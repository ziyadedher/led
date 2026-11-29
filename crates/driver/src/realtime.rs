//! Supabase Realtime WebSocket subscriber.
//!
//! Subscribes to `postgres_changes` for our panel — both the `panels`
//! row (`id=eq.<panel_id>`) and the `entries` rows
//! (`panel_id=eq.<panel_id>`) — over `wss://<ref>.supabase.co/realtime/v1`.
//! Each event nudges the sync loop, which then re-pulls authoritative
//! state via PostgREST.
//!
//! The endpoint is part of the public `*.supabase.co` cert chain, so
//! tungstenite's webpki-roots-backed rustls config trusts it without
//! any custom CA — same chain PostgREST already rides on.
//!
//! Phoenix Channels protocol notes: messages are JSON objects with
//! `topic`/`event`/`payload`/`ref`/`join_ref`. Heartbeats go to topic
//! `phoenix`; the server boots us if it doesn't see one within ~60s.

use std::time::Duration;

use anyhow::Context;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::mpsc::SyncSender;

use tokio::sync::{mpsc, watch};

use crate::live::{self, LiveEvent};
use tokio::time::{interval, sleep, timeout, Instant};
use tokio_tungstenite::{connect_async, tungstenite::Message};

const HEARTBEAT_PERIOD: Duration = Duration::from_secs(30);
const RECONNECT_BACKOFF: Duration = Duration::from_secs(5);
/// Cap on the WebSocket + TLS handshake.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// The server answers every heartbeat with a `phx_reply`, so a socket
/// that has delivered nothing for two heartbeat periods is half-open
/// (e.g. the AP dropped us without a FIN) and would otherwise stop
/// delivering nudges with no error. Reconnect instead.
const LIVENESS_TIMEOUT: Duration = Duration::from_secs(2 * 30 + 5);

/// Run the listener forever. Sends `()` on `nudge_tx` whenever a
/// `postgres_changes` event arrives for our panel that might change
/// what we hold; `held_last_updated` is the `panels.last_updated` of
/// the state sync currently holds. Returns only on unrecoverable
/// errors — transient disconnects retry.
///
/// The same channel also carries Broadcast `overlay` / `doodle`
/// events (reactions and live drawing from the dash or MCP); those go
/// straight to the render loop on `live_tx` and never touch Postgres.
pub async fn run(
    supabase_url: String,
    anon_key: String,
    panel_id: String,
    nudge_tx: mpsc::Sender<()>,
    held_last_updated: watch::Receiver<String>,
    live_tx: SyncSender<LiveEvent>,
) -> anyhow::Result<()> {
    let ws_url = build_ws_url(&supabase_url, &anon_key)?;
    let ctx = Listener {
        anon_key: &anon_key,
        panel_id: &panel_id,
        nudge_tx: &nudge_tx,
        held_last_updated: &held_last_updated,
        live_tx: &live_tx,
    };

    loop {
        match connect_and_listen(&ws_url, &ctx).await {
            Ok(()) => tracing::warn!("Realtime WebSocket closed cleanly, reconnecting"),
            Err(err) => tracing::warn!(error = ?err, "Realtime WebSocket failed, retrying"),
        }
        sleep(RECONNECT_BACKOFF).await;
    }
}

fn build_ws_url(supabase_url: &str, anon_key: &str) -> anyhow::Result<String> {
    let base = supabase_url.trim_end_matches('/');
    let scheme_swap = base
        .strip_prefix("https://")
        .map(|rest| format!("wss://{rest}"))
        .or_else(|| {
            base.strip_prefix("http://")
                .map(|rest| format!("ws://{rest}"))
        })
        .with_context(|| format!("supabase_url has unrecognized scheme: {supabase_url}"))?;
    Ok(format!(
        "{scheme_swap}/realtime/v1/websocket?apikey={anon_key}&vsn=1.0.0"
    ))
}

struct Listener<'a> {
    anon_key: &'a str,
    panel_id: &'a str,
    nudge_tx: &'a mpsc::Sender<()>,
    held_last_updated: &'a watch::Receiver<String>,
    live_tx: &'a SyncSender<LiveEvent>,
}

