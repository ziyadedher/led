//! Local controls: rotary encoder (with push switch) and the display
//! toggle. Pure state machines fed with sampled pin levels and a
//! millisecond timestamp; the firmware polls the GPIOs at ~1 kHz.
//!
//! * Turning the knob steps `brightness` ([`crate::gamma::step_brightness`]).
//! * A short press cycles to the next mode in the cycle list.
//! * A long press (>= [`LONG_PRESS_MS`]) toggles pause.
//! * A very long press (>= [`SETUP_PRESS_MS`]) enters Wi-Fi setup.
//! * Flipping the toggle sets `is_off` to match the switch. Only edges
//!   act: at boot the dash's state wins, so a panel switched off from
//!   the dash stays off until someone flips the switch.

/// Quadrature decoder (Gray-code state table; invalid jumps ignored).
#[derive(Clone, Debug)]
pub struct Quadrature {
    state: u8,
    acc: i8,
    /// State transitions per mechanical detent (4 for most EC11 parts,
    /// 2 for some).
    per_detent: i8,
}

/// `TABLE[old << 2 | new]`: +1 clockwise step, -1 counter-clockwise,
/// 0 for no change or an invalid (double) transition.
const TABLE: [i8; 16] = [0, -1, 1, 0, 1, 0, 0, -1, -1, 0, 0, 1, 0, 1, -1, 0];

impl Quadrature {
    #[must_use]
    pub fn new(per_detent: u8, a: bool, b: bool) -> Self {
        Self {
            state: Self::encode(a, b),
            acc: 0,
            per_detent: i8::try_from(per_detent.clamp(1, 4)).unwrap_or(4),
        }
    }

    fn encode(a: bool, b: bool) -> u8 {
        (u8::from(a) << 1) | u8::from(b)
    }

    /// Feed one sample; returns +1 / -1 when a full detent completes.
    pub fn sample(&mut self, a: bool, b: bool) -> i8 {
        let new = Self::encode(a, b);
        let step = TABLE[usize::from(self.state << 2 | new)];
        self.state = new;
        self.acc += step;
        if self.acc >= self.per_detent {
            self.acc = 0;
            1
        } else if self.acc <= -self.per_detent {
            self.acc = 0;
            -1
        } else {
            0
        }
    }
}

/// Integrating debouncer: the output changes only after the input has
/// held a new level for `hold_ms`.
#[derive(Clone, Debug)]
pub struct Debouncer {
    stable: bool,
    candidate: bool,
    since: u64,
    hold_ms: u64,
}

impl Debouncer {
    #[must_use]
    pub fn new(level: bool, hold_ms: u64) -> Self {
        Self {
            stable: level,
            candidate: level,
            since: 0,
            hold_ms,
        }
    }

    /// Returns `Some(new_level)` on a debounced edge.
    pub fn sample(&mut self, level: bool, now_ms: u64) -> Option<bool> {
        if level != self.candidate {
            self.candidate = level;
            self.since = now_ms;
        }
        if self.candidate != self.stable && now_ms.saturating_sub(self.since) >= self.hold_ms {
            self.stable = self.candidate;
            return Some(self.stable);
        }
        None
    }

    #[must_use]
    pub fn level(&self) -> bool {
        self.stable
    }
}

pub const LONG_PRESS_MS: u64 = 1_000;
pub const SETUP_PRESS_MS: u64 = 8_000;
pub const DEBOUNCE_MS: u64 = 15;

/// What the user did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// Knob turned by this many detents (positive = clockwise).
    Turn(i32),
    ShortPress,
    LongPress,
    /// Held for [`SETUP_PRESS_MS`]: fires while still held.
    SetupPress,
    /// Toggle switch moved; `true` = display on.
    Toggle(bool),
}

/// All controls together. Pins are active-low (pressed / on = `false`
/// level), matching the pull-ups on the controls board.
#[derive(Clone, Debug)]
pub struct Controls {
    quad: Quadrature,
    button: Debouncer,
    toggle: Debouncer,
    pressed_at: Option<u64>,
    setup_fired: bool,
}

/// One sample of every control pin (raw GPIO levels).
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub enc_a: bool,
    pub enc_b: bool,
    pub enc_sw: bool,
    pub toggle: bool,
}

impl Controls {
    #[must_use]
    pub fn new(initial: Sample, per_detent: u8) -> Self {
        Self {
            quad: Quadrature::new(per_detent, initial.enc_a, initial.enc_b),
            button: Debouncer::new(initial.enc_sw, DEBOUNCE_MS),
            toggle: Debouncer::new(initial.toggle, DEBOUNCE_MS * 2),
            pressed_at: None,
            setup_fired: false,
        }
    }

