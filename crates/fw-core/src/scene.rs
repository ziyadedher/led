//! Panel state -> display-core [`Mode`], per frame.
//!
//! Mirrors the Pi driver's `build_mode` (crates/driver/src/display.rs)
//! with two differences that matter on a microcontroller:
//!
//! * `mode_config` is parsed once, when sync delivers it, into a
//!   [`PreparedMode`] holding the typed config. The JSON is never kept as
//!   a `serde_json::Value` tree (a 3.5 MB gif would be ~16 MB of tree).
//! * Time is injected (Unix ms from SNTP) instead of read from the OS;
//!   with no system time zone, a panel without `timezone` shows UTC.

use std::sync::Arc;

use display_core::{
    aquarium::AquariumSceneConfig,
    boot::BootScene,
    city::CitySceneConfig,
    clock::{ClockSceneConfig, ClockTime},
    fire::FireScene,
    fireworks::FireworksScene,
    fluid::FluidConfig,
    fx::FxScene,
    gif::GifScene,
    image::ImageScene,
    lava::LavaScene,
    life::{Lattice, LifeSceneConfig},
    maze::MazeConfig,
    physarum::PhysarumConfig,
    plasma::PlasmaScene,
    pong::{PongSceneConfig, PongTime},
    rain::RainScene,
    rd::RdConfig,
    sand::SandConfig,
    setup::SetupScene,
    shapes::ShapesScene,
    sky::SkySceneConfig,
    sort::SortConfig,
    starfield::StarfieldScene,
    swarm::SwarmConfig,
    test::TestScene,
    tetris::TetrisSceneConfig,
    text::{MarqueeOptions, Rgb, TextEntry, TextEntryColor, TextEntryOptions, TextScene},
    warp::WarpScene,
    LocalTime, Mode,
};
use serde::Deserialize;

use crate::time;

/// `mode_config` parsed for its mode. Cheap to clone (big payloads are
/// behind `Arc`).
#[derive(Clone, Debug)]
pub enum PreparedMode {
    Text,
    Clock(ClockSceneConfig),
    Life(LifeSceneConfig),
    Image(Arc<ImageScene>),
    Gif(Arc<GifScene>),
    Shapes(ShapesScene),
    Test(TestScene),
    Plasma(PlasmaScene),
    Fire(FireScene),
    Rain(RainScene),
    Starfield(StarfieldScene),
    Lava(LavaScene),
    Warp(WarpScene),
    Fx(FxScene),
    Sky(SkySceneConfig),
    Pong(PongSceneConfig),
    Tetris(TetrisSceneConfig),
    Aquarium(AquariumSceneConfig),
    City(CitySceneConfig),
    Fireworks(FireworksScene),
    Physarum(PhysarumConfig),
    Rd(RdConfig),
    Fluid(FluidConfig),
    Sand(SandConfig),
    Swarm(SwarmConfig),
    Maze(MazeConfig),
    Sort(SortConfig),
}

/// Every `panels.mode` value the renderer knows (anything else renders
/// as text, like the Pi driver).
pub const MODES: &[&str] = &[
    "text", "clock", "life", "image", "paint", "gif", "shapes", "test", "plasma", "fire", "rain",
    "starfield", "lava", "warp", "fx", "sky", "pong", "tetris", "aquarium", "city", "fireworks",
    "physarum", "rd", "fluid", "sand", "swarm", "maze", "sort",
];

/// Lenient parse: a malformed or mismatched config renders the mode's
/// defaults rather than nothing (same as the driver's
/// `unwrap_or_default`).
fn cfg<'a, T: Deserialize<'a> + Default>(raw: Option<&'a str>) -> T {
    raw.and_then(|r| serde_json::from_str(r).ok()).unwrap_or_default()
}

