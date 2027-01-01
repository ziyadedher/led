//! ESP32-S3 HUB75 panel firmware.
//!
//! Threads:
//! * display (core 1, highest app priority): render + encode + flip.
//!   Refresh itself is DMA-driven and needs no CPU.
//! * controls (core 0): encoder/toggle at 1 kHz, CC sense, status LED.
//! * sync, realtime, ota (core 0): network.
//! * main: Wi-Fi supervisor (station, setup portal, SNTP).
//!
//! All non-hardware logic lives in crates/fw-core (host-tested).

mod config;
mod controls;
mod display;
mod hub75;
mod net;
mod ota;
mod provision;
mod realtime;
mod shared;
mod sync_task;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use display_core::{setup::SetupScene, text::Rgb};
use esp_idf_svc::{
    eventloop::EspSystemEventLoop,
    ipv4,
    netif::{EspNetif, NetifConfiguration, NetifStack},
    hal::{cpu::Core, peripherals::Peripherals},
    hal::task::thread::ThreadSpawnConfiguration,
    nvs::EspDefaultNvsPartition,
    sntp::EspSntp,
    wifi::{
        AccessPointConfiguration, AuthMethod, BlockingWifi, ClientConfiguration, Configuration,
        EspWifi, WifiDriver, WifiEvent,
    },
};
use fw_core::{power::BudgetConfig, provision::{ap_ssid, join_failure, password_rejected, setup_note}};

use crate::shared::{now_ms, Channels, Shared};

/// Station connect attempts before the setup AP opens alongside.
const STA_TRIES_BEFORE_PORTAL: u32 = 3;
/// How long setup opened by hand waits for a phone before giving up.
const ASKED_SETUP_TIMEOUT: Duration = Duration::from_secs(300);

fn spawn(name: &'static core::ffi::CStr, core: Core, prio: u8, stack: usize, f: impl FnOnce() + Send + 'static) {
    ThreadSpawnConfiguration {
        name: Some(name),
        stack_size: stack,
        priority: prio,
        pin_to_core: Some(core),
        ..Default::default()
    }
    .set()
    .expect("thread config");
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(f)
        .expect("spawn");
    ThreadSpawnConfiguration::default().set().expect("thread config reset");
}

