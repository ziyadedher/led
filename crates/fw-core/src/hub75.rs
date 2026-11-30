//! HUB75 frame encoding for LCD_CAM (i8080, 16-bit) + circular GDMA.
//!
//! # Signal scheme
//!
//! Every HUB75 signal except CLK is a bit of the 16-bit word LCD_CAM
//! clocks out on each PCLK edge (see [`bits`]); CLK is the write strobe.
//! A frame is a sequence of *row-plane slots*, each [`ROW_WORDS`] words
//! long. During a slot the panel shifts in the next row-plane's colour
//! bits while displaying the previously latched one: OE (active low) is
//! asserted for a *window* inside the slot, the address lines select
//! the row being displayed, and LAT is pulsed on the last word to
//! latch the data just shifted in. OE is blanked for `lead` words at the
//! start of the slot (where the address may change) and `tail` words at
//! the end (around the latch), which prevents ghosting.
//!
//! # Binary-coded modulation
//!
//! Each colour channel is [`PLANES`] (8) bits after gamma. Bit plane `p`
//! must be lit for a time proportional to `2^p`. Repeating every slot
//! `2^p` times is far too slow (a 64x64 1/32 panel would refresh at
//! ~40 Hz), so like ESP32-HUB75-MatrixPanel-DMA we split the planes at a
//! *transition bit* `t`:
//!
//! * planes `p <= t` are shown once, with an OE window of
//!   `full * 2^p / 2^t` words;
//! * planes `p > t` are shown `2^(p-t)` times with the full window.
//!
//! The repeats cost no memory: the DMA descriptor chain simply points at
//! the same row-plane buffer several times ([`Plan::chain`]). Because a
//! slot displays its *predecessor's* data, each buffer's OE window is
//! the window of the plane before it in the chain; every repeated plane
//! has the full window, so a buffer's window is the same no matter
//! which instance of it is playing.
//!
//! With the defaults (t = 3, 56-word window) the 8 planes need 34 slots
//! per row: 32 rows x 34 x 64 words = 69 632 words a frame, i.e.
//! ~230 Hz at a 16 MHz PCLK and ~287 Hz at 20 MHz, with every channel's
//! light output exactly `7 * value` word-times per frame.
//!
//! # Memory layout
//!
//! One frame buffer is `SCAN_ROWS * PLANES` row-plane buffers of
//! [`ROW_WORDS`] `u16`s, buffer index `row * PLANES + plane`
//! ([`buffer_index`]): 32 KiB. The firmware keeps two in internal SRAM
//! (front for DMA, back for the encoder) and flips at frame boundaries.

use embedded_graphics::{pixelcolor::Rgb888, prelude::*, Pixel};

pub const WIDTH: usize = 64;
pub const HEIGHT: usize = 64;
/// 1/32 scan: rows `y` and `y + 32` are driven together.
pub const SCAN_ROWS: usize = HEIGHT / 2;
/// Bits per colour channel after gamma.
pub const PLANES: usize = 8;
/// Words per row-plane slot: one per column, no padding.
pub const ROW_WORDS: usize = WIDTH;
/// `u16` words in one frame buffer.
pub const FRAME_WORDS: usize = SCAN_ROWS * PLANES * ROW_WORDS;
/// Full-scale dimming factor (Q8), see [`Plan::window_len`].
pub const DIM_FULL: u16 = 256;

/// Bit positions inside a DMA word (= LCD_CAM data line numbers; the
/// pin for each line comes from [`crate::pins::Hub75Pins::data_lines`]).
pub mod bits {
    pub const R1: u16 = 1 << 0;
    pub const G1: u16 = 1 << 1;
    pub const B1: u16 = 1 << 2;
    pub const R2: u16 = 1 << 3;
    pub const G2: u16 = 1 << 4;
    pub const B2: u16 = 1 << 5;
    /// A..E are bits 6..=10 (A = LSB of the row address).
    pub const ADDR_SHIFT: u16 = 6;
    pub const ADDR_MASK: u16 = 0x1f << ADDR_SHIFT;
    pub const LAT: u16 = 1 << 11;
    /// Output enable, active low: set = LEDs off.
    pub const OE_N: u16 = 1 << 12;
    pub const COLOR_MASK: u16 = R1 | G1 | B1 | R2 | G2 | B2;
}

