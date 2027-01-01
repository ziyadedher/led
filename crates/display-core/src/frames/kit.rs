//! Shared plumbing for the third scene wave (tetris, fireworks,
//! aquarium, maze, city, sort): NaN-safe clamps, integer hashing, a
//! Q10 sine LUT, a fixed 64×64 additive framebuffer, and the
//! caller-injected local wall-clock sample.
//!
//! Older scenes each carry private copies of these helpers; the new
//! ones share this module instead so the conventions (integer/LUT
//! trig, hash-only randomness, f64 time folding) live in one place.
//! Everything here is bit-identical on armv6 and wasm32: no libm
//! transcendental calls at runtime, no OS RNG, no std::time.

use embedded_graphics::{pixelcolor::Rgb888, prelude::*, Pixel};
use serde::{Deserialize, Serialize};

use crate::frames::text::Rgb;

/// Caller-injected local wall-clock sample. The driver fills this
/// from chrono (honouring an optional IANA timezone) and the dash
/// preview from `Date` — `millis` lets clock-driven animation (the
/// tetris drop sequence) run smoothly off the wall clock instead of
/// the free-running step counter. Missing fields default to zero, so
/// older callers that only send h/m/s still parse.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct LocalTime {
    #[serde(default)]
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
    #[serde(default)]
    pub second: u8,
    #[serde(default)]
    pub millis: u16,
}

impl LocalTime {
    /// Clamped components — a malformed injected time must never
    /// index out of a table.
    #[must_use]
    pub(crate) fn sanitized(self) -> Self {
        Self {
            hour: self.hour.min(23),
            minute: self.minute.min(59),
            second: self.second.min(59),
            millis: self.millis.min(999),
        }
    }
}

/// `f32::clamp` propagates NaN, and the driver feeds raw persisted
/// configs straight into render — NaN falls back to `default`.
pub(crate) fn finite_clamp(v: f32, lo: f32, hi: f32, default: f32) -> f32 {
    if v.is_nan() {
        default
    } else {
        v.clamp(lo, hi)
    }
}

/// lowbias32-style u32 finalizer — the only randomness source.
pub(crate) fn mix(mut h: u32) -> u32 {
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h
}

pub(crate) fn hash2(a: u32, b: u32) -> u32 {
    mix(a.wrapping_mul(0x9e37_79b9) ^ mix(b ^ 0x632b_e5ab))
}

pub(crate) fn hash3(a: u32, b: u32, c: u32) -> u32 {
    mix(hash2(a, b) ^ c.wrapping_mul(0x85eb_ca6b))
}

/// Step counter folded onto a power-of-two `period` after scaling by
/// `speed` — computed in f64 so it stays exact far past 2^24 steps,
/// then wrapped before narrowing. Returns [0, period).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
pub(crate) fn fold_step(step: usize, speed: f32, period: u32) -> u32 {
    let t = (step as f64) * f64::from(speed);
    (t.rem_euclid(f64::from(period))) as u32 % period.max(1)
}

/* ─── trig ───────────────────────────────────────────────────────── */

/// Sine of an 8-bit phase (256 = one turn), Q10 amplitude (±1024).
pub(crate) fn sin8(phase: u32) -> i32 {
    i32::from(SIN_LUT[(phase & 0xff) as usize])
}

/// Cosine counterpart of [`sin8`].
pub(crate) fn cos8(phase: u32) -> i32 {
    sin8(phase.wrapping_add(64))
}

/// Sine of a 16-bit phase (65536 = one turn) with linear
/// interpolation between LUT entries, Q10 amplitude. Smooth enough
/// for slow sub-pixel motion.
pub(crate) fn sin16(phase: u32) -> i32 {
    let p = phase & 0xffff;
    let i = p >> 8;
    let f = (p & 0xff) as i32;
    let a = sin8(i);
    let b = sin8(i + 1);
    a + (((b - a) * f) >> 8)
}

const SIN_LUT: [i16; 256] = build_sin_lut();

