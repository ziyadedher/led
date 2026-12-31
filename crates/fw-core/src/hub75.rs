//! HUB75 frame encoding for LCD_CAM (i8080, 16-bit) + circular GDMA.
//!
//! # Signal scheme
//!
//! Every HUB75 signal except CLK is a bit of the 16-bit word LCD_CAM
//! clocks out on each PCLK edge (see [`bits`]); CLK is the write strobe.
//!
//! The sequencing follows the Pi 5 driver (`crates/driver/src/sink/rp1`),
//! which is known-good on our panels: every row slot is
//!
//! 1. **shift**: 64 colour words with OE off, the address still on the
//!    previously latched row;
//! 2. **latch**: LAT high on the last colour word (CLK can't be paused
//!    in i8080 mode, so a longer LAT would shift extra words in before
//!    the latch closes);
//! 3. **blank**: [`BLANK_WORDS`] + [`LEAD_WORDS`] words (2 us at 16 MHz),
//!    OE off, address switched to the new row. The previous row's driver
//!    and the column lines need this long to discharge: with 0.4 us, lit
//!    pixels left a faint red vertical streak (red has the lowest forward
//!    voltage, so it shows first). The Pi driver waits 24 ticks;
//! 4. **dwell**: OE on for the plane's weight, colour lines held at 0 and
//!    the address steady. Nothing but CLK moves while LEDs are lit.
//!
//! The earlier scheme (shift the next row while the previous one is lit,
//! like ESP32-HUB75-MatrixPanel-DMA) made a real panel blank out ~15
//! times a second on busy patterns (1-pixel checkerboard) behind jumper
//! wires and a Bonnet.
//!
//! # Binary-coded modulation and schedule
//!
//! Each colour channel is [`PLANES`] (8) bits after gamma. Plane `p` must
//! be lit `base * 2^p` words per frame. A frame is a sequence of
//! *subframes* ([`Plan::schedule`]), each scanning all 32 rows with one
//! plane. Planes above the transition bit `t` are split into
//! `2^(p-t)` subframes of `base * 2^t` words each, spread evenly over the
//! frame, so the bright planes light every LED many times per frame.
//!
//! # Memory layout
//!
//! *Data buffers*: one per `(row, plane)`, [`DATA_WORDS`] words (shift +
//! latch + blank), double-buffered. *Dwell buffers*: one per row,
//! [`LEAD_WORDS`] of "address r, OE off" then [`DWELL_WORDS`] of "address
//! r, OE on", shared by both frame buffers and every plane (keeping most
//! of the blank here costs 2 KB instead of 13 KB per frame buffer) (a DMA descriptor points at a prefix of it).
//! The address during a slot's shift is the row before it in the scan,
//! which is always `r - 1` (row 0 follows row 31 of the previous
//! subframe), so each data buffer's control words are fixed.

use embedded_graphics::{pixelcolor::Rgb888, prelude::*, Pixel};

pub const WIDTH: usize = 64;
pub const HEIGHT: usize = 64;
/// 1/32 scan: rows `y` and `y + 32` are driven together.
pub const SCAN_ROWS: usize = HEIGHT / 2;
/// Colour depth per channel after gamma.
pub const PLANES: usize = 8;
/// Colour words shifted per row.
pub const ROW_WORDS: usize = WIDTH;
/// OE-off settling words after the latch, address on the new row.
pub const BLANK_WORDS: usize = 6;
/// One data buffer: shift (+ latch on its last word) + blank. Even, so
/// it's 4-byte sized.
pub const DATA_WORDS: usize = ROW_WORDS + BLANK_WORDS;
/// Data buffers per frame.
pub const BUFFERS: usize = SCAN_ROWS * PLANES;
/// One frame buffer (the double-buffered part).
pub const FRAME_WORDS: usize = BUFFERS * DATA_WORDS;
/// Longest single dwell (one subframe of a split plane).
pub const DWELL_WORDS: usize = 128;
/// OE-off words at the start of each dwell buffer: the rest of the blank.
pub const LEAD_WORDS: usize = 26;
/// One row's dwell buffer.
pub const DWELL_STRIDE: usize = LEAD_WORDS + DWELL_WORDS;
/// All dwell buffers (shared, written once).
pub const DWELL_TOTAL: usize = SCAN_ROWS * DWELL_STRIDE;
/// Full-scale dimming factor (Q8), see [`Encoder::set_dim`].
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

