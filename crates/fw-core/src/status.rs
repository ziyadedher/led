//! Status LED patterns.
//!
//! | State                         | Plain LED             | RGB LED (DevKit) |
//! |-------------------------------|-----------------------|------------------|
//! | Wi-Fi setup portal open       | slow blink (1 Hz)     | blue blink       |
//! | Connecting to Wi-Fi           | fast blink (4 Hz)     | amber blink      |
//! | Wi-Fi up, Supabase not synced | double blink          | amber steady     |
//! | Synced                        | dim steady            | green, dim       |
//! | Sync failing                  | short blip every 2 s  | red blip         |
//! | OTA in progress               | breathing             | purple breathing |
//! | Offline bring-up image        | dim steady            | cyan, dim        |

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Setup,
    Connecting,
    Online,
    Synced,
    SyncError,
    Updating,
}

/// LED output: brightness 0..=255 and an RGB hint for colour LEDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Output {
    pub level: u8,
    pub rgb: [u8; 3],
}

impl Output {
    /// The RGB colour scaled by `level`, for a WS2812.
    #[must_use]
    pub fn scaled(&self) -> [u8; 3] {
        self.rgb.map(|c| ((u16::from(c) * u16::from(self.level)) / 255) as u8)
    }
}

const BLUE: [u8; 3] = [0, 40, 255];
const AMBER: [u8; 3] = [255, 120, 0];
const GREEN: [u8; 3] = [0, 255, 40];
const RED: [u8; 3] = [255, 0, 0];
const PURPLE: [u8; 3] = [160, 0, 255];

/// Pattern value at monotonic time `t_ms`.
#[must_use]
pub fn output(state: State, t_ms: u64) -> Output {
    let on = |level: u8, rgb| Output { level, rgb };
    let off = |rgb| Output { level: 0, rgb };
    match state {
        State::Setup => {
            if t_ms % 1000 < 500 { on(255, BLUE) } else { off(BLUE) }
        }
        State::Connecting => {
            if t_ms % 250 < 125 { on(255, AMBER) } else { off(AMBER) }
        }
        State::Online => {
            let p = t_ms % 1500;
            if p < 100 || (200..300).contains(&p) { on(255, AMBER) } else { off(AMBER) }
        }
        State::Synced => on(40, GREEN),
        State::SyncError => {
            if t_ms % 2000 < 80 { on(255, RED) } else { off(RED) }
        }
        State::Updating => {
            let p = (t_ms % 2000) as i64;
            let tri = if p < 1000 { p } else { 2000 - p };
            on((tri * 255 / 1000) as u8, PURPLE)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn duty(state: State) -> f32 {
        (0..10_000u64).filter(|&t| output(state, t).level > 0).count() as f32 / 10_000.0
    }

    #[test]
    fn patterns_are_distinguishable() {
        assert!((duty(State::Setup) - 0.5).abs() < 0.01);
        assert!((duty(State::Connecting) - 0.5).abs() < 0.01);
        assert!(duty(State::Online) < 0.2);
        assert_eq!(duty(State::Synced), 1.0);
        assert!(duty(State::SyncError) < 0.05);
        assert_eq!(output(State::Synced, 0).level, 40, "steady state is dim");
        assert_eq!(output(State::Updating, 1000).level, 255);
        assert_eq!(output(State::Updating, 0).level, 0);
    }

    #[test]
    fn scaled_colour() {
        let o = Output { level: 128, rgb: [255, 0, 100] };
        assert_eq!(o.scaled(), [128, 0, 50]);
    }
}
