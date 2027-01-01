//! ESP32-S3 HUB75 panel firmware.
//!
//! Threads:
//! * display (core 1, highest app priority): render + encode + flip.
//!   Refresh itself is DMA-driven and needs no CPU.
//! * controls (core 0): encoder/toggle at 1 kHz, CC sense, status LED.
//! * sync, realtime, ota (core 0): network.
//! * improv (core 0): Wi-Fi setup over USB.
//! * main: Wi-Fi supervisor (see wifi.rs).
//!
//! All non-hardware logic lives in crates/fw-core (host-tested).

mod config;
mod controls;
mod display;
mod hub75;
mod improv;
mod net;
mod ota;
mod portal;
mod realtime;
mod selftest;
mod shared;
mod stats;
mod sync_task;
mod wifi;

use std::ffi::CStr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use esp_idf_svc::{
    eventloop::EspSystemEventLoop,
    hal::{cpu::Core, peripherals::Peripherals, task::thread::ThreadSpawnConfiguration},
    nvs::EspDefaultNvsPartition,
};
use fw_core::{power::BudgetConfig, selftest::Report};

use crate::shared::{Channels, Shared};

/// Start a pinned thread. Stack sizes are tight because a board without
/// PSRAM has ~320 KB in all; the stats log shows what each leaves unused.
fn spawn(name: &'static CStr, core: Core, prio: u8, stack: usize, f: impl FnOnce() + Send + 'static) {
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
        "led-firmware {} on {} (updates: {}, panel {:?}, PCLK div {}, color order {:?})",
        fw_core::driver_version(),
        board.name,
        cfg.variant.unwrap_or("off"),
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
    if stored.panel.is_none() && !panel_name.is_empty() {
        settings.lock().unwrap().save_panel(&panel_name)?;
    }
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
    let Channels { nudge_tx, nudge_rx, patch_tx, patch_rx, live_tx, live_rx } = Channels::new();

    let mut report = Report::default();
    if offline {
        selftest::panel_lines(&board, &mut report);
    }

    // Display first, before Wi-Fi takes internal RAM: its frame buffers
    // must come from internal DMA-capable SRAM.
    let (s, c) = (shared.clone(), display::DisplayConfig {
        pins: board.pins.hub75,
        clk_div: cfg.clk_div,
        drive: cfg.drive,
        color_order: cfg.color_order,
        gamma: cfg.gamma,
        model: cfg.model,
    });
    spawn(c"display", Core::Core1, 20, 24 * 1024, move || display::run(s, live_rx, c));

    if offline {
        log::warn!("offline bring-up image (no Supabase): self-test, then patterns and scenes");
        shared.set_local_mode("test", None);
        let (modem, nvs) = (peripherals.modem, nvs_part);
        selftest::rest(&board, &mut report, modem, sysloop, nvs, &shared);
        let c = controls::ControlsConfig {
            board,
            budget,
            encoder_steps: cfg.encoder_steps,
            // A failure stays on the panel until somebody uses the knob.
            offline: Some(controls::Offline { demo: report.passed() }),
        };
        controls::run(shared, patch_tx, c);
        return Ok(());
    }
    if !online {
        log::warn!("no panel name configured; opening setup");
    }

    let (s, c) = (shared.clone(), controls::ControlsConfig {
        board,
        budget,
        encoder_steps: cfg.encoder_steps,
        offline: None,
    });
    spawn(c"controls", Core::Core0, 10, 5 * 1024, move || controls::run(s, patch_tx, c));

    if ota::pending_verify() {
        let (s, st) = (shared.clone(), settings.clone());
        spawn(c"bootcheck", Core::Core0, 5, 4 * 1024, move || ota::run_boot_check(s, st));
    }

    let info = [
        "led-firmware".to_string(),
        fw_core::VERSION.to_string(),
        "ESP32-S3".to_string(),
        if panel_name.is_empty() { "LED panel".to_string() } else { panel_name.clone() },
    ];
    let (s, provisioned) = (settings.clone(), creds.is_some());
    spawn(c"improv", Core::Core0, 4, 4 * 1024, move || improv::run(s, info, provisioned));

    if online {
        let (url, key) = (cfg.supabase_url.to_string(), cfg.anon_key.to_string());
        let c = fw_core::sync::Config {
            supabase_url: url.clone(),
            anon_key: key.clone(),
            panel_name: panel_name.clone(),
        };
        let s = shared.clone();
        spawn(c"sync", Core::Core0, 8, 12 * 1024, move || sync_task::run(s, c, nudge_rx, patch_rx));

        let (s, nudge_tx) = (shared.clone(), nudge_tx.clone());
        spawn(c"realtime", Core::Core0, 7, 7 * 1024, move || realtime::run(s, url, key, nudge_tx, live_tx));
    }

    if let Some(variant) = cfg.variant {
        let (s, st) = (shared.clone(), settings.clone());
        spawn(c"ota", Core::Core0, 3, 10 * 1024, move || ota::run_updates(s, st, variant));
    }

    wifi::Supervisor::new(
        peripherals.modem,
        sysloop,
        nvs_part,
        wifi::Config { creds, panel_name },
        shared,
        settings,
        nudge_tx,
    )?
    .run()
}
