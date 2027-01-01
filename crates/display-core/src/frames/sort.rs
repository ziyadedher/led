//! Sorting show — 64 values get shuffled and then sorted, one
//! comparison at a time, by a rotating cast of algorithms (bubble,
//! quick, insertion, heap, shell, merge, selection, radix, cocktail,
//! comb). Compares flash white, writes flash red; a green sweep
//! verifies the result before the next shuffle. Three looks: classic
//! bars, a scatter of dots, or a color wheel that resolves into a
//! perfect spectrum.
//!
//! Each run is recorded up front: the algorithm executes on a copy
//! and logs its compare/swap/write operations (a few KB at most),
//! then the sim plays the log back at a rate that fits the whole
//! sort into ~14 s — so quadratic sorts blur and n·log n sorts are
//! deliberate. State lives in the `SimHost`; shuffles are integer
//! hashes of (seed, run), so the driver and WASM preview agree.

use std::sync::OnceLock;

use embedded_graphics::{
    mono_font::{ascii::FONT_4X6, MonoTextStyleBuilder},
    pixelcolor::Rgb888,
    prelude::*,
    primitives::{PrimitiveStyle, Rectangle},
    text::Text,
};
use serde::{Deserialize, Serialize};

use crate::frames::kit::{cos8, finite_clamp, hash3, hue, lerp, mix, scale, sin8, Frame, C3};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum SortAlgorithm {
    /// Rotate through every algorithm, one per run.
    #[default]
    Cycle,
    Bubble,
    Cocktail,
    Insertion,
    Selection,
    Shell,
    Comb,
    Quick,
    Heap,
    Merge,
    Radix,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum SortStyle {
    #[default]
    Bars,
    Dots,
    Wheel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum SortPalette {
    #[default]
    Rainbow,
    Ember,
    Ice,
}

fn d_speed() -> f32 { 1.0 }
fn d_true() -> bool { true }

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SortConfig {
    #[serde(default)]
    pub algorithm: SortAlgorithm,
    #[serde(default)]
    pub style: SortStyle,
    #[serde(default)]
    pub palette: SortPalette,
    /// Playback tempo. Clamped [0.25, 4].
    #[serde(default = "d_speed")]
    pub speed: f32,
    /// Show the algorithm's name as each run starts.
    #[serde(default = "d_true")]
    pub labels: bool,
}

impl Default for SortConfig {
    fn default() -> Self {
        Self {
            algorithm: SortAlgorithm::Cycle,
            style: SortStyle::Bars,
            palette: SortPalette::Rainbow,
            speed: d_speed(),
            labels: true,
        }
    }
}

const N: usize = 64;
const CYCLE: [SortAlgorithm; 10] = [
    SortAlgorithm::Bubble,
    SortAlgorithm::Quick,
    SortAlgorithm::Insertion,
    SortAlgorithm::Heap,
    SortAlgorithm::Shell,
    SortAlgorithm::Merge,
    SortAlgorithm::Selection,
    SortAlgorithm::Radix,
    SortAlgorithm::Cocktail,
    SortAlgorithm::Comb,
];

fn name(a: SortAlgorithm) -> &'static str {
    match a {
        SortAlgorithm::Cycle => "",
        SortAlgorithm::Bubble => "BUBBLE",
        SortAlgorithm::Cocktail => "COCKTAIL",
        SortAlgorithm::Insertion => "INSERTION",
        SortAlgorithm::Selection => "SELECTION",
        SortAlgorithm::Shell => "SHELL",
        SortAlgorithm::Comb => "COMB",
        SortAlgorithm::Quick => "QUICK",
        SortAlgorithm::Heap => "HEAP",
        SortAlgorithm::Merge => "MERGE",
        SortAlgorithm::Radix => "RADIX",
    }
}

/* ─── op log ───────────────────────────────────────────────────── */

const OP_CMP: u16 = 0;
const OP_SWAP: u16 = 1;
const OP_SET: u16 = 2;

/// One logged operation in 16 bits (kind 2, b 7, a 7): indices are below
/// [`N`] and values at most `N`, and a full log is thousands long.
#[allow(clippy::cast_possible_truncation)]
fn op(kind: u16, a: usize, b: usize) -> u16 {
    kind << 14 | (b as u16 & 0x7f) << 7 | (a as u16 & 0x7f)
}

/// `(kind, a, b)` of a logged operation.
fn decode(op: u16) -> (u16, usize, usize) {
    (op >> 14, usize::from(op & 0x7f), usize::from(op >> 7 & 0x7f))
}

/// Runs an algorithm on a scratch copy, logging every operation.
struct Rec {
    a: [u8; N],
    ops: Vec<u16>,
}

impl Rec {
    fn lt(&mut self, i: usize, j: usize) -> bool {
        self.ops.push(op(OP_CMP, i, j));
        self.a[i] < self.a[j]
    }
    fn gt(&mut self, i: usize, j: usize) -> bool {
        self.ops.push(op(OP_CMP, i, j));
        self.a[i] > self.a[j]
    }
    fn swap(&mut self, i: usize, j: usize) {
        if i != j {
            self.ops.push(op(OP_SWAP, i, j));
            self.a.swap(i, j);
        }
    }
    fn set(&mut self, i: usize, v: u8) {
        self.ops.push(op(OP_SET, i, usize::from(v)));
        self.a[i] = v;
    }

    fn run(&mut self, alg: SortAlgorithm) {
        match alg {
            SortAlgorithm::Bubble | SortAlgorithm::Cycle => {
                for i in 0..N {
                    let mut swapped = false;
                    for j in 0..N - 1 - i {
                        if self.gt(j, j + 1) {
                            self.swap(j, j + 1);
                            swapped = true;
                        }
                    }
                    if !swapped {
                        break;
                    }
                }
            }
            SortAlgorithm::Cocktail => {
                let (mut lo, mut hi) = (0, N - 1);
                while lo < hi {
                    for j in lo..hi {
                        if self.gt(j, j + 1) {
                            self.swap(j, j + 1);
                        }
                    }
                    hi -= 1;
                    for j in (lo..hi).rev() {
                        if self.gt(j, j + 1) {
                            self.swap(j, j + 1);
                        }
                    }
                    lo += 1;
                }
            }
            SortAlgorithm::Insertion => {
                for i in 1..N {
                    let mut j = i;
                    while j > 0 && self.gt(j - 1, j) {
                        self.swap(j - 1, j);
                        j -= 1;
                    }
                }
            }
            SortAlgorithm::Selection => {
                for i in 0..N {
                    let mut m = i;
                    for j in i + 1..N {
                        if self.lt(j, m) {
                            m = j;
                        }
                    }
                    self.swap(i, m);
                }
            }
            SortAlgorithm::Shell => {
                for gap in [23, 10, 4, 1] {
                    for i in gap..N {
                        let mut j = i;
                        while j >= gap && self.gt(j - gap, j) {
                            self.swap(j - gap, j);
                            j -= gap;
                        }
                    }
                }
            }
            SortAlgorithm::Comb => {
                let mut gap = N;
                let mut sorted = false;
                while !sorted {
                    gap = (gap * 10 / 13).max(1);
                    sorted = gap == 1;
                    for i in 0..N - gap {
                        if self.gt(i, i + gap) {
                            self.swap(i, i + gap);
                            sorted = false;
                        }
                    }
                }
            }
            SortAlgorithm::Quick => {
                let mut stack = vec![(0usize, N - 1)];
                while let Some((lo, hi)) = stack.pop() {
                    if lo >= hi {
                        continue;
                    }
                    // Lomuto with a median-ish (middle) pivot.
                    self.swap((lo + hi) / 2, hi);
                    let mut p = lo;
                    for j in lo..hi {
                        if self.lt(j, hi) {
                            self.swap(p, j);
                            p += 1;
                        }
                    }
                    self.swap(p, hi);
                    if p > 0 {
                        stack.push((lo, p - 1));
                    }
                    stack.push((p + 1, hi));
                }
            }
            SortAlgorithm::Heap => {
                let sift = |r: &mut Rec, mut root: usize, end: usize| loop {
                    let child = 2 * root + 1;
                    if child > end {
                        break;
                    }
                    let mut c = child;
                    if child < end && r.lt(child, child + 1) {
                        c = child + 1;
                    }
                    if r.lt(root, c) {
                        r.swap(root, c);
                        root = c;
                    } else {
                        break;
                    }
                };
                for start in (0..N / 2).rev() {
                    sift(self, start, N - 1);
                }
                for end in (1..N).rev() {
                    self.swap(0, end);
                    sift(self, 0, end - 1);
                }
            }
            SortAlgorithm::Merge => {
                let mut width = 1;
                while width < N {
                    let mut lo = 0;
                    while lo < N {
                        let mid = (lo + width).min(N);
                        let hi = (lo + 2 * width).min(N);
                        let (mut i, mut j) = (lo, mid);
                        let mut merged = Vec::with_capacity(hi - lo);
                        while i < mid && j < hi {
                            if self.gt(i, j) {
                                merged.push(self.a[j]);
                                j += 1;
                            } else {
                                merged.push(self.a[i]);
                                i += 1;
                            }
                        }
                        merged.extend_from_slice(&self.a[i..mid]);
                        merged.extend_from_slice(&self.a[j..hi]);
                        for (k, v) in merged.into_iter().enumerate() {
                            if self.a[lo + k] != v {
                                self.set(lo + k, v);
                            }
                        }
                        lo += 2 * width;
                    }
                    width *= 2;
                }
            }
            SortAlgorithm::Radix => {
                // LSD, base 8: two passes over values 1..=64.
                for shift in [0u32, 3] {
                    let key = |v: u8| ((u32::from(v) - 1) >> shift) & 7;
                    let mut buckets: [Vec<u8>; 8] = Default::default();
                    for i in 0..N {
                        // Reading a value counts as a "look" (compare
                        // flash) so the distribution pass is visible.
                        self.ops.push(op(OP_CMP, i, i));
                        buckets[key(self.a[i]) as usize].push(self.a[i]);
                    }
                    let mut k = 0;
                    for b in &buckets {
                        for &v in b {
                            self.set(k, v);
                            k += 1;
                        }
                    }
                }
            }
        }
    }
}

/* ─── sim ──────────────────────────────────────────────────────── */

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Shuffle,
    Sort,
    Verify,
    Hold,
}

