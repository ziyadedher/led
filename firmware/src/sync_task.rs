//! Sync thread: drives fw_core::sync::SyncMachine over HTTPS.

use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Duration;

use fw_core::sync::{Config, Event, Patch, Poll, SyncMachine};

use crate::net::Http;
use crate::shared::{now_ms, unix_ms, Shared};

pub fn run(shared: Arc<Shared>, cfg: Config, nudge_rx: Receiver<()>, patch_rx: Receiver<Patch>) {
    log::info!("sync: panel {:?} at {}", cfg.panel_name, cfg.supabase_url);
    let mut machine = SyncMachine::new(cfg);
    let mut http = Http::new();
    loop {
        while nudge_rx.try_recv().is_ok() {
            machine.nudge();
        }
        while let Ok(p) = patch_rx.try_recv() {
            machine.queue_patch(p);
        }
        if !shared.online() {
            http.close();
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        match machine.next(now_ms(), unix_ms()) {
            Poll::Request(req) => {
                log::debug!("sync: {:?} {}", req.method, req.url);
                let resp = http.execute(&req);
                if let Err(e) = &resp {
                    log::warn!("sync: {:?} {} failed: {e}", req.method, req.url);
                }
                match machine.on_response(now_ms(), resp) {
                    Some(Event::Resolved(id)) => {
                        log::info!("sync: panel id {id}");
                        *shared.panel_id.lock().unwrap() = id;
                    }
                    Some(Event::Downloaded(d)) => {
                        log::info!(
                            "sync: {} mode={} brightness={} off={} entries={}{}",
                            d.meta.last_updated,
                            d.meta.mode,
                            d.meta.brightness,
                            d.meta.is_off,
                            d.entries.len(),
                            if d.config.is_some() { " (new config)" } else { "" }
                        );
                        shared.apply_download(*d, now_ms());
                        *shared.held_last_updated.lock().unwrap() = machine.held_last_updated().to_string();
                        shared.sync_state.store(1, Ordering::Relaxed);
                    }
                    Some(Event::Failed(why)) => {
                        log::warn!("sync: {why}");
                        shared.sync_state.store(2, Ordering::Relaxed);
                    }
                    Some(Event::Patched) => {
                        shared.sync_state.store(1, Ordering::Relaxed);
                    }
                    None => {
                        if shared.sync_state.load(Ordering::Relaxed) == 2 {
                            shared.sync_state.store(1, Ordering::Relaxed);
                        }
                    }
                }
            }
            Poll::Idle { until_ms } => {
                let wait = until_ms.saturating_sub(now_ms()).clamp(1, 100);
                if nudge_rx.recv_timeout(Duration::from_millis(wait)).is_ok() {
                    machine.nudge();
                }
            }
            Poll::Busy => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}
