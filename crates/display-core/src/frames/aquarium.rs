//! Aquarium — a pixel fish tank that follows your day. Sprite fish of
//! several species cruise back and forth (easing into their turns),
//! seaweed sways, bubbles stream from a bubbler and a treasure chest,
//! light rays slant down from the surface and caustics ripple across
//! the sand. With `follow_daylight` the tank lighting tracks the local
//! clock: warm dawn, bright midday, violet dusk, and a dim moonlit
//! night where the fish drift sleepily in place.
//!
//! Stateless: every element's position is a closed-form function of
//! (config, step) from seeded sines on the shared Q10 LUT, and the
//! lighting a function of the injected local time — the driver and the
//! WASM preview agree pixel-for-pixel.
//!
//! Cost: one row-gradient background fill + a cheap per-pixel ray and
//! caustic add, ~12 small sprites, a few dozen bubbles. Well under the
//! heavy ambient scenes on a Pi Zero W.

use embedded_graphics::{pixelcolor::Rgb888, prelude::*};
use serde::{Deserialize, Serialize};

use crate::frames::kit::{
    finite_clamp, fold_step, hash2, hash3, lerp, scale, sin16, sin8, Frame, LocalTime, C3, FB,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum AquariumTheme {
    /// Tropical reef: clownfish, tangs, puffers, coral.
    #[default]
    Reef,
    /// Planted freshwater tank: goldfish, neon tetras, angelfish.
    Lagoon,
    /// Midnight zone: glowing lanternfish, an anglerfish, jellyfish.
    Deep,
}

fn d_fish() -> u32 { 7 }
fn d_speed() -> f32 { 1.0 }
fn d_true() -> bool { true }

/// Persisted shape (panels.mode_config) — everything but `now`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AquariumSceneConfig {
    #[serde(default)]
    pub theme: AquariumTheme,
    /// Number of fish. Clamped [0, 12].
    #[serde(default = "d_fish")]
    pub fish: u32,
    /// Swim tempo. Clamped [0.25, 3].
    #[serde(default = "d_speed")]
    pub speed: f32,
    /// Tank lighting follows local time of day.
    #[serde(default = "d_true")]
    pub follow_daylight: bool,
    #[serde(default = "d_true")]
    pub bubbles: bool,
    /// IANA timezone; `None` = the Pi's local time. Driver-only.
    #[serde(default)]
    pub timezone: Option<String>,
}

impl Default for AquariumSceneConfig {
    fn default() -> Self {
        Self {
            theme: AquariumTheme::Reef,
            fish: d_fish(),
            speed: d_speed(),
            follow_daylight: true,
            bubbles: true,
            timezone: None,
        }
    }
}

