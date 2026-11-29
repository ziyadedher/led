//! Live layers drawn over whatever scene is showing: short reaction
//! animations ("overlays": hearts, confetti, a status ping, a text
//! toast, ...) and a finger-drawn doodle layer.
//!
//! Both arrive over Supabase Realtime Broadcast, never through the
//! `panels` row: they are ephemeral, so they must not bump
//! `last_updated` (which would make every driver and dash re-download
//! the full row). The driver keeps the active overlay and the doodle
//! canvas locally and injects them into [`crate::PanelState`] each
//! frame; the WASM preview does the same from the dash's own events.
//!
//! Cost on the Pi Zero W: an overlay is a sparse particle/sprite pass
//! into the shared 64×64 [`Frame`] (well under 1.5k pixel writes, the
//! ripple's ring test is ~12k integer compares) plus one lit-pixel
//! flush, for a few seconds at a time. The doodle layer is a single
//! 4096-pixel lit flush while visible.
//!
//! Wire formats (Broadcast payloads, JSON):
//! - `overlay`: [`OverlayEvent`], e.g.
//!   `{"kind":"hearts","color":{"r":255,"g":60,"b":120},"seed":7}`.
//! - `doodle`: [`DoodleStroke`], e.g.
//!   `{"seq":3,"c":[255,138,44],"w":1,"p":[10,10,12,11],"cont":true}`.
//!
//! Unknown fields are ignored and unknown `kind`s fail to parse, so
//! older drivers drop newer events instead of misrendering them.

use std::sync::Arc;

use embedded_graphics::{
    mono_font::{ascii::FONT_6X10, MonoTextStyle},
    pixelcolor::Rgb888,
    prelude::*,
    primitives::Rectangle,
    text::{Baseline, Text},
};
use serde::{Deserialize, Serialize};

use crate::frames::fireworks::{LUT_STD, MAX_AGE};
use crate::frames::kit::{cos8, hash2, hash3, hue, lerp, scale, sin8, Frame, C3, FB};
use crate::frames::text::Rgb;

/* ─── overlay events ──────────────────────────────────────────────── */

/// Which reaction animation to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayKind {
    /// Pixel hearts float up from the bottom edge.
    Hearts,
    /// Party-popper confetti bursts from both bottom corners.
    Confetti,
    /// A few firework bursts.
    Fireworks,
    /// Twinkling four-point stars all over.
    Sparkle,
    /// A big smiley pops in, blinks, and pops out.
    Smile,
    /// A glowing border that pulses three times — the "look at me"
    /// status light (Claude needs you, a build finished, ...).
    Ping,
    /// Rings spreading from a point, like tapping on water.
    Ripple,
    /// Text only (pass `text`).
    Toast,
}

/// One reaction as sent over the wire.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct OverlayEvent {
    pub kind: OverlayKind,
    /// Tint; each kind has its own default palette when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgb>,
    /// Short message shown on a banner across the middle while the
    /// animation plays. Sanitized to printable ASCII, at most
    /// [`MAX_TEXT`] characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Randomizes particle layout; the sender picks it so the panel
    /// and every preview play the same animation.
    #[serde(default)]
    pub seed: u32,
    /// Ripple origin (0-63); defaults to the center.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<u8>,
}

/// Longest toast text, in characters.
pub const MAX_TEXT: usize = 40;
/// Hard cap on any overlay's length (15 s at 60 steps/s).
pub const MAX_STEPS: u32 = 15 * 60;

/// Text banner scroll speed: 2 px every 3 steps (40 px/s).
const TEXT_PX_NUM: u32 = 2;
const TEXT_PX_DEN: u32 = 3;
const GLYPH_W: u32 = 6;

