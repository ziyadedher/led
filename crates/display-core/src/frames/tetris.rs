//! Tetris clock — at each minute change the digits that changed
//! shake loose and fall away, then tetrominoes drop in one by one
//! (rotating and sliding into place on the way down) and lock to
//! build the new HH:MM. On the hour the whole board line-clears and
//! rebuilds. Between minutes the board sits still under a slow glint.
//!
//! Stateless: the frame is a pure function of (config, injected local
//! time incl. millis, step). The drop sequence runs off the wall
//! clock (`now.second`/`now.millis`), so a paused panel (frozen
//! `now`) freezes mid-drop, and a panel switched on mid-minute shows
//! the settled board immediately.
//!
//! Digit decomposition: each digit is a hand-drawn 4×6 cell glyph;
//! the tetromino tiling and a gravity-valid drop order (every piece
//! falls straight down its columns past nothing already locked) are
//! found once by a tiny backtracking search, cached in a `OnceLock`.

use std::sync::OnceLock;

use embedded_graphics::{pixelcolor::Rgb888, prelude::*};
use serde::{Deserialize, Serialize};

use crate::frames::clock::ClockFormat;
use crate::frames::kit::{self, finite_clamp, hash2, lerp, scale, Frame, LocalTime, C3};
use crate::frames::text::Rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
pub enum TetrisPalette {
    /// The familiar seven tetromino colors.
    #[default]
    Classic,
    /// Hot pinks, cyans and limes.
    Neon,
    /// Soft candy tones.
    Pastel,
    /// Every piece in `color`, shaded per piece kind.
    Mono,
}

fn d_color() -> Rgb { Rgb { r: 0xff, g: 0x8a, b: 0x2c } }
fn d_cell() -> u8 { 3 }
fn d_speed() -> f32 { 1.0 }

/// Persisted shape (panels.mode_config) — everything but `now`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TetrisSceneConfig {
    #[serde(default)]
    pub palette: TetrisPalette,
    /// Piece color for the Mono palette.
    #[serde(default = "d_color")]
    pub color: Rgb,
    /// Cell size in pixels. Clamped [2, 3] (3 fills the panel width).
    #[serde(default = "d_cell")]
    pub cell: u8,
    #[serde(default)]
    pub format: ClockFormat,
    /// Drop-sequence tempo. Clamped [0.25, 4].
    #[serde(default = "d_speed")]
    pub speed: f32,
    /// Thin progress bar under the digits that fills across the minute.
    #[serde(default)]
    pub seconds_bar: bool,
    /// IANA timezone; `None` = the Pi's local time. Driver-only (the
    /// dash preview samples browser time).
    #[serde(default)]
    pub timezone: Option<String>,
}

impl Default for TetrisSceneConfig {
    fn default() -> Self {
        Self {
            palette: TetrisPalette::Classic,
            color: d_color(),
            cell: d_cell(),
            format: ClockFormat::H24,
            speed: d_speed(),
            seconds_bar: false,
            timezone: None,
        }
    }
}

impl TetrisSceneConfig {
    #[must_use]
    pub fn into_frame(self, now: LocalTime) -> TetrisScene {
        TetrisScene {
            palette: self.palette,
            color: self.color,
            cell: self.cell,
            format: self.format,
            speed: self.speed,
            seconds_bar: self.seconds_bar,
            now,
        }
    }
}

/// Per-frame render payload — config + injected local time.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TetrisScene {
    #[serde(default)]
    pub palette: TetrisPalette,
    #[serde(default = "d_color")]
    pub color: Rgb,
    #[serde(default = "d_cell")]
    pub cell: u8,
    #[serde(default)]
    pub format: ClockFormat,
    #[serde(default = "d_speed")]
    pub speed: f32,
    #[serde(default)]
    pub seconds_bar: bool,
    #[serde(default)]
    pub now: LocalTime,
}

impl Default for TetrisScene {
    fn default() -> Self {
        TetrisSceneConfig::default().into_frame(LocalTime::default())
    }
}

/* ─── glyphs + tetrominoes ─────────────────────────────────────── */

const GW: usize = 4;
const GH: usize = 6;