impl AquariumSceneConfig {
    #[must_use]
    pub fn into_frame(self, now: LocalTime) -> AquariumScene {
        AquariumScene {
            theme: self.theme,
            fish: self.fish,
            speed: self.speed,
            follow_daylight: self.follow_daylight,
            bubbles: self.bubbles,
            now,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AquariumScene {
    #[serde(default)]
    pub theme: AquariumTheme,
    #[serde(default = "d_fish")]
    pub fish: u32,
    #[serde(default = "d_speed")]
    pub speed: f32,
    #[serde(default = "d_true")]
    pub follow_daylight: bool,
    #[serde(default = "d_true")]
    pub bubbles: bool,
    /// Local time — only read when `follow_daylight` is on.
    #[serde(default = "noon")]
    pub now: LocalTime,
}

fn noon() -> LocalTime {
    LocalTime { hour: 12, ..LocalTime::default() }
}

impl Default for AquariumScene {
    fn default() -> Self {
        AquariumSceneConfig::default().into_frame(noon())
    }
}

/* ─── sprites ──────────────────────────────────────────────────────
 *
 * Masks face right. 'x' body, 't' tail/fins, 'e' eye, 'b' belly /
 * accent, '.' transparent. Species map those to colors (with stripe
 * rules by column).
 */

const SMALL: [&str; 3] = ["t.xx.", "ttxex", "t.bb."];
const MEDIUM: [&str; 5] = ["...xx...", "t.xxxxx.", "ttxxxxex", "t.bbbbb.", "...bb..."];
const TALL: [&str; 7] = ["...t...", "..tx...", "t.xxxx.", "ttxxxex", "t.xxbb.", "..tb...", "...t..."];
const ROUND: [&str; 5] = ["..xxx.", "txxxxx", "txxxex", "tbbbbb", "..bbb."];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Species {
    Clown,
    Tang,
    Puffer,
    Angel,
    Chromis,
    Goldfish,
    Neon,
    Guppy,
    Lantern,
    Angler,
}

impl Species {
    fn mask(self) -> &'static [&'static str] {
        match self {
            Species::Clown | Species::Tang | Species::Goldfish => &MEDIUM,
            Species::Puffer | Species::Angler => &ROUND,
            Species::Angel => &TALL,
            Species::Chromis | Species::Neon | Species::Guppy | Species::Lantern => &SMALL,
        }
    }

    /// Color for a mask cell; `x` counts from the tail (facing-right
    /// sprite coordinates).
    fn color(self, ch: u8, x: usize, seed: u32) -> C3 {
        const EYE: C3 = [8, 8, 12];
        if ch == b'e' {
            return if self == Species::Lantern { [180, 255, 255] } else { EYE };
        }
        match self {
            Species::Clown => match (ch, x) {
                (b't', _) => [235, 90, 10],
                (_, 3 | 6) => [245, 245, 240],
                _ => [255, 120, 20],
            },
            Species::Tang => match ch {
                b't' => [255, 205, 40],
                b'b' => [40, 70, 200],
                _ => [50, 110, 255],
            },
            Species::Puffer => match ch {
                b't' => [220, 170, 40],
                b'b' => [245, 240, 215],
                _ if (x + (seed as usize)) & 1 == 0 => [200, 160, 50],
                _ => [245, 205, 70],
            },
            Species::Angel => match (ch, x) {
                (b't', _) => [190, 190, 210],
                (_, 3 | 5) => [40, 40, 50],
                _ => [225, 225, 210],
            },
            Species::Chromis => match ch {
                b'b' => [40, 170, 200],
                b't' => [30, 140, 190],
                _ => [70, 230, 200],
            },
            Species::Goldfish => match ch {
                b't' => [255, 190, 90],
                b'b' => [255, 170, 60],
                _ => [255, 120, 20],
            },
            Species::Neon => match ch {
                b'b' => [235, 30, 40],
                b't' => [140, 140, 160],
                _ => [30, 200, 255],
            },
            Species::Guppy => match ch {
                // Showy tails pick a hue from the seed.
                b't' => [[255, 60, 160], [255, 200, 30], [80, 140, 255]][(seed % 3) as usize],
                _ => [190, 200, 180],
            },
            Species::Lantern => match ch {
                b'b' => [40, 60, 90],
                _ => [25, 35, 60],
            },
            Species::Angler => match ch {
                b't' => [40, 30, 30],
                b'b' => [60, 45, 40],
                _ => [50, 38, 34],
            },
        }
    }
}

fn roster(theme: AquariumTheme) -> &'static [Species] {
    match theme {
        AquariumTheme::Reef => &[Species::Clown, Species::Tang, Species::Chromis, Species::Puffer, Species::Clown, Species::Angel, Species::Chromis],
        AquariumTheme::Lagoon => &[Species::Neon, Species::Goldfish, Species::Neon, Species::Angel, Species::Guppy, Species::Neon, Species::Guppy],
        AquariumTheme::Deep => &[Species::Lantern, Species::Lantern, Species::Angler, Species::Lantern],
    }
}

/* ─── lighting ─────────────────────────────────────────────────── */

/// (light level Q8, warm tint Q8, is_night) for a minute of the day.
fn daylight(minute: u32) -> (u32, u32, bool) {
    // Key frames (minute, light, warmth).
    const K: [(u32, u32, u32); 9] = [
        (0, 64, 0),
        (5 * 60, 64, 0),
        (6 * 60 + 30, 190, 150), // dawn glow
        (8 * 60, 256, 20),
        (17 * 60, 256, 20),
        (19 * 60, 200, 170), // golden hour
        (20 * 60 + 15, 120, 90), // violet dusk
        (21 * 60 + 30, 64, 0),
        (24 * 60, 64, 0),
    ];
    let m = minute % 1440;
    let i = K.iter().rposition(|k| k.0 <= m).unwrap_or(0).min(K.len() - 2);
    let (a, b) = (K[i], K[i + 1]);
    let t = (m - a.0) * 256 / (b.0 - a.0).max(1);
    let mixu = |p: u32, q: u32| (p * (256 - t) + q * t) / 256;
    let light = mixu(a.1, b.1);
    (light, mixu(a.2, b.2), light < 90)
}

/* ─── render ───────────────────────────────────────────────────── */

const SAND_TOP: i32 = 56;

#[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::too_many_lines)]
pub fn render<D>(scene: &AquariumScene, step: usize, canvas: &mut D) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    let speed = finite_clamp(scene.speed, 0.25, 3.0, d_speed());
    let (light, warmth, night) = if scene.follow_daylight {
        let n = scene.now.sanitized();
        daylight(u32::from(n.hour) * 60 + u32::from(n.minute))
    } else {
        (256, 0, false)
    };
    // Scene phase clock: Q16 turns (65536 = one cycle) at `hz`
    // cycles per second, offset per `salt`. Folded in f64 inside
    // fold_step, so it stays smooth at any uptime.
    let clock = |hz: f64, salt: u32| -> u32 {
        #[allow(clippy::cast_possible_truncation)]
        let r = (f64::from(speed) * hz * 65536.0 / 60.0) as f32;
        fold_step(step, r, 65536).wrapping_add(hash2(salt, 77) & 0xffff)
    };