    /// Feed one sample, push gestures into `out`.
    pub fn sample(&mut self, s: Sample, now_ms: u64, out: &mut Vec<Gesture>) {
        let d = self.quad.sample(s.enc_a, s.enc_b);
        if d != 0 {
            // Coalesce with a turn queued in the same poll batch.
            if let Some(Gesture::Turn(n)) = out.last_mut() {
                *n += i32::from(d);
            } else {
                out.push(Gesture::Turn(i32::from(d)));
            }
        }
        match self.button.sample(s.enc_sw, now_ms) {
            Some(false) => {
                self.pressed_at = Some(now_ms);
                self.setup_fired = false;
            }
            Some(true) => {
                if let Some(t) = self.pressed_at.take() {
                    let held = now_ms.saturating_sub(t);
                    if self.setup_fired {
                        // Already acted while held.
                    } else if held >= LONG_PRESS_MS {
                        out.push(Gesture::LongPress);
                    } else {
                        out.push(Gesture::ShortPress);
                    }
                }
            }
            None => {}
        }
        if let Some(t) = self.pressed_at {
            if !self.setup_fired && now_ms.saturating_sub(t) >= SETUP_PRESS_MS {
                self.setup_fired = true;
                out.push(Gesture::SetupPress);
            }
        }
        if let Some(level) = self.toggle.sample(s.toggle, now_ms) {
            out.push(Gesture::Toggle(!level));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Gray sequence for one clockwise detent starting at 11 (detent
    /// rest position of an EC11 with pull-ups).
    const CW: [(bool, bool); 4] = [(false, true), (false, false), (true, false), (true, true)];

    fn turn(q: &mut Quadrature, seq: &[(bool, bool)]) -> i32 {
        seq.iter().map(|&(a, b)| i32::from(q.sample(a, b))).sum()
    }

    #[test]
    fn one_detent_each_way() {
        let mut q = Quadrature::new(4, true, true);
        assert_eq!(turn(&mut q, &CW), 1);
        let ccw: Vec<_> = CW.iter().rev().skip(1).copied().chain([(true, true)]).collect();
        assert_eq!(turn(&mut q, &ccw), -1);
    }

    #[test]
    fn contact_bounce_does_not_add_steps() {
        let mut q = Quadrature::new(4, true, true);
        // Bounce on the first edge: 11 -> 01 -> 11 -> 01, then continue.
        let seq = [
            (false, true),
            (true, true),
            (false, true),
            (false, false),
            (true, false),
            (true, true),
        ];
        assert_eq!(turn(&mut q, &seq), 1);
    }

    #[test]
    fn invalid_double_transitions_are_ignored() {
        let mut q = Quadrature::new(4, true, true);
        // 11 -> 00 skips a state: no direction can be inferred.
        assert_eq!(turn(&mut q, &[(false, false), (true, true), (false, false)]), 0);
    }

    #[test]
    fn half_detent_encoders() {
        let mut q = Quadrature::new(2, true, true);
        assert_eq!(turn(&mut q, &CW), 2);
    }

    #[test]
    fn debouncer_needs_a_stable_level() {
        let mut d = Debouncer::new(true, 15);
        assert_eq!(d.sample(false, 0), None);
        assert_eq!(d.sample(true, 5), None); // bounce
        assert_eq!(d.sample(false, 6), None);
        assert_eq!(d.sample(false, 20), None);
        assert_eq!(d.sample(false, 21), Some(false));
        assert_eq!(d.sample(false, 100), None);
    }

    fn idle() -> Sample {
        Sample {
            enc_a: true,
            enc_b: true,
            enc_sw: true,
            toggle: true,
        }
    }

    fn run(c: &mut Controls, samples: &[(u64, Sample)]) -> Vec<Gesture> {
        let mut out = Vec::new();
        for &(t, s) in samples {
            c.sample(s, t, &mut out);
        }
        out
    }

    fn press(from: u64, for_ms: u64) -> Vec<(u64, Sample)> {
        let down = Sample {
            enc_sw: false,
            ..idle()
        };
        let mut v: Vec<(u64, Sample)> = (from..from + for_ms).map(|t| (t, down)).collect();
        v.extend((from + for_ms..from + for_ms + 50).map(|t| (t, idle())));
        v
    }

    #[test]
    fn short_long_and_setup_presses() {
        let mut c = Controls::new(idle(), 4);
        assert_eq!(run(&mut c, &press(0, 200)), vec![Gesture::ShortPress]);
        assert_eq!(run(&mut c, &press(1000, 1500)), vec![Gesture::LongPress]);
        assert_eq!(run(&mut c, &press(5000, 9000)), vec![Gesture::SetupPress]);
    }

    #[test]
    fn toggle_edges_only() {
        let mut c = Controls::new(idle(), 4);
        let off = Sample {
            toggle: false,
            ..idle()
        };
        let samples: Vec<_> = (0..100).map(|t| (t, off)).collect();
        // Level low = switch closed = display on.
        assert_eq!(run(&mut c, &samples), vec![Gesture::Toggle(true)]);
        let samples: Vec<_> = (100..200).map(|t| (t, idle())).collect();
        assert_eq!(run(&mut c, &samples), vec![Gesture::Toggle(false)]);
    }

    #[test]
    fn turns_coalesce_within_a_batch() {
        let mut c = Controls::new(idle(), 4);
        let mut samples = Vec::new();
        for i in 0..3u64 {
            for (k, &(a, b)) in CW.iter().enumerate() {
                samples.push((i * 4 + k as u64, Sample { enc_a: a, enc_b: b, ..idle() }));
            }
        }
        assert_eq!(run(&mut c, &samples), vec![Gesture::Turn(3)]);
    }

    proptest! {
        /// Any number of clean detents in one direction decode exactly.
        #[test]
        fn clean_rotation_decodes_exactly(n in 0usize..50, cw in any::<bool>()) {
            let mut q = Quadrature::new(4, true, true);
            let one: Vec<(bool, bool)> = if cw {
                CW.to_vec()
            } else {
                vec![(true, false), (false, false), (false, true), (true, true)]
            };
            let mut total = 0;
            for _ in 0..n {
                total += turn(&mut q, &one);
            }
            prop_assert_eq!(total, if cw { n as i32 } else { -(n as i32) });
        }

        /// Random noise never produces more detents than transitions/4.
        #[test]
        fn noise_is_bounded(seq in proptest::collection::vec((any::<bool>(), any::<bool>()), 0..200)) {
            let mut q = Quadrature::new(4, true, true);
            let total = turn(&mut q, &seq).unsigned_abs() as usize;
            prop_assert!(total <= seq.len() / 4 + 1);
        }
    }
}