#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
const fn build_sin_lut() -> [i16; 256] {
    let mut out = [0i16; 256];
    let mut i = 0;
    while i < 256 {
        let x = (i as f32) * (2.0 * core::f32::consts::PI / 256.0);
        let y = sin_const(x) * 1024.0;
        // Round half away from zero.
        out[i] = if y >= 0.0 { (y + 0.5) as i16 } else { (y - 0.5) as i16 };
        i += 1;
    }
    out
}

const fn sin_const(x: f32) -> f32 {
    let pi = core::f32::consts::PI;
    let mut x = x;
    while x > pi {
        x -= 2.0 * pi;
    }
    while x < -pi {
        x += 2.0 * pi;
    }
    let x2 = x * x;
    x * (1.0 - x2 / 6.0 + x2 * x2 / 120.0 - x2 * x2 * x2 / 5040.0
        + x2 * x2 * x2 * x2 / 362_880.0
        - x2 * x2 * x2 * x2 * x2 / 39_916_800.0)
}

/* ─── color ──────────────────────────────────────────────────────── */

pub(crate) type C3 = [u8; 3];

pub(crate) const fn rgb(c: Rgb) -> C3 {
    [c.r, c.g, c.b]
}

/// Scale by a Q8 factor (256 = unity; >256 brightens, saturating).
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn scale(c: C3, q8: u32) -> C3 {
    let s = |v: u8| ((u32::from(v) * q8) >> 8).min(255) as u8;
    [s(c[0]), s(c[1]), s(c[2])]
}

/// Linear blend, `t` in Q8 (0 = a, 256 = b).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn lerp(a: C3, b: C3, t: u32) -> C3 {
    let t = t.min(256) as i32;
    let l = |x: u8, y: u8| (i32::from(x) + (((i32::from(y) - i32::from(x)) * t) >> 8)) as u8;
    [l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2])]
}

/// Six-segment HSV hue wheel at full saturation/value; `h` in [0, 256).
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn hue(h: u32) -> C3 {
    let h = (h & 0xff) * 6;
    let seg = h >> 8;
    let f = (h & 0xff) as u8;
    let (up, down) = (f, 255 - f);
    match seg {
        0 => [255, up, 0],
        1 => [down, 255, 0],
        2 => [0, 255, up],
        3 => [0, down, 255],
        4 => [up, 0, 255],
        _ => [255, 0, down],
    }
}

/* ─── framebuffer ────────────────────────────────────────────────── */

pub(crate) const FB: usize = 64;

/// Fixed 64×64 RGB buffer (12 KiB, stack-allocated — no per-frame
/// heap churn on the Pi Zero). Scenes paint into it with set/add and
/// flush once; the canvas clips anything off its own bounds.
pub(crate) struct Frame {
    pub px: [C3; FB * FB],
}

impl Frame {
    pub(crate) fn new() -> Self {
        Self { px: [[0; 3]; FB * FB] }
    }

    #[inline]
    #[allow(clippy::cast_sign_loss)]
    pub(crate) fn set(&mut self, x: i32, y: i32, c: C3) {
        if (0..FB as i32).contains(&x) && (0..FB as i32).contains(&y) {
            self.px[y as usize * FB + x as usize] = c;
        }
    }

    #[inline]
    #[allow(clippy::cast_sign_loss)]
    pub(crate) fn get(&self, x: i32, y: i32) -> C3 {
        if (0..FB as i32).contains(&x) && (0..FB as i32).contains(&y) {
            self.px[y as usize * FB + x as usize]
        } else {
            [0; 3]
        }
    }

    /// Saturating additive blend.
    #[inline]
    #[allow(clippy::cast_sign_loss)]
    pub(crate) fn add(&mut self, x: i32, y: i32, c: C3) {
        if (0..FB as i32).contains(&x) && (0..FB as i32).contains(&y) {
            let p = &mut self.px[y as usize * FB + x as usize];
            p[0] = p[0].saturating_add(c[0]);
            p[1] = p[1].saturating_add(c[1]);
            p[2] = p[2].saturating_add(c[2]);
        }
    }