impl OverlayEvent {
    /// Clamp everything a remote sender controls: printable-ASCII
    /// text of bounded length (the font is ASCII-only), coordinates on
    /// the panel.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.text = self.text.and_then(|t| {
            let clean: String = t
                .chars()
                .map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '?' })
                .take(MAX_TEXT)
                .collect();
            let trimmed = clean.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });
        self.x = self.x.map(|v| v.min(63));
        self.y = self.y.map(|v| v.min(63));
        self
    }

    /// Total length in scene steps (60/s).
    #[must_use]
    pub fn duration_steps(&self) -> u32 {
        let base = match self.kind {
            OverlayKind::Hearts | OverlayKind::Confetti => 220,
            OverlayKind::Fireworks => 250,
            OverlayKind::Sparkle | OverlayKind::Smile => 190,
            OverlayKind::Ping => 330,
            OverlayKind::Ripple => 160,
            OverlayKind::Toast => 0,
        };
        let text = self.text.as_deref().map_or(0, text_steps);
        base.max(text).clamp(30, MAX_STEPS)
    }
}

#[allow(clippy::cast_possible_truncation)]
fn text_width(text: &str) -> u32 {
    text.len() as u32 * GLYPH_W
}

/// Steps the banner needs: centered short text holds for 3 s; long
/// text scrolls fully across once.
fn text_steps(text: &str) -> u32 {
    let w = text_width(text);
    if w <= 62 {
        180
    } else {
        (64 + w) * TEXT_PX_DEN / TEXT_PX_NUM + 24
    }
}

/// An overlay in flight: the event plus how far into it we are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveOverlay {
    pub event: OverlayEvent,
    /// Steps since it started (60/s, wall-clock driven by the caller
    /// and independent of the scene's `step`, so reactions still play
    /// on a paused panel).
    pub age: u32,
}

impl ActiveOverlay {
    #[must_use]
    pub fn finished(&self) -> bool {
        self.age >= self.event.duration_steps()
    }
}

/* ─── doodle layer ────────────────────────────────────────────────── */

/// How long a doodle stays at full strength after the last stroke.
pub const DOODLE_HOLD_MS: u64 = 30_000;
/// Then it fades out over this long.
pub const DOODLE_FADE_MS: u64 = 4_000;
/// Cap on points per stroke message (a 50 ms batch is ~10).
pub const MAX_STROKE_POINTS: usize = 256;

const DOODLE_BYTES: usize = FB * FB * 3;

/// Doodle opacity (0-255) `ms_since_last_stroke` after the last
/// stroke: full for [`DOODLE_HOLD_MS`], then a linear fade.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn doodle_alpha(ms_since_last_stroke: u64) -> u8 {
    if ms_since_last_stroke <= DOODLE_HOLD_MS {
        255
    } else {
        let into = ms_since_last_stroke - DOODLE_HOLD_MS;
        if into >= DOODLE_FADE_MS {
            0
        } else {
            (255 - into * 255 / DOODLE_FADE_MS) as u8
        }
    }
}

/// A doodle snapshot ready to composite: 64×64 RGB (black =
/// transparent) at `alpha`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoodleLayer {
    pub px: Arc<Vec<u8>>,
    pub alpha: u8,
}

fn default_width() -> u8 {
    1
}

/// One batch of a live stroke, as sent over the wire.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct DoodleStroke {
    /// Per-sender sequence number; a gap means a message was lost, so
    /// the first point isn't joined to the previous batch.
    #[serde(default)]
    pub seq: u64,
    /// Ink color. `[0,0,0]` erases.
    #[serde(default)]
    pub c: Option<[u8; 3]>,
    /// Brush size in pixels (1-3).
    #[serde(default = "default_width")]
    pub w: u8,
    /// Flat `[x0, y0, x1, y1, ...]` panel coordinates.
    #[serde(default)]
    pub p: Vec<i32>,
    /// Continues the previous batch's stroke (join its last point).
    #[serde(default)]
    pub cont: bool,
    /// Wipe the layer before drawing (alone: just wipe).
    #[serde(default)]
    pub clear: bool,
}

/// The driver's persistent doodle canvas. Strokes rasterize here; the
/// render loop takes cheap [`DoodleLayer`] snapshots (an `Arc` clone).
#[derive(Clone, Debug)]
pub struct DoodleCanvas {
    px: Arc<Vec<u8>>,
    last_point: Option<(i32, i32)>,
    last_seq: Option<u64>,
    lit: bool,
    revision: u64,
}

impl Default for DoodleCanvas {
    fn default() -> Self {
        Self {
            px: Arc::new(vec![0; DOODLE_BYTES]),
            last_point: None,
            last_seq: None,
            lit: false,
            revision: 0,
        }
    }
}

