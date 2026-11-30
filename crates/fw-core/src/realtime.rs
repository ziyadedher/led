//! Supabase Realtime (Phoenix channels over WebSocket) protocol.
//!
//! Same subscription as the Pi driver (crates/driver/src/realtime.rs):
//! topic `realtime:driver:<panel_id>`, `postgres_changes` for our
//! `panels` row and its `entries`, plus Broadcast (reactions/doodles).
//! A `postgres_changes` event nudges sync, which re-pulls via PostgREST;
//! our own heartbeat writes are filtered out so they don't cost a probe.

use serde_json::{json, Value};

use crate::live::{self, LiveEvent};
use crate::time::same_instant;

pub const HEARTBEAT_MS: u64 = 30_000;
/// No frame for two heartbeats (the server replies to each): half-open.
pub const LIVENESS_MS: u64 = 2 * HEARTBEAT_MS + 5_000;
pub const RECONNECT_MS: u64 = 5_000;

/// `wss://<ref>.supabase.co/realtime/v1/websocket?apikey=..&vsn=1.0.0`.
#[must_use]
pub fn ws_url(supabase_url: &str, anon_key: &str) -> Option<String> {
    let base = supabase_url.trim_end_matches('/');
    let swapped = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        return None;
    };
    Some(format!("{swapped}/realtime/v1/websocket?apikey={anon_key}&vsn=1.0.0"))
}

#[must_use]
pub fn topic(panel_id: &str) -> String {
    format!("realtime:driver:{panel_id}")
}

/// The `phx_join` for our channel.
#[must_use]
pub fn join_message(panel_id: &str, anon_key: &str) -> String {
    json!({
        "topic": topic(panel_id),
        "event": "phx_join",
        "payload": {
            "config": {
                "broadcast": { "self": false, "ack": false },
                "postgres_changes": [
                    { "event": "*", "schema": "public", "table": "panels",
                      "filter": format!("id=eq.{panel_id}") },
                    { "event": "*", "schema": "public", "table": "entries",
                      "filter": format!("panel_id=eq.{panel_id}") }
                ]
            },
            "access_token": anon_key
        },
        "ref": "1",
        "join_ref": "1"
    })
    .to_string()
}

#[must_use]
pub fn heartbeat_message(seq: u64) -> String {
    json!({ "topic": "phoenix", "event": "heartbeat", "payload": {}, "ref": seq.to_string() })
        .to_string()
}

/// What to do with one incoming text frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Frame {
    Nudge,
    Live(LiveEvent),
    /// Join refused / channel closed: reconnect.
    Trouble,
    Ignore,
}

#[must_use]
pub fn classify(text: &str, held_last_updated: &str) -> Frame {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Frame::Ignore;
    };
    match v.get("event").and_then(Value::as_str) {
        Some("broadcast") => live::parse_broadcast(&v).map_or(Frame::Ignore, Frame::Live),
        Some("postgres_changes") => {
            if is_last_seen_only(&v) || is_panel_update_at(&v, held_last_updated) {
                Frame::Ignore
            } else {
                Frame::Nudge
            }
        }
        Some("phx_error" | "phx_close") => Frame::Trouble,
        Some("phx_reply") => {
            let status = v.pointer("/payload/status").and_then(Value::as_str);
            let is_join = v.get("ref").and_then(Value::as_str) == Some("1");
            if is_join && status == Some("error") {
                Frame::Trouble
            } else {
                Frame::Ignore
            }
        }
        _ => Frame::Ignore,
    }
}

/// UPDATE of `panels` whose new `last_updated` equals the one held
/// (heartbeat, driver_version): nothing sync fetches changed.
fn is_panel_update_at(v: &Value, held: &str) -> bool {
    let Some(data) = v.pointer("/payload/data") else {
        return false;
    };
    if data.get("type").and_then(Value::as_str) != Some("UPDATE")
        || data.get("table").and_then(Value::as_str) != Some("panels")
        || held.is_empty()
    {
        return false;
    }
    data.pointer("/record/last_updated")
        .and_then(Value::as_str)
        .is_some_and(|new| crate::time::parse_timestamp(new).is_some() && same_instant(new, held))
}

/// UPDATE of `panels` where only `last_seen` differs (needs REPLICA
/// IDENTITY FULL to ever trigger; harmless otherwise).
fn is_last_seen_only(v: &Value) -> bool {
    let Some(data) = v.pointer("/payload/data") else {
        return false;
    };
    if data.get("type").and_then(Value::as_str) != Some("UPDATE")
        || data.get("table").and_then(Value::as_str) != Some("panels")
    {
        return false;
    }
    let (Some(rec), Some(old)) = (
        data.get("record").and_then(Value::as_object),
        data.get("old_record").and_then(Value::as_object),
    ) else {
        return false;
    };
    let differing: Vec<&str> = rec
        .iter()
        .filter(|(k, val)| old.get(*k) != Some(*val))
        .map(|(k, _)| k.as_str())
        .collect();
    differing == ["last_seen"]
}