    let (top, bottom, sand): (C3, C3, C3) = match scene.theme {
        AquariumTheme::Reef => ([30, 140, 190], [6, 40, 95], [205, 180, 120]),
        AquariumTheme::Lagoon => ([40, 125, 105], [8, 45, 40], [120, 100, 70]),
        AquariumTheme::Deep => ([6, 24, 60], [0, 3, 12], [40, 38, 50]),
    };

    let mut f = Frame::new();

    // Water: one color per row; light rays slant down from the surface.
    let ray_phase = clock(0.03, 1) >> 8;
    for y in 0..SAND_TOP {
        let row = lerp(top, bottom, (y as u32) * 256 / SAND_TOP as u32);
        for x in 0..FB as i32 {
            let mut c = row;
            if scene.theme != AquariumTheme::Deep && y < 44 {
                // Three soft beams leaning right, drifting.
                let u = ((x * 4 + y * 2) as u32).wrapping_add(ray_phase * 2) & 0xff;
                let beam = (sin8(u * 3) + sin8(u * 5 + 40) / 2).max(0) as u32;
                let add = beam * (44 - y as u32) / 44 / 22;
                c = [c[0].saturating_add(add as u8 / 2), c[1].saturating_add(add as u8), c[2].saturating_add(add as u8)];
            }
            f.set(x, y, c);
        }
    }
    // Surface shimmer line.
    for x in 0..FB as i32 {
        let s = sin8((x as u32) * 9 + (clock(0.4, 2) >> 8)) / 1024 + 1;
        f.set(x, 0, lerp(top, [200, 240, 255], 60 + 60 * s as u32));
    }