/// Target run length at speed 1, in steps.
const SORT_STEPS: u32 = 14 * 60;
const SHUFFLE_STEPS: u32 = 60;
const VERIFY_STEPS: u32 = 64;
const HOLD_STEPS: u32 = 90;

pub struct State {
    algorithm: SortAlgorithm,
    seed: u32,
    run: u32,
    current: SortAlgorithm,
    phase: Phase,
    phase_steps: u32,
    values: [u8; N],
    ops: Vec<u16>,
    pos: usize,
    /// Q8 ops per step for the current playback.
    rate_q8: u32,
    acc: u32,
    /// Most recent op, for highlights.
    last: Option<u16>,
}

impl State {
    #[must_use]
    pub fn new(cfg: &SortConfig, seed: u32) -> Self {
        #[allow(clippy::cast_possible_truncation)]
        let values = core::array::from_fn(|i| i as u8 + 1);
        let mut s = Self {
            algorithm: cfg.algorithm,
            seed: mix(seed),
            run: 0,
            current: SortAlgorithm::Bubble,
            phase: Phase::Verify,
            phase_steps: 0,
            values,
            ops: Vec::new(),
            pos: 0,
            rate_q8: 256,
            acc: 0,
            last: None,
        };
        s.start_shuffle();
        s
    }

