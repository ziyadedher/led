//! Updates from GitHub Releases, and boot validation with rollback.
//! Policy and verification: fw_core::ota.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use esp_idf_svc::ota::EspOta;
use esp_idf_svc::sys;
use fw_core::ota::{
    manifest_url, parse_manifest, should_update, BootCheck, BootVerdict, ImageVerifier,
    CHECK_PERIOD_MS, FIRST_CHECK_MS,
};

use crate::net::{Http, Settings};
use crate::shared::{now_ms, restart, Shared};

/// Time for sync and realtime to hang up before a check.
const SETTLE: Duration = Duration::from_secs(3);

/// Whether the running image still has to prove itself.
pub fn pending_verify() -> bool {
    let mut state: sys::esp_ota_img_states_t = 0;
    // SAFETY: FFI; the running partition pointer is static.
    unsafe {
        let part = sys::esp_ota_get_running_partition();
        sys::esp_ota_get_state_partition(part, &mut state) == sys::ESP_OK
            && state == sys::esp_ota_img_states_t_ESP_OTA_IMG_PENDING_VERIFY
    }
}

/// Boot validation thread: mark valid once healthy, else roll back.
pub fn run_boot_check(shared: Arc<Shared>, settings: Arc<Mutex<Settings>>) {
    let check = BootCheck::default();
    log::warn!("ota: new image pending verification (rollback in {} s if unhealthy)", check.deadline_ms / 1000);
    loop {
        let v = check.verdict(
            now_ms(),
            shared.frames.load(Ordering::Relaxed),
            shared.synced_once.load(Ordering::Relaxed),
            shared.has_wifi_creds.load(Ordering::Relaxed),
        );
        match v {
            BootVerdict::Wait => std::thread::sleep(Duration::from_secs(1)),
            BootVerdict::MarkValid => {
                // SAFETY: plain FFI.
                unsafe { sys::esp_ota_mark_app_valid_cancel_rollback() };
                // It stuck: forget the attempt, so going back to an older
                // version over USB doesn't block this one.
                let _ = settings.lock().unwrap().set_attempted_update("");
                log::info!("ota: image marked valid");
                return;
            }
            BootVerdict::Rollback => {
                log::error!("ota: image unhealthy, rolling back");
                // SAFETY: plain FFI; reboots.
                unsafe { sys::esp_ota_mark_app_invalid_rollback_and_reboot() };
                return;
            }
        }
    }
}

/// Periodic update check.
pub fn run_updates(shared: Arc<Shared>, settings: Arc<Mutex<Settings>>, variant: &'static str) {
    std::thread::sleep(Duration::from_millis(FIRST_CHECK_MS));
    loop {
        if shared.wifi_up.load(Ordering::Relaxed) {
            shared.network_busy.store(true, Ordering::Relaxed);
            let began = now_ms();
            std::thread::sleep(SETTLE);
            match check_and_install(&shared, &settings, variant) {
                Ok(false) => log::info!("ota: up to date ({})", fw_core::VERSION),
                Ok(true) => {
                    log::info!("ota: update installed in {} s, rebooting", (now_ms() - began) / 1000);
                    restart();
                }
                Err(e) => log::warn!("ota: {e:#}"),
            }
            shared.updating.store(false, Ordering::Relaxed);
            shared.network_busy.store(false, Ordering::Relaxed);
        }
        std::thread::sleep(Duration::from_millis(CHECK_PERIOD_MS));
    }
}

fn fetch_manifest(http: &mut Http, url: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let status = http.stream(url, |chunk| {
        if out.len() + chunk.len() > 4096 {
            bail!("too large");
        }
        out.extend_from_slice(chunk);
        Ok(())
    })?;
    if !(200..300).contains(&status) {
        bail!("HTTP {status}");
    }
    Ok(out)
}

fn check_and_install(shared: &Shared, settings: &Mutex<Settings>, variant: &str) -> Result<bool> {
    let mut http = Http::with_redirects();
    let url = manifest_url(variant);
    let json = fetch_manifest(&mut http, &url).with_context(|| format!("manifest {url}"))?;
    // SAFETY: FFI; partition entries are static, NULL if there is no slot.
    let slot = unsafe { sys::esp_ota_get_next_update_partition(core::ptr::null()).as_ref() }
        .context("no update slot")?
        .size;
    let m = parse_manifest(&json, variant, slot).map_err(|e| anyhow::anyhow!("manifest rejected: {e:?}"))?;
    let attempted = settings.lock().unwrap().attempted_update();
    if !should_update(fw_core::VERSION, attempted.as_deref(), &m) {
        return Ok(false);
    }

    log::info!("ota: installing {} ({} bytes) from {}", m.version, m.size, m.url);
    shared.updating.store(true, Ordering::Relaxed);
    // The image comes from the same host: reconnect rather than hold two.
    http.close();
    let mut verifier = ImageVerifier::new(&m).context("manifest hash")?;
    let mut ota = EspOta::new()?;
    // Erase only what the image needs; the size is enforced below.
    let mut update = ota.initiate_update_with_known_size(m.size as usize)?;
    let written = http
        .stream(&m.url, |chunk| {
            verifier.update(chunk).map_err(|e| anyhow::anyhow!("{e:?}"))?;
            update.write(chunk)?;
            Ok(())
        })
        .and_then(|status| match status {
            200..=299 => verifier.finish().map_err(|e| anyhow::anyhow!("{e:?}")),
            s => Err(anyhow::anyhow!("HTTP {s}")),
        });
    if let Err(e) = written {
        let _ = update.abort();
        return Err(e.context("image"));
    }
    // Before switching: if the new image can't even boot, the rollback
    // must already know not to fetch it again.
    settings.lock().unwrap().set_attempted_update(&m.version)?;
    update.complete()?;
    Ok(true)
}