/// Index of row-plane buffer `(row, plane)` within a frame buffer.
#[must_use]
pub const fn buffer_index(row: usize, plane: usize) -> usize {
    row * PLANES + plane
}

/// BCM schedule parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Planes `<= transition` are shown once with a shortened window;
    /// planes above it are repeated. Must be `< PLANES`.
    pub transition: u8,
    /// OE-blanked words at the start of each slot.
    pub lead: u8,
    /// OE-blanked words at the end of each slot (LAT is on the last).
    pub tail: u8,
}

impl Default for Plan {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Plan {
    /// 56-word full window = 7 * 2^3, so every plane window is an exact
    /// integer at full brightness.
    pub const DEFAULT: Plan = Plan {
        transition: 3,
        lead: 4,
        tail: 4,
    };

    /// Words per slot during which OE may be asserted.
    #[must_use]
    pub fn full_window(&self) -> usize {
        ROW_WORDS - usize::from(self.lead) - usize::from(self.tail)
    }

    /// How many times plane `p` is shown per frame.
    #[must_use]
    pub fn repeats(&self, p: usize) -> usize {
        let t = usize::from(self.transition);
        if p <= t {
            1
        } else {
            1 << (p - t)
        }
    }

    #[must_use]
    pub fn slots_per_row(&self) -> usize {
        (0..PLANES).map(|p| self.repeats(p)).sum()
    }

    /// OE window (words) while plane `p` is displayed, at dimming `dim`
    /// (Q8: 256 = full, 0 = dark). Rounded to the nearest word.
    #[must_use]
    pub fn window_len(&self, p: usize, dim: u16) -> usize {
        let dim = u64::from(dim.min(DIM_FULL));
        let t = u32::from(self.transition);
        let full = self.full_window() as u64;
        // full * dim/256 * 2^min(p,t)/2^t, rounded.
        let p_eff = (p as u32).min(t);
        let num = full * dim * (1u64 << p_eff);
        let den = u64::from(DIM_FULL) << t;
        ((num + den / 2) / den) as usize
    }

    /// Word-times plane `p` is lit per frame (window x repeats).
    #[must_use]
    pub fn weight(&self, p: usize, dim: u16) -> usize {
        self.window_len(p, dim) * self.repeats(p)
    }

    /// The DMA descriptor chain: row-plane buffer indices in output
    /// order. Row-major, planes ascending, repeats adjacent.
    #[must_use]
    pub fn chain(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(SCAN_ROWS * self.slots_per_row());
        for row in 0..SCAN_ROWS {
            for p in 0..PLANES {
                for _ in 0..self.repeats(p) {
                    out.push(buffer_index(row, p));
                }
            }
        }
        out
    }

    /// Words clocked out per full frame.
    #[must_use]
    pub fn words_per_frame(&self) -> usize {
        SCAN_ROWS * self.slots_per_row() * ROW_WORDS
    }

    /// Full-frame refresh rate at a given pixel clock.
    #[must_use]
    pub fn refresh_hz(&self, pclk_hz: u32) -> f32 {
        pclk_hz as f32 / self.words_per_frame() as f32
    }

    /// Fraction of time a full-on channel is lit (all planes set) at
    /// `dim`: the duty-cycle input to the current model.
    #[must_use]
    pub fn max_duty(&self, dim: u16) -> f32 {
        let lit: usize = (0..PLANES).map(|p| self.weight(p, dim)).sum();
        lit as f32 / (self.slots_per_row() * ROW_WORDS) as f32
    }

    /// The control (non-colour) bits of word `col` in buffer
    /// `(row, plane)`: address, LAT, OE. See the module docs for why
    /// these describe the *previous* slot's plane.
    #[must_use]
    pub fn control_word(&self, row: usize, plane: usize, col: usize, dim: u16) -> u16 {
        let (shown_row, shown_plane) = if plane == 0 {
            ((row + SCAN_ROWS - 1) % SCAN_ROWS, PLANES - 1)
        } else {
            (row, plane - 1)
        };
        let lead = usize::from(self.lead);
        let len = self.window_len(shown_plane, dim);
        let mut w = (shown_row as u16) << bits::ADDR_SHIFT;
        if !(lead..lead + len).contains(&col) {
            w |= bits::OE_N;
        }
        if col == ROW_WORDS - 1 {
            w |= bits::LAT;
        }
        w
    }
}

/// Physical order of the colour channels on the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorOrder {
    #[default]
    Rgb,
    Rbg,
    Grb,
    Gbr,
    Brg,
    Bgr,
}