    #[must_use]
    pub fn compatible(&self, cfg: &SortConfig) -> bool {
        self.algorithm == cfg.algorithm
    }

    fn start_shuffle(&mut self) {
        // Fisher–Yates, recorded as swaps so the shuffle animates.
        let mut rec = Rec { a: self.values, ops: Vec::with_capacity(N) };
        for i in (1..N).rev() {
            let j = (hash3(self.seed, self.run, i as u32) as usize) % (i + 1);
            rec.swap(i, j);
        }
        self.load(rec.ops, SHUFFLE_STEPS);
        self.phase = Phase::Shuffle;
    }

    fn start_sort(&mut self) {
        self.current = match self.algorithm {
            SortAlgorithm::Cycle => CYCLE[(self.run.wrapping_add(self.seed % 10) % 10) as usize],
            a => a,
        };
        let mut rec = Rec { a: self.values, ops: Vec::with_capacity(4096) };
        rec.run(self.current);
        self.load(rec.ops, SORT_STEPS);
        self.phase = Phase::Sort;
    }

    #[allow(clippy::cast_possible_truncation)]
    fn load(&mut self, ops: Vec<u16>, steps: u32) {
        self.rate_q8 = ((ops.len() as u32 * 256) / steps).clamp(48, 64 * 256);
        self.ops = ops;
        self.pos = 0;
        self.acc = 0;
        self.phase_steps = 0;
        self.last = None;
    }