impl DoodleCanvas {
    /// Rasterize one stroke batch (Bresenham between consecutive
    /// points, square brush).
    pub fn apply(&mut self, s: &DoodleStroke) {
        self.revision = self.revision.wrapping_add(1);
        if s.clear {
            self.clear();
        }
        let joined = s.cont && self.last_seq.is_some_and(|q| q.wrapping_add(1) == s.seq);
        self.last_seq = Some(s.seq);
        let pts: Vec<(i32, i32)> = s
            .p
            .chunks_exact(2)
            .take(MAX_STROKE_POINTS)
            .map(|c| (c[0].clamp(0, 63), c[1].clamp(0, 63)))
            .collect();
        let Some(&first) = pts.first() else {
            if !s.cont {
                self.last_point = None;
            }
            return;
        };
        let color = s.c.unwrap_or([255, 138, 44]);
        let w = i32::from(s.w.clamp(1, 3));
        let px = Arc::make_mut(&mut self.px);
        let mut prev = if joined { self.last_point.unwrap_or(first) } else { first };
        for &p in &pts {
            line(prev, p, |x, y| stamp(px, x, y, w, color));
            prev = p;
        }
        self.last_point = Some(prev);
        if color != [0, 0, 0] {
            self.lit = true;
        }
    }

    pub fn clear(&mut self) {
        if self.lit {
            Arc::make_mut(&mut self.px).fill(0);
        }
        self.lit = false;
        self.last_point = None;
    }

    /// Anything drawn since the last clear.
    #[must_use]
    pub fn is_lit(&self) -> bool {
        self.lit
    }

    /// Bumped on every applied stroke (frame-reuse key).
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub fn layer(&self, alpha: u8) -> DoodleLayer {
        DoodleLayer { px: Arc::clone(&self.px), alpha }
    }
}

#[allow(clippy::cast_sign_loss)]
fn stamp(px: &mut [u8], x: i32, y: i32, w: i32, c: C3) {
    // Brush grows down/right from the point, so a 2-px line is
    // centered on the finger at the 64-px scale.
    let off = (w - 1) / 2;
    for yy in y - off..y - off + w {
        for xx in x - off..x - off + w {
            if (0..64).contains(&xx) && (0..64).contains(&yy) {
                let i = (yy as usize * FB + xx as usize) * 3;
                px[i..i + 3].copy_from_slice(&c);
            }
        }
    }
}

fn line((mut x0, mut y0): (i32, i32), (x1, y1): (i32, i32), mut plot: impl FnMut(i32, i32)) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        plot(x0, y0);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

/* ─── compositing ─────────────────────────────────────────────────── */

/// Brightness factor for the scene underneath: a visible doodle dims
/// it to 30% so the drawing reads.
#[must_use]
pub(crate) fn backdrop_scale(doodle: Option<&DoodleLayer>) -> f32 {
    match doodle {
        Some(d) if d.alpha > 0 => 1.0 - 0.7 * f32::from(d.alpha) / 255.0,
        _ => 1.0,
    }
}

/// Draw the doodle layer, then the overlay, onto `canvas` (after the
/// scene).
pub(crate) fn draw<D>(
    overlay: Option<&ActiveOverlay>,
    doodle: Option<&DoodleLayer>,
    canvas: &mut D,
) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    let overlay = overlay.filter(|o| !o.finished());
    let doodle = doodle.filter(|d| d.alpha > 0);
    if overlay.is_none() && doodle.is_none() {
        return Ok(());
    }
    let mut f = Frame::new();
    if let Some(d) = doodle {
        let a = u32::from(d.alpha) + 1;
        for (dst, src) in f.px.iter_mut().zip(d.px.chunks_exact(3)) {
            *dst = scale([src[0], src[1], src[2]], a);
        }
    }
    if let Some(o) = overlay {
        draw_overlay(&mut f, o);
    }
    f.flush_lit(canvas)?;
    if let Some(o) = overlay {
        if let Some(text) = o.event.text.as_deref() {
            draw_banner(canvas, o, text)?;
        }
    }
    Ok(())
}

