//! Gamma correction and brightness math.
//!
//! display-core renders sRGB-ish 8-bit values (and applies the panel's
//! user brightness as a multiply, same as the dash preview). LEDs are
//! linear in duty cycle, so the encoder maps every channel through a
//! power-law table before splitting it into bit planes. Global current
//! capping is done separately, by shortening the OE window
//! ([`crate::hub75::Plan::window_len`]), which keeps all 8 bits of
//! colour resolution instead of crushing the table.

/// 8-bit -> 8-bit gamma table.
#[derive(Clone)]
pub struct Lut {
    pub gamma: f32,
    pub table: [u8; 256],
}

impl Lut {
    /// `out = round(255 * (in / 255) ^ gamma)`, except that any non-zero
    /// input maps to at least 1 so dim content (a 1-px clock digit at low
    /// brightness) doesn't vanish entirely.
    #[must_use]
    pub fn new(gamma: f32) -> Self {
        let g = if gamma.is_finite() { gamma.clamp(1.0, 4.0) } else { 2.2 };
        let mut table = [0u8; 256];
        for (i, out) in table.iter_mut().enumerate() {
            let x = i as f32 / 255.0;
            let y = (powf(x, g) * 255.0 + 0.5) as u32;
            *out = if i == 0 { 0 } else { y.clamp(1, 255) as u8 };
        }
        Self { gamma: g, table }
    }

    /// Sum of linear duty over a canvas, in "full channels": 1.0 = one
    /// channel of one pixel fully on. Input to the current model.
    #[must_use]
    pub fn linear_load(&self, px: &[[u8; 3]]) -> f32 {
        let sum: u64 = px
            .iter()
            .map(|p| p.iter().map(|&c| u64::from(self.table[usize::from(c)])).sum::<u64>())
            .sum();
        sum as f32 / 255.0
    }
}

impl Default for Lut {
    fn default() -> Self {
        Self::new(DEFAULT_GAMMA)
    }
}

/// Matches the perceived response of the Pi driver closely enough that
/// a scene looks the same on both.
pub const DEFAULT_GAMMA: f32 = 2.2;

/// `x^g` for x in [0, 1] via exp/ln, so it behaves the same with and
/// without a libm (newlib's powf is fine too, this just avoids
/// depending on it for a table built once).
fn powf(x: f32, g: f32) -> f32 {
    if x <= 0.0 {
        0.0
    } else {
        f64::exp(g as f64 * f64::ln(x as f64)) as f32
    }
}

/// One encoder detent's brightness step on the 0..=1 scale stored in
/// `panels.brightness`. Steps are multiplicative near the bottom so the
/// knob feels even (perceived brightness is roughly logarithmic) and
/// additive above, so 1.0 is reachable in a dozen clicks.
#[must_use]
pub fn step_brightness(current: f32, detents: i32) -> f32 {
    let mut b = if current.is_finite() { current.clamp(0.0, 1.0) } else { 1.0 };
    let n = detents.unsigned_abs().min(100);
    for _ in 0..n {
        b = if detents > 0 {
            if b < 0.02 {
                0.02
            } else {
                (b + (b * 0.25).clamp(0.01, 0.08)).min(1.0)
            }
        } else if b <= 0.02 {
            0.0
        } else {
            (b - (b * 0.2).clamp(0.01, 0.08)).max(0.02)
        };
    }
    // Two decimals: what the dash's fader produces, and keeps the
    // written value stable across a round trip through `real`.
    (b * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn lut_endpoints_and_midpoint() {
        let l = Lut::new(2.2);
        assert_eq!(l.table[0], 0);
        assert_eq!(l.table[255], 255);
        assert_eq!(l.table[1], 1, "non-zero stays visible");
        // 0.5^2.2 * 255 = 55.4
        assert_eq!(l.table[128], 56);
        let linear = Lut::new(1.0);
        assert!(linear.table.iter().enumerate().all(|(i, &v)| usize::from(v) == i));
    }

    #[test]
    fn lut_is_monotonic_for_any_gamma() {
        for g in [1.0f32, 1.8, 2.2, 2.8, 4.0, f32::NAN, 100.0] {
            let l = Lut::new(g);
            assert!(l.table.windows(2).all(|w| w[0] <= w[1]), "gamma {g}");
        }
    }

    #[test]
    fn linear_load_counts_full_channels() {
        let l = Lut::new(2.2);
        assert_eq!(l.linear_load(&[[255, 255, 255], [0, 0, 0]]), 3.0);
        assert_eq!(l.linear_load(&[[255, 0, 0]; 10]), 10.0);
        assert!(l.linear_load(&[[128, 128, 128]]) < 0.7);
    }

    #[test]
    fn brightness_steps_reach_both_ends() {
        let mut b = 0.0;
        let mut clicks = 0;
        while b < 1.0 {
            b = step_brightness(b, 1);
            clicks += 1;
            assert!(clicks < 40, "too many clicks to reach full");
        }
        assert_eq!(b, 1.0);
        let mut clicks = 0;
        while b > 0.0 {
            b = step_brightness(b, -1);
            clicks += 1;
            assert!(clicks < 60, "too many clicks to reach off");
        }
        assert_eq!(step_brightness(f32::NAN, -1), 0.92);
    }

    proptest! {
        #[test]
        fn brightness_steps_are_monotonic_and_bounded(b in 0.0f32..=1.0, n in 1i32..20) {
            let up = step_brightness(b, n);
            let down = step_brightness(b, -n);
            prop_assert!((0.0..=1.0).contains(&up) && (0.0..=1.0).contains(&down));
            prop_assert!(up >= (b * 100.0).round() / 100.0 - 1e-6);
            prop_assert!(down <= (b * 100.0).round() / 100.0 + 1e-6);
        }
    }
}