    /// Alpha blend toward `c` by Q8 `a`.
    #[inline]
    pub(crate) fn blend(&mut self, x: i32, y: i32, c: C3, a: u32) {
        let cur = self.get(x, y);
        self.set(x, y, lerp(cur, c, a));
    }

    pub(crate) fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: C3) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.set(xx, yy, c);
            }
        }
    }

    /// Write every pixel to the canvas (full-frame scenes).
    #[allow(clippy::cast_possible_wrap)]
    pub(crate) fn flush<D>(&self, canvas: &mut D) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb888>,
    {
        canvas.draw_iter(self.px.iter().enumerate().map(|(i, c)| {
            Pixel(Point::new((i % FB) as i32, (i / FB) as i32), Rgb888::new(c[0], c[1], c[2]))
        }))
    }

    /// Write only lit pixels (sparse scenes over the cleared canvas).
    #[allow(clippy::cast_possible_wrap)]
    pub(crate) fn flush_lit<D>(&self, canvas: &mut D) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb888>,
    {
        canvas.draw_iter(self.px.iter().enumerate().filter(|(_, c)| c[0] | c[1] | c[2] != 0).map(
            |(i, c)| Pixel(Point::new((i % FB) as i32, (i / FB) as i32), Rgb888::new(c[0], c[1], c[2])),
        ))
    }
}

/// `v.floor() as i32` without the libm call: the Pi Zero W's VFPv2 and
/// (through LLVM) the ESP32-S3 have no floor instruction, and scenes need
/// it several times per pixel. Truncate, then step down for negative
/// non-integers. Bit-identical to `floor() as i32` for every in-range
/// input (and NaN → 0 in both). Elsewhere floor is native, and there the
/// cast form measured slower.
#[inline]
#[allow(clippy::cast_possible_truncation)]
#[allow(clippy::cast_precision_loss)]
pub(crate) fn floori(v: f32) -> i32 {
    if cfg!(any(target_arch = "arm", target_arch = "xtensa")) {
        floori_add(v)
    } else {
        v.floor() as i32
    }
}

/// Adding 1.5 · 2^23 leaves `v` rounded to an integer in the low mantissa
/// bits; step down if that rounded up. Exact for |v| < 2^22.
#[inline]
#[allow(clippy::cast_possible_wrap)]
#[allow(clippy::cast_precision_loss)]
fn floori_add(v: f32) -> i32 {
    const MAGIC: f32 = 12_582_912.0;
    let i = (v + MAGIC).to_bits() as i32 - MAGIC.to_bits() as i32;
    i - i32::from(i as f32 > v)
}

/// `x.powf(e)` for x in [0, 1] from a table: `powf` is a slow library
/// call, and some scenes want it for every pixel. Well within half a
/// brightness step; the first few entries, where the curve is too steep to
/// interpolate, call `powf`.
pub(crate) struct PowTable {
    e: f32,
    at: [f32; 257],
}

impl PowTable {
    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn new(e: f32) -> Self {
        Self { e, at: core::array::from_fn(|i| (i as f32 / 256.0).powf(e)) }
    }

    #[inline]
    #[allow(clippy::cast_possible_truncation)]
    #[allow(clippy::cast_precision_loss)]
    #[allow(clippy::cast_sign_loss)]
    pub(crate) fn at(&self, x: f32) -> f32 {
        let p = x.clamp(0.0, 1.0) * 256.0;
        let i = (p as usize).min(255);
        if i < 4 {
            return x.max(0.0).powf(self.e);
        }
        self.at[i] + (self.at[i + 1] - self.at[i]) * (p - i as f32)
    }
}