async fn connect_and_listen(ws_url: &str, ctx: &Listener<'_>) -> anyhow::Result<()> {
    let Listener {
        anon_key,
        panel_id,
        nudge_tx,
        held_last_updated,
        live_tx,
    } = *ctx;
    tracing::info!("Connecting to Supabase Realtime...");
    let (mut ws, _resp) = timeout(CONNECT_TIMEOUT, connect_async(ws_url))
        .await
        .context("realtime connect timed out")?
        .context("realtime connect")?;

    // Filter lives in the `config.postgres_changes` array below.
    let topic = format!("realtime:driver:{panel_id}");
    let join = json!({
        "topic": topic,
        "event": "phx_join",
        "payload": {
            "config": {
                // Receive reactions/doodles other clients broadcast on
                // this topic (we never send, so `self` is moot).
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
    });
    ws.send(Message::Text(join.to_string()))
        .await
        .context("send phx_join")?;
    tracing::info!(topic = %topic, "Realtime channel joined");

    // Refresh state on every fresh connection — covers initial startup
    // and the race window between drop and re-join where events would
    // otherwise be lost.
    let _ = nudge_tx.try_send(());

    let mut heartbeat = interval(HEARTBEAT_PERIOD);
    heartbeat.tick().await; // skip the immediate fire
    let mut next_ref: u64 = 2;
    let mut last_rx = Instant::now();

    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                if last_rx.elapsed() > LIVENESS_TIMEOUT {
                    anyhow::bail!(
                        "no frames for {}s (heartbeat replies missing); reconnecting",
                        last_rx.elapsed().as_secs()
                    );
                }
                let hb = json!({
                    "topic": "phoenix",
                    "event": "heartbeat",
                    "payload": {},
                    "ref": next_ref.to_string()
                });
                next_ref += 1;
                ws.send(Message::Text(hb.to_string()))
                    .await
                    .context("send heartbeat")?;
            }
            incoming = ws.next() => {
                let Some(msg) = incoming else { return Ok(()); };
                let msg = msg.context("ws recv")?;
                last_rx = Instant::now();
                match msg {
                    Message::Text(text) => match classify(&text, &held_last_updated.borrow()) {
                        Frame::Nudge => {
                            let _ = nudge_tx.try_send(());
                        }
                        Frame::Live(event) => live::forward(live_tx, event),
                        Frame::Ignore => {}
                    },
                    Message::Ping(payload) => {
                        ws.send(Message::Pong(payload)).await.ok();
                    }
                    Message::Close(_) => return Ok(()),
                    Message::Binary(_) | Message::Pong(_) | Message::Frame(_) => {}
                }
            }
        }
    }
}

/// What to do with one Realtime frame.
#[derive(Debug, PartialEq, Eq)]
enum Frame {
    /// Something sync would fetch may have changed: pull.
    Nudge,
    /// A reaction / doodle stroke for the render loop.
    Live(LiveEvent),
    Ignore,
}

fn classify(text: &str, held_last_updated: &str) -> Frame {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        tracing::trace!(raw = %text, "Realtime: non-JSON frame ignored");
        return Frame::Ignore;
    };
    if value.get("event").and_then(Value::as_str) == Some("broadcast") {
        return live::parse_broadcast(&value).map_or(Frame::Ignore, Frame::Live);
    }
    if should_nudge_value(&value, held_last_updated) {
        Frame::Nudge
    } else {
        Frame::Ignore
    }
}

/// Whether a Realtime frame should trigger a sync pull.
#[cfg(test)]
fn should_nudge(text: &str, held_last_updated: &str) -> bool {
    classify(text, held_last_updated) == Frame::Nudge
}

fn should_nudge_value(value: &Value, held_last_updated: &str) -> bool {
    match value.get("event").and_then(Value::as_str) {
        Some("postgres_changes") => {
            // Skip the self-loop: our own last_seen heartbeat updates
            // round-trip through Realtime as panel UPDATEs — every
            // nudge for those would re-probe an unchanged row.
            !(is_last_seen_only_panel_update(value) || is_panel_update_at(value, held_last_updated))
        }
        Some("phx_error" | "phx_close") => {
            tracing::warn!(frame = %value, "Realtime control frame indicates trouble");
            false
        }
        _ => false, // phx_reply, system, presence, etc.
    }
}