/// Q8 envelope: quick fade-in, fade-out over the last 24 steps.
fn envelope(age: u32, dur: u32) -> u32 {
    let fade_in = (age * 32).min(256);
    let left = dur.saturating_sub(age);
    let fade_out = (left * 256 / 24).min(256);
    fade_in.min(fade_out)
}

fn draw_overlay(f: &mut Frame, o: &ActiveOverlay) {
    let e = &o.event;
    let dur = e.duration_steps();
    let env = envelope(o.age, dur);
    let tint = e.color.map(|c| [c.r, c.g, c.b]);
    let seed = e.seed;
    match e.kind {
        OverlayKind::Hearts => hearts(f, o.age, seed, tint, env),
        OverlayKind::Confetti => confetti(f, o.age, seed, tint, env),
        OverlayKind::Fireworks => fireworks(f, o.age, seed, tint),
        OverlayKind::Sparkle => sparkle(f, o.age, seed, tint, env),
        OverlayKind::Smile => smile(f, o.age, dur, tint),
        OverlayKind::Ping => ping(f, o.age, tint, env),
        OverlayKind::Ripple => {
            let x = e.x.map_or(32, i32::from);
            let y = e.y.map_or(32, i32::from);
            ripple(f, o.age, x, y, tint, env);
        }
        OverlayKind::Toast => {}
    }
}

/* ─── hearts ──────────────────────────────────────────────────────── */

const HEART_BIG: [&[u8; 7]; 6] = [
    b".XX.XX.",
    b"XXXXXXX",
    b"XXXXXXX",
    b".XXXXX.",
    b"..XXX..",
    b"...X...",
];
const HEART_SMALL: [&[u8; 5]; 4] = [b"XX.XX", b"XXXXX", b".XXX.", b"..X.."];

#[allow(clippy::cast_possible_wrap)]
fn hearts(f: &mut Frame, age: u32, seed: u32, tint: Option<C3>, env: u32) {
    const PINKS: [C3; 4] = [[255, 40, 80], [255, 90, 150], [230, 20, 60], [255, 140, 180]];
    for i in 0..16u32 {
        let h = hash3(seed, i, 0x4ea7);
        let delay = (h % 100) as i32;
        let t = age as i32 - delay;
        let life = 110 + (hash2(h, 1) % 50) as i32;
        if t < 0 || t > life {
            continue;
        }
        let big = !hash2(h, 2).is_multiple_of(3);
        let x0 = 3 + (hash2(h, 3) % 54) as i32;
        // Rise from below the bottom edge to above the top, easing out.
        let u = t * 256 / life;
        let y = 68 - (78 * (512 - u) * u) / (256 * 256);
        let wob = sin8(hash2(h, 4) + (t as u32) * 3) * 3 / 1024;
        let base = tint.map_or(PINKS[(hash2(h, 5) % 4) as usize], |c| {
            lerp(c, [255, 255, 255], hash2(h, 5) % 70)
        });
        let fade = if t > life - 20 { ((life - t) * 256 / 20) as u32 } else { 256 };
        let c = scale(base, env.min(fade));
        let hi = scale(lerp(base, [255, 255, 255], 170), env.min(fade));
        let x = x0 + wob;
        if big {
            sprite(f, &HEART_BIG, x - 3, y - 3, c);
            f.set(x - 2, y - 2, hi);
        } else {
            sprite(f, &HEART_SMALL, x - 2, y - 2, c);
        }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
fn sprite<const W: usize>(f: &mut Frame, rows: &[&[u8; W]], x: i32, y: i32, c: C3) {
    for (dy, row) in rows.iter().enumerate() {
        for (dx, &b) in row.iter().enumerate() {
            if b == b'X' {
                f.set(x + dx as i32, y + dy as i32, c);
            }
        }
    }
}

/* ─── confetti ────────────────────────────────────────────────────── */

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss
)]
fn confetti(f: &mut Frame, age: u32, seed: u32, tint: Option<C3>, env: u32) {
    const COLORS: [C3; 7] = [
        [255, 50, 60],
        [255, 200, 40],
        [60, 220, 90],
        [60, 140, 255],
        [220, 80, 255],
        [40, 230, 230],
        [255, 255, 255],
    ];
    for i in 0..80u32 {
        let h = hash3(seed, i, 0xc0f7);
        // Two volleys a beat apart.
        let delay = if i % 2 == 0 { 0 } else { 14 } + (h % 8);
        let Some(t) = age.checked_sub(delay) else { continue };
        let t = t as f32;
        let left = i % 4 < 2;
        let vx = 0.55 + (hash2(h, 1) % 100) as f32 * 0.0085; // 0.55–1.4
        let vy = -1.05 - (hash2(h, 2) % 100) as f32 * 0.009; // -1.05 – -1.95
        // Air drag on the sideways throw: reaches vx·T/2 at t = T.
        let tx = 70.0_f32;
        let dx = if t < tx { vx * (t - t * t / (2.0 * tx)) } else { vx * tx / 2.0 };
        // Gravity until a slow flutter-down terminal speed.
        let (g, vt) = (0.032_f32, 0.28 + (hash2(h, 3) % 20) as f32 * 0.01);
        let tc = (vt - vy) / g;
        let dy = if t < tc {
            vy * t + 0.5 * g * t * t
        } else {
            vy * tc + 0.5 * g * tc * tc + vt * (t - tc)
        };
        let sway = if t > tc {
            (sin8(hash2(h, 4) + (t as u32) * 4) * 2 / 1024) as f32
        } else {
            0.0
        };
        let x = if left { dx + sway } else { 63.0 - dx + sway };
        let y = 63.0 + dy;
        if y > 66.0 {
            continue;
        }
        let base = tint.map_or(COLORS[(hash2(h, 5) % 7) as usize], |c| {
            lerp(c, [255, 255, 255], hash2(h, 5) % 110)
        });
        let c = scale(base, env);
        let (xi, yi) = (x as i32, y as i32);
        // Tumble: flat (2×1), edge-on (1×1), tall (1×2).
        match (hash2(h, 6) + age / 5) % 4 {
            0 => {
                f.set(xi, yi, c);
                f.set(xi + 1, yi, c);
            }
            2 => {
                f.set(xi, yi, c);
                f.set(xi, yi + 1, c);
            }
            _ => f.set(xi, yi, scale(c, 180)),
        }
    }
}