/// 4×6 digit glyphs. Every glyph's cell count is a multiple of four
/// and 4-connected so it tiles exactly with tetrominoes.
const GLYPHS: [[&str; GH]; 10] = [
    ["####", "#..#", "#..#", "#..#", "#..#", "####"],
    [".##.", "..#.", "..#.", "..#.", "..#.", "..##"],
    ["####", "#..#", "...#", "####", "#...", "####"],
    ["####", "...#", ".###", ".###", "...#", "####"],
    ["#..#", "#..#", "####", "...#", "...#", "..##"],
    ["####", "#...", "####", "...#", "#..#", "####"],
    ["####", "#...", "#...", "####", "#..#", "####"],
    [".###", "...#", "...#", "...#", "...#", "...#"],
    [".###", "#..#", "####", "#..#", "#..#", ".###"],
    ["####", "#..#", "####", "...#", "...#", "####"],
];

/// Tetromino kinds, in the classic order I O T S Z J L.
const SHAPES: [[(i8, i8); 4]; 7] = [
    [(0, 0), (1, 0), (2, 0), (3, 0)], // I
    [(0, 0), (1, 0), (0, 1), (1, 1)], // O
    [(0, 0), (1, 0), (2, 0), (1, 1)], // T
    [(1, 0), (2, 0), (0, 1), (1, 1)], // S
    [(0, 0), (1, 0), (1, 1), (2, 1)], // Z
    [(0, 0), (0, 1), (1, 1), (2, 1)], // J
    [(2, 0), (0, 1), (1, 1), (2, 1)], // L
];

/// Cells of `kind` after `rot` clockwise quarter turns, normalized so
/// the bounding box starts at (0, 0) and sorted row-major.
fn shape(kind: u8, rot: u8) -> [(i8, i8); 4] {
    let mut s = SHAPES[usize::from(kind) % 7];
    for _ in 0..(rot % 4) {
        for c in &mut s {
            *c = (-c.1, c.0);
        }
        let mx = s.iter().map(|c| c.0).min().unwrap_or(0);
        let my = s.iter().map(|c| c.1).min().unwrap_or(0);
        for c in &mut s {
            c.0 -= mx;
            c.1 -= my;
        }
    }
    s.sort_by_key(|c| (c.1, c.0));
    s
}

/// One drop: piece kind/orientation and the top-left of its
/// normalized bounding box in glyph cell coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Drop {
    pub kind: u8,
    pub rot: u8,
    pub x: i8,
    pub y: i8,
}

impl Drop {
    fn cells(self) -> [(i8, i8); 4] {
        let mut s = shape(self.kind, self.rot);
        for c in &mut s {
            c.0 += self.x;
            c.1 += self.y;
        }
        s
    }
}

fn glyph_mask(d: usize) -> [bool; GW * GH] {
    let mut m = [false; GW * GH];
    for (y, row) in GLYPHS[d].iter().enumerate() {
        for (x, ch) in row.bytes().enumerate() {
            m[y * GW + x] = ch == b'#';
        }
    }
    m
}

/// Backtracking exact cover of the glyph by tetrominoes; on each
/// complete tiling, accept it only if a gravity-valid order exists.
#[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_sign_loss)]
fn tile(need: &[bool; GW * GH], covered: &mut [bool; GW * GH], placed: &mut Vec<Drop>, order: &[u8; 7]) -> Option<Vec<Drop>> {
    let Some(first) = (0..GW * GH).find(|&i| need[i] && !covered[i]) else {
        return drop_order(placed);
    };
    let (fx, fy) = ((first % GW) as i8, (first / GW) as i8);
    for &kind in order {
        for rot in 0..4u8 {
            let s = shape(kind, rot);
            // The shape's row-major first cell must land on `first`.
            let (ax, ay) = (fx - s[0].0, fy - s[0].1);
            let fits = s.iter().all(|&(cx, cy)| {
                let (x, y) = (ax + cx, ay + cy);
                (0..GW as i8).contains(&x) && (0..GH as i8).contains(&y) && {
                    let i = y as usize * GW + x as usize;
                    need[i] && !covered[i]
                }
            });
            if !fits {
                continue;
            }
            let d = Drop { kind, rot, x: ax, y: ay };
            for (x, y) in d.cells() {
                covered[y as usize * GW + x as usize] = true;
            }
            placed.push(d);
            if let Some(done) = tile(need, covered, placed, order) {
                return Some(done);
            }
            placed.pop();
            for (x, y) in d.cells() {
                covered[y as usize * GW + x as usize] = false;
            }
        }
    }
    None
}