    pub fn advance(&mut self, cfg: &SortConfig, elapsed: usize) {
        let speed = finite_clamp(cfg.speed, 0.25, 4.0, d_speed());
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let speed_q8 = (speed * 256.0) as u32;
        for _ in 0..elapsed {
            self.tick(speed_q8);
        }
    }

    fn tick(&mut self, speed_q8: u32) {
        self.phase_steps += 1;
        match self.phase {
            Phase::Shuffle | Phase::Sort => {
                self.acc += self.rate_q8 * speed_q8 / 256;
                while self.acc >= 256 && self.pos < self.ops.len() {
                    self.acc -= 256;
                    self.apply(self.ops[self.pos]);
                    self.pos += 1;
                }
                if self.pos >= self.ops.len() {
                    if self.phase == Phase::Shuffle {
                        self.start_sort();
                    } else {
                        self.phase = Phase::Verify;
                        self.phase_steps = 0;
                        self.last = None;
                    }
                }
            }
            Phase::Verify => {
                if self.phase_steps >= VERIFY_STEPS {
                    self.phase = Phase::Hold;
                    self.phase_steps = 0;
                }
            }
            Phase::Hold => {
                if self.phase_steps * speed_q8 / 256 >= HOLD_STEPS {
                    self.run = self.run.wrapping_add(1);
                    self.start_shuffle();
                }
            }
        }
    }

    fn apply(&mut self, o: u16) {
        let (kind, a, b) = decode(o);
        match kind {
            OP_SWAP => self.values.swap(a, b),
            OP_SET => {
                #[allow(clippy::cast_possible_truncation)]
                let v = b as u8;
                self.values[a] = v;
            }
            _ => {}
        }
        self.last = Some(o);
    }
}

/* ─── render ───────────────────────────────────────────────────── */

fn ramp(p: SortPalette, v: u8) -> C3 {
    let t = (u32::from(v).saturating_sub(1)) * 255 / 63;
    match p {
        SortPalette::Rainbow => hue(t * 216 / 255),
        SortPalette::Ember => {
            if t < 128 {
                lerp([90, 0, 20], [255, 90, 10], t * 2)
            } else {
                lerp([255, 90, 10], [255, 235, 140], (t - 128) * 2)
            }
        }
        SortPalette::Ice => {
            if t < 128 {
                lerp([20, 20, 120], [30, 170, 255], t * 2)
            } else {
                lerp([30, 170, 255], [230, 255, 255], (t - 128) * 2)
            }
        }
    }
}

/// Per-pixel wheel sector (0..64, or 255 outside the ring) and radius,
/// computed once with integer dot products against the sin LUT —
/// no libm atan2, so it's bit-identical everywhere.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn wheel_lut() -> &'static [(u8, u8)] {
    // A `Vec`, so the 8 KB is only taken once the style is used.
    static LUT: OnceLock<Vec<(u8, u8)>> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut out = vec![(255u8, 0u8); N * N];
        for y in 0..64i32 {
            for x in 0..64i32 {
                let (dx, dy) = (2 * x - 63, 2 * y - 63); // half-pixel centered, ×2
                let r2 = dx * dx + dy * dy;
                if !(14 * 14..=62 * 62).contains(&r2) {
                    continue;
                }
                // Nearest of 256 LUT directions by integer dot
                // product; sector 0 starts at 12 o'clock, clockwise
                // (screen y points down, so +angle is clockwise).
                let best = (0..256u32)
                    .max_by_key(|&a| cos8(a) * dx + sin8(a) * dy)
                    .unwrap_or(0);
                let sector = (best.wrapping_sub(192) & 0xff) as u8 / 4;
                let r = (r2 as u32 * 255 / (62 * 62)) as u8;
                out[(y * 64 + x) as usize] = (sector, r);
            }
        }
        out
    })
}