/* ─── fireworks ───────────────────────────────────────────────────── */

#[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
fn fireworks(f: &mut Frame, age: u32, seed: u32, tint: Option<C3>) {
    const RISE: u32 = 26;
    const LIFE: u32 = 120;
    for k in 0..4u32 {
        let h = hash3(seed, k, 0xf12e);
        let launch = k * 38 + h % 12;
        let Some(a) = age.checked_sub(launch) else { continue };
        let cx = 12 + (hash2(h, 1) % 40) as i32;
        let cy = 12 + (hash2(h, 2) % 18) as i32;
        if a < RISE {
            // Rocket: ease-out climb with a short trail.
            for back in 0..3u32 {
                let Some(b) = a.checked_sub(back * 2) else { break };
                let u = (b * 256 / RISE) as i32;
                let e = 256 - (256 - u) * (256 - u) / 256;
                let y = 63 - (63 - cy) * e / 256;
                f.add(cx, y, scale([255, 210, 150], [256, 110, 50][back as usize]));
            }
            continue;
        }
        let b = a - RISE;
        if b >= LIFE {
            continue;
        }
        let col = tint.unwrap_or_else(|| hue(hash2(h, 3)));
        let col2 = lerp(col, [255, 255, 255], 90);
        for i in 0..44u32 {
            let ph = hash3(h, i, 7);
            let ang = ph & 0xff;
            let r = 600 + ((ph >> 8) & 0x1ff) as i32 * 424 / 511;
            let v = 2900 * r / 1024;
            let (vx, vy) = (cos8(ang) * v / 1024, sin8(ang) * v / 1024);
            for &(back, q) in &[(0u32, 256u32), (3, 100)] {
                let Some(t) = b.checked_sub(back) else { break };
                let tu = (t as usize).min(MAX_AGE);
                let (d, gg) = (i64::from(LUT_STD.0[tu]), i64::from(LUT_STD.1[tu]));
                let x = cx + ((i64::from(vx) * d) >> 20) as i32;
                let y = cy + ((i64::from(vy) * d + 16 * gg) >> 20) as i32;
                let fade = if t * 2 < LIFE {
                    256
                } else {
                    let rem = (LIFE - t.min(LIFE)) * 512 / LIFE;
                    rem * rem / 256
                };
                let c = if t < 5 { [255, 255, 255] } else if i % 2 == 0 { col } else { col2 };
                f.add(x, y, scale(c, fade * q / 256));
            }
        }
    }
}