/// Order pieces so each falls past nothing already locked: whenever
/// two pieces share a column, the lower one drops first. Ties go to
/// the lowest-reaching, then leftmost piece, so boards build
/// bottom-up. `None` if the constraint graph has a cycle.
fn drop_order(pieces: &[Drop]) -> Option<Vec<Drop>> {
    let n = pieces.len();
    let cells: Vec<[(i8, i8); 4]> = pieces.iter().map(|p| p.cells()).collect();
    // before[a][b]: a must drop before b.
    let mut before = vec![vec![false; n]; n];
    for a in 0..n {
        for b in 0..n {
            if a != b {
                before[a][b] = cells[a]
                    .iter()
                    .any(|&(xa, ya)| cells[b].iter().any(|&(xb, yb)| xa == xb && ya > yb));
            }
        }
    }
    let mut done = vec![false; n];
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let next = (0..n)
            .filter(|&b| !done[b] && (0..n).all(|a| done[a] || !before[a][b]))
            .max_by_key(|&b| {
                let bottom = cells[b].iter().map(|c| c.1).max().unwrap_or(0);
                let left = cells[b].iter().map(|c| c.0).min().unwrap_or(0);
                (bottom, -left)
            })?;
        done[next] = true;
        out.push(pieces[next]);
    }
    Some(out)
}

/// Drop sequences for digits 0–9, solved once.
pub(crate) fn digit_drops() -> &'static [Vec<Drop>; 10] {
    static DROPS: OnceLock<[Vec<Drop>; 10]> = OnceLock::new();
    DROPS.get_or_init(|| {
        core::array::from_fn(|d| {
            let need = glyph_mask(d);
            // Rotate the kind preference per digit so the boards mix
            // piece shapes instead of solving everything with I bars.
            let base = [2u8, 6, 5, 3, 4, 1, 0];
            let mut order = base;
            order.rotate_left(d % 5);
            let mut covered = [false; GW * GH];
            tile(&need, &mut covered, &mut Vec::new(), &order).unwrap_or_default()
        })
    })
}

/* ─── palette ──────────────────────────────────────────────────── */

fn piece_color(p: TetrisPalette, mono: Rgb, kind: u8) -> C3 {
    let k = usize::from(kind) % 7;
    match p {
        TetrisPalette::Classic => [
            [0x22, 0xd8, 0xf0], // I cyan
            [0xf5, 0xd0, 0x1e], // O yellow
            [0xa8, 0x3c, 0xf0], // T purple
            [0x3c, 0xdc, 0x3c], // S green
            [0xf0, 0x32, 0x32], // Z red
            [0x2e, 0x5c, 0xff], // J blue
            [0xff, 0x8a, 0x1e], // L orange
        ][k],
        TetrisPalette::Neon => [
            [0x00, 0xff, 0xe0],
            [0xff, 0xf0, 0x40],
            [0xff, 0x2e, 0xc8],
            [0x9c, 0xff, 0x2e],
            [0xff, 0x40, 0x70],
            [0x5a, 0x6e, 0xff],
            [0xff, 0x9a, 0x00],
        ][k],
        TetrisPalette::Pastel => [
            [0x9e, 0xe6, 0xf0],
            [0xf6, 0xe7, 0x9a],
            [0xcf, 0xa8, 0xf0],
            [0xa8, 0xe8, 0xa8],
            [0xf2, 0xa0, 0xa8],
            [0xa0, 0xb4, 0xf6],
            [0xf8, 0xc4, 0x96],
        ][k],
        TetrisPalette::Mono => {
            // Gentle per-kind value variation so piece seams read.
            const SHADE: [u32; 7] = [256, 220, 240, 200, 232, 212, 248];
            scale(kit::rgb(mono), SHADE[k])
        }
    }
}

/* ─── render ───────────────────────────────────────────────────── */

const MS_OUT: i64 = 600; // old digit falls away / line-clear blink
const MS_DIGIT_STAGGER: i64 = 160; // per digit position
const MS_PIECE_GAP: i64 = 380; // between consecutive pieces of a digit
const CELLS_PER_SEC: i64 = 26; // fall rate at speed 1
const MS_LOCK_FLASH: i64 = 140;

struct Layout {
    /// Left x of each digit slot (cells → px).
    dx: [i32; 4],
    colon_x: i32,
    y0: i32,
    /// Spawn height in cells above the digit top.
    spawn: i32,
}

impl Layout {
    fn new(c: i32, bar: bool) -> Self {
        let total = 21 * c;
        let x0 = (64 - total) / 2;
        let mut y0 = (64 - 6 * c) / 2;
        if bar {
            y0 -= 2;
        }
        Self {
            dx: [x0, x0 + 5 * c, x0 + 12 * c, x0 + 17 * c],
            colon_x: x0 + 10 * c,
            y0,
            spawn: (y0 + c - 1) / c + 4,
        }
    }
}