    // Sand with grain texture and caustic ripples.
    let cph = clock(0.25, 3) >> 8;
    for y in SAND_TOP..FB as i32 {
        for x in 0..FB as i32 {
            let grain = (hash3(x as u32, y as u32, 5) >> 28) * 6;
            let mut c = scale(sand, 200 + grain);
            if y > SAND_TOP + 1 {
                c = scale(c, 256 - (y - SAND_TOP) as u32 * 12);
            }
            let caustic = sin8((x as u32) * 11 + cph) + sin8((x as u32) * 7 + (y as u32) * 37 + 256 - cph * 2 / 3);
            if caustic > 1300 && scene.theme != AquariumTheme::Deep {
                c = lerp(c, [255, 250, 220], 90);
            }
            f.set(x, y, c);
        }
    }
    // Sand ridge: a gentle undulation along the top edge.
    for x in 0..FB as i32 {
        if sin8((x as u32) * 5 + 30) > 600 {
            f.set(x, SAND_TOP - 1, scale(sand, 190));
        }
    }

    // Plants & decor.
    let (stalks, plant_a, plant_b): (u32, C3, C3) = match scene.theme {
        AquariumTheme::Reef => (4, [40, 170, 70], [90, 200, 60]),
        AquariumTheme::Lagoon => (8, [30, 150, 50], [110, 190, 40]),
        AquariumTheme::Deep => (3, [60, 40, 90], [90, 50, 120]),
    };
    let sway = clock(0.22, 4);
    for k in 0..stalks {
        let hk = hash2(k, 31);
        let bx = 3 + (hk % 58) as i32;
        let height = 10 + (hk >> 8) % if scene.theme == AquariumTheme::Lagoon { 30 } else { 18 };
        for s in 0..height {
            let y = SAND_TOP - 1 - s as i32;
            let amp = s as i32 * 3 / height as i32;
            let off = sin16(sway.wrapping_add(s * 2400).wrapping_add(hk)) * amp / 1024;
            let c = if (s / 3 + k) % 2 == 0 { plant_a } else { plant_b };
            f.set(bx + off, y, c);
            if s % 4 == 2 {
                f.set(bx + off + if (s / 4) % 2 == 0 { 1 } else { -1 }, y, plant_b);
            }
        }
    }
    if scene.theme == AquariumTheme::Reef {
        draw_coral(&mut f);
    }
    let chest_x = 40;
    draw_chest(&mut f, chest_x, SAND_TOP - 4, scene.theme);

    // Fish.
    let roster = roster(scene.theme);
    let count = scene.fish.min(12);
    // Emissive points (lantern photophores, angler lures) collected
    // here and painted after the lighting pass.
    let mut glows: Vec<(i32, i32, C3)> = Vec::new();
    for i in 0..count {
        let hi = hash2(i, 0xf15e);
        let sp = roster[(hi as usize >> 4) % roster.len()];
        let mask = sp.mask();
        let (w, h) = (mask[0].len() as i32, mask.len() as i32);
        // Each fish cruises a cosine path (eases into its turns); the
        // period, reach and depth are seeded per fish. At night the
        // reach shrinks so they hover sleepily in place.
        let period = 9.0 + f64::from(hi % 17) + f64::from(w) * 1.2;
        let ph = clock(1.0 / period, i);
        let reach_day = 18 + (hi >> 8) % 24;
        let reach = if night { 4 } else { reach_day };
        let cx = 32 + ((hi >> 12) % 17) as i32 - 8;
        let cos_v = sin16(ph.wrapping_add(16384));
        let x = cx + cos_v * reach as i32 / 1024 - w / 2;
        let facing_right = sin16(ph) < 0; // dx/dt = -sin
        let depth_lo = 4;
        let depth_hi = SAND_TOP - h - 3;
        let base_y = depth_lo + ((hi >> 16) % (depth_hi - depth_lo).max(1) as u32) as i32;
        let base_y = if night { (base_y + 38) / 2 } else { base_y };
        let bob = sin16(clock(1.0 / 2.4, i + 100)) * 2 / 1024;
        let wander = sin16(clock(1.0 / 23.0, i + 200)) * 5 / 1024;
        let y = (base_y + bob + wander).clamp(2, SAND_TOP - h - 1);
        for (ry, row) in mask.iter().enumerate() {
            for (rx, ch) in row.bytes().enumerate() {
                if ch == b'.' {
                    continue;
                }
                let px = if facing_right { x + rx as i32 } else { x + w - 1 - rx as i32 };
                f.set(px, y + ry as i32, sp.color(ch, rx, hi));
                if sp == Species::Lantern && (ch == b'e' || (ch == b'b' && rx % 2 == 0)) {
                    glows.push((px, y + ry as i32, [90, 255, 230]));
                }
            }
        }
        if sp == Species::Angler {
            // Lure stalk; the glowing bulb is drawn after lighting.
            let lx = if facing_right { x + w } else { x - 1 };
            f.set(lx, y - 1, [70, 60, 50]);
            glows.push((lx + if facing_right { 1 } else { -1 }, y - 1, [255, 240, 150]));
        }
    }