impl ColorOrder {
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_uppercase().as_str() {
            "" | "RGB" => Self::Rgb,
            "RBG" => Self::Rbg,
            "GRB" => Self::Grb,
            "GBR" => Self::Gbr,
            "BRG" => Self::Brg,
            "BGR" => Self::Bgr,
            _ => return None,
        })
    }

    #[must_use]
    pub fn permute<T>(self, [r, g, b]: [T; 3]) -> [T; 3] {
        match self {
            Self::Rgb => [r, g, b],
            Self::Rbg => [r, b, g],
            Self::Grb => [g, r, b],
            Self::Gbr => [g, b, r],
            Self::Brg => [b, r, g],
            Self::Bgr => [b, g, r],
        }
    }
}

/// 64x64 RGB canvas display-core renders into.
#[derive(Clone)]
pub struct Canvas {
    pub px: Vec<[u8; 3]>,
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            px: vec![[0; 3]; WIDTH * HEIGHT],
        }
    }
}

impl Canvas {
    #[must_use]
    pub fn get(&self, x: usize, y: usize) -> [u8; 3] {
        self.px[y * WIDTH + x]
    }
}

impl OriginDimensions for Canvas {
    fn size(&self) -> Size {
        Size::new(WIDTH as u32, HEIGHT as u32)
    }
}

impl DrawTarget for Canvas {
    type Color = Rgb888;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Rgb888>>,
    {
        for Pixel(p, c) in pixels {
            if let (Ok(x), Ok(y)) = (usize::try_from(p.x), usize::try_from(p.y)) {
                if x < WIDTH && y < HEIGHT {
                    self.px[y * WIDTH + x] = [c.r(), c.g(), c.b()];
                }
            }
        }
        Ok(())
    }

    fn clear(&mut self, color: Rgb888) -> Result<(), Self::Error> {
        self.px.fill([color.r(), color.g(), color.b()]);
        Ok(())
    }
}

/// Turns canvases into DMA frame buffers. Holds the control-bit
/// template for the current `(plan, dim)` so encoding a frame is one
/// OR per word.
pub struct Encoder {
    plan: Plan,
    dim: u16,
    template: Vec<u16>,
    pub order: ColorOrder,
}

impl Encoder {
    #[must_use]
    pub fn new(plan: Plan, order: ColorOrder) -> Self {
        let mut e = Self {
            plan,
            dim: DIM_FULL,
            template: vec![0; FRAME_WORDS],
            order,
        };
        e.rebuild();
        e
    }

    #[must_use]
    pub fn plan(&self) -> Plan {
        self.plan
    }

    #[must_use]
    pub fn dim(&self) -> u16 {
        self.dim
    }

    /// Change the global OE dimming (Q8). Cheap when unchanged.
    pub fn set_dim(&mut self, dim: u16) {
        let dim = dim.min(DIM_FULL);
        if dim != self.dim {
            self.dim = dim;
            self.rebuild();
        }
    }

    /// Same words as [`Plan::control_word`] (the proptests compare the
    /// result against a reference built from it), computed per slot
    /// rather than per word: the limiter can change `dim` every frame.
    fn rebuild(&mut self) {
        let windows: [usize; PLANES] = core::array::from_fn(|p| self.plan.window_len(p, self.dim));
        let lead = usize::from(self.plan.lead);
        for row in 0..SCAN_ROWS {
            for p in 0..PLANES {
                let (shown_row, shown_plane) = if p == 0 {
                    ((row + SCAN_ROWS - 1) % SCAN_ROWS, PLANES - 1)
                } else {
                    (row, p - 1)
                };
                let addr = (shown_row as u16) << bits::ADDR_SHIFT;
                let lit = lead..lead + windows[shown_plane];
                let base = buffer_index(row, p) * ROW_WORDS;
                for (col, w) in self.template[base..base + ROW_WORDS].iter_mut().enumerate() {
                    *w = addr
                        | if lit.contains(&col) { 0 } else { bits::OE_N }
                        | if col == ROW_WORDS - 1 { bits::LAT } else { 0 };
                }
            }
        }
    }