impl PreparedMode {
    /// Parse `mode_config` (raw JSON text, `None` = absent) for `mode`.
    #[must_use]
    pub fn parse(mode: &str, raw: Option<&str>) -> Self {
        match mode {
            "clock" => Self::Clock(cfg(raw)),
            "life" => Self::Life(cfg(raw)),
            "image" | "paint" => Self::Image(Arc::new(cfg(raw))),
            "gif" => Self::Gif(Arc::new(cfg(raw))),
            "shapes" => Self::Shapes(cfg(raw)),
            "test" => Self::Test(cfg(raw)),
            "plasma" => Self::Plasma(cfg(raw)),
            "fire" => Self::Fire(cfg(raw)),
            "rain" => Self::Rain(cfg(raw)),
            "starfield" => Self::Starfield(cfg(raw)),
            "lava" => Self::Lava(cfg(raw)),
            "warp" => Self::Warp(cfg(raw)),
            "fx" => Self::Fx(cfg(raw)),
            "sky" => Self::Sky(cfg(raw)),
            "pong" => Self::Pong(cfg(raw)),
            "tetris" => Self::Tetris(cfg(raw)),
            "aquarium" => Self::Aquarium(cfg(raw)),
            "city" => Self::City(cfg(raw)),
            "fireworks" => Self::Fireworks(cfg(raw)),
            "physarum" => Self::Physarum(cfg(raw)),
            "rd" => Self::Rd(cfg(raw)),
            "fluid" => Self::Fluid(cfg(raw)),
            "sand" => Self::Sand(cfg(raw)),
            "swarm" => Self::Swarm(cfg(raw)),
            "maze" => Self::Maze(cfg(raw)),
            "sort" => Self::Sort(cfg(raw)),
            _ => Self::Text,
        }
    }

    /// Payloads too big to keep a raw copy of for mode cycling.
    #[must_use]
    pub fn is_bitmap(mode: &str) -> bool {
        matches!(mode, "image" | "paint" | "gif")
    }
}

/// What the renderer needs from the synced panel state.
#[derive(Clone, Debug)]
pub struct PanelView {
    /// False until sync has resolved the panel (shows the boot scene).
    pub resolved: bool,
    pub mode: Arc<PreparedMode>,
    pub entries: Arc<Vec<TextEntry>>,
    pub scroll: i32,
    pub is_paused: bool,
    pub timezone: Option<String>,
}

impl Default for PanelView {
    fn default() -> Self {
        Self {
            resolved: false,
            mode: Arc::new(PreparedMode::Text),
            entries: Arc::new(Vec::new()),
            scroll: 0,
            is_paused: false,
            timezone: None,
        }
    }
}

/// Scene-animation clock: 60 steps per second of wall time, frozen
/// while paused/off (integer port of the driver's `StepClock`).
#[derive(Clone, Debug, Default)]
pub struct StepClock {
    acc_ms: u64,
    last_ms: Option<u64>,
}

impl StepClock {
    /// Advance to `now_ms` (monotonic) and return the step.
    pub fn tick(&mut self, now_ms: u64, frozen: bool) -> usize {
        let dt = self.last_ms.map_or(0, |l| now_ms.saturating_sub(l).min(250));
        self.last_ms = Some(now_ms);
        if !frozen {
            self.acc_ms += dt;
        }
        (self.acc_ms * 60 / 1000) as usize
    }
}

/// xorshift32: the only randomness the firmware's life mode needs.
#[derive(Clone, Debug)]
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
}

const LIFE_RESEED_GENERATIONS: u32 = 1500;

struct LifeState {
    lattice: Lattice,
    last_step: usize,
    generations: u32,
    recent: [u32; 4],
    rng: Rng,
}

impl LifeState {
    fn new(step: usize, seed: u32) -> Self {
        let mut s = Self {
            lattice: Lattice::new(64, 64),
            last_step: step,
            generations: 0,
            recent: [0; 4],
            rng: Rng(seed | 1),
        };
        s.reseed();
        s
    }

    fn reseed(&mut self) {
        for y in 0..64 {
            for x in 0..64 {
                // ~28% live density (matches the driver).
                let alive = self.rng.next() % 100 < 28;
                self.lattice.set(x, y, alive);
            }
        }
        self.generations = 0;
        self.recent = [0; 4];
    }