/// Index of the data buffer for `(row, plane)`.
#[must_use]
pub const fn buffer_index(row: usize, plane: usize) -> usize {
    row * PLANES + plane
}

/// Where a DMA descriptor points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seg {
    /// A whole data buffer (shift + latch + blank).
    Data(usize),
    /// Row `row`'s dwell buffer: the lead, then `len` lit words.
    Dwell { row: usize, len: usize },
}

/// BCM schedule parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Planes `<= transition` get one subframe; plane `p` above it is
    /// split into `2^(p - transition)` subframes.
    pub transition: u8,
    /// Dwell words of plane 0.
    pub base: u8,
}

impl Default for Plan {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Plan {
    /// Plane 0 dwells 8 words (0.5 us at 16 MHz), the MSB 1024 words
    /// split over 8 subframes of 128: 19 subframes a frame.
    pub const DEFAULT: Plan = Plan {
        transition: 4,
        base: 8,
    };

    /// Subframes plane `p` is split into.
    #[must_use]
    pub fn repeats(&self, p: usize) -> usize {
        let t = usize::from(self.transition);
        if p <= t {
            1
        } else {
            1 << (p - t)
        }
    }

    /// Dwell words of each of plane `p`'s subframes.
    #[must_use]
    pub fn dwell(&self, p: usize) -> usize {
        (usize::from(self.base) << p) / self.repeats(p)
    }

    /// Plane order, one entry per subframe, repeats spread evenly.
    #[must_use]
    pub fn schedule(&self) -> Vec<usize> {
        let mut occ: Vec<(u64, usize)> = Vec::new();
        for p in 0..PLANES {
            let n = self.repeats(p) as u64;
            for k in 0..n {
                occ.push(((2 * k + 1) * 1024 / (2 * n), PLANES - 1 - p));
            }
        }
        occ.sort_unstable();
        occ.into_iter().map(|(_, q)| PLANES - 1 - q).collect()
    }

    /// The DMA chain: per subframe, per row, the data buffer then its dwell.
    #[must_use]
    pub fn chain(&self) -> Vec<Seg> {
        let mut out = Vec::new();
        for p in self.schedule() {
            let len = self.dwell(p);
            assert!(len <= DWELL_WORDS && len & 1 == 0, "dwell {len}");
            for row in 0..SCAN_ROWS {
                out.push(Seg::Data(buffer_index(row, p)));
                out.push(Seg::Dwell { row, len });
            }
        }
        out
    }

    /// Words clocked out per full frame.
    #[must_use]
    pub fn words_per_frame(&self) -> usize {
        // Computed, not summed over `chain()`: that list is ~15 KB, too
        // much to allocate just for this on a PSRAM-less board.
        (0..PLANES)
            .map(|p| self.repeats(p) * SCAN_ROWS * (DATA_WORDS + LEAD_WORDS + self.dwell(p)))
            .sum()
    }

    /// Full-frame refresh rate at a given pixel clock.
    #[must_use]
    pub fn refresh_hz(&self, pclk_hz: u32) -> f32 {
        pclk_hz as f32 / self.words_per_frame() as f32
    }

    /// Lit word-times per frame of a full-on channel, over all words: the
    /// duty-cycle input to the current model.
    #[must_use]
    pub fn max_duty(&self, dim: u16) -> f32 {
        let lit = (usize::from(self.base) * 255) as f32 * f32::from(dim.min(DIM_FULL))
            / f32::from(DIM_FULL);
        lit / (self.words_per_frame() / SCAN_ROWS) as f32
    }

