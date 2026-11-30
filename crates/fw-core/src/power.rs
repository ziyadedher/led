//! USB-C source detection and the panel current limiter.
//!
//! # CC classification
//!
//! The board terminates CC1/CC2 with 5.1 kOhm Rd and reads both on ADC1.
//! A Type-C source advertises its current with its Rp pull-up, which
//! appears across our Rd as (Type-C spec, sink thresholds):
//!
//! | vRd on the active CC | Advertisement          |
//! |----------------------|------------------------|
//! | < 0.20 V             | nothing attached (vRa) |
//! | 0.20 - 0.66 V        | Default USB power      |
//! | 0.66 - 1.23 V        | 1.5 A                  |
//! | > 1.23 V             | 3.0 A                  |
//!
//! Only one CC line carries Rp (the other is VCONN/open), so we take the
//! higher of the two. Readings are debounced (spec tCCDebounce is
//! 100-200 ms) before the budget changes, and a Default reading is
//! treated as 500 mA (USB 2.0) since we can't tell 900 mA USB 3 apart.
//!
//! # Current model
//!
//! The panel is a constant-current design: each lit LED channel draws a
//! fixed current while its row is selected and OE is asserted, so
//!
//! ```text
//! I_panel = I_quiescent + I_full_white * load / (3 * 4096) * dim_duty
//! ```
//!
//! where `load` is the gamma-corrected sum of all channel values in
//! units of one fully-on channel ([`crate::gamma::Lut::linear_load`]),
//! and `dim_duty` is the fraction of the maximum OE window in use.
//! `I_full_white` is the panel's draw at full white with this firmware's
//! OE timing (all planes set, full window). The defaults are estimates
//! (the controller design budgets ~2.5 A at full white for the Adafruit
//! 5362 64x64 P2; Adafruit specs these panels at up to ~4 A, which
//! includes the longer duty of other drivers): measure with a USB power
//! meter on a full-white test pattern and set `LED_PANEL_FULL_WHITE_MA`.
//!
//! The limiter computes, every frame, the largest `dim` that keeps the
//! estimate within `budget - logic - margin`, dropping immediately and
//! recovering slowly (no visible pumping on flashing content).

use crate::hub75::DIM_FULL;

/// What the USB-C source advertises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CcAdvertisement {
    /// Below vRa: nothing attached, or no CC sense on this board.
    Open,
    Default,
    Current1A5,
    Current3A0,
}

impl CcAdvertisement {
    /// Current the source promises at 5 V, in mA (`None` = unknown).
    #[must_use]
    pub fn budget_ma(self) -> Option<u32> {
        match self {
            Self::Open => None,
            Self::Default => Some(500),
            Self::Current1A5 => Some(1500),
            Self::Current3A0 => Some(3000),
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Default => "default",
            Self::Current1A5 => "1.5A",
            Self::Current3A0 => "3A",
        }
    }
}

/// Spec sink thresholds, millivolts.
pub const V_RA_MAX_MV: u32 = 200;
pub const V_RD_USB_MAX_MV: u32 = 660;
pub const V_RD_1A5_MAX_MV: u32 = 1230;

/// Classify one pair of CC readings (millivolts).
#[must_use]
pub fn classify_cc(cc1_mv: u32, cc2_mv: u32) -> CcAdvertisement {
    let v = cc1_mv.max(cc2_mv);
    if v < V_RA_MAX_MV {
        CcAdvertisement::Open
    } else if v < V_RD_USB_MAX_MV {
        CcAdvertisement::Default
    } else if v < V_RD_1A5_MAX_MV {
        CcAdvertisement::Current1A5
    } else {
        CcAdvertisement::Current3A0
    }
}

/// Requires `needed` consecutive identical classifications before the
/// reported advertisement changes. Sample every ~50 ms with `needed = 4`
/// for ~200 ms (tCCDebounce max).
#[derive(Clone, Debug)]
pub struct CcDebouncer {
    needed: u8,
    candidate: CcAdvertisement,
    count: u8,
    stable: Option<CcAdvertisement>,
}

impl CcDebouncer {
    #[must_use]
    pub fn new(needed: u8) -> Self {
        Self {
            needed: needed.max(1),
            candidate: CcAdvertisement::Open,
            count: 0,
            stable: None,
        }
    }

    /// Feed one reading; returns the debounced value (`None` until the
    /// first stable reading).
    pub fn feed(&mut self, cc1_mv: u32, cc2_mv: u32) -> Option<CcAdvertisement> {
        let c = classify_cc(cc1_mv, cc2_mv);
        if c == self.candidate {
            self.count = self.count.saturating_add(1);
        } else {
            self.candidate = c;
            self.count = 1;
        }
        if self.count >= self.needed {
            self.stable = Some(c);
        }
        self.stable
    }