    /// Encode `canvas` through `lut` (gamma, 8 bit -> 8 bit) into `out`
    /// (`FRAME_WORDS` long).
    pub fn encode(&self, canvas: &Canvas, lut: &[u8; 256], out: &mut [u16]) {
        assert_eq!(out.len(), FRAME_WORDS);
        for row in 0..SCAN_ROWS {
            let top = &canvas.px[row * WIDTH..(row + 1) * WIDTH];
            let bot = &canvas.px[(row + SCAN_ROWS) * WIDTH..(row + SCAN_ROWS + 1) * WIDTH];
            let row_base = buffer_index(row, 0) * ROW_WORDS;
            for col in 0..WIDTH {
                let [r1, g1, b1] = self.order.permute(top[col].map(|c| lut[usize::from(c)]));
                let [r2, g2, b2] = self.order.permute(bot[col].map(|c| lut[usize::from(c)]));
                // Spread each channel's 8 bits over the 8 planes at once:
                // byte p of `spread(v)` is bit p of v, in bit 0.
                let s = spread(r1)
                    | spread(g1) << 1
                    | spread(b1) << 2
                    | spread(r2) << 3
                    | spread(g2) << 4
                    | spread(b2) << 5;
                for p in 0..PLANES {
                    let i = row_base + p * ROW_WORDS + col;
                    out[i] = self.template[i] | ((s >> (8 * p)) as u16 & 0x3f);
                }
            }
        }
    }
}

/// Byte `p` of the result holds bit `p` of `v` in its bit 0.
#[inline]
fn spread(v: u8) -> u64 {
    // Multiply-free bit spread: 8 bits -> 8 bytes.
    let mut x = u64::from(v);
    x = (x | (x << 28)) & 0x0000_000f_0000_000f;
    x = (x | (x << 14)) & 0x0003_0003_0003_0003;
    x = (x | (x << 7)) & 0x0101_0101_0101_0101;
    x
}