    /// Control bits of word `col` of data buffer `buf`.
    #[must_use]
    pub fn data_control(buf: usize, col: usize) -> u16 {
        let row = buf / PLANES;
        let prev = (row + SCAN_ROWS - 1) % SCAN_ROWS;
        let addr = |r: usize| (r as u16) << bits::ADDR_SHIFT;
        if col < ROW_WORDS - 1 {
            addr(prev) | bits::OE_N
        } else if col == ROW_WORDS - 1 {
            addr(prev) | bits::OE_N | bits::LAT
        } else {
            addr(row) | bits::OE_N
        }
    }
}

/// The shared dwell buffers: for row r, "address r, colours 0" with OE off
/// for `LEAD_WORDS`, then on for `DWELL_WORDS`.
#[must_use]
pub fn dwell_buffers() -> Vec<u16> {
    (0..DWELL_TOTAL)
        .map(|i| {
            let oe = if i % DWELL_STRIDE < LEAD_WORDS { bits::OE_N } else { 0 };
            ((i / DWELL_STRIDE) as u16) << bits::ADDR_SHIFT | oe
        })
        .collect()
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

/// Turns canvases into DMA frame buffers (the data buffers; dwell
/// buffers come from [`dwell_buffers`]).
pub struct Encoder {
    plan: Plan,
    dim: u16,
    pub order: ColorOrder,
}

impl Encoder {
    #[must_use]
    pub fn new(plan: Plan, order: ColorOrder) -> Self {
        Self {
            plan,
            dim: DIM_FULL,
            order,
        }
    }

    #[must_use]
    pub fn plan(&self) -> Plan {
        self.plan
    }

    #[must_use]
    pub fn dim(&self) -> u16 {
        self.dim
    }

    /// Global dimming (Q8). Applied by scaling the gamma-corrected values,
    /// so low brightness loses some of the bottom bits of depth.
    pub fn set_dim(&mut self, dim: u16) {
        self.dim = dim.min(DIM_FULL);
    }

    /// Encode `canvas` through `lut` (gamma, 8 bit -> 8 bit) into `out`
    /// (`FRAME_WORDS` long). Every word is written exactly once, with its
    /// final value, so `out` may be the buffer being scanned out (single
    /// buffering): the worst case is a torn frame, never a dark one.
    pub fn encode(&self, canvas: &Canvas, lut: &[u8; 256], out: &mut [u16]) {
        assert_eq!(out.len(), FRAME_WORDS);
        // Latch + blank words. Control words come straight from the layout
        // (no 36 KiB template: RAM is tight on PSRAM-less boards).
        for (buf, words) in out.chunks_exact_mut(DATA_WORDS).enumerate() {
            for (col, w) in words.iter_mut().enumerate().skip(WIDTH) {
                *w = Plan::data_control(buf, col);
            }
        }
        let dim = u32::from(self.dim);
        let level = |c: u8| ((u32::from(lut[usize::from(c)]) * dim) >> 8) as u8;
        for row in 0..SCAN_ROWS {
            let top = &canvas.px[row * WIDTH..(row + 1) * WIDTH];
            let bot = &canvas.px[(row + SCAN_ROWS) * WIDTH..(row + SCAN_ROWS + 1) * WIDTH];
            for col in 0..WIDTH {
                let [r1, g1, b1] = self.order.permute(top[col].map(level));
                let [r2, g2, b2] = self.order.permute(bot[col].map(level));
                let s = spread(r1)
                    | spread(g1) << 1
                    | spread(b1) << 2
                    | spread(r2) << 3
                    | spread(g2) << 4
                    | spread(b2) << 5;
                for p in 0..PLANES {
                    let buf = buffer_index(row, p);
                    out[buf * DATA_WORDS + col] =
                        Plan::data_control(buf, col) | ((s >> (8 * p)) as u16 & bits::COLOR_MASK);
                }
            }
        }
    }
}

/// Byte `p` of the result holds bit `p` of `v` in its bit 0.
#[inline]
fn spread(v: u8) -> u64 {
    let mut x = u64::from(v);
    x = (x | (x << 28)) & 0x0000_000f_0000_000f;
    x = (x | (x << 14)) & 0x0003_0003_0003_0003;
    x = (x | (x << 7)) & 0x0101_0101_0101_0101;
    x
}

/// The word stream of one frame, in output order.
pub fn stream<'a>(
    plan: &Plan,
    frame: &'a [u16],
    dwell: &'a [u16],
) -> impl Iterator<Item = u16> + 'a {
    plan.chain().into_iter().flat_map(move |seg| {
        let words: &'a [u16] = match seg {
            Seg::Data(b) => &frame[b * DATA_WORDS..(b + 1) * DATA_WORDS],
            Seg::Dwell { row, len } => &dwell[row * DWELL_STRIDE..row * DWELL_STRIDE + LEAD_WORDS + len],
        };
        words.iter().copied()
    })
}