    #[must_use]
    pub fn stable(&self) -> Option<CcAdvertisement> {
        self.stable
    }
}

/// Electrical constants of the current model (all mA at 5 V).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurrentModel {
    /// Panel driver ICs with all LEDs off.
    pub panel_quiescent_ma: u32,
    /// Panel at full white, full OE window.
    pub panel_full_white_ma: u32,
    /// ESP32-S3 + Wi-Fi peak + LDO, when powered from the same source.
    pub logic_ma: u32,
    /// Headroom kept free (source tolerance, VBUS droop).
    pub margin_ma: u32,
}

impl Default for CurrentModel {
    fn default() -> Self {
        Self {
            panel_quiescent_ma: 60,
            panel_full_white_ma: 2500,
            logic_ma: 250,
            margin_ma: 100,
        }
    }
}

/// Channels on the panel (64 x 64 x RGB).
pub const PANEL_CHANNELS: f32 = 3.0 * 4096.0;

impl CurrentModel {
    /// Estimated panel current for a frame with linear `load` at `dim`.
    #[must_use]
    pub fn panel_ma(&self, load: f32, dim: u16) -> f32 {
        let frac = (load / PANEL_CHANNELS).clamp(0.0, 1.0);
        self.panel_quiescent_ma as f32
            + self.panel_full_white_ma as f32 * frac * f32::from(dim.min(DIM_FULL)) / f32::from(DIM_FULL)
    }

    /// Largest `dim` (Q8) whose estimate fits `budget_ma`.
    #[must_use]
    pub fn max_dim(&self, budget_ma: u32, load: f32) -> u16 {
        let avail = budget_ma as f32
            - self.logic_ma as f32
            - self.margin_ma as f32
            - self.panel_quiescent_ma as f32;
        if avail <= 0.0 {
            return 0;
        }
        let frac = (load / PANEL_CHANNELS).clamp(0.0, 1.0);
        let full = self.panel_full_white_ma as f32 * frac;
        if full <= avail {
            DIM_FULL
        } else {
            ((avail / full) * f32::from(DIM_FULL)) as u16
        }
    }
}

/// Where the power budget comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetConfig {
    /// Budget when the CC lines don't tell us (DevKit, or a dumb
    /// USB-A-to-C cable which reads Open/Default): the rating of the
    /// supply actually feeding the panel.
    pub fallback_ma: u32,
    /// Logic shares the panel's supply (true on the controller board;
    /// false on the DevKit where the panel has its own 5 V brick).
    pub logic_on_supply: bool,
}

/// Budget for the panel's supply given a (debounced) CC reading.
#[must_use]
pub fn budget_ma(cfg: &BudgetConfig, cc: Option<CcAdvertisement>) -> u32 {
    match cc.and_then(CcAdvertisement::budget_ma) {
        Some(ma) => ma,
        None => cfg.fallback_ma,
    }
}

/// Per-frame limiter: instant attack, slow release.
#[derive(Clone, Debug)]
pub struct Limiter {
    pub model: CurrentModel,
    dim: u16,
    /// Dim steps (Q8) recovered per frame.
    pub release_per_frame: u16,
}

impl Limiter {
    #[must_use]
    pub fn new(model: CurrentModel) -> Self {
        Self {
            model,
            dim: DIM_FULL,
            release_per_frame: 2,
        }
    }

    /// Dim to use for a frame with linear `load` under `budget_ma`.
    pub fn update(&mut self, budget_ma: u32, load: f32, logic_on_supply: bool) -> u16 {
        let model = if logic_on_supply {
            self.model
        } else {
            CurrentModel {
                logic_ma: 0,
                ..self.model
            }
        };
        let target = model.max_dim(budget_ma, load);
        self.dim = if target < self.dim {
            target
        } else {
            self.dim.saturating_add(self.release_per_frame).min(target)
        };
        self.dim
    }

