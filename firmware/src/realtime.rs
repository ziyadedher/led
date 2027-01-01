//! Supabase Realtime over the esp_websocket_client component.
//! Protocol logic (join, heartbeat, echo filtering): fw_core::realtime.

use std::sync::mpsc::{self, SyncSender};
use std::sync::Arc;
use std::time::Duration;

use esp_idf_svc::ws::client::{
    EspWebSocketClient, EspWebSocketClientConfig, WebSocketEventType,
};
use esp_idf_svc::ws::FrameType;
use fw_core::live::LiveEvent;
use fw_core::realtime::{classify, join_message, ws_url, Frame, Liveness, Tick, RECONNECT_MS};

use crate::shared::{now_ms, Shared};

/// Messages larger than this are not parsed; a big `postgres_changes`
/// (a gif row) just nudges sync, which is all it would do anyway.
const MAX_MESSAGE: usize = 32 * 1024;

enum WsEvent {
    Connected,
    Closed,
    Text(String),
    TooBig,
}

pub fn run(
    shared: Arc<Shared>,
    supabase_url: String,
    anon_key: String,
    nudge_tx: SyncSender<()>,
    live_tx: SyncSender<LiveEvent>,
) {
    let Some(url) = ws_url(&supabase_url, &anon_key) else {
        log::error!("realtime: bad SUPABASE_URL {supabase_url:?}");
        return;
    };
    loop {
        let panel_id = shared.panel_id.lock().unwrap().clone();
        if panel_id.is_empty() || !shared.online() {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        if let Err(e) = session(&shared, &url, &panel_id, &anon_key, &nudge_tx, &live_tx) {
            log::warn!("realtime: {e:#}");
        }
        std::thread::sleep(Duration::from_millis(RECONNECT_MS));
    }
}

fn session(
    shared: &Shared,
    url: &str,
    panel_id: &str,
    anon_key: &str,
    nudge_tx: &SyncSender<()>,
    live_tx: &SyncSender<LiveEvent>,
) -> anyhow::Result<()> {
    let (tx, rx) = mpsc::sync_channel::<WsEvent>(32);
    let mut partial: Vec<u8> = Vec::new();
    let mut too_big = false;
    let config = EspWebSocketClientConfig {
        crt_bundle_attach: Some(esp_idf_svc::sys::esp_crt_bundle_attach),
        disable_auto_reconnect: true,
        buffer_size: 4096,
        task_stack: 6144,
        network_timeout_ms: Duration::from_secs(20),
        ..Default::default()
    };
    let mut client = EspWebSocketClient::new(url, &config, Duration::from_secs(20), move |ev| {
        let ev = match ev {
            Ok(ev) => ev,
            // esp-idf-svc doesn't know the client's BEGIN / FINISH events
            // and reports them as this error. BEGIN precedes every connect:
            // treating it as a failure hung up before the handshake.
            Err(e) if e.0.code() == esp_idf_svc::sys::ESP_ERR_INVALID_ARG => return,
            Err(_) => {
                let _ = tx.try_send(WsEvent::Closed);
                return;
            }
        };
        match &ev.event_type {
            WebSocketEventType::Connected => {
                let _ = tx.try_send(WsEvent::Connected);
            }
            WebSocketEventType::Disconnected
            | WebSocketEventType::Closed
            | WebSocketEventType::Close(_) => {
                let _ = tx.try_send(WsEvent::Closed);
            }
            WebSocketEventType::Text(msg) => {
                if msg.is_first() {
                    partial.clear();
                    too_big = false;
                }
                if partial.len() + msg.data().len() > MAX_MESSAGE {
                    too_big = true;
                    partial.clear();
                } else if !too_big {
                    partial.extend_from_slice(msg.data());
                }
                if msg.is_last() {
                    let ev = if too_big {
                        WsEvent::TooBig
                    } else {
                        // Hand the buffer over instead of copying it.
                        String::from_utf8(std::mem::take(&mut partial)).map_or(WsEvent::TooBig, WsEvent::Text)
                    };
                    partial.clear();
                    let _ = tx.try_send(ev);
                }
            }
            _ => {}
        }
    })?;

    let mut liveness = Liveness::new(now_ms());
    let mut joined = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(WsEvent::Connected) => {
                client.send(FrameType::Text(false), join_message(panel_id, anon_key).as_bytes())?;
                joined = true;
                liveness = Liveness::new(now_ms());
                log::info!("realtime: joined realtime:driver:{panel_id}");
                // Catch anything missed while disconnected.
                let _ = nudge_tx.try_send(());
            }
            Ok(WsEvent::Closed) => anyhow::bail!("socket closed"),
            Ok(WsEvent::TooBig) => {
                liveness.received(now_ms());
                let _ = nudge_tx.try_send(());
            }
            Ok(WsEvent::Text(text)) => {
                liveness.received(now_ms());
                let held = shared.held_last_updated.lock().unwrap().clone();
                match classify(&text, &held) {
                    Frame::Nudge => {
                        let _ = nudge_tx.try_send(());
                    }
                    Frame::Live(e) => {
                        let _ = live_tx.try_send(e);
                    }
                    Frame::Trouble => anyhow::bail!("channel error: {text}"),
                    Frame::Ignore => {}
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => anyhow::bail!("callback gone"),
        }
        if joined {
            match liveness.tick(now_ms()) {
                Tick::SendHeartbeat(m) => client.send(FrameType::Text(false), m.as_bytes())?,
                Tick::Reconnect => anyhow::bail!("no frames for too long"),
                Tick::Wait => {}
            }
        } else if liveness.tick(now_ms()) == Tick::Reconnect {
            anyhow::bail!("connect timed out");
        }
        if !shared.online() {
            return Ok(());
        }
        // Reconnect if the panel was re-resolved (row recreated).
        if *shared.panel_id.lock().unwrap() != panel_id {
            anyhow::bail!("panel id changed");
        }
    }
}