#[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
pub fn render<D>(state: &State, cfg: &SortConfig, canvas: &mut D) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    let s = state;
    let mut mark = [0u8; N]; // 1 = compared, 2 = written
    if let Some(o) = s.last {
        let (kind, a, b) = decode(o);
        match kind {
            OP_CMP => {
                mark[a] = 1;
                mark[b.min(N - 1)] = 1;
            }
            OP_SWAP => {
                mark[a] = 2;
                mark[b] = 2;
            }
            _ => mark[a] = 2,
        }
    }
    let verified = match s.phase {
        Phase::Verify => s.phase_steps as usize * N / VERIFY_STEPS as usize,
        Phase::Hold => N,
        _ => 0,
    };
    let color = |i: usize| -> C3 {
        let base = ramp(cfg.palette, s.values[i]);
        match mark[i] {
            1 => [255, 255, 255],
            2 => [255, 40, 40],
            _ if i < verified => {
                if s.phase == Phase::Verify && i + 1 == verified { [255, 255, 255] } else { lerp(base, [60, 255, 90], 72) }
            }
            _ => base,
        }
    };

    let mut f = Frame::new();
    match cfg.style {
        SortStyle::Bars => {
            for i in 0..N {
                let h = i32::from(s.values[i]);
                let c = color(i);
                for y in 64 - h..64 {
                    // Slight vertical shading toward the base.
                    let shade = 170 + (y - (64 - h)) as u32 * 86 / h.max(1) as u32;
                    f.set(i as i32, y, scale(c, 256 - shade / 4 + 40));
                }
            }
        }
        SortStyle::Dots => {
            #[allow(clippy::needless_range_loop)]
            for i in 0..N {
                let y = 64 - i32::from(s.values[i]);
                let c = color(i);
                f.set(i as i32, y, c);
                // Faint stem helps read the order.
                for yy in y + 1..64 {
                    f.set(i as i32, yy, scale(c, 22));
                }
                if mark[i] != 0 {
                    f.set(i as i32, y - 1, scale(c, 120));
                    f.set(i as i32, y + 1, scale(c, 120));
                }
            }
        }
        SortStyle::Wheel => {
            let lut = wheel_lut();
            for (p, &(sector, r)) in lut.iter().enumerate() {
                if sector == 255 {
                    continue;
                }
                let i = usize::from(sector);
                // Disparity: values far from home are drawn nearer the
                // hub, so the wheel blooms outward as it sorts.
                let home = (i as i32 - i32::from(s.values[i]) + 1).unsigned_abs();
                let reach = 255 - (home.min(32) * 7) as u8;
                if r > reach {
                    continue;
                }
                f.px[p] = color(i);
            }
        }
    }
    f.flush_lit(canvas)?;

    if cfg.labels && s.phase == Phase::Sort && s.phase_steps < 150 {
        let label = name(s.current);
        let w = label.len() as i32 * 4 + 2;
        Rectangle::new(Point::new(0, 0), Size::new(w as u32, 8))
            .into_styled(PrimitiveStyle::with_fill(Rgb888::BLACK))
            .draw(canvas)?;
        let style = MonoTextStyleBuilder::new().font(&FONT_4X6).text_color(Rgb888::new(230, 230, 235)).build();
        Text::new(label, Point::new(1, 6), style).draw(canvas)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_algorithm_sorts() {
        for alg in CYCLE {
            let mut a = [0u8; N];
            for (i, v) in a.iter_mut().enumerate() {
                #[allow(clippy::cast_possible_truncation)]
                let x = ((i * 37 + 11) % N) as u8 + 1;
                *v = x;
            }
            let mut rec = Rec { a, ops: Vec::new() };
            rec.run(alg);
            let mut want = a;
            want.sort_unstable();
            assert_eq!(rec.a, want, "{alg:?} failed to sort");
            // Replaying the log on the original reproduces the result.
            let mut replay = a;
            for &o in &rec.ops {
                let (kind, i, j) = decode(o);
                match kind {
                    OP_SWAP => replay.swap(i, j),
                    #[allow(clippy::cast_possible_truncation)]
                    OP_SET => replay[i] = j as u8,
                    _ => {}
                }
            }
            assert_eq!(replay, want, "{alg:?} log does not replay");
        }
    }

    #[test]
    fn wheel_lut_covers_every_sector() {
        let mut seen = [false; N];
        for &(s, _) in wheel_lut().iter() {
            if s != 255 {
                seen[usize::from(s)] = true;
            }
        }
        assert!(seen.iter().all(|&b| b), "some wheel sectors are empty");
    }
}