/// Heartbeat / liveness bookkeeping for one connection.
#[derive(Clone, Debug)]
pub struct Liveness {
    last_rx_ms: u64,
    next_hb_ms: u64,
    seq: u64,
}

/// What the connection loop should do now.
#[derive(Debug, PartialEq, Eq)]
pub enum Tick {
    Wait,
    SendHeartbeat(String),
    Reconnect,
}

impl Liveness {
    #[must_use]
    pub fn new(now_ms: u64) -> Self {
        Self {
            last_rx_ms: now_ms,
            next_hb_ms: now_ms + HEARTBEAT_MS,
            seq: 2,
        }
    }

    pub fn received(&mut self, now_ms: u64) {
        self.last_rx_ms = now_ms;
    }

    pub fn tick(&mut self, now_ms: u64) -> Tick {
        if now_ms.saturating_sub(self.last_rx_ms) > LIVENESS_MS {
            return Tick::Reconnect;
        }
        if now_ms >= self.next_hb_ms {
            self.next_hb_ms = now_ms + HEARTBEAT_MS;
            let msg = heartbeat_message(self.seq);
            self.seq += 1;
            return Tick::SendHeartbeat(msg);
        }
        Tick::Wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELD: &str = "2026-11-28T10:00:00.123456+00:00";

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR")))
            .unwrap()
    }

    #[test]
    fn url_and_join() {
        assert_eq!(
            ws_url("https://abc.supabase.co/", "KEY").unwrap(),
            "wss://abc.supabase.co/realtime/v1/websocket?apikey=KEY&vsn=1.0.0"
        );
        assert_eq!(ws_url("http://localhost:54321", "k").unwrap(), "ws://localhost:54321/realtime/v1/websocket?apikey=k&vsn=1.0.0");
        assert_eq!(ws_url("ftp://x", "k"), None);
        let j: Value = serde_json::from_str(&join_message("p1", "KEY")).unwrap();
        assert_eq!(j["topic"], "realtime:driver:p1");
        assert_eq!(j["payload"]["config"]["postgres_changes"][1]["filter"], "panel_id=eq.p1");
        assert_eq!(j["payload"]["access_token"], "KEY");
    }

    #[test]
    fn heartbeat_echo_is_ignored_real_changes_nudge() {
        let echo = fixture("realtime_panel_update_heartbeat.json");
        assert_eq!(classify(&echo, HELD), Frame::Ignore);
        let change = fixture("realtime_panel_update_brightness.json");
        assert_eq!(classify(&change, HELD), Frame::Nudge);
        // Nothing held yet: everything nudges.
        assert_eq!(classify(&echo, ""), Frame::Nudge);
        let entry = fixture("realtime_entries_insert.json");
        assert_eq!(classify(&entry, HELD), Frame::Nudge);
    }

    #[test]
    fn broadcasts_and_control_frames() {
        let b = fixture("realtime_broadcast_overlay.json");
        assert!(matches!(classify(&b, HELD), Frame::Live(LiveEvent::Overlay(_))));
        let ok = r#"{"event":"phx_reply","topic":"realtime:driver:p1","ref":"1","payload":{"status":"ok","response":{}}}"#;
        assert_eq!(classify(ok, HELD), Frame::Ignore);
        let err = r#"{"event":"phx_reply","topic":"realtime:driver:p1","ref":"1","payload":{"status":"error","response":{"reason":"bad"}}}"#;
        assert_eq!(classify(err, HELD), Frame::Trouble);
        assert_eq!(classify(r#"{"event":"phx_close","payload":{}}"#, HELD), Frame::Trouble);
        assert_eq!(classify("garbage", HELD), Frame::Ignore);
    }

    #[test]
    fn liveness_heartbeats_and_reconnects() {
        let mut l = Liveness::new(0);
        assert_eq!(l.tick(1000), Tick::Wait);
        let Tick::SendHeartbeat(m) = l.tick(HEARTBEAT_MS) else { panic!() };
        assert!(m.contains("\"ref\":\"2\""));
        l.received(HEARTBEAT_MS + 100);
        assert_eq!(l.tick(HEARTBEAT_MS + 200), Tick::Wait);
        assert_eq!(l.tick(HEARTBEAT_MS + 100 + LIVENESS_MS + 1), Tick::Reconnect);
    }
}