    fn advance(&mut self) {
        self.lattice = self.lattice.step();
        self.generations += 1;
        self.recent.rotate_left(1);
        self.recent[3] = self.lattice.population();
        let p = self.recent;
        let warmed = p[0] != 0;
        let period1 = p[0] == p[1] && p[1] == p[2] && p[2] == p[3];
        let period2 = p[0] == p[2] && p[1] == p[3] && p[0] != p[1];
        if (warmed && (period1 || period2))
            || self.generations >= LIFE_RESEED_GENERATIONS
            || self.lattice.population() < 5
        {
            self.reseed();
        }
    }
}

/// Per-render-loop state that turns a [`PanelView`] into a [`Mode`].
#[derive(Default)]
pub struct SceneBuilder {
    life: Option<LifeState>,
    frozen_clock: Option<ClockTime>,
    frozen_local: Option<LocalTime>,
}

impl SceneBuilder {
    /// Build this frame's mode. `unix_ms` is wall time (may be unsynced).
    pub fn build(
        &mut self,
        view: &PanelView,
        step: usize,
        unix_ms: i64,
        setup: Option<&SetupScene>,
    ) -> Mode {
        if let Some(s) = setup {
            self.life = None;
            return Mode::Setup(s.clone());
        }
        if !view.resolved {
            self.life = None;
            return Mode::Boot(BootScene::default());
        }
        let tz = view.timezone.as_deref();
        let paused = view.is_paused;
        if !matches!(*view.mode, PreparedMode::Life(_)) {
            self.life = None;
        }
        match &*view.mode {
            PreparedMode::Text => Mode::Text(TextScene {
                entries: (*view.entries).clone(),
                scroll: view.scroll,
            }),
            PreparedMode::Clock(c) => {
                let zone = c.timezone.as_deref().or(tz);
                let now = self.clock(paused, unix_ms, zone);
                Mode::Clock(c.clone().into_frame(now))
            }
            PreparedMode::Life(c) => {
                let interval = (c.step_interval_frames.max(1)) as usize;
                #[allow(clippy::cast_possible_truncation)]
                let seed = (unix_ms as u32) ^ 0x9e37_79b9;
                let s = self.life.get_or_insert_with(|| LifeState::new(step, seed));
                // Bounded catch-up: the step clock clamps elapsed time.
                let mut n = 0;
                while step.saturating_sub(s.last_step) >= interval && n < 30 {
                    s.last_step += interval;
                    s.advance();
                    n += 1;
                }
                if n == 30 {
                    s.last_step = step;
                }
                Mode::Life(c.clone().into_frame(&s.lattice))
            }
            PreparedMode::Image(i) => Mode::Image(i.clone()),
            PreparedMode::Gif(g) => Mode::Gif(g.clone()),
            PreparedMode::Shapes(s) => Mode::Shapes(s.clone()),
            PreparedMode::Test(t) => Mode::Test(t.clone()),
            PreparedMode::Plasma(p) => Mode::Plasma(p.clone()),
            PreparedMode::Fire(f) => Mode::Fire(f.clone()),
            PreparedMode::Rain(r) => Mode::Rain(r.clone()),
            PreparedMode::Starfield(s) => Mode::Starfield(s.clone()),
            PreparedMode::Lava(l) => Mode::Lava(l.clone()),
            PreparedMode::Warp(w) => Mode::Warp(w.clone()),
            PreparedMode::Fx(f) => Mode::Fx(f.clone()),
            PreparedMode::Sky(c) => {
                // Sky math is UTC-based.
                let now = time::local(unix_ms, None).sky();
                Mode::Sky(c.clone().into_frame(now))
            }
            PreparedMode::Pong(c) => {
                let l = time::local(unix_ms, tz);
                Mode::Pong(c.clone().into_frame(PongTime {
                    hour: l.hour,
                    minute: l.minute,
                    second: l.second,
                }))
            }
            PreparedMode::Tetris(c) => {
                let now = self.local(paused, unix_ms, c.timezone.as_deref().or(tz));
                Mode::Tetris(c.clone().into_frame(now))
            }
            PreparedMode::Aquarium(c) => {
                let now = self.local(paused, unix_ms, c.timezone.as_deref().or(tz));
                Mode::Aquarium(c.clone().into_frame(now))
            }
            PreparedMode::City(c) => {
                let now = self.local(paused, unix_ms, c.timezone.as_deref().or(tz));
                Mode::City(c.clone().into_frame(now))
            }
            PreparedMode::Fireworks(f) => Mode::Fireworks(f.clone()),
            PreparedMode::Physarum(c) => Mode::Physarum(c.clone()),
            PreparedMode::Rd(c) => Mode::Rd(c.clone()),
            PreparedMode::Fluid(c) => Mode::Fluid(c.clone()),
            PreparedMode::Sand(c) => Mode::Sand(c.clone()),
            PreparedMode::Swarm(c) => Mode::Swarm(c.clone()),
            PreparedMode::Maze(c) => Mode::Maze(c.clone()),
            PreparedMode::Sort(c) => Mode::Sort(c.clone()),
        }
    }