/// Panel simulator for tests and diagnostics: replays the DMA chain the
/// way a HUB75 panel consumes it (shift on every word, latch on LAT,
/// light the latched row selected by the address lines while OE is
/// low) and returns per-pixel, per-channel lit word-times for one
/// steady-state frame. Indexed `[y * WIDTH + x][channel]` in the
/// panel's physical channel order.
#[must_use]
pub fn simulate_panel(plan: &Plan, frame: &[u16]) -> Vec<[u32; 3]> {
    let chain = plan.chain();
    let mut shift = [0u16; WIDTH];
    let mut latched = [0u16; WIDTH];
    let mut lit = vec![[0u32; 3]; WIDTH * HEIGHT];
    // Two passes: the first primes the latch with the previous frame's
    // last row-plane (steady state), only the second is counted.
    for pass in 0..2 {
        for &buf in &chain {
            let words = &frame[buf * ROW_WORDS..(buf + 1) * ROW_WORDS];
            for (col, &w) in words.iter().enumerate() {
                // Display during this word uses what is latched now.
                if pass == 1 && w & bits::OE_N == 0 {
                    let row = usize::from((w & bits::ADDR_MASK) >> bits::ADDR_SHIFT);
                    for x in 0..WIDTH {
                        let l = latched[x];
                        let top = &mut lit[row * WIDTH + x];
                        top[0] += u32::from(l & bits::R1 != 0);
                        top[1] += u32::from(l & bits::G1 != 0);
                        top[2] += u32::from(l & bits::B1 != 0);
                        let bot = &mut lit[(row + SCAN_ROWS) * WIDTH + x];
                        bot[0] += u32::from(l & bits::R2 != 0);
                        bot[1] += u32::from(l & bits::G2 != 0);
                        bot[2] += u32::from(l & bits::B2 != 0);
                    }
                }
                // Shift register: the first word shifted ends up in the
                // far column after 64 clocks.
                shift.copy_within(1.., 0);
                shift[WIDTH - 1] = w;
                let _ = col;
                if w & bits::LAT != 0 {
                    latched = shift;
                }
            }
        }
    }
    lit
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn identity_lut() -> [u8; 256] {
        core::array::from_fn(|i| i as u8)
    }

    /// Straight-from-the-spec encoder: every word computed from scratch.
    fn reference_encode(plan: &Plan, canvas: &Canvas, lut: &[u8; 256], dim: u16) -> Vec<u16> {
        let mut out = vec![0u16; FRAME_WORDS];
        for row in 0..SCAN_ROWS {
            for plane in 0..PLANES {
                for col in 0..WIDTH {
                    let top = canvas.get(col, row);
                    let bot = canvas.get(col, row + SCAN_ROWS);
                    let bit = |v: u8| u16::from((lut[usize::from(v)] >> plane) & 1);
                    let color = bit(top[0])
                        | bit(top[1]) << 1
                        | bit(top[2]) << 2
                        | bit(bot[0]) << 3
                        | bit(bot[1]) << 4
                        | bit(bot[2]) << 5;
                    let shown_row = if plane == 0 { (row + 31) % 32 } else { row };
                    let shown_plane = if plane == 0 { 7 } else { plane - 1 };
                    let lead = plan.lead as usize;
                    let len = plan.window_len(shown_plane, dim);
                    let oe_n = if col >= lead && col < lead + len { 0 } else { bits::OE_N };
                    let lat = if col == 63 { bits::LAT } else { 0 };
                    out[(row * PLANES + plane) * ROW_WORDS + col] =
                        color | (shown_row as u16) << 6 | oe_n | lat;
                }
            }
        }
        out
    }

    fn canvas_from(seed: &[u8]) -> Canvas {
        let mut c = Canvas::default();
        for (i, px) in c.px.iter_mut().enumerate() {
            let k = i * 3;
            *px = [
                seed[k % seed.len()],
                seed[(k + 1) % seed.len()],
                seed[(k + 2) % seed.len()],
            ];
        }
        c
    }

    fn color_bars() -> Canvas {
        let mut c = Canvas::default();
        let bars = [
            [0, 0, 0],
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [255, 255, 0],
            [0, 255, 255],
            [255, 0, 255],
            [255, 255, 255],
        ];
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let b: [u8; 3] = bars[x / 8];
                let ramp = (y * 4) as u8;
                c.px[y * WIDTH + x] = b.map(|v: u8| v.min(ramp.saturating_add(3)));
            }
        }
        c
    }

    fn fnv1a(words: &[u16]) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for w in words {
            for b in w.to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        h
    }

    #[test]
    fn default_plan_shape_and_refresh() {
        let p = Plan::DEFAULT;
        assert_eq!(p.full_window(), 56);
        assert_eq!(p.slots_per_row(), 34);
        assert_eq!(p.words_per_frame(), 69_632);
        assert_eq!(p.chain().len(), 32 * 34);
        // >= 120 Hz even at 10 MHz; several hundred at 16-20 MHz.
        assert!(p.refresh_hz(10_000_000) > 140.0);
        assert!(p.refresh_hz(16_000_000) > 229.0);
        assert!(p.refresh_hz(20_000_000) > 287.0);
    }

    #[test]
    fn plane_weights_are_binary_at_full_brightness() {
        let p = Plan::DEFAULT;
        for plane in 0..PLANES {
            assert_eq!(p.weight(plane, DIM_FULL), 7 << plane, "plane {plane}");
        }
        // Every repeated plane, and plane t, uses the full window: the
        // invariant that lets repeated buffers share one OE pattern.
        for dim in 0..=DIM_FULL {
            for plane in usize::from(p.transition)..PLANES {
                assert_eq!(p.window_len(plane, dim), p.window_len(PLANES - 1, dim));
            }
        }
    }

    #[test]
    fn plane_weights_hold_for_other_transitions() {
        // Beyond t = 5 the LSB window (56 / 2^t words) rounds to zero.
        for t in 0..=5u8 {
            let p = Plan {
                transition: t,
                lead: 4,
                tail: 4,
            };
            let w0 = p.weight(0, DIM_FULL) as f64;
            for plane in 0..PLANES {
                let ratio = p.weight(plane, DIM_FULL) as f64 / w0;
                let want = f64::from(1u32 << plane);
                assert!((ratio - want).abs() / want < 0.15, "t={t} plane={plane} ratio={ratio}");
            }
        }
    }

    #[test]
    fn dimming_is_monotonic_and_reaches_zero() {
        let p = Plan::DEFAULT;
        let mut last = 0.0;
        for dim in 0..=DIM_FULL {
            let d = p.max_duty(dim);
            assert!(d >= last, "duty fell at dim {dim}");
            last = d;
        }
        assert_eq!(p.max_duty(0), 0.0);
        // 7 * 255 lit word-times out of 34 * 64.
        assert!((p.max_duty(DIM_FULL) - 1785.0 / 2176.0).abs() < 1e-6);
    }

    #[test]
    fn control_words_blank_around_latch_and_address_change() {
        let p = Plan::DEFAULT;
        for row in 0..SCAN_ROWS {
            for plane in 0..PLANES {
                for col in (0..4).chain(60..64) {
                    let w = p.control_word(row, plane, col, DIM_FULL);
                    assert_ne!(w & bits::OE_N, 0, "row {row} plane {plane} col {col} lit");
                }
                let last = p.control_word(row, plane, 63, DIM_FULL);
                assert_ne!(last & bits::LAT, 0);
                // Address is constant within a slot.
                let a0 = p.control_word(row, plane, 0, DIM_FULL) & bits::ADDR_MASK;
                for col in 0..64 {
                    assert_eq!(p.control_word(row, plane, col, DIM_FULL) & bits::ADDR_MASK, a0);
                }
            }
        }
    }

    #[test]
    fn encoder_template_matches_control_word_at_every_dim() {
        let mut enc = Encoder::new(Plan::DEFAULT, ColorOrder::Rgb);
        for dim in [0u16, 1, 37, 128, 200, 255, 256] {
            enc.set_dim(dim);
            for row in 0..SCAN_ROWS {
                for p in 0..PLANES {
                    for col in 0..ROW_WORDS {
                        let i = buffer_index(row, p) * ROW_WORDS + col;
                        assert_eq!(enc.template[i], Plan::DEFAULT.control_word(row, p, col, dim));
                    }
                }
            }
        }
    }

    #[test]
    fn spread_puts_bit_p_in_byte_p() {
        for v in 0..=255u8 {
            let s = spread(v);
            for p in 0..8 {
                assert_eq!((s >> (8 * p)) & 0xff, u64::from((v >> p) & 1));
            }
        }
    }

    #[test]
    fn encoder_matches_reference_on_color_bars() {
        let enc = Encoder::new(Plan::DEFAULT, ColorOrder::Rgb);
        let lut = crate::gamma::Lut::new(2.2).table;
        let mut out = vec![0; FRAME_WORDS];
        enc.encode(&color_bars(), &lut, &mut out);
        assert_eq!(out, reference_encode(&Plan::DEFAULT, &color_bars(), &lut, DIM_FULL));
    }

    /// Golden: pins the exact DMA layout. If this changes on purpose,
    /// re-check the module docs and the firmware's descriptor chain,
    /// then update the constant.
    #[test]
    fn golden_layout_hash() {
        let enc = Encoder::new(Plan::DEFAULT, ColorOrder::Rgb);
        let mut out = vec![0; FRAME_WORDS];
        enc.encode(&color_bars(), &identity_lut(), &mut out);
        assert_eq!(fnv1a(&out), GOLDEN_COLOR_BARS);
        // A few hand-checked words.
        // Row 0 plane 0 col 0: displaying row 31 plane 7 (address 31),
        // in the lead blank (OE_N), not the latch word, colour = black.
        assert_eq!(out[0], (31 << 6) | bits::OE_N);
        // Row 0 plane 1 col 4: first lit word of plane 0's 7-word window.
        let px = color_bars().get(4, 0); // black bar, ramp
        assert_eq!(px, [0, 0, 0]);
        assert_eq!(out[ROW_WORDS + 4], 0);
        // Row 0 plane 1 col 11: just past the 7-word window.
        assert_eq!(out[ROW_WORDS + 11] & !bits::COLOR_MASK, bits::OE_N);
        // Latch word.
        assert_ne!(out[ROW_WORDS + 63] & bits::LAT, 0);
    }

    const GOLDEN_COLOR_BARS: u64 = 0x94af6dd1eb049ee5;

    #[test]
    fn color_order_permutes_channels() {
        let mut c = Canvas::default();
        c.px[0] = [255, 0, 0];
        let lut = identity_lut();
        let mut out = vec![0; FRAME_WORDS];
        Encoder::new(Plan::DEFAULT, ColorOrder::Bgr).encode(&c, &lut, &mut out);
        // Pixel (0,0), plane 7: red lands on the B1 line.
        assert_eq!(out[buffer_index(0, 7) * ROW_WORDS] & bits::COLOR_MASK, bits::B1);
        assert_eq!(ColorOrder::parse("bgr"), Some(ColorOrder::Bgr));
        assert_eq!(ColorOrder::parse("xyz"), None);
    }

    #[test]
    fn simulated_panel_shows_exactly_seven_times_each_value() {
        let enc = Encoder::new(Plan::DEFAULT, ColorOrder::Rgb);
        let c = color_bars();
        let mut out = vec![0; FRAME_WORDS];
        enc.encode(&c, &identity_lut(), &mut out);
        let lit = simulate_panel(&Plan::DEFAULT, &out);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let want = c.get(x, y).map(|v| 7 * u32::from(v));
                assert_eq!(lit[y * WIDTH + x], want, "pixel ({x},{y})");
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

        /// Optimised encoder == reference encoder for arbitrary frames,
        /// gamma tables and dimming.
        #[test]
        fn encoder_matches_reference(
            seed in proptest::collection::vec(any::<u8>(), 1..512),
            gamma in 1.0f32..3.0,
            dim in 0u16..=256,
        ) {
            let mut enc = Encoder::new(Plan::DEFAULT, ColorOrder::Rgb);
            enc.set_dim(dim);
            let lut = crate::gamma::Lut::new(gamma).table;
            let c = canvas_from(&seed);
            let mut out = vec![0; FRAME_WORDS];
            enc.encode(&c, &lut, &mut out);
            prop_assert_eq!(out, reference_encode(&Plan::DEFAULT, &c, &lut, dim));
        }

        /// Encode -> panel decode round trip: perceived light is exactly
        /// proportional to the gamma-corrected value at full brightness.
        #[test]
        fn encode_decode_round_trip(seed in proptest::collection::vec(any::<u8>(), 1..256)) {
            let enc = Encoder::new(Plan::DEFAULT, ColorOrder::Rgb);
            let lut = crate::gamma::Lut::new(2.2).table;
            let c = canvas_from(&seed);
            let mut out = vec![0; FRAME_WORDS];
            enc.encode(&c, &lut, &mut out);
            let lit = simulate_panel(&Plan::DEFAULT, &out);
            for (i, px) in c.px.iter().enumerate() {
                let want = px.map(|v| 7 * u32::from(lut[usize::from(v)]));
                prop_assert_eq!(lit[i], want);
            }
        }

        /// Dimmed output never exceeds the undimmed output and stays
        /// within one LSB window per plane of the ideal scale.
        #[test]
        fn dimmed_light_is_bounded(v in any::<u8>(), dim in 0u16..=256) {
            let p = Plan::DEFAULT;
            let lit: usize = (0..PLANES).filter(|b| v >> b & 1 == 1).map(|b| p.weight(b, dim)).sum();
            let full: usize = 7 * usize::from(v);
            prop_assert!(lit <= full);
            let ideal = full as f64 * f64::from(dim) / 256.0;
            // Each set plane can be off by half a word per repeat.
            let slack: f64 = (0..PLANES).filter(|b| v >> b & 1 == 1).map(|b| 0.5 * p.repeats(b) as f64).sum();
            prop_assert!((lit as f64 - ideal).abs() <= slack + 1e-9, "lit {lit} ideal {ideal}");
        }
    }
}
