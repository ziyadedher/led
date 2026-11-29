//! Fireworks — shells launch from the ground with a sputtering trail,
//! burst into peonies, rings, willows, palms, hearts and crackling
//! chrysanthemums, then drift and fade under gravity and drag. An
//! optional finale every N minutes floods the sky for a few seconds.
//!
//! Fully closed-form and stateless: the timeline is cut into launch
//! slots; slot k's launch time, position, burst kind and colors all
//! come from hashing k, and every particle's position is evaluated
//! directly at its age from integer drag/gravity LUTs (no stepping),
//! so frame(step) is identical whether or not earlier frames were
//! rendered — on the Pi and in the WASM preview alike. Trails are the
//! same formula re-evaluated a few steps back at lower intensity.
//!
//! Cost: ~5 live shells × ≤64 particles × ≤3 trail samples ≈ 1k
//! additive pixel writes per frame, a couple of integer multiplies
//! each. No full-screen math.

use embedded_graphics::{pixelcolor::Rgb888, prelude::*};
use serde::{Deserialize, Serialize};

use crate::frames::kit::{
    cos8, finite_clamp, hash2, hash3, hue, lerp, scale, sin8, Frame, C3,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum FireworksPalette {
    /// Mixed festival colors, sometimes two-tone.
    #[default]
    Festive,
    /// Gold, amber and white — a classy champagne show.
    Gold,
    /// Magenta, cyan, lime.
    Neon,
    /// Every particle its own hue around the burst.
    Rainbow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum FireworksShape {
    /// Random mix of every burst kind.
    #[default]
    Mix,
    Peony,
    Ring,
    Willow,
    Palm,
    Heart,
    Crackle,
}

fn d_density() -> f32 { 1.0 }
fn d_finale() -> u32 { 10 }
fn d_ground() -> bool { true }

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FireworksScene {
    /// Launch rate multiplier. Clamped [0.25, 3].
    #[serde(default = "d_density")]
    pub density: f32,
    #[serde(default)]
    pub palette: FireworksPalette,
    #[serde(default)]
    pub shape: FireworksShape,
    /// Minutes between grand finales (a ~12 s barrage); 0 = never.
    /// Clamped [0, 120].
    #[serde(default = "d_finale")]
    pub finale_minutes: u32,
    /// Dark hill silhouette along the bottom edge.
    #[serde(default = "d_ground")]
    pub ground: bool,
}

impl Default for FireworksScene {
    fn default() -> Self {
        Self {
            density: d_density(),
            palette: FireworksPalette::Festive,
            shape: FireworksShape::Mix,
            finale_minutes: d_finale(),
            ground: d_ground(),
        }
    }
}

/* ─── physics LUTs ─────────────────────────────────────────────────
 *
 * With per-step velocity drag `k`, displacement after `b` steps is
 * v0·D[b] where D[b] = Σ_{j<b} k^j, and the gravity drop is
 * g·G[b] where G[b] = Σ_{j<b} D[j]. Both are tabulated in Q8 with
 * pure integer recurrences at compile time.
 */

pub(crate) const MAX_AGE: usize = 200;

const fn drag_luts(k_q16: u32) -> ([u32; MAX_AGE + 1], [u32; MAX_AGE + 1]) {
    let mut d = [0u32; MAX_AGE + 1];
    let mut g = [0u32; MAX_AGE + 1];
    let mut p: u32 = 256 << 8; // k^j in Q16
    let mut i = 1;
    while i <= MAX_AGE {
        d[i] = d[i - 1] + (p >> 8);
        g[i] = g[i - 1] + d[i - 1];
        p = ((p as u64 * k_q16 as u64) >> 16) as u32;
        i += 1;
    }
    (d, g)
}

/// Standard shells (k ≈ 0.955).
pub(crate) const LUT_STD: ([u32; MAX_AGE + 1], [u32; MAX_AGE + 1]) = drag_luts(62_587);
/// Willow / palm: lighter drag so stars travel and hang (k ≈ 0.972).
const LUT_SOFT: ([u32; MAX_AGE + 1], [u32; MAX_AGE + 1]) = drag_luts(63_701);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Peony,
    Ring,
    Willow,
    Palm,
    Heart,
    Crackle,
}

/// Steps per launch slot at density 1.
const SLOT: u32 = 54;
/// Finale window length and slot.
const FINALE_STEPS: u64 = 12 * 60;
const FINALE_SLOT: u32 = 9;

const SEED_NORMAL: u32 = 0x0f1e_2d3c;
const SEED_FINALE: u32 = 0x7a6b_5c4d;

struct Shell {
    seed: u32,
    /// Steps since launch.
    age: u32,
}

pub fn render<D>(scene: &FireworksScene, step: usize, canvas: &mut D) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    let density = finite_clamp(scene.density, 0.25, 3.0, d_density());
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let slot = ((SLOT as f32 / density) as u32).max(6);
    let t = step as u64;

    let mut f = Frame::new();
    let mut shells: Vec<Shell> = Vec::with_capacity(16);
    collect(&mut shells, t, slot, SEED_NORMAL, None);

    let finale = scene.finale_minutes.min(120);
    if finale > 0 {
        let period = u64::from(finale) * 3600;
        // Finale = a dense second launch stream confined to the last
        // FINALE_STEPS of each period. Check this period's window and
        // the previous one (its last shells may still be burning).
        let end = (t / period + 1) * period;
        for e in [end, end - period] {
            if e > 0 {
                let window = (e.saturating_sub(FINALE_STEPS), e);
                collect(&mut shells, t, FINALE_SLOT, SEED_FINALE, Some(window));
            }
        }
    }

    for s in &shells {
        draw_shell(&mut f, scene, s);
    }

    if scene.ground {
        draw_ground(&mut f);
    }
    f.flush_lit(canvas)
}