/* ─── sparkle ─────────────────────────────────────────────────────── */

#[allow(clippy::cast_possible_wrap)]
fn sparkle(f: &mut Frame, age: u32, seed: u32, tint: Option<C3>, env: u32) {
    for i in 0..56u32 {
        let h = hash3(seed, i, 0x5a4c);
        let x = (h % 64) as i32;
        let y = (hash2(h, 1) % 64) as i32;
        let period = 34 + hash2(h, 2) % 30;
        let ph = (age + hash2(h, 3) % period) % period;
        // Triangle twinkle, sharpened.
        let tri = if ph * 2 < period { ph * 512 / period } else { (period - ph) * 512 / period };
        let k = tri * tri / 256 * env / 256;
        if k < 8 {
            continue;
        }
        let base = tint.map_or_else(
            || if hash2(h, 4).is_multiple_of(3) { [255, 255, 255] } else { [255, 214, 120] },
            |c| lerp(c, [255, 255, 255], hash2(h, 4) % 90),
        );
        f.add(x, y, scale(base, k));
        let arm = scale(base, k / 3);
        f.add(x - 1, y, arm);
        f.add(x + 1, y, arm);
        f.add(x, y - 1, arm);
        f.add(x, y + 1, arm);
        if k > 200 {
            let tip = scale(base, k / 8);
            f.add(x - 2, y, tip);
            f.add(x + 2, y, tip);
            f.add(x, y - 2, tip);
            f.add(x, y + 2, tip);
        }
    }
}

/* ─── smile ───────────────────────────────────────────────────────── */

fn smile(f: &mut Frame, age: u32, dur: u32, tint: Option<C3>) {
    // Pop in with a little overshoot, hold, shrink out.
    const POP: u32 = 22;
    let s256: i32 = if age < POP {
        let u = i32::try_from(age * 256 / POP).unwrap_or(256);
        // 0 → 1.15 → 1 (quadratic overshoot).
        let over = u * (256 + 38 * (256 - u) / 64) / 256;
        over.min(300)
    } else if age + 16 >= dur {
        i32::try_from(dur.saturating_sub(age) * 16).unwrap_or(0)
    } else {
        256
    };
    let r = 24 * s256 / 256;
    if r < 2 {
        return;
    }
    let face = tint.unwrap_or([255, 200, 30]);
    let rim = scale(face, 140);
    let ink: C3 = [40, 18, 0];
    let blink = (110..118).contains(&age);
    let (cx, cy) = (32i32, 32i32);
    let r2 = r * r;
    let ri2 = (r - 2) * (r - 2);
    // Eyes and mouth in face-relative Q8 coordinates.
    let ex = r * 90 / 256;
    let ey = r * 70 / 256;
    let erx = (r * 34 / 256).max(1);
    let ery = (r * 56 / 256).max(1);
    let m_in = r * 120 / 256;
    let m_out = r * 165 / 256;
    for y in -r..=r {
        for x in -r..=r {
            let d2 = x * x + y * y;
            if d2 > r2 {
                continue;
            }
            let mut c = if d2 >= ri2 { rim } else { face };
            // Eyes: vertical ellipses, or a slit while blinking.
            for side in [-1, 1] {
                let dx = x - side * ex;
                let dy = y + ey;
                let inside = if blink {
                    dy.abs() <= 1.max(r / 16) && dx.abs() <= erx + 1
                } else {
                    dx * dx * ery * ery + dy * dy * erx * erx <= erx * erx * ery * ery
                };
                if inside {
                    c = ink;
                }
            }
            // Mouth: lower arc of an annulus.
            if y > r * 20 / 256 && d2 >= m_in * m_in && d2 <= m_out * m_out {
                c = ink;
            }
            f.set(cx + x, cy + y, c);
        }
    }
}

/* ─── ping ────────────────────────────────────────────────────────── */