    // Bubbles: a steady bubbler at the left, puffs from the chest.
    if scene.bubbles {
        let t = (step as f64 * f64::from(speed)) as u64;
        draw_bubbles(&mut f, t, 5, 70, 1, SAND_TOP - 1);
        // Chest burps a little cluster every ~8 s.
        let burp = t % 480;
        if burp < 200 {
            for j in 0..5u64 {
                let age = burp as i32 - j as i32 * 9;
                if age < 0 {
                    continue;
                }
                let y = SAND_TOP - 4 - age * 3 / 10 - j as i32;
                let x = chest_x + 3 + sin8((age as u32) * 6 + j as u32 * 50) / 900;
                if y > 1 {
                    bubble(&mut f, x, y, j % 2 == 0);
                }
            }
        }
    }

    // Lighting pass: dim + warm/cool the whole tank by time of day.
    if light < 256 || warmth > 0 {
        let night_tint: C3 = [10, 20, 60];
        for p in &mut f.px {
            let mut c = scale(*p, light);
            if warmth > 0 {
                c = lerp(c, scale([255, 150, 90], light), warmth / 3);
            }
            if night {
                c = lerp(c, night_tint, 70);
            }
            *p = c;
        }
    }

    // Emissive bits, unaffected by the tank lighting.
    if night && scene.theme != AquariumTheme::Deep {
        // A pale moonbeam slanting through the water.
        for y in 0..SAND_TOP {
            for d in 0..3 {
                let x = 14 + y / 3 + d;
                let a = 18 + (2 - d.abs_diff(1)) * 10;
                f.blend(x, y, [170, 190, 255], a);
            }
        }
    }
    if scene.theme == AquariumTheme::Deep {
        draw_deep_glow(&mut f, step, speed);
    }
    for (x, y, c) in glows {
        f.set(x, y, c);
    }

    f.flush(canvas)
}

/// One rising bubble stream: a bubble every `every` steps from
/// (`x0`, `y0`), wobbling as it climbs.
#[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
fn draw_bubbles(f: &mut Frame, t: u64, x0: i32, every: u64, rise_q4: i32, y0: i32) {
    // Look back only as far as a bubble can still be on screen.
    let lifetime = (y0.max(0) as u64 + 2) * 8 / rise_q4.max(1) as u64 + 20;
    let first = t.saturating_sub(lifetime) / every;
    for k in first..=t / every {
        let born = k * every + u64::from(hash2(k as u32, 9) % 20);
        if born > t {
            continue;
        }
        let age = (t - born) as i32;
        let y = y0 - age * rise_q4 * 4 / 16 / 2;
        if y < 1 {
            continue;
        }
        let x = x0 + sin8((age as u32).wrapping_mul(4).wrapping_add((k as u32).wrapping_mul(37))) * 3 / 2048;
        bubble(f, x, y, hash2(k as u32, 3) & 3 == 0);
    }
}

fn bubble(f: &mut Frame, x: i32, y: i32, big: bool) {
    let c = [190, 230, 255];
    if big {
        for (dx, dy) in [(0, -1), (-1, 0), (1, 0), (0, 1)] {
            f.blend(x + dx, y + dy, c, 150);
        }
        f.blend(x - 1, y - 1, [255, 255, 255], 60);
    } else {
        f.blend(x, y, c, 170);
    }
}