    #[must_use]
    pub fn dim(&self) -> u16 {
        self.dim
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn classification_follows_type_c_thresholds() {
        assert_eq!(classify_cc(0, 0), CcAdvertisement::Open);
        assert_eq!(classify_cc(199, 0), CcAdvertisement::Open);
        // Default USB Rp (56k to 5 V, or 80 uA) across 5.1k: ~0.42 V.
        assert_eq!(classify_cc(420, 0), CcAdvertisement::Default);
        assert_eq!(classify_cc(0, 659), CcAdvertisement::Default);
        // 1.5 A Rp (22k / 180 uA): ~0.92 V.
        assert_eq!(classify_cc(0, 920), CcAdvertisement::Current1A5);
        assert_eq!(classify_cc(1229, 0), CcAdvertisement::Current1A5);
        // 3.0 A Rp (10k / 330 uA): ~1.68 V.
        assert_eq!(classify_cc(1680, 3), CcAdvertisement::Current3A0);
        // The higher line wins (cable orientation doesn't matter).
        assert_eq!(classify_cc(1680, 420), CcAdvertisement::Current3A0);
    }

    #[test]
    fn debouncer_needs_consecutive_agreement() {
        let mut d = CcDebouncer::new(3);
        assert_eq!(d.feed(1680, 0), None);
        assert_eq!(d.feed(1680, 0), None);
        assert_eq!(d.feed(1680, 0), Some(CcAdvertisement::Current3A0));
        // A glitch doesn't change the stable value...
        assert_eq!(d.feed(420, 0), Some(CcAdvertisement::Current3A0));
        assert_eq!(d.feed(1680, 0), Some(CcAdvertisement::Current3A0));
        // ...a sustained change does.
        d.feed(920, 0);
        d.feed(920, 0);
        assert_eq!(d.feed(920, 0), Some(CcAdvertisement::Current1A5));
    }

    #[test]
    fn budget_falls_back_when_cc_unknown() {
        let cfg = BudgetConfig {
            fallback_ma: 4000,
            logic_on_supply: false,
        };
        assert_eq!(budget_ma(&cfg, None), 4000);
        assert_eq!(budget_ma(&cfg, Some(CcAdvertisement::Open)), 4000);
        assert_eq!(budget_ma(&cfg, Some(CcAdvertisement::Default)), 500);
        assert_eq!(budget_ma(&cfg, Some(CcAdvertisement::Current3A0)), 3000);
    }

    #[test]
    fn model_examples() {
        let m = CurrentModel::default();
        // Full white at full dim: quiescent + full white.
        assert_eq!(m.panel_ma(PANEL_CHANNELS, DIM_FULL), 2560.0);
        // Black costs only quiescent.
        assert_eq!(m.panel_ma(0.0, DIM_FULL), 60.0);
        // 3 A source: 3000 - 250 - 100 - 60 = 2590 available: full
        // white fits.
        assert_eq!(m.max_dim(3000, PANEL_CHANNELS), DIM_FULL);
        // 1.5 A: 1090 available, full white capped to ~43%.
        let d = m.max_dim(1500, PANEL_CHANNELS);
        assert!((108..=112).contains(&d), "dim {d}");
        // Default USB: 90 mA for the panel. Full white is nearly dark,
        // but a sparse clock face (2% load, ~50 mA) runs uncapped.
        assert!(m.max_dim(500, PANEL_CHANNELS) < 10);
        assert_eq!(m.max_dim(500, PANEL_CHANNELS * 0.02), DIM_FULL);
        // Typical sparse content (10% load) runs uncapped on 1.5 A.
        assert_eq!(m.max_dim(1500, PANEL_CHANNELS * 0.1), DIM_FULL);
        // Budget below fixed costs: dark.
        assert_eq!(m.max_dim(300, 1.0), 0);
    }

    #[test]
    fn limiter_attacks_fast_and_releases_slowly() {
        let mut l = Limiter::new(CurrentModel::default());
        assert_eq!(l.update(1500, 0.0, true), DIM_FULL);
        let capped = l.update(1500, PANEL_CHANNELS, true);
        assert!(capped < 128, "full white on 1.5 A must be capped hard: {capped}");
        // Content goes black: dim creeps back up, not instantly.
        let next = l.update(1500, 0.0, true);
        assert_eq!(next, capped + 2);
        for _ in 0..200 {
            l.update(1500, 0.0, true);
        }
        assert_eq!(l.dim(), DIM_FULL);
    }

    proptest! {
        /// The limiter's choice never exceeds the budget (model-wise).
        #[test]
        fn limited_frames_fit_the_budget(
            budget in 600u32..5000,
            load in 0.0f32..PANEL_CHANNELS,
        ) {
            let m = CurrentModel::default();
            let dim = m.max_dim(budget, load);
            let total = m.panel_ma(load, dim) + (m.logic_ma + m.margin_ma) as f32;
            prop_assert!(total <= budget as f32 + 1.0, "total {total} > budget {budget}");
        }

        /// More budget never means a darker panel.
        #[test]
        fn max_dim_monotonic_in_budget(budget in 0u32..5000, load in 0.0f32..PANEL_CHANNELS) {
            let m = CurrentModel::default();
            prop_assert!(m.max_dim(budget + 100, load) >= m.max_dim(budget, load));
        }
    }
}