/// `true` when the frame is an UPDATE of our `panels` row whose new
/// `last_updated` equals the one we already hold — nothing sync would
/// fetch changed (heartbeats, `driver_version`). Without REPLICA
/// IDENTITY FULL, Supabase sends only the primary key in
/// `old_record`, so [`is_last_seen_only_panel_update`] can't see this;
/// comparing against held state works regardless. Timestamps are
/// compared as instants: `PostgREST` and Realtime may format them
/// differently. Anything unparseable nudges (the safe default).
fn is_panel_update_at(frame: &Value, held_last_updated: &str) -> bool {
    let Some(data) = frame.get("payload").and_then(|p| p.get("data")) else {
        return false;
    };
    if data.get("type").and_then(Value::as_str) != Some("UPDATE")
        || data.get("table").and_then(Value::as_str) != Some("panels")
    {
        return false;
    }
    let Some(new) = data
        .get("record")
        .and_then(|r| r.get("last_updated"))
        .and_then(Value::as_str)
    else {
        return false;
    };
    match (parse_timestamp(new), parse_timestamp(held_last_updated)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// Parse a Postgres `timestamptz` as rendered by `PostgREST` (RFC 3339)
/// or in Postgres' text format (`2026-01-02 03:04:05.123456+00`).
fn parse_timestamp(s: &str) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(s)
        .or_else(|_| chrono::DateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f%#z"))
        .or_else(|_| chrono::DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f%#z"))
        .ok()
}

/// `true` when the postgres_changes payload is an UPDATE on the
/// `panels` table and the only column that actually changed is
/// `last_seen`. Phoenix payload shape:
///   { payload: { data: { table, type, record, old_record } } }
fn is_last_seen_only_panel_update(frame: &Value) -> bool {
    let data = frame.get("payload").and_then(|p| p.get("data"));
    let Some(data) = data else { return false };
    if data.get("type").and_then(Value::as_str) != Some("UPDATE") {
        return false;
    }
    if data.get("table").and_then(Value::as_str) != Some("panels") {
        return false;
    }
    let record = data.get("record");
    let old = data.get("old_record");
    let (Some(record), Some(old)) = (record, old) else {
        return false;
    };
    let (Some(record), Some(old)) = (record.as_object(), old.as_object()) else {
        return false;
    };
    // Walk the keys and ensure every column besides last_seen matches.
    let differing: Vec<&str> = record
        .iter()
        .filter(|(k, v)| old.get(*k) != Some(*v))
        .map(|(k, _)| k.as_str())
        .collect();
    differing.len() == 1 && differing[0] == "last_seen"
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELD: &str = "2026-11-28T10:00:00.123456+00:00";

    /// A `postgres_changes` frame as Supabase sends it for a table
    /// without REPLICA IDENTITY FULL: `old_record` carries only the PK.
    fn panel_update(last_updated: &str) -> String {
        json!({
            "topic": "realtime:driver:p1",
            "event": "postgres_changes",
            "payload": {
                "data": {
                    "table": "panels",
                    "type": "UPDATE",
                    "schema": "public",
                    "record": {
                        "id": "p1",
                        "last_seen": "2026-11-28T10:05:00+00:00",
                        "last_updated": last_updated,
                        "is_paused": false
                    },
                    "old_record": { "id": "p1" }
                },
                "ids": [1]
            },
            "ref": null
        })
        .to_string()
    }

    #[test]
    fn heartbeat_update_with_pk_only_old_record_does_not_nudge() {
        assert!(!should_nudge(&panel_update(HELD), HELD));
        // Same instant, Postgres text format.
        assert!(!should_nudge(
            &panel_update("2026-11-28 10:00:00.123456+00"),
            HELD
        ));
    }

    #[test]
    fn panel_update_that_moves_last_updated_nudges() {
        assert!(should_nudge(
            &panel_update("2026-11-28T10:00:01+00:00"),
            HELD
        ));
        // Unparseable → nudge (safe default).
        assert!(should_nudge(&panel_update("not a time"), HELD));
        // Nothing held yet.
        assert!(should_nudge(&panel_update(HELD), ""));
    }

    #[test]
    fn entries_events_always_nudge() {
        let frame = json!({
            "event": "postgres_changes",
            "payload": { "data": {
                "table": "entries", "type": "INSERT",
                "record": { "panel_id": "p1", "last_updated": HELD },
                "old_record": {}
            } }
        })
        .to_string();
        assert!(should_nudge(&frame, HELD));
    }

    #[test]
    fn broadcasts_go_to_the_render_loop_not_sync() {
        let frame = json!({
            "topic": "realtime:driver:p1",
            "event": "broadcast",
            "payload": { "type": "broadcast", "event": "overlay",
                         "payload": { "kind": "confetti" } }
        })
        .to_string();
        assert!(matches!(
            classify(&frame, HELD),
            Frame::Live(LiveEvent::Overlay(_))
        ));
        assert!(
            !should_nudge(&frame, HELD),
            "a reaction must never trigger a row pull"
        );
    }

    #[test]
    fn control_and_reply_frames_do_not_nudge() {
        let reply =
            json!({ "event": "phx_reply", "topic": "phoenix", "payload": { "status": "ok" } });
        assert!(!should_nudge(&reply.to_string(), HELD));
        assert!(!should_nudge("not json", HELD));
    }
}