fn draw_chest(f: &mut Frame, x: i32, y: i32, theme: AquariumTheme) {
    let (wood, trim, gold): (C3, C3, C3) = if theme == AquariumTheme::Deep {
        ([45, 30, 25], [80, 70, 40], [120, 100, 40])
    } else {
        ([120, 70, 30], [190, 150, 60], [255, 215, 70])
    };
    const ART: [&str; 5] = ["..ttttt..", ".twwwwwt.", "tttttgttt", "twwwwwwwt", "ttttttttt"];
    for (ry, row) in ART.iter().enumerate() {
        for (rx, ch) in row.bytes().enumerate() {
            #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
            let (px, py) = (x + rx as i32, y + ry as i32 - 1);
            match ch {
                b't' => f.set(px, py, trim),
                b'w' => f.set(px, py, wood),
                b'g' => f.set(px, py, gold),
                _ => {}
            }
        }
    }
}

fn draw_coral(f: &mut Frame) {
    // Brain coral mound + a branching fan, static.
    const MOUND: [&str; 4] = ["..pppp..", ".pqppqp.", "pppqpppp", "pqpppqpp"];
    const FAN: [&str; 7] = ["r.r..r", ".r.rr.", "r.rr.r", ".rrr..", "..rr..", "..r...", "..r..."];
    let stamp = |f: &mut Frame, art: &[&str], x: i32, y: i32| {
        for (ry, row) in art.iter().enumerate() {
            for (rx, ch) in row.bytes().enumerate() {
                #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
                let (px, py) = (x + rx as i32, y + ry as i32);
                match ch {
                    b'p' => f.set(px, py, [235, 110, 140]),
                    b'q' => f.set(px, py, [255, 170, 190]),
                    b'r' => f.set(px, py, [255, 90, 60]),
                    _ => {}
                }
            }
        }
    };
    stamp(f, &MOUND, 18, SAND_TOP - 3);
    stamp(f, &FAN, 54, SAND_TOP - 7);
}

/// Deep theme: lanternfish photophores, angler lures, and pulsing
/// jellyfish, drawn after the lighting pass so they glow.
#[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn draw_deep_glow(f: &mut Frame, step: usize, speed: f32) {
    let pulse_clock = fold_step(step, speed / 150.0 * 256.0, 256);
    for j in 0..3u32 {
        let hj = hash2(j, 0x7e11);
        let x = 8 + (hj % 48) as i32;
        // Rise slowly with pulses; wrap from below the sand to the top.
        let rise = fold_step(step, speed * (0.05 + (hj >> 8) as f32 % 3.0 * 0.01), 80 * 16) as i32 / 16;
        let y = 62 - ((rise + (hj >> 16) as i32 % 80) % 80);
        let pulse = sin8(pulse_clock * 2 + j * 70);
        let bell_w = if pulse > 0 { 5 } else { 4 };
        let hue: C3 = [[255, 80, 200], [80, 200, 255], [180, 120, 255]][j as usize];
        for dx in 0..bell_w {
            f.blend(x + dx - bell_w / 2, y, hue, 200);
            if dx > 0 && dx < bell_w - 1 {
                f.blend(x + dx - bell_w / 2, y - 1, hue, 160);
            }
        }
        for tnt in [-1, 1] {
            for s in 1..5 {
                let wob = sin8(pulse_clock * 3 + (s as u32) * 40 + j * 30) / 900;
                f.blend(x + tnt + wob, y + s, hue, 120 - s as u32 * 20);
            }
        }
    }
    // Drifting bioluminescent motes.
    let tw = fold_step(step, speed, 1 << 16);
    for k in 0..14u32 {
        let hk = hash2(k, 0xb10);
        let x = (hk % 64) as i32;
        let y = 4 + ((hk >> 8) % 50) as i32;
        let phase = (tw / 6).wrapping_add(hk >> 20) & 0xff;
        let a = (sin8(phase) + 1024) as u32 * 120 / 2048;
        f.blend(x, y, [120, 255, 220], a);
    }
}
