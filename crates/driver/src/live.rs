//! Live layers: reactions and doodles that arrive over Supabase
//! Realtime Broadcast on the channel the driver already holds
//! (`realtime:driver:<panel_id>`), and the render-loop state that
//! plays them.
//!
//! Nothing here touches Postgres. Broadcast messages don't move
//! `panels.last_updated`, so they trigger no probe, no row download
//! and no dash refetch: a reaction costs one ~100-byte websocket
//! frame. If the panel is offline the event is simply missed, which is
//! fine for something this ephemeral.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
use std::time::{Duration, Instant};

use display_core::overlay::{
    doodle_alpha, ActiveOverlay, DoodleCanvas, DoodleLayer, DoodleStroke, OverlayEvent,
};
use serde::Deserialize;
use serde_json::Value;

/// A decoded Broadcast event for the render loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveEvent {
    Overlay(OverlayEvent),
    Doodle(DoodleStroke),
}

/// Capacity of the realtime → render channel. Strokes arrive ~20/s
/// while someone draws; anything beyond this backlog is dropped
/// rather than stalling the websocket task.
pub const CHANNEL_CAPACITY: usize = 64;

#[must_use]
pub fn channel() -> (SyncSender<LiveEvent>, Receiver<LiveEvent>) {
    std::sync::mpsc::sync_channel(CHANNEL_CAPACITY)
}

/// Decode a Phoenix `broadcast` frame (`{"event":"broadcast",
/// "payload":{"event":"overlay"|"doodle","payload":{...}}}`).
/// Unknown events and malformed payloads are ignored.
#[must_use]
pub fn parse_broadcast(frame: &Value) -> Option<LiveEvent> {
    if frame.get("event").and_then(Value::as_str) != Some("broadcast") {
        return None;
    }
    let outer = frame.get("payload")?;
    let body = outer.get("payload")?;
    match outer.get("event").and_then(Value::as_str)? {
        "overlay" => OverlayEvent::deserialize(body)
            .ok()
            .map(|e| LiveEvent::Overlay(e.sanitized())),
        "doodle" => DoodleStroke::deserialize(body).ok().map(LiveEvent::Doodle),
        _ => None,
    }
}

/// Hand an event to the render loop without ever blocking the
/// websocket task.
pub fn forward(tx: &SyncSender<LiveEvent>, event: LiveEvent) {
    match tx.try_send(event) {
        Ok(()) | Err(TrySendError::Disconnected(_)) => {}
        Err(TrySendError::Full(_)) => tracing::debug!("live event dropped: render loop backlog"),
    }
}

/// At most this many reactions are kept from a burst (the first plays
/// at once, the rest wait); older ones are dropped, so a spammed button can't queue minutes of
/// animation.
const MAX_QUEUED: usize = 3;
/// With a backlog, a reaction gets at least this long before the next
/// one takes over.
const MIN_SHOW: Duration = Duration::from_millis(1200);

/// Render-loop side: the playing overlay, its queue, and the doodle
/// canvas.
pub struct LiveLayers {
    active: Option<(OverlayEvent, Instant)>,
    queue: VecDeque<OverlayEvent>,
    doodle: DoodleCanvas,
    last_stroke: Option<Instant>,
}

impl Default for LiveLayers {
    fn default() -> Self {
        Self {
            active: None,
            queue: VecDeque::with_capacity(MAX_QUEUED),
            doodle: DoodleCanvas::default(),
            last_stroke: None,
        }
    }
}

/// What the render loop injects into `PanelState` this frame.
pub struct LiveFrame {
    pub overlay: Option<ActiveOverlay>,
    pub doodle: Option<DoodleLayer>,
    /// Changes whenever the composited layers would (frame-reuse key).
    pub key: (u32, u64, u8),
}

impl LiveLayers {
    /// Drain pending events and advance timers. Cheap when idle: one
    /// `try_recv` and two `Option` checks.
    pub fn poll(&mut self, rx: &Receiver<LiveEvent>, is_off: bool, now: Instant) -> LiveFrame {
        while let Ok(event) = rx.try_recv() {
            match event {
                // Reactions on a dark panel would play unseen; drop them.
                LiveEvent::Overlay(_) if is_off => {}
                LiveEvent::Overlay(mut e) => {
                    if e.seed == 0 {
                        e.seed = now_seed();
                    }
                    if self.queue.len() == MAX_QUEUED {
                        self.queue.pop_front();
                    }
                    self.queue.push_back(e);
                }
                LiveEvent::Doodle(stroke) => {
                    self.doodle.apply(&stroke);
                    self.last_stroke = Some(now);
                }
            }
        }
        if is_off {
            self.active = None;
        }

        // Advance the overlay: finished, or pre-empted by a backlog.
        let done = self.active.as_ref().is_some_and(|(e, started)| {
            let age = age_steps(now.saturating_duration_since(*started));
            age >= e.duration_steps()
                || (!self.queue.is_empty() && now.saturating_duration_since(*started) >= MIN_SHOW)
        });
        if done || self.active.is_none() {
            self.active = self.queue.pop_front().map(|e| (e, now));
        }
        let overlay = self.active.as_ref().map(|(e, started)| ActiveOverlay {
            event: e.clone(),
            age: age_steps(now.saturating_duration_since(*started)),
        });

        // Doodle: full strength, then fade, then wipe.
        let mut alpha = 0;
        if let Some(t) = self.last_stroke {
            let ms =
                u64::try_from(now.saturating_duration_since(t).as_millis()).unwrap_or(u64::MAX);
            alpha = doodle_alpha(ms);
            if alpha == 0 {
                self.doodle.clear();
                self.last_stroke = None;
            }
        }
        let doodle = (alpha > 0 && self.doodle.is_lit()).then(|| self.doodle.layer(alpha));

        LiveFrame {
            key: (
                overlay.as_ref().map_or(u32::MAX, |o| o.age),
                self.doodle.revision(),
                doodle.as_ref().map_or(0, |d| d.alpha),
            ),
            overlay,
            doodle,
        }
    }
}