/// Panel simulator: replays the stream the way a HUB75 panel consumes it
/// (shift on every word, latch on LAT, light the latched row selected by
/// the address while OE is low) and returns per-pixel, per-channel lit
/// word-times for one steady-state frame, `[y * WIDTH + x][channel]`.
#[must_use]
pub fn simulate_panel(plan: &Plan, frame: &[u16], dwell: &[u16]) -> Vec<[u32; 3]> {
    let mut shift = [0u16; WIDTH];
    let mut latched = [0u16; WIDTH];
    let mut lit = vec![[0u32; 3]; WIDTH * HEIGHT];
    for pass in 0..2 {
        for w in stream(plan, frame, dwell) {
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
            // The first word shifted ends up in column 0 after 64 clocks.
            shift.copy_within(1.., 0);
            shift[WIDTH - 1] = w;
            if w & bits::LAT != 0 {
                latched = shift;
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

    /// Straight-from-the-spec encoder.
    fn reference_encode(canvas: &Canvas, lut: &[u8; 256], dim: u16) -> Vec<u16> {
        let mut out = vec![0u16; FRAME_WORDS];
        for row in 0..SCAN_ROWS {
            for plane in 0..PLANES {
                for col in 0..DATA_WORDS {
                    let mut w = Plan::data_control(buffer_index(row, plane), col);
                    if col < WIDTH {
                        let v =
                            |c: u8| ((u32::from(lut[usize::from(c)]) * u32::from(dim)) >> 8) as u8;
                        let bit = |c: u8| u16::from((v(c) >> plane) & 1);
                        let t = canvas.get(col, row);
                        let b = canvas.get(col, row + SCAN_ROWS);
                        w |= bit(t[0])
                            | bit(t[1]) << 1
                            | bit(t[2]) << 2
                            | bit(b[0]) << 3
                            | bit(b[1]) << 4
                            | bit(b[2]) << 5;
                    }
                    out[buffer_index(row, plane) * DATA_WORDS + col] = w;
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

    fn checkerboard() -> Canvas {
        let mut c = Canvas::default();
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                if (x + y) % 2 == 0 {
                    c.px[y * WIDTH + x] = [255; 3];
                }
            }
        }
        c
    }

    #[test]
    fn words_per_frame_matches_the_chain() {
        for transition in 3..8 {
            let plan = Plan { transition, base: 8 };
            if (0..PLANES).any(|p| plan.dwell(p) > DWELL_WORDS) {
                continue;
            }
            let n: usize = plan
                .chain()
                .iter()
                .map(|s| match s {
                    Seg::Data(_) => DATA_WORDS,
                    Seg::Dwell { len, .. } => LEAD_WORDS + len,
                })
                .sum();
            assert_eq!(plan.words_per_frame(), n);
        }
    }

    /// Single buffering re-encodes in place: stale contents must not leak.
    #[test]
    fn encode_ignores_previous_contents() {
        let enc = Encoder::new(Plan::DEFAULT, ColorOrder::Rgb);
        let lut: [u8; 256] = core::array::from_fn(|i| i as u8);
        let mut canvas = Canvas::default();
        canvas.px[5] = [200, 3, 77];
        let (mut a, mut b) = (vec![0u16; FRAME_WORDS], vec![0xffff; FRAME_WORDS]);
        enc.encode(&canvas, &lut, &mut a);
        enc.encode(&canvas, &lut, &mut b);
        assert_eq!(a, b);
    }

    #[test]
    fn plan_shape() {
        let p = Plan::DEFAULT;
        assert_eq!(p.schedule().len(), 19);
        for plane in 0..PLANES {
            assert_eq!(p.dwell(plane) * p.repeats(plane), 8 << plane);
        }
        assert_eq!(DATA_WORDS % 2, 0);
        assert!(p.refresh_hz(16_000_000) > 100.0);
    }

    #[test]
    fn schedule_spreads_bright_planes() {
        let p = Plan::DEFAULT;
        let s = p.schedule();
        for plane in 0..PLANES {
            assert_eq!(s.iter().filter(|&&q| q == plane).count(), p.repeats(plane));
        }
        let msb: Vec<usize> = s
            .iter()
            .enumerate()
            .filter(|(_, &q)| q == 7)
            .map(|(i, _)| i)
            .collect();
        assert!(msb.windows(2).all(|w| w[1] - w[0] >= 2), "{s:?}");
    }

    /// The point of this scheme: while LEDs are lit, no colour line, no
    /// address line and no LAT changes.
    #[test]
    fn nothing_moves_while_lit() {
        let p = Plan::DEFAULT;
        let enc = Encoder::new(p, ColorOrder::Rgb);
        let mut out = vec![0; FRAME_WORDS];
        enc.encode(&checkerboard(), &identity_lut(), &mut out);
        let dwell = dwell_buffers();
        let words: Vec<u16> = stream(&p, &out, &dwell).collect();
        for i in 1..words.len() {
            let (a, b) = (words[i - 1], words[i]);
            if b & bits::OE_N == 0 {
                assert_eq!(b & (bits::COLOR_MASK | bits::LAT), 0, "word {i}");
                assert_eq!(
                    a & bits::ADDR_MASK,
                    b & bits::ADDR_MASK,
                    "address moved into lit word {i}"
                );
            }
        }
    }

    #[test]
    fn simulated_panel_light_is_base_times_value() {
        let p = Plan::DEFAULT;
        let enc = Encoder::new(p, ColorOrder::Rgb);
        let c = checkerboard();
        let mut out = vec![0; FRAME_WORDS];
        enc.encode(&c, &identity_lut(), &mut out);
        let lit = simulate_panel(&p, &out, &dwell_buffers());
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                assert_eq!(
                    lit[y * WIDTH + x],
                    c.get(x, y).map(|v| 8 * u32::from(v)),
                    "({x},{y})"
                );
            }
        }
    }

    #[test]
    fn color_order_permutes_channels() {
        let mut c = Canvas::default();
        c.px[0] = [255, 0, 0];
        let mut out = vec![0; FRAME_WORDS];
        Encoder::new(Plan::DEFAULT, ColorOrder::Bgr).encode(&c, &identity_lut(), &mut out);
        assert_eq!(
            out[buffer_index(0, 7) * DATA_WORDS] & bits::COLOR_MASK,
            bits::B1
        );
        assert_eq!(ColorOrder::parse("bgr"), Some(ColorOrder::Bgr));
        assert_eq!(ColorOrder::parse("xyz"), None);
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

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]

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
            prop_assert_eq!(out, reference_encode(&c, &lut, dim));
        }

        #[test]
        fn encode_decode_round_trip(seed in proptest::collection::vec(any::<u8>(), 1..256)) {
            let enc = Encoder::new(Plan::DEFAULT, ColorOrder::Rgb);
            let lut = crate::gamma::Lut::new(2.2).table;
            let c = canvas_from(&seed);
            let mut out = vec![0; FRAME_WORDS];
            enc.encode(&c, &lut, &mut out);
            let lit = simulate_panel(&Plan::DEFAULT, &out, &dwell_buffers());
            for (i, px) in c.px.iter().enumerate() {
                let want = px.map(|v| 8 * u32::from(lut[usize::from(v)]));
                prop_assert_eq!(lit[i], want);
            }
        }
    }
}