/// Longest a shell can be on screen (rise + longest burst life).
const MAX_LIFE: u32 = 70 + 190;

/// Gather the shells alive at `t` from one launch stream.
fn collect(out: &mut Vec<Shell>, t: u64, slot: u32, salt: u32, window: Option<(u64, u64)>) {
    let slot = u64::from(slot);
    let first = t.saturating_sub(u64::from(MAX_LIFE)) / slot;
    let last = t / slot;
    for k in first..=last {
        #[allow(clippy::cast_possible_truncation)]
        let (lo, hi) = (k as u32, (k >> 32) as u32);
        let h = hash3(lo, hi, salt);
        // ~1 in 6 slots stays dark so the rhythm isn't metronomic
        // (finales never skip).
        if window.is_none() && h.is_multiple_of(6) {
            continue;
        }
        #[allow(clippy::cast_possible_truncation)]
        let launch = k * slot + u64::from((h >> 8) % ((slot as u32) * 2 / 3).max(1));
        if let Some((a, b)) = window {
            if launch < a || launch >= b {
                continue;
            }
        }
        if launch > t {
            continue;
        }
        let age = t - launch;
        if age >= u64::from(MAX_LIFE) {
            continue;
        }
        #[allow(clippy::cast_possible_truncation)]
        out.push(Shell { seed: h, age: age as u32 });
    }
}