#[allow(clippy::cast_sign_loss, clippy::cast_possible_wrap)]
fn ping(f: &mut Frame, age: u32, tint: Option<C3>, env: u32) {
    let c = tint.unwrap_or([255, 150, 30]);
    // Three slow breaths: raised cosine over 110 steps each.
    let ph = (age % 110) * 256 / 110;
    let breath = ((1024 - cos8(ph)) / 8) as u32; // 0..256
    let k = (64 + breath * 192 / 256) * env / 256;
    const BAND: [u32; 4] = [256, 150, 70, 24];
    for (d, &q) in BAND.iter().enumerate() {
        let d = d as i32;
        let col = scale(c, k * q / 256);
        for i in d..64 - d {
            f.set(i, d, col);
            f.set(i, 63 - d, col);
            f.set(d, i, col);
            f.set(63 - d, i, col);
        }
    }
    // Brighter corner brackets.
    let hot = scale(lerp(c, [255, 255, 255], 80), k);
    for i in 0..6 {
        for (x, y) in [(i, 0), (0, i), (63 - i, 0), (63, i), (i, 63), (0, 63 - i), (63 - i, 63), (63, 63 - i)] {
            f.set(x, y, hot);
        }
    }
}

/* ─── ripple ──────────────────────────────────────────────────────── */

#[allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]
fn ripple(f: &mut Frame, age: u32, ox: i32, oy: i32, tint: Option<C3>, env: u32) {
    let c = tint.unwrap_or([90, 200, 255]);
    // Three rings, 18 steps apart, growing 0.5 px/step (Q4 radii).
    let mut rings = [None; 3];
    for (k, slot) in rings.iter_mut().enumerate() {
        let Some(t) = age.checked_sub(k as u32 * 18) else { continue };
        let r16 = (t * 8) as i32; // 0.5 px/step in Q4
        let fade = 256u32.saturating_sub(t * 256 / 140);
        if fade > 0 {
            *slot = Some((r16, fade));
        }
    }
    if rings.iter().all(Option::is_none) {
        return;
    }
    for y in 0..64 {
        for x in 0..64 {
            let (dx, dy) = (x - ox, y - oy);
            let d2 = (dx * dx + dy * dy) * 256; // Q4² (×16²)
            let mut best = 0u32;
            for (r16, fade) in rings.iter().flatten() {
                // |d - r| <= 1.25 px, compared without a sqrt:
                // (r-w)² <= d² <= (r+w)².
                let w = 20;
                let lo = (r16 - w).max(0);
                let hi = r16 + w;
                if d2 >= lo * lo && d2 <= hi * hi {
                    best = best.max(*fade);
                }
            }
            if best > 0 {
                f.add(x, y, scale(c, best * env / 256));
            }
        }
    }
    // The drop itself.
    if age < 10 {
        f.add(ox, oy, scale([255, 255, 255], (10 - age) * 25));
    }
}

/* ─── text banner ─────────────────────────────────────────────────── */