/// `x.log2()` for normal positive x, to within 0.0003: the exponent, plus
/// a polynomial in the mantissa.
#[inline]
#[allow(clippy::cast_possible_wrap)]
#[allow(clippy::cast_precision_loss)]
pub(crate) fn log2_approx(x: f32) -> f32 {
    let bits = x.to_bits();
    let exponent = (bits >> 23) as i32 - 127;
    // Mantissa as m in [1, 2); log2(m) = (m - 1) · p(m), exact at both ends.
    let m = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000);
    let t = m - 1.0;
    let p = LOG2_C[0] + t * (LOG2_C[1] + t * (LOG2_C[2] + t * (LOG2_C[3] + t * LOG2_C[4])));
    exponent as f32 + t * p
}
const LOG2_C: [f32; 5] = [1.442616, -0.717064, 0.442274, -0.227713, 0.059887];

/// A zeroed `w` × `h` grid, one allocation per row: a 16 KB block every
/// frame fails on a fragmented small heap long before memory runs out.
pub(crate) fn grid(w: usize, h: usize) -> Vec<Vec<f32>> {
    vec![vec![0.0; w]; h]
}

/// Pixels on their way to the canvas, sent [`Batch::SIZE`] at a time. A
/// full-frame `Vec<Pixel>` is 48 KB, more than an ESP32 without PSRAM has
/// left next to Wi-Fi. Order is kept, so later pixels still win.
pub(crate) struct Batch<'a, D: DrawTarget<Color = Rgb888>> {
    canvas: &'a mut D,
    px: Vec<Pixel<Rgb888>>,
    /// First drawing error, reported by [`Batch::finish`].
    result: Result<(), D::Error>,
}

impl<'a, D: DrawTarget<Color = Rgb888>> Batch<'a, D> {
    const SIZE: usize = 128;

    pub(crate) fn new(canvas: &'a mut D) -> Self {
        Self { canvas, px: Vec::with_capacity(Self::SIZE), result: Ok(()) }
    }

    #[inline]
    pub(crate) fn push(&mut self, pixel: Pixel<Rgb888>) {
        self.px.push(pixel);
        if self.px.len() == Self::SIZE {
            self.send();
        }
    }

    fn send(&mut self) {
        if self.result.is_ok() {
            self.result = self.canvas.draw_iter(self.px.drain(..));
        } else {
            self.px.clear();
        }
    }

    pub(crate) fn finish(mut self) -> Result<(), D::Error> {
        self.send();
        self.result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floori_cast_form_matches_floor() {
        for i in -4000..4000 {
            for v in [i as f32 / 16.0 + 0.001 * (i % 7) as f32, i as f32 * 1000.3, i as f32] {
                assert_eq!(floori_add(v), v.floor() as i32, "{v}");
                assert_eq!(floori(v), v.floor() as i32, "{v}");
            }
        }
    }

    #[test]
    fn approximations_are_close() {
        for e in [0.55, 0.85] {
            let table = PowTable::new(e);
            for i in 0..=10_000 {
                let x = i as f32 / 10_000.0;
                assert!((table.at(x) - x.powf(e)).abs() < 0.5 / 255.0, "{x}^{e}");
            }
        }
        for i in 1..20_000 {
            let x = i as f32 * 0.02;
            assert!((log2_approx(x) - x.log2()).abs() < 3e-4, "log2 {x}");
        }
    }

    #[test]
    fn sin_lut_is_sane() {
        assert_eq!(sin8(0), 0);
        assert_eq!(sin8(64), 1024);
        assert_eq!(sin8(128), 0);
        assert_eq!(sin8(192), -1024);
        assert_eq!(cos8(0), 1024);
        // Interpolated variant agrees at LUT nodes.
        assert_eq!(sin16(64 << 8), 1024);
    }

    #[test]
    fn fold_step_stays_in_range_far_out() {
        for step in [0usize, 1, 1 << 24, (1 << 40) + 7, usize::MAX / 3] {
            assert!(fold_step(step, 1.7, 4096) < 4096);
        }
    }

    #[test]
    fn local_time_sanitizes() {
        let t = LocalTime { hour: 99, minute: 99, second: 99, millis: 9999 }.sanitized();
        assert_eq!((t.hour, t.minute, t.second, t.millis), (23, 59, 59, 999));
    }
}