#[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn draw_shell(f: &mut Frame, scene: &FireworksScene, s: &Shell) {
    let h = s.seed;
    let x0 = 8 + (hash2(h, 1) % 48) as i32;
    let burst_y = 8 + (hash2(h, 2) % 22) as i32;
    let rise = 42 + hash2(h, 3) % 24;
    let drift = (hash2(h, 4) % 9) as i32 - 4; // px of lean over the rise

    let kind = match scene.shape {
        FireworksShape::Mix => match hash2(h, 5) % 12 {
            0..=3 => Kind::Peony,
            4 | 5 => Kind::Ring,
            6 | 7 => Kind::Willow,
            8 => Kind::Palm,
            9 => Kind::Heart,
            _ => Kind::Crackle,
        },
        FireworksShape::Peony => Kind::Peony,
        FireworksShape::Ring => Kind::Ring,
        FireworksShape::Willow => Kind::Willow,
        FireworksShape::Palm => Kind::Palm,
        FireworksShape::Heart => Kind::Heart,
        FireworksShape::Crackle => Kind::Crackle,
    };

    // Rising rocket: decelerating climb, a few sputtering trail dots.
    if s.age < rise {
        for back in 0..4u32 {
            let Some(a) = s.age.checked_sub(back * 2) else { break };
            let (x, y) = rocket_pos(a, rise, x0, burst_y, drift);
            let q = [256, 120, 60, 28][back as usize];
            let spark = if back > 0 && hash3(h, a, 9).is_multiple_of(3) { 0 } else { q };
            f.add(x, y, scale([255, 200, 140], spark));
        }
        return;
    }

    let b = s.age - rise;
    let (cx, cy) = rocket_pos(rise, rise, x0, burst_y, drift);
    let (life, soft) = match kind {
        Kind::Willow => (185, true),
        Kind::Palm => (120, true),
        Kind::Crackle => (110, false),
        _ => (95, false),
    };
    if b >= life {
        return;
    }
    let (n, base_v): (u32, i32) = match kind {
        Kind::Peony => (44 + hash2(h, 6) % 20, 3000),
        Kind::Ring => (32, 3100),
        Kind::Willow => (40, 1700),
        Kind::Palm => (7, 2300),
        Kind::Heart => (40, 2600),
        Kind::Crackle => (48, 2800),
    };
    // Size jitter per shell (Q8 ~0.8–1.2).
    let size = 205 + (hash2(h, 7) % 102) as i32;
    let (col_a, col_b) = shell_colors(scene.palette, h, kind);
    let lut = if soft { &LUT_SOFT } else { &LUT_STD };
    // Gravity in Q12 px/step², heavier on willows so they droop.
    let g: i64 = if kind == Kind::Willow { 30 } else { 16 };
    let trail: &[(u32, u32)] = match kind {
        Kind::Willow | Kind::Palm => &[(0, 256), (3, 130), (6, 70), (10, 34)],
        _ => &[(0, 256), (2, 110), (4, 45)],
    };
    // Ring bursts get a random tilt so they read as 3-D hoops.
    let tilt = 128 + (hash2(h, 8) % 128) as i32;
    let spin = hash2(h, 9);

    for i in 0..n {
        let ph = hash3(h, i, 11);
        // Velocity in Q12 px/step.
        let (vx, vy) = match kind {
            Kind::Ring => {
                let a = (i * 256 / n).wrapping_add(spin);
                (cos8(a) * base_v / 1024, sin8(a) * base_v / 1024 * tilt / 256)
            }
            Kind::Heart => {
                // Parametric heart, scaled into the shell's speed.
                let a = i * 256 / n;
                let (s1, c1) = (sin8(a), cos8(a));
                let hx = s1 * s1 / 1024 * s1 / 1024; // sin³
                let hy = (13 * c1 - 5 * cos8(2 * a) - 2 * cos8(3 * a) - cos8(4 * a)) / 16;
                (hx * base_v / 1024, -hy * base_v / 1024)
            }
            Kind::Palm => {
                let a = (i * 256 / n).wrapping_add(spin) + ph % 10;
                let v = base_v + (ph >> 8) as i32 % 400;
                (cos8(a) * v / 1024, sin8(a) * v / 1024 - 600)
            }
            _ => {
                // Peony family: spherical shell projected to 2-D — a
                // random point on a sphere's silhouette (|v| = sin θ
                // biased toward the rim) gives the dense outer ring.
                let a = ph & 0xff;
                let r = 600 + ((ph >> 8) & 0x1ff) as i32 * 424 / 511;
                let v = base_v * r / 1024;
                (cos8(a) * v / 1024, sin8(a) * v / 1024)
            }
        };
        let (vx, vy) = (vx * size / 256, vy * size / 256);
        let color = if kind != Kind::Ring && i % 2 == 1 { col_b } else { col_a };
        let color = if scene.palette == FireworksPalette::Rainbow {
            hue((i * 256 / n).wrapping_add(spin))
        } else {
            color
        };

        for &(back, q) in trail {
            let Some(age) = b.checked_sub(back) else { break };
            let age_u = (age as usize).min(MAX_AGE);
            let (d, gg) = (i64::from(lut.0[age_u]), i64::from(lut.1[age_u]));
            let x = cx + ((i64::from(vx) * d) >> 20) as i32;
            let y = cy + ((i64::from(vy) * d + g * gg) >> 20) as i32;
            let mut inten = intensity(age, life) * q / 256;
            if kind == Kind::Crackle && age * 10 > life * 5 && !hash3(h, i, age / 3).is_multiple_of(3) {
                inten = 0; // strobing crackle
            }
            if inten == 0 {
                continue;
            }
            // Fresh stars burn white-hot before taking their color.
            let c = if age < 6 { lerp(color, [255, 255, 255], (6 - age) * 40) } else { color };
            let c = if kind == Kind::Crackle && age * 10 > life * 5 { [255, 250, 230] } else { c };
            f.add(x, y, scale(c, inten));
        }
    }
}