#[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
fn draw_banner<D>(canvas: &mut D, o: &ActiveOverlay, text: &str) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    let dur = o.event.duration_steps();
    let env = envelope(o.age, dur);
    let accent = o.event.color.map_or([255, 138, 44], |c| [c.r, c.g, c.b]);
    let ink = scale(lerp(accent, [255, 255, 255], 150), env);
    let edge = scale(accent, env * 200 / 256);
    // Band grows out from the center line over the first 8 steps.
    let half = (6 * o.age.min(8) / 8) as i32;
    if half == 0 {
        return Ok(());
    }
    let (top, bottom) = (32 - half, 32 + half);
    canvas.fill_solid(
        &Rectangle::new(Point::new(0, top), Size::new(64, (bottom - top) as u32)),
        Rgb888::new(6, 4, 2),
    )?;
    let edge = Rgb888::new(edge[0], edge[1], edge[2]);
    canvas.fill_solid(&Rectangle::new(Point::new(0, top - 1), Size::new(64, 1)), edge)?;
    canvas.fill_solid(&Rectangle::new(Point::new(0, bottom), Size::new(64, 1)), edge)?;
    if half < 6 {
        return Ok(());
    }
    let w = text_width(text) as i32;
    let x = if w <= 62 {
        (64 - w) / 2
    } else {
        64 - (o.age * TEXT_PX_NUM / TEXT_PX_DEN) as i32
    };
    let style = MonoTextStyle::new(&FONT_6X10, Rgb888::new(ink[0], ink[1], ink[2]));
    // Clip to the band so scrolling glyphs don't spill.
    let mut clipped = canvas.clipped(&Rectangle::new(Point::new(0, top), Size::new(64, 12)));
    Text::with_baseline(text, Point::new(x, 27), style, Baseline::Top).draw(&mut clipped)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_parse_and_sanitize() {
        let e: OverlayEvent = serde_json_like(
            r#"{"kind":"toast","text":"  hi ☃ there  ","x":200,"extra":1}"#,
        );
        let e = e.sanitized();
        assert_eq!(e.kind, OverlayKind::Toast);
        assert_eq!(e.text.as_deref(), Some("hi ? there"));
        assert_eq!(e.x, Some(63));
        let long = OverlayEvent { text: Some("x".repeat(500)), ..e }.sanitized();
        assert_eq!(long.text.unwrap().len(), MAX_TEXT);
    }

    #[test]
    fn durations_are_bounded_and_fit_the_text() {
        for kind in [
            OverlayKind::Hearts,
            OverlayKind::Confetti,
            OverlayKind::Fireworks,
            OverlayKind::Sparkle,
            OverlayKind::Smile,
            OverlayKind::Ping,
            OverlayKind::Ripple,
            OverlayKind::Toast,
        ] {
            let e = OverlayEvent { kind, color: None, text: None, seed: 1, x: None, y: None };
            let d = e.duration_steps();
            assert!((30..=MAX_STEPS).contains(&d), "{kind:?}: {d}");
            let t = OverlayEvent { text: Some("w".repeat(MAX_TEXT)), ..e };
            // Long text must scroll fully off before the overlay ends.
            assert!(t.duration_steps() * TEXT_PX_NUM / TEXT_PX_DEN >= 64 + 6 * MAX_TEXT as u32);
        }
    }

    #[test]
    fn doodle_strokes_join_only_across_consecutive_batches() {
        let mut c = DoodleCanvas::default();
        let red = Some([255, 0, 0]);
        c.apply(&DoodleStroke { seq: 1, c: red, w: 1, p: vec![0, 0, 4, 0], ..Default::default() });
        assert!(c.is_lit());
        // Continues from (4,0) to (4,4): the column x=4 fills in.
        c.apply(&DoodleStroke { seq: 2, c: red, w: 1, p: vec![4, 4], cont: true, ..Default::default() });
        let at = |c: &DoodleCanvas, x: usize, y: usize| c.px[(y * 64 + x) * 3];
        assert_eq!(at(&c, 4, 2), 255);
        // A gap in seq (lost message) must not draw a bogus joining line.
        c.apply(&DoodleStroke { seq: 9, c: red, w: 1, p: vec![20, 20], cont: true, ..Default::default() });
        assert_eq!(at(&c, 12, 12), 0);
        assert_eq!(at(&c, 20, 20), 255);
        // Out-of-range points clamp instead of panicking.
        c.apply(&DoodleStroke { seq: 10, c: red, w: 3, p: vec![-50, 900, 70, -3], ..Default::default() });
        c.apply(&DoodleStroke { clear: true, ..Default::default() });
        assert!(!c.is_lit());
        assert!(c.px.iter().all(|&b| b == 0));
    }

    #[test]
    fn doodle_fades_after_the_hold() {
        assert_eq!(doodle_alpha(0), 255);
        assert_eq!(doodle_alpha(DOODLE_HOLD_MS), 255);
        let mid = doodle_alpha(DOODLE_HOLD_MS + DOODLE_FADE_MS / 2);
        assert!((100..160).contains(&mid));
        assert_eq!(doodle_alpha(DOODLE_HOLD_MS + DOODLE_FADE_MS), 0);
    }

    /// Minimal JSON parse without pulling serde_json into the lib:
    /// it's a dev-dependency, so tests may use it.
    fn serde_json_like<T: serde::de::DeserializeOwned>(s: &str) -> T {
        serde_json::from_str(s).unwrap()
    }
}