/// Wall-clock elapsed → 60/s steps, like the scene clock.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn age_steps(d: Duration) -> u32 {
    (d.as_secs_f64() * 60.0).min(f64::from(u32::MAX)) as u32
}

fn now_seed() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.subsec_nanos() | 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use display_core::overlay::OverlayKind;
    use serde_json::json;

    #[allow(clippy::needless_pass_by_value)]
    fn frame(event: &str, payload: Value) -> Value {
        json!({
            "topic": "realtime:driver:p1",
            "event": "broadcast",
            "payload": { "type": "broadcast", "event": event, "payload": payload },
            "ref": null
        })
    }

    #[test]
    fn parses_overlay_and_doodle_broadcasts() {
        let f = frame(
            "overlay",
            json!({ "kind": "hearts", "text": "hi\u{1F600}", "seed": 3 }),
        );
        let Some(LiveEvent::Overlay(e)) = parse_broadcast(&f) else {
            panic!()
        };
        assert_eq!(e.kind, OverlayKind::Hearts);
        assert_eq!(e.text.as_deref(), Some("hi?"));
        let f = frame(
            "doodle",
            json!({ "seq": 1, "c": [1, 2, 3], "p": [1, 1, 2, 2] }),
        );
        assert!(matches!(parse_broadcast(&f), Some(LiveEvent::Doodle(_))));
    }

    #[test]
    fn ignores_unknown_or_malformed_broadcasts() {
        assert_eq!(
            parse_broadcast(&frame("overlay", json!({ "kind": "lasers" }))),
            None
        );
        assert_eq!(parse_broadcast(&frame("cursor", json!({}))), None);
        assert_eq!(
            parse_broadcast(&frame("doodle", json!({ "p": "nope" }))),
            None
        );
        assert_eq!(
            parse_broadcast(&json!({ "event": "postgres_changes" })),
            None
        );
    }

    fn hearts() -> LiveEvent {
        LiveEvent::Overlay(OverlayEvent {
            kind: OverlayKind::Hearts,
            color: None,
            text: None,
            seed: 0,
            x: None,
            y: None,
        })
    }

    #[test]
    fn overlays_play_queue_and_expire() {
        let (tx, rx) = channel();
        let mut live = LiveLayers::default();
        let t0 = Instant::now();
        assert!(live.poll(&rx, false, t0).overlay.is_none());

        // Spam: one plays, at most MAX_QUEUED wait.
        for _ in 0..10 {
            tx.try_send(hearts()).unwrap();
        }
        let f = live.poll(&rx, false, t0);
        let o = f.overlay.expect("first reaction starts at once");
        assert_eq!(o.age, 0);
        assert_ne!(o.event.seed, 0, "a seed is assigned");
        // The burst collapsed to the newest MAX_QUEUED; one now plays.
        assert_eq!(live.queue.len(), MAX_QUEUED - 1);

        // A backlog pre-empts after MIN_SHOW; the queue drains.
        let mut t = t0;
        for _ in 0..MAX_QUEUED - 1 {
            t += MIN_SHOW;
            assert!(live.poll(&rx, false, t).overlay.is_some());
        }
        assert!(live.queue.is_empty());
        // The last one runs to completion, then nothing.
        t += Duration::from_secs(20);
        assert!(live.poll(&rx, false, t).overlay.is_none());
    }

    #[test]
    fn off_panels_drop_reactions() {
        let (tx, rx) = channel();
        let mut live = LiveLayers::default();
        tx.try_send(hearts()).unwrap();
        assert!(live.poll(&rx, true, Instant::now()).overlay.is_none());
        assert!(live.poll(&rx, false, Instant::now()).overlay.is_none());
    }

    #[test]
    fn doodles_hold_fade_and_clear() {
        let (tx, rx) = channel();
        let mut live = LiveLayers::default();
        let t0 = Instant::now();
        tx.try_send(LiveEvent::Doodle(DoodleStroke {
            seq: 1,
            c: Some([255, 255, 255]),
            p: vec![1, 1, 9, 9],
            ..DoodleStroke::default()
        }))
        .unwrap();
        let f = live.poll(&rx, false, t0);
        assert_eq!(f.doodle.as_ref().map(|d| d.alpha), Some(255));
        let held = live.poll(&rx, false, t0 + Duration::from_secs(20));
        assert_eq!(held.key, f.key, "a held doodle doesn't force re-renders");
        let fading = live.poll(&rx, false, t0 + Duration::from_secs(32));
        assert!(fading.doodle.is_some_and(|d| d.alpha < 255));
        assert!(live
            .poll(&rx, false, t0 + Duration::from_mins(1))
            .doodle
            .is_none());
        assert!(!live.doodle.is_lit(), "canvas wiped after the fade");
    }
}