fn main() -> Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();

    let cfg = config::build();
    let board = cfg.board;
    log::info!(
        "led-firmware {} on {} (panel {:?}, PCLK div {}, color order {:?})",
        fw_core::driver_version(),
        board.name,
        cfg.panel,
        cfg.clk_div,
        cfg.color_order
    );
    for (sig, gpio, idc) in board.pins.hub75.table() {
        log::info!("  HUB75 {sig:>3}: GPIO{gpio:<2} -> IDC pin {idc}");
    }

    let peripherals = Peripherals::take()?;
    let sysloop = EspSystemEventLoop::take()?;
    let nvs_part = EspDefaultNvsPartition::take()?;
    let settings = Arc::new(Mutex::new(net::Settings::open(nvs_part.clone())?));
    let stored = settings.lock().unwrap().load();

    let creds = stored
        .ssid
        .clone()
        .map(|s| (s, stored.password.clone()))
        .or_else(|| cfg.wifi.map(|(s, p)| (s.to_string(), p.to_string())));
    let panel_name = stored.panel.clone().unwrap_or_else(|| cfg.panel.to_string());
    // No Supabase compiled in = the offline bring-up image: no network
    // at all, the knob walks through test patterns and scenes.
    let offline = cfg.supabase_url.is_empty() || cfg.anon_key.is_empty();
    // A fleet image without a panel name must be provisioned first.
    let online = !offline && !panel_name.is_empty();

    let budget = BudgetConfig {
        fallback_ma: cfg.supply_ma,
        logic_on_supply: board.has_cc_sense,
    };
    let shared = Shared::new(budget.fallback_ma, budget.logic_on_supply);
    shared.has_wifi_creds.store(creds.is_some(), Ordering::Relaxed);
    let ch = Channels::new();

    // Display first, before Wi-Fi takes internal RAM: its frame buffers
    // must come from internal DMA-capable SRAM.
    {
        let shared = shared.clone();
        let live_rx = ch.live_rx;
        let dcfg = display::DisplayConfig {
            pins: board.pins.hub75,
            clk_div: cfg.clk_div,
            color_order: cfg.color_order,
            gamma: cfg.gamma,
            model: cfg.model,
        };
        spawn(c"display", Core::Core1, 20, 24 * 1024, move || display::run(shared, live_rx, dcfg));
    }

    if offline {
        log::warn!(
            "offline bring-up image (built without SUPABASE_URL / SUPABASE_ANON_KEY): \
             the knob cycles test patterns and scenes locally"
        );
        // LED_OFFLINE_HOLD=<pattern> (e.g. Checkerboard) pins one test
        // pattern instead of cycling, for photos / debugging.
        match option_env!("LED_OFFLINE_HOLD") {
            Some(p) if !p.is_empty() => {
                let raw = format!("{{\"pattern\":\"{p}\"}}");
                shared.set_local_mode("test", Some(&raw));
            }
            _ => shared.set_local_mode("test", None),
        }
        if let Some(b) = option_env!("LED_OFFLINE_BRIGHTNESS").and_then(|v| v.parse::<f32>().ok()) {
            let mut p = shared.panel.lock().unwrap();
            p.brightness = b.clamp(0.0, 1.0);
            p.version = p.version.wrapping_add(1);
        }
    } else if panel_name.is_empty() {
        log::warn!("no panel name configured; opening the setup portal");
    }
    {
        let shared = shared.clone();
        let tx = ch.patch_tx.clone();
        let ccfg = controls::ControlsConfig {
            board,
            budget,
            encoder_steps: cfg.encoder_steps,
            offline,
        };
        spawn(c"controls", Core::Core0, 10, 8 * 1024, move || controls::run(shared, tx, ccfg));
    }

    if ota::pending_verify() {
        let shared = shared.clone();
        spawn(c"bootcheck", Core::Core0, 5, 4 * 1024, move || ota::run_boot_check(shared));
    }

    {
        let settings = settings.clone();
        let provisioned = Arc::new(std::sync::atomic::AtomicBool::new(creds.is_some()));
        let info = [
            "led-firmware".to_string(),
            fw_core::VERSION.to_string(),
            "ESP32-S3".to_string(),
            if panel_name.is_empty() { "LED panel".to_string() } else { panel_name.clone() },
        ];
        spawn(c"improv", Core::Core0, 4, 6 * 1024, move || provision::run_improv(settings, info, provisioned));
    }

    if online {
        let sync_cfg = fw_core::sync::Config {
            supabase_url: cfg.supabase_url.to_string(),
            anon_key: cfg.anon_key.to_string(),
            panel_name: panel_name.clone(),
        };
        let s = shared.clone();
        let (nudge_rx, patch_rx) = (ch.nudge_rx, ch.patch_rx);
        spawn(c"sync", Core::Core0, 8, 16 * 1024, move || sync_task::run(s, sync_cfg, nudge_rx, patch_rx));

        let s = shared.clone();
        let (url, key) = (cfg.supabase_url.to_string(), cfg.anon_key.to_string());
        let (ntx, ltx) = (ch.nudge_tx.clone(), ch.live_tx.clone());
        spawn(c"realtime", Core::Core0, 7, 10 * 1024, move || realtime::run(s, url, key, ntx, ltx));
    }

    if let Some(pk) = cfg.ota_pubkey {
        let s = shared.clone();
        let url = cfg.manifest_url;
        spawn(c"ota", Core::Core0, 3, 16 * 1024, move || ota::run_updates(s, url, pk));
    } else {
        log::info!("ota: no LED_OTA_PUBKEY compiled in; updates disabled");
    }

    if offline {
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }

    // ---- Wi-Fi supervisor (this thread) ----
    let _wifi_events = sysloop.subscribe::<WifiEvent, _>(|ev| {
        if let WifiEvent::StaDisconnected(d) = ev {
            // 8 (we left on purpose) and 205 (generic retry failure) follow
            // the real cause; keep that.
            if !matches!(d.reason(), 8 | 205) {
                provision::LAST_DISCONNECT.store(d.reason(), Ordering::Relaxed);
            }
        }
    })?;
    let mut wifi = BlockingWifi::wrap(
        EspWifi::wrap_all(
            WifiDriver::new(peripherals.modem, sysloop.clone(), Some(nvs_part))?,
            EspNetif::new(NetifStack::Sta)?,
            // Phones on the setup network must ask us for DNS (the default
            // is 8.8.8.8, unreachable from there): see `start_dns`.
            EspNetif::new_with_conf(&NetifConfiguration {
                ip_configuration: Some(ipv4::Configuration::Router(ipv4::RouterConfiguration {
                    dns: Some(provision::PORTAL_IP),
                    ..Default::default()
                })),
                ..NetifConfiguration::wifi_default_router()
            })?,
        )?,
        sysloop,
    )?;
    let mac = wifi.wifi().sta_netif().get_mac().unwrap_or([0; 6]);
    let ap_name = ap_ssid(mac);
    let mut sntp: Option<EspSntp<'static>> = None;
    let mut portal = None;
    let mut failures = 0u32;
    let mut started = false;
    // Setup opened with the knob: until then, don't rejoin the saved network.
    let mut asked_until: Option<Instant> = None;

    loop {
        if shared.want_setup.swap(false, Ordering::Relaxed) {
            asked_until = Some(Instant::now() + ASKED_SETUP_TIMEOUT);
        }
        let want_portal = creds.is_none()
            || panel_name.is_empty()
            || failures >= STA_TRIES_BEFORE_PORTAL
            || asked_until.is_some()
            || portal.is_some();

        if want_portal && portal.is_none() {
            log::info!("wifi: opening setup AP {ap_name:?} (portal http://192.168.71.1/)");
            let ap = AccessPointConfiguration {
                ssid: ap_name.as_str().try_into().unwrap_or_default(),
                auth_method: AuthMethod::None,
                channel: 6,
                ..Default::default()
            };
            let conf = match &creds {
                Some((s, p)) => Configuration::Mixed(client_config(s, p), ap),
                None => Configuration::Mixed(ClientConfiguration::default(), ap),
            };
            if started {
                let _ = wifi.stop();
            }
            wifi.set_configuration(&conf)?;
            wifi.start()?;
            started = true;
            let networks = scan(&mut wifi);
            provision::start_dns();
            portal = Some(provision::start_portal(
                settings.clone(),
                networks,
                panel_name.clone(),
                creds.as_ref().map(|c| c.0.clone()).unwrap_or_default(),
            )?);
            shared.setup_active.store(true, Ordering::Relaxed);
            shared.panel.lock().unwrap().setup = Some(SetupScene {
                color: Rgb { r: 0xff, g: 0xb8, b: 0x4d },
                ssid: ap_name.clone(),
                portal_url: provision::PORTAL_IP.to_string(),
                note: Some(setup_note(
                    &ap_name,
                    &provision::PORTAL_IP.to_string(),
                    creds.as_ref().map_or("", |c| c.0.as_str()),
                    if asked_until.is_some() { 0 } else { provision::LAST_DISCONNECT.load(Ordering::Relaxed) },
                )),
            });
            bump(&shared);
        }

        let Some((ssid, pass)) = &creds else {
            // Portal only; it reboots once credentials are saved.
            std::thread::sleep(Duration::from_secs(1));
            continue;
        };

        if let Some(until) = asked_until {
            if Instant::now() < until || provision::portal_clients() > 0 {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            // Nobody came: back to the saved network.
            asked_until = None;
        }

        if !wifi.is_connected().unwrap_or(false) {
            // Joining moves the radio to the router's channel, which would
            // drop a phone that's filling in the setup form.
            if portal.is_some() && provision::portal_clients() > 0 {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            shared.wifi_up.store(false, Ordering::Relaxed);
            if !started {
                wifi.set_configuration(&Configuration::Client(client_config(ssid, pass)))?;
                wifi.start()?;
                started = true;
            }
            log::info!("wifi: connecting to {ssid:?} (attempt {})", failures + 1);
            match wifi.connect().and_then(|()| wifi.wait_netif_up()) {
                Ok(()) => {
                    failures = 0;
                    if portal.is_some() {
                        // The network came back while setup was open. A
                        // restart closes setup and frees its memory.
                        log::info!("wifi: joined {ssid:?}; restarting to leave setup");
                        std::thread::sleep(Duration::from_millis(200));
                        // SAFETY: plain FFI.
                        unsafe { esp_idf_svc::sys::esp_restart() };
                    }
                    let ip = wifi.wifi().sta_netif().get_ip_info().map(|i| i.ip.to_string()).unwrap_or_default();
                    log::info!("wifi: up, IP {ip}");
                    shared.wifi_up.store(true, Ordering::Relaxed);
                    if sntp.is_none() {
                        sntp = EspSntp::new_default().ok();
                    }
                    let _ = ch.nudge_tx.try_send(());
                }
                Err(e) => {
                    failures += 1;
                    let reason = provision::LAST_DISCONNECT.load(Ordering::Relaxed);
                    if let Some(why) = join_failure(ssid, reason) {
                        log::warn!("wifi: {why} (reason {reason})");
                    }
                    log::warn!("wifi: connect failed: {e}");
                    // A refused password won't fix itself: ask right away.
                    if password_rejected(reason) && portal.is_none() {
                        failures = failures.max(STA_TRIES_BEFORE_PORTAL);
                        continue;
                    }
                    std::thread::sleep(Duration::from_secs(u64::from(failures.min(6)) * 5));
                }
            }
        } else {
            shared.wifi_up.store(true, Ordering::Relaxed);
            std::thread::sleep(Duration::from_secs(1));
        }
        let _ = now_ms;
    }
}

fn client_config(ssid: &str, pass: &str) -> ClientConfiguration {
    ClientConfiguration {
        ssid: ssid.try_into().unwrap_or_default(),
        password: pass.try_into().unwrap_or_default(),
        auth_method: if pass.is_empty() { AuthMethod::None } else { AuthMethod::WPA2Personal },
        ..Default::default()
    }
}

fn scan(wifi: &mut BlockingWifi<EspWifi<'static>>) -> Vec<String> {
    let aps = wifi.scan().unwrap_or_else(|e| {
        log::warn!("wifi: scan failed: {e}");
        Vec::new()
    });
    log::info!("wifi: {} access points in range (2.4 GHz)", aps.len());
    let mut found: Vec<(i8, String)> = aps
        .into_iter()
        .inspect(|a| log::info!("wifi: sees {:?} on channel {} at {} dBm", a.ssid, a.channel, a.signal_strength))
        .map(|a| (a.signal_strength, a.ssid.to_string()))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    let mut names: Vec<String> = Vec::new();
    for (_, s) in found {
        if !s.is_empty() && !names.contains(&s) {
            names.push(s);
        }
    }
    names.truncate(20);
    names
}

fn bump(shared: &Shared) {
    let mut p = shared.panel.lock().unwrap();
    p.version = p.version.wrapping_add(1);
}
