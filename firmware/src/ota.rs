//! OTA: signed-manifest update check against GitHub Releases, and boot
//! validation with rollback. Policy and verification: fw_core::ota.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use esp_idf_svc::ota::EspOta;
use esp_idf_svc::sys;
use fw_core::ota::{
    parse_pubkey, should_update, verify_manifest, BootCheck, BootVerdict, ImageVerifier,
    CHECK_PERIOD_MS, FIRST_CHECK_MS,
};

use crate::net::Http;
use crate::shared::{now_ms, Shared};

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
pub fn run_boot_check(shared: Arc<Shared>) {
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

/// Periodic update check. Disabled when no public key was compiled in.
pub fn run_updates(shared: Arc<Shared>, manifest_url: &'static str, pubkey_hex: &'static str) {
    let Some(key) = parse_pubkey(pubkey_hex) else {
        log::error!("ota: LED_OTA_PUBKEY invalid; updates disabled");
        return;
    };
    std::thread::sleep(Duration::from_millis(FIRST_CHECK_MS));
    loop {
        if shared.wifi_up.load(Ordering::Relaxed) {
            match check_and_install(&shared, manifest_url, &key) {
                Ok(false) => log::info!("ota: up to date ({})", fw_core::VERSION),
                Ok(true) => {
                    log::info!("ota: update installed, rebooting");
                    std::thread::sleep(Duration::from_millis(500));
                    // SAFETY: plain FFI.
                    unsafe { sys::esp_restart() };
                }
                Err(e) => log::warn!("ota: check failed: {e:#}"),
            }
            shared.updating.store(false, Ordering::Relaxed);
        }
        std::thread::sleep(Duration::from_millis(CHECK_PERIOD_MS));
    }
}

fn fetch(http: &mut Http, url: &str, max: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let status = http.stream(url, |chunk| {
        if out.len() + chunk.len() > max {
            bail!("{url}: larger than {max} bytes");
        }
        out.extend_from_slice(chunk);
        Ok(())
    })?;
    if !(200..300).contains(&status) {
        bail!("{url}: HTTP {status}");
    }
    Ok(out)
}

fn check_and_install(
    shared: &Shared,
    manifest_url: &str,
    key: &ed25519_dalek_key::VerifyingKey,
) -> Result<bool> {
    let mut http = Http::with_redirects();
    let manifest = fetch(&mut http, manifest_url, 4096).context("manifest")?;
    let sig = fetch(&mut http, &format!("{manifest_url}.sig"), 512).context("signature")?;
    let m = verify_manifest(&manifest, &String::from_utf8_lossy(&sig), key)
        .map_err(|e| anyhow::anyhow!("manifest rejected: {e:?}"))?;
    if !should_update(fw_core::VERSION, &m) {
        return Ok(false);
    }
    log::info!("ota: installing {} ({} bytes) from {}", m.version, m.size, m.url);
    shared.updating.store(true, Ordering::Relaxed);
    let mut verifier = ImageVerifier::new(&m).context("manifest hash")?;
    let mut ota = EspOta::new()?;
    let mut update = ota.initiate_update()?;
    let status = http.stream(&m.url, |chunk| {
        verifier.update(chunk).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        update.write(chunk)?;
        Ok(())
    });
    let ok = match status {
        Ok(s) if (200..300).contains(&s) => verifier.finish().map_err(|e| anyhow::anyhow!("{e:?}")),
        Ok(s) => Err(anyhow::anyhow!("image: HTTP {s}")),
        Err(e) => Err(e),
    };
    match ok {
        Ok(()) => {
            update.complete()?;
            Ok(true)
        }
        Err(e) => {
            let _ = update.abort();
            Err(e)
        }
    }
}

/// fw-core re-exports the key type via ed25519-dalek; alias the path.
mod ed25519_dalek_key {
    pub use fw_core::ota::VerifyingKey;
}