    /// Wall clock, frozen while paused (like every animated mode).
    fn clock(&mut self, paused: bool, unix_ms: i64, tz: Option<&str>) -> ClockTime {
        if paused {
            if let Some(t) = self.frozen_clock {
                return t;
            }
        }
        let t = time::local(unix_ms, tz).clock();
        self.frozen_clock = Some(t);
        t
    }

    fn local(&mut self, paused: bool, unix_ms: i64, tz: Option<&str>) -> LocalTime {
        if paused {
            if let Some(t) = self.frozen_local {
                return t;
            }
        }
        let t = time::local(unix_ms, tz).local_time();
        self.frozen_local = Some(t);
        t
    }

    /// Drop per-mode state after a renderer panic.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Modes the encoder push-button cycles through: the config-light ones
/// (bitmap modes need an upload, so they're dash-only).
pub const CYCLE: &[&str] = &[
    "text", "clock", "sky", "pong", "tetris", "aquarium", "city", "plasma", "fire", "lava", "warp",
    "starfield", "rain", "fireworks", "life", "physarum", "fluid", "sand", "swarm", "maze",
];

/// Simulations that peak at 140-245 KB of heap: they can't run next to
/// Wi-Fi and TLS on an ESP32 without PSRAM. An allocation failure aborts,
/// and the saved mode would come straight back after the reboot.
#[must_use]
pub fn needs_psram(mode: &Mode) -> bool {
    matches!(mode, Mode::Physarum(_) | Mode::Rd(_) | Mode::Fluid(_))
}

/// Still lines of text, for messages from the firmware itself.
#[must_use]
pub fn notice(lines: &[&str], color: Rgb) -> Vec<TextEntry> {
    let line = |t: &&str| TextEntry {
        text: (*t).into(),
        options: TextEntryOptions {
            color: TextEntryColor::Rgb(color),
            marquee: MarqueeOptions { speed: 0 },
        },
    };
    lines.iter().map(line).collect()
}

/// Shown instead of a [`needs_psram`] scene on a board without it.
#[must_use]
pub fn low_memory_notice() -> Mode {
    let amber = Rgb { r: 0xff, g: 0xb8, b: 0x4d };
    Mode::Text(TextScene { entries: notice(&["this scene", "needs more", "memory"], amber), scroll: 0 })
}

/// Next mode in [`CYCLE`] after `current` (first entry when `current`
/// isn't in the cycle, e.g. a gif).
#[must_use]
pub fn next_cycle_mode(current: &str) -> &'static str {
    match CYCLE.iter().position(|m| *m == current) {
        Some(i) => CYCLE[(i + 1) % CYCLE.len()],
        None => CYCLE[0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub75::Canvas;

    fn view(mode: PreparedMode) -> PanelView {
        PanelView {
            resolved: true,
            mode: Arc::new(mode),
            ..PanelView::default()
        }
    }

    const T: i64 = 1_795_968_062_345;

    #[test]
    fn every_mode_name_parses_to_its_variant() {
        for m in MODES {
            let p = PreparedMode::parse(m, None);
            let is_text = matches!(p, PreparedMode::Text);
            assert_eq!(is_text, *m == "text", "{m}");
        }
        assert!(matches!(PreparedMode::parse("nonsense", None), PreparedMode::Text));
        // Mismatched or broken configs fall back to defaults.
        assert!(matches!(
            PreparedMode::parse("clock", Some("{\"bitmap\":[1,2,3]}")),
            PreparedMode::Clock(_)
        ));
        assert!(matches!(PreparedMode::parse("gif", Some("not json")), PreparedMode::Gif(_)));
    }

    #[test]
    fn boot_and_setup_take_precedence() {
        let mut b = SceneBuilder::default();
        assert!(matches!(b.build(&PanelView::default(), 0, T, None), Mode::Boot(_)));
        let setup = SetupScene::default();
        assert!(matches!(
            b.build(&view(PreparedMode::Text), 0, T, Some(&setup)),
            Mode::Setup(_)
        ));
    }

    #[test]
    fn clock_uses_panel_timezone_and_freezes_when_paused() {
        let mut b = SceneBuilder::default();
        let mut v = view(PreparedMode::parse("clock", Some("{}")));
        v.timezone = Some("America/Los_Angeles".into());
        let Mode::Clock(c) = b.build(&v, 0, T, None) else { panic!() };
        let la = format!("{c:?}");
        assert!(la.contains("hour: 8"), "{la}");
        v.is_paused = true;
        let Mode::Clock(c2) = b.build(&v, 0, T + 3_600_000, None) else { panic!() };
        assert_eq!(format!("{c2:?}"), la, "paused clock must not advance");
    }

    #[test]
    fn step_clock_runs_at_60hz_and_freezes() {
        let mut c = StepClock::default();
        assert_eq!(c.tick(1000, false), 0);
        assert_eq!(c.tick(2000, false), 15, "gaps clamp to 250 ms");
        assert_eq!(c.tick(2250, false), 30);
        assert_eq!(c.tick(3250, true), 30);
        assert_eq!(c.tick(3350, false), 36);
    }

    #[test]
    fn life_evolves_and_is_bounded() {
        let mut b = SceneBuilder::default();
        let v = view(PreparedMode::parse("life", Some("{}")));
        b.build(&v, 0, T, None);
        // A huge step jump must not spin forever.
        b.build(&v, 10_000_000, T, None);
        assert!(b.life.is_some());
        b.build(&view(PreparedMode::Text), 0, T, None);
        assert!(b.life.is_none(), "life state dropped when leaving the mode");
    }

    /// Every mode renders through the firmware's canvas without
    /// panicking, using the same display-core entry point as the Pi
    /// driver and the WASM sim.
    #[test]
    fn every_mode_renders_on_the_firmware_canvas() {
        let mut sims = display_core::SimHost::default();
        for m in MODES {
            let mut b = SceneBuilder::default();
            let mut canvas = Canvas::default();
            let v = view(PreparedMode::parse(m, Some("{}")));
            for step in [0usize, 1, 60, 600] {
                let scene = display_core::Scene {
                    mode: b.build(&v, step, T, None),
                    panel: display_core::PanelState::default(),
                };
                display_core::render_with_sims(&scene, step, &mut sims, &mut canvas).unwrap();
            }
        }
    }

    #[test]
    fn cycle_wraps_and_handles_unknown() {
        assert_eq!(next_cycle_mode("text"), "clock");
        assert_eq!(next_cycle_mode(CYCLE[CYCLE.len() - 1]), "text");
        assert_eq!(next_cycle_mode("gif"), "text");
        for m in CYCLE {
            assert!(MODES.contains(m), "{m} isn't a renderable mode");
            assert!(!PreparedMode::is_bitmap(m));
        }
    }
}
