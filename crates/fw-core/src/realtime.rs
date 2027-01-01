//! Supabase Realtime (Phoenix channels over WebSocket) protocol.
//!
//! Same subscription as the Pi driver (crates/driver/src/realtime.rs):
//! topic `realtime:driver:<panel_id>`, `postgres_changes` for our
//! `panels` row and its `entries`, plus Broadcast (reactions/doodles).
//! A `postgres_changes` event nudges sync, which re-pulls via PostgREST;
//! our own heartbeat writes are filtered out so they don't cost a probe.

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::value::RawValue;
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
    let swapped = base
        .strip_prefix("https://")
        .map(|rest| format!("wss://{rest}"))
        .or_else(|| base.strip_prefix("http://").map(|rest| format!("ws://{rest}")))?;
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

/// A frame's outer fields, borrowed from the text. Every row change (our
/// own 30 s heartbeat included) arrives with the full row and its column
/// list; as a `Value` tree that takes tens of KB, which ran a board
/// without PSRAM out of memory. So only the needed fields are picked out.
#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(borrow)]
    event: Cow<'a, str>,
    #[serde(borrow, default, rename = "ref")]
    reference: Option<Cow<'a, str>>,
    #[serde(borrow, default)]
    payload: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct ChangePayload<'a> {
    #[serde(borrow)]
    data: Change<'a>,
}

#[derive(Deserialize)]
struct Change<'a> {
    #[serde(borrow, rename = "type")]
    kind: Cow<'a, str>,
    #[serde(borrow)]
    table: Cow<'a, str>,
    #[serde(borrow, default)]
    record: Option<&'a RawValue>,
    #[serde(borrow, default)]
    old_record: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Stamp<'a> {
    #[serde(borrow)]
    last_updated: Cow<'a, str>,
}

#[derive(Deserialize)]
struct Reply<'a> {
    #[serde(borrow)]
    status: Cow<'a, str>,
}

#[must_use]
pub fn classify(text: &str, held_last_updated: &str) -> Frame {
    let Ok(f) = serde_json::from_str::<Envelope>(text) else {
        return Frame::Ignore;
    };
    match &*f.event {
        "broadcast" => serde_json::from_str::<Value>(text)
            .ok()
            .and_then(|v| live::parse_broadcast(&v))
            .map_or(Frame::Ignore, Frame::Live),
        "postgres_changes" => {
            let change = f
                .payload
                .and_then(|p| serde_json::from_str::<ChangePayload>(p.get()).ok())
                .map(|p| p.data);
            match change {
                Some(c)
                    if c.kind == "UPDATE"
                        && c.table == "panels"
                        && (is_at(&c, held_last_updated) || is_last_seen_only(&c)) =>
                {
                    Frame::Ignore
                }
                _ => Frame::Nudge,
            }
        }
        "phx_error" | "phx_close" => Frame::Trouble,
        "phx_reply" if f.reference.as_deref() == Some("1") => {
            let refused = f
                .payload
                .and_then(|p| serde_json::from_str::<Reply>(p.get()).ok())
                .is_some_and(|r| r.status == "error");
            if refused { Frame::Trouble } else { Frame::Ignore }
        }
        _ => Frame::Ignore,
    }
}

/// The row's `last_updated` equals the one held (heartbeat,
/// driver_version): nothing sync fetches changed.
fn is_at(c: &Change, held: &str) -> bool {
    !held.is_empty()
        && c.record
            .and_then(|r| serde_json::from_str::<Stamp>(r.get()).ok())
            .is_some_and(|new| {
                crate::time::parse_timestamp(&new.last_updated).is_some()
                    && same_instant(&new.last_updated, held)
            })
}

/// Only `last_seen` differs (needs REPLICA IDENTITY FULL to ever trigger;
/// harmless otherwise).
fn is_last_seen_only(c: &Change) -> bool {
    type Row<'a> = BTreeMap<Cow<'a, str>, &'a RawValue>;
    // The default replica identity sends just the key: skip the work.
    let Some(old) = c.old_record.filter(|o| o.get().contains("\"last_seen\"")) else {
        return false;
    };
    let (Some(Ok(new)), Ok(old)) = (
        c.record.map(|r| serde_json::from_str::<Row>(r.get())),
        serde_json::from_str::<Row>(old.get()),
    ) else {
        return false;
    };
    let differing: Vec<&str> = new
        .iter()
        .filter(|(k, v)| old.get(*k).map(|o| o.get()) != Some(v.get()))
        .map(|(k, _)| &**k)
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
    fn only_last_seen_changed_is_ignored_with_full_replica_identity() {
        let msg = |seen: &str, brightness: &str| {
            format!(
                r#"{{"event":"postgres_changes","ref":null,"payload":{{"data":{{"type":"UPDATE","table":"panels",
                "record":{{"id":"p","brightness":{brightness},"last_seen":"{seen}"}},
                "old_record":{{"id":"p","brightness":1,"last_seen":"a"}}}}}}}}"#
            )
        };
        assert_eq!(classify(&msg("b", "1"), HELD), Frame::Ignore);
        assert_eq!(classify(&msg("b", "2"), HELD), Frame::Nudge);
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
