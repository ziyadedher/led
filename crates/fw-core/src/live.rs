//! Live layers (reactions + doodles from Realtime Broadcast) for the
//! render loop. Port of the Pi driver's `live.rs` with the clock
//! injected as milliseconds, so it runs (and is tested) without
//! `std::time::Instant`.

use std::collections::VecDeque;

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

/// Decode a Phoenix `broadcast` frame
/// (`{"event":"broadcast","payload":{"event":"overlay"|"doodle","payload":{...}}}`).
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

const MAX_QUEUED: usize = 3;
const MIN_SHOW_MS: u64 = 1200;

/// What the render loop injects into `PanelState` this frame.
pub struct LiveFrame {
    pub overlay: Option<ActiveOverlay>,
    pub doodle: Option<DoodleLayer>,
    /// Changes whenever the composited layers would.
    pub key: (u32, u64, u8),
}

pub struct LiveLayers {
    active: Option<(OverlayEvent, u64)>,
    queue: VecDeque<OverlayEvent>,
    doodle: DoodleCanvas,
    last_stroke: Option<u64>,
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

fn age_steps(ms: u64) -> u32 {
    u32::try_from(ms * 60 / 1000).unwrap_or(u32::MAX)
}

impl LiveLayers {
    /// Apply incoming events and advance timers. `seed` replaces a zero
    /// overlay seed (any changing number, e.g. the monotonic clock).
    pub fn poll(
        &mut self,
        events: impl IntoIterator<Item = LiveEvent>,
        is_off: bool,
        now_ms: u64,
    ) -> LiveFrame {
        for event in events {
            match event {
                LiveEvent::Overlay(_) if is_off => {}
                LiveEvent::Overlay(mut e) => {
                    if e.seed == 0 {
                        e.seed = (now_ms as u32) | 1;
                    }
                    if self.queue.len() == MAX_QUEUED {
                        self.queue.pop_front();
                    }
                    self.queue.push_back(e);
                }
                LiveEvent::Doodle(stroke) => {
                    self.doodle.apply(&stroke);
                    self.last_stroke = Some(now_ms);
                }
            }
        }
        if is_off {
            self.active = None;
        }
        let done = self.active.as_ref().is_some_and(|(e, started)| {
            let age_ms = now_ms.saturating_sub(*started);
            age_steps(age_ms) >= e.duration_steps()
                || (!self.queue.is_empty() && age_ms >= MIN_SHOW_MS)
        });
        if done || self.active.is_none() {
            self.active = self.queue.pop_front().map(|e| (e, now_ms));
        }
        let overlay = self.active.as_ref().map(|(e, started)| ActiveOverlay {
            event: e.clone(),
            age: age_steps(now_ms.saturating_sub(*started)),
        });
        let mut alpha = 0;
        if let Some(t) = self.last_stroke {
            alpha = doodle_alpha(now_ms.saturating_sub(t));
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

#[cfg(test)]
mod tests {
    use super::*;
    use display_core::overlay::OverlayKind;
    use serde_json::json;

    fn frame(event: &str, payload: Value) -> Value {
        json!({
            "topic": "realtime:driver:p1",
            "event": "broadcast",
            "payload": { "type": "broadcast", "event": event, "payload": payload },
            "ref": null
        })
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
    fn parses_dash_broadcasts() {
        // Shapes as sent by dash/src/utils/live.ts.
        let f = frame("overlay", json!({ "kind": "confetti", "seed": 9 }));
        assert!(matches!(parse_broadcast(&f), Some(LiveEvent::Overlay(e)) if e.seed == 9));
        let f = frame("doodle", json!({ "seq": 1, "c": [255, 138, 44], "w": 1, "p": [1, 1, 2, 2] }));
        assert!(matches!(parse_broadcast(&f), Some(LiveEvent::Doodle(_))));
        assert_eq!(parse_broadcast(&frame("overlay", json!({ "kind": "lasers" }))), None);
        assert_eq!(parse_broadcast(&frame("cursor", json!({}))), None);
    }

    #[test]
    fn reactions_queue_bounded_and_expire() {
        let mut live = LiveLayers::default();
        let f = live.poll(std::iter::repeat_with(hearts).take(10), false, 0);
        assert_eq!(f.overlay.as_ref().map(|o| o.age), Some(0));
        assert_eq!(live.queue.len(), MAX_QUEUED - 1);
        let mut t = 0;
        for _ in 0..MAX_QUEUED - 1 {
            t += MIN_SHOW_MS;
            assert!(live.poll([], false, t).overlay.is_some());
        }
        assert!(live.poll([], false, t + 20_000).overlay.is_none());
    }

    #[test]
    fn off_panel_drops_reactions() {
        let mut live = LiveLayers::default();
        assert!(live.poll([hearts()], true, 0).overlay.is_none());
        assert!(live.poll([], false, 1).overlay.is_none());
    }

    #[test]
    fn doodle_holds_then_fades_and_clears() {
        let mut live = LiveLayers::default();
        let stroke = LiveEvent::Doodle(DoodleStroke {
            seq: 1,
            c: Some([255, 255, 255]),
            p: vec![1, 1, 9, 9],
            ..DoodleStroke::default()
        });
        let f = live.poll([stroke], false, 0);
        assert_eq!(f.doodle.as_ref().map(|d| d.alpha), Some(255));
        assert_eq!(live.poll([], false, 20_000).key, f.key);
        assert!(live.poll([], false, 60_000).doodle.is_none());
    }
}