/// Burst intensity in Q8 at `age` of `life`: full, then an eased
/// fade over the second half.
fn intensity(age: u32, life: u32) -> u32 {
    if age * 2 < life {
        256
    } else {
        let rem = life.saturating_sub(age) * 512 / life.max(1); // 256 → 0
        rem * rem / 256
    }
}

#[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
fn rocket_pos(age: u32, rise: u32, x0: i32, burst_y: i32, drift: i32) -> (i32, i32) {
    // Ballistic ease-out: fast off the pad, slowing toward apex.
    let u = (age.min(rise) * 256 / rise.max(1)) as i32; // Q8
    let e = 256 - (256 - u) * (256 - u) / 256;
    let y = 63 - (63 - burst_y) * e / 256;
    let x = x0 + drift * u / 256;
    (x, y)
}

fn shell_colors(p: FireworksPalette, h: u32, kind: Kind) -> (C3, C3) {
    const FESTIVE: [C3; 8] = [
        [255, 40, 50],
        [40, 255, 90],
        [70, 110, 255],
        [255, 190, 40],
        [200, 70, 255],
        [40, 230, 255],
        [255, 255, 235],
        [255, 110, 20],
    ];
    const GOLD: [C3; 4] = [[255, 190, 70], [255, 150, 40], [255, 225, 150], [255, 245, 215]];
    const NEON: [C3; 4] = [[255, 40, 200], [30, 255, 230], [170, 255, 30], [130, 80, 255]];
    if kind == Kind::Willow && p != FireworksPalette::Neon {
        return ([255, 170, 60], [255, 205, 110]);
    }
    let pick = |set: &[C3], salt: u32| set[(hash2(h, salt) as usize) % set.len()];
    match p {
        FireworksPalette::Festive | FireworksPalette::Rainbow => {
            let a = pick(&FESTIVE, 20);
            // One shell in three is two-tone.
            let b = if hash2(h, 21).is_multiple_of(3) { pick(&FESTIVE, 22) } else { a };
            (a, b)
        }
        FireworksPalette::Gold => (pick(&GOLD, 20), pick(&GOLD, 22)),
        FireworksPalette::Neon => {
            let a = pick(&NEON, 20);
            (a, if hash2(h, 21) & 1 == 0 { pick(&NEON, 22) } else { a })
        }
    }
}

/// Low rolling hills, drawn opaque over the sky so falling stars
/// sink behind them.
#[allow(clippy::cast_possible_wrap)]
fn draw_ground(f: &mut Frame) {
    for x in 0..64i32 {
        let ph = (x as u32) * 4;
        let top = 59 - (sin8(ph + 40) * 2 + sin8(ph * 3 + 9)) / 1024;
        for y in top..64 {
            let c = if y == top { [14, 12, 24] } else { [6, 5, 12] };
            f.set(x, y, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luts_are_monotonic_and_bounded() {
        for lut in [&LUT_STD, &LUT_SOFT] {
            for i in 1..=MAX_AGE {
                assert!(lut.0[i] >= lut.0[i - 1]);
                assert!(lut.1[i] >= lut.1[i - 1]);
            }
            // Max reach ≈ 1/(1-k) steps of initial velocity.
            assert!(lut.0[MAX_AGE] < 40 * 256);
        }
    }

    #[test]
    fn heart_is_symmetric() {
        // sin³ is odd around a=0/128, so the burst mirrors left/right.
        let a = 40u32;
        let s = sin8(a);
        let s2 = sin8(256 - a);
        assert_eq!(s, -s2);
    }
}