fn digits(format: ClockFormat, minute_of_day: u32) -> [Option<u8>; 4] {
    #[allow(clippy::cast_possible_truncation)]
    let (h, m) = ((minute_of_day / 60) as u8, (minute_of_day % 60) as u8);
    let hh = match format {
        ClockFormat::H24 => h,
        ClockFormat::H12 => match h {
            0 => 12,
            1..=12 => h,
            _ => h - 12,
        },
    };
    let lead = if format == ClockFormat::H12 && hh < 10 { None } else { Some(hh / 10) };
    [lead, Some(hh % 10), Some(m / 10), Some(m % 10)]
}

/// Paint one tetromino cell with a bevel: lit top-left edge, shaded
/// bottom-right edge.
fn draw_cell(f: &mut Frame, px: i32, py: i32, c: i32, base: C3, boost: u32) {
    let base = if boost > 0 { lerp(base, [255, 255, 255], boost) } else { base };
    let hi = lerp(base, [255, 255, 255], 90);
    let lo = scale(base, 150);
    for dy in 0..c {
        for dx in 0..c {
            // Top-left corner + the lit edge (stopping short of the
            // opposite corners) highlight; the mirror edge shades.
            let col = if dx + dy == 0 || (c > 2 && (dx == 0 || dy == 0) && dx + dy < c - 1) {
                hi
            } else if dx + dy == 2 * (c - 1) || (c > 2 && (dx == c - 1 || dy == c - 1) && dx + dy > c - 1) {
                lo
            } else {
                base
            };
            f.set(px + dx, py + dy, col);
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
pub fn render<D>(scene: &TetrisScene, step: usize, canvas: &mut D) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    let c = i32::from(scene.cell.clamp(2, 3));
    let speed = finite_clamp(scene.speed, 0.25, 4.0, d_speed());
    let speed_q8 = i64::from((speed * 256.0) as i32).max(1);
    let lay = Layout::new(c, scene.seconds_bar);
    let now = scene.now.sanitized();
    let cur_min = u32::from(now.hour) * 60 + u32::from(now.minute);
    let prev_min = (cur_min + 1439) % 1440;
    let cur = digits(scene.format, cur_min);
    let prev = digits(scene.format, prev_min);
    let line_clear = now.minute == 0;
    // Wall ms since the minute rolled, scaled by tempo.
    let t = (i64::from(now.second) * 1000 + i64::from(now.millis)) * speed_q8 / 256;

    // Idle glint: a soft diagonal sweep every ~7 s, step-driven.
    let glint = i64::from(kit::fold_step(step, 1.0, 420)) - 40;

    let mut f = Frame::new();
    let drops = digit_drops();

    for slot in 0..4 {
        let ox = lay.dx[slot];
        let changed = line_clear || cur[slot] != prev[slot];
        let boost_at = |px: i32, py: i32| -> u32 {
            let dist = (i64::from(px + py) - glint).abs();
            if dist < 3 { (3 - dist) as u32 * 28 } else { 0 }
        };

        if !changed {
            if let Some(d) = cur[slot] {
                for p in &drops[usize::from(d)] {
                    let col = piece_color(scene.palette, scene.color, p.kind);
                    for (x, y) in p.cells() {
                        let (px, py) = (ox + i32::from(x) * c, lay.y0 + i32::from(y) * c);
                        draw_cell(&mut f, px, py, c, col, boost_at(px, py));
                    }
                }
            }
            continue;
        }

        // Phase 1: the old digit leaves (fall-away, or line-clear blink).
        if t < MS_OUT {
            if let Some(d) = prev[slot] {
                // Accelerating fall: ~64 px over MS_OUT.
                let dy = if line_clear { 0 } else { (t * t * 64 / (MS_OUT * MS_OUT)) as i32 };
                let blink_white = line_clear && (t / 100) % 2 == 0;
                for p in &drops[usize::from(d)] {
                    let col = if blink_white { [255, 255, 255] } else { piece_color(scene.palette, scene.color, p.kind) };
                    for (x, y) in p.cells() {
                        let (px, py) = (ox + i32::from(x) * c, lay.y0 + i32::from(y) * c + dy);
                        draw_cell(&mut f, px, py, c, col, 0);
                    }
                }
            }
        }

        // Phase 2: the new digit's pieces drop in order.
        let Some(d) = cur[slot] else { continue };
        let start = MS_OUT + slot as i64 * MS_DIGIT_STAGGER;
        for (i, p) in drops[usize::from(d)].iter().enumerate() {
            let t0 = start + i as i64 * MS_PIECE_GAP;
            if t < t0 {
                break; // later pieces start later still
            }
            let travel = ((t - t0) * CELLS_PER_SEC / 1000) as i32;
            let dist = lay.spawn + i32::from(p.y);
            let col = piece_color(scene.palette, scene.color, p.kind);
            let (cells, landed_for) = if travel >= dist {
                let land_ms = t0 + i64::from(dist) * 1000 / CELLS_PER_SEC;
                (p.cells(), t - land_ms)
            } else {
                // In flight: spin + slide resolve while the piece is
                // still wholly above the digit (rows < -4 relative).
                let h = hash2(u32::from(d) * 16 + i as u32, slot as u32);
                let free_rows = (lay.spawn - 4).max(0);
                let spins = (h % 4) as i32;
                let slide0 = (h >> 8) as i32 % 5 - 2;
                let row = travel.min(free_rows);
                let spins_left = (spins - row / 2).max(0);
                let slide_left = if slide0 > 0 {
                    (slide0 - row / 2).max(0)
                } else {
                    (slide0 + row / 2).min(0)
                };
                let (spins_left, slide_left) = if travel >= free_rows { (0, 0) } else { (spins_left, slide_left) };
                let rot = (i32::from(p.rot) - spins_left).rem_euclid(4) as u8;
                let fly = Drop {
                    kind: p.kind,
                    rot,
                    x: p.x + slide_left as i8,
                    y: (travel - lay.spawn) as i8,
                };
                (fly.cells(), -1)
            };
            let flash = if (0..MS_LOCK_FLASH).contains(&landed_for) {
                (180 - landed_for * 180 / MS_LOCK_FLASH) as u32
            } else {
                0
            };
            for (x, y) in cells {
                let (px, py) = (ox + i32::from(x) * c, lay.y0 + i32::from(y) * c);
                draw_cell(&mut f, px, py, c, col, flash.max(if landed_for > MS_LOCK_FLASH { boost_at(px, py) } else { 0 }));
            }
        }
    }

    // Colon: two 2×2 dots, lit for the first half of each second.
    if now.millis < 500 {
        let col = match scene.palette {
            TetrisPalette::Mono => scale(kit::rgb(scene.color), 200),
            _ => [0xd8, 0xd8, 0xe0],
        };
        let cx = lay.colon_x + (c - 2) / 2;
        for y in [lay.y0 + c + c / 2 - 1, lay.y0 + 4 * c + c / 2 - 1] {
            f.fill_rect(cx, y, 2, 2, col);
        }
    }

    if scene.seconds_bar {
        let x0 = lay.dx[0];
        let span = lay.dx[3] + 4 * c - x0;
        let ms = i32::from(now.second) * 1000 + i32::from(now.millis);
        let fill = span * ms / 60_000;
        let y = lay.y0 + 6 * c + 3;
        for x in 0..span {
            let col = if x <= fill { [70, 70, 84] } else { [14, 14, 18] };
            f.set(x0 + x, y, col);
        }
    }

    f.flush_lit(canvas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_digit_tiles_with_a_valid_drop_order() {
        for (d, seq) in digit_drops().iter().enumerate() {
            let need = glyph_mask(d);
            let want = need.iter().filter(|&&b| b).count();
            assert_eq!(want % 4, 0, "digit {d} cell count must be a multiple of 4");
            assert_eq!(seq.len() * 4, want, "digit {d} not fully tiled");
            let mut seen = [false; GW * GH];
            for (i, p) in seq.iter().enumerate() {
                for (x, y) in p.cells() {
                    #[allow(clippy::cast_sign_loss)]
                    let idx = y as usize * GW + x as usize;
                    assert!(need[idx] && !seen[idx], "digit {d} overlap/stray cell");
                    // Gravity: nothing locked above this cell in its column.
                    for q in &seq[..i] {
                        for (qx, qy) in q.cells() {
                            assert!(!(qx == x && qy < y), "digit {d}: piece {i} falls through a locked piece");
                        }
                    }
                    seen[idx] = true;
                }
            }
        }
    }

    #[test]
    fn digits_use_a_mix_of_pieces() {
        let kinds: std::collections::BTreeSet<u8> =
            digit_drops().iter().flatten().map(|p| p.kind).collect();
        assert!(kinds.len() >= 4, "only {kinds:?} used");
    }
}
