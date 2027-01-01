use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chrono::{Local, Timelike};
use chrono_tz::Tz;
use display_core::{
    aquarium::AquariumSceneConfig,
    boot::BootScene,
    city::CitySceneConfig,
    clock::{ClockSceneConfig, ClockTime},
    gif::GifScene,
    image::ImageScene,
    life::{Lattice, LifeSceneConfig},
    pong::{PongSceneConfig, PongTime},
    setup::SetupScene,
    shapes::ShapesScene,
    sky::{SkySceneConfig, SkyTime},
    test::TestScene,
    tetris::TetrisSceneConfig,
    text::TextScene,
    LocalTime, Mode, PanelState, Scene, SimHost,
};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::path::Path;

use crate::live::{LiveEvent, LiveLayers};
use crate::sink::{MatrixSink, PixelBuffer};
use crate::state::State;
use crate::telemetry::Metrics;

// Re-export the on-wire types so the rest of the driver crate can keep
// `use crate::display::TextEntry` etc.
pub use display_core::{
    FlashState, MarqueeOptions, RainbowOptions, Rgb, TextEntry, TextEntryColor, TextEntryOptions,
};

/// Driver-side panel: the renderer-relevant subset (scroll, pause,
/// flash, mode) plus the DB fields we keep around for sync.
// Not `Eq`: `brightness` is an f32. Manual `Default` so brightness
// defaults to full (1.0), not 0.0 — a derived default would render the
// pre-first-fetch boot screen black.
#[derive(PartialEq, Clone, Debug, Deserialize, Serialize)]
pub struct Panel {
    /// Unique identifier of the panel.
    #[serde(skip_serializing)]
    pub id: String,
    /// Human-readable name for the panel.
    pub name: String,
    /// Number of lines to scroll the display by.
    pub scroll: i32,
    /// True if and only if the display has all effects paused.
    pub is_paused: bool,
    /// True if and only if the panel is "off" — render is short-
    /// circuited to a black canvas without disturbing the configured
    /// mode/config. Composes with is_paused.
    #[serde(default)]
    pub is_off: bool,
    /// The current state of the flash effect.
    pub flash: FlashState,
    /// When the panel was last updated. Compared against the previous
    /// value to decide whether to re-pull entries.
    #[serde(skip_serializing)]
    pub last_updated: String,
    /// Render mode: "text", "clock", … . Drives the dispatch in `drive`.
    /// `panels.mode` is `not null default 'text'` server-side, so the
    /// field is always present on the wire — no serde default needed.
    pub mode: String,
    /// Mode-specific configuration (e.g. clock format/color). Free-form
    /// jsonb; per-mode helpers parse the relevant subset.
    #[serde(default)]
    pub mode_config: JsonValue,
    /// Server-maintained timestamp of the last `mode_config` change
    /// (migration 20261128000001; absent before it is applied). Lets
    /// sync skip re-downloading an unchanged multi-MB config when only
    /// small columns (pause, brightness, ...) moved `last_updated`.
    #[serde(default, skip_serializing)]
    pub config_updated_at: Option<String>,
    /// Final brightness multiplier in [0, 1] applied to every pixel.
    /// Defaults to full for rows predating the column.
    #[serde(default = "default_brightness")]
    pub brightness: f32,
    /// Where the panel lives (IANA zone, migration 20261130000001).
    /// Clock-type modes use it unless their config names a zone; `None`
    /// falls back to the system clock.
    #[serde(default)]
    pub timezone: Option<String>,
}

fn default_brightness() -> f32 {
    1.0
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            scroll: 0,
            is_paused: false,
            is_off: false,
            flash: FlashState::default(),
            last_updated: String::new(),
            mode: String::new(),
            mode_config: JsonValue::default(),
            config_updated_at: None,
            brightness: 1.0,
            timezone: None,
        }
    }
}

/// Wall-clock source for the scene-animation `step`. display-core
/// renderers are written against a nominal 60 steps/s (gif frame
/// timing, marquee px/step, ambient-scene speeds), but the render
/// loop itself runs at whatever rate the sink imposes — the Zero W's
/// panel-refresh vsync, the Pi 5's DMA throughput — which varies with
/// hardware and matrix config. Counting loop iterations made every
/// animation's real-time speed processor-dependent; deriving `step`
/// from elapsed wall time pins it to 60 logical steps per second on
/// every backend. The loop itself stays free-running (on HUB75 the
/// present call IS the panel refresh — throttling it would change
/// brightness/flicker behavior).
struct StepClock {
    /// Fractional steps accumulated while unfrozen. f64 at 60/s is
    /// exact far beyond any plausible uptime.
    acc: f64,
    last: Instant,
}

impl StepClock {
    fn new() -> Self {
        Self {
            acc: 0.0,
            last: Instant::now(),
        }
    }

    /// Advance by elapsed wall time (unless `frozen`) and return the
    /// current step. Freezing (pause / off) holds the accumulator so
    /// animations resume exactly where they stopped.
    #[allow(clippy::cast_possible_truncation)]
    #[allow(clippy::cast_sign_loss)]
    fn tick(&mut self, frozen: bool) -> usize {
        let now = Instant::now();
        // Clamp pathological gaps (suspend, stalled sink) so a resume
        // nudges forward instead of fast-forwarding the scene.
        let dt = (now - self.last).as_secs_f64().min(0.25);
        self.last = now;
        if !frozen {
            self.acc += dt * 60.0;
        }
        self.acc as usize
    }
}

/// Everything a rendered frame is a function of. When it hasn't
/// changed since the last render, the pixels wouldn't either, so the
/// loop re-presents the previous buffer instead of re-rendering.
///
/// The loop runs at the sink's pace (~100-120 Hz on the BCM panel)
/// while `step` only advances 60 times a second, and static modes
/// (image, paint, paused, off, clock between seconds) don't change at
/// all — so this skips roughly half the renders of animated modes and
/// nearly all of them for static ones.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct FrameKey {
    /// Scene clock (frozen while paused/off).
    step: usize,
    /// Bumped by sync on every state write (mode, config, entries,
    /// pause, brightness, flash, ...).
    state_version: u64,
    /// Wall-clock second, for the time-injected modes (clock, pong,
    /// sky) whose `now` is sampled in `build_mode`.
    unix_second: u64,
    /// Bumped whenever the wifi-setup marker changes.
    setup_generation: u64,
    /// Reaction age / doodle revision / doodle alpha (see
    /// [`crate::live::LiveFrame::key`]); constant while idle.
    live: (u32, u64, u8),
}

/// While off, the panel shows black and nothing animates, so there's
/// no point spinning the loop (each BCM present is a full panel scan,
/// which busy-waits the single core). Throttling to ~20 presents a
/// second keeps the panel refreshed (black) at a fraction of the CPU;
/// turning back on is picked up within this delay.
const OFF_PRESENT_INTERVAL: Duration = Duration::from_millis(50);

/// Run the render loop forever on the calling thread. Blocking by
/// design: run it on a dedicated OS thread (see `main.rs`), not an
/// async worker — on the single-core Zero W it would otherwise
/// monopolize the runtime's only worker.
pub fn drive(
    mut sink: Box<dyn MatrixSink>,
    state: &RwLock<State>,
    metrics: &Metrics,
    live_rx: &std::sync::mpsc::Receiver<LiveEvent>,
) -> anyhow::Result<()> {
    tracing::info!("Initializing display...");
    let (width, height) = sink.dimensions();
    let mut buffer = PixelBuffer::new(width, height);

    let mut clock = StepClock::new();
    let mut frame = FrameState::default();
    let mut setup = SetupMarker::default();
    let mut last_key: Option<FrameKey> = None;
    // State version whose render panicked. Rendering it again would
    // panic again every frame (each time running the panic hook), so
    // the panel shows black until sync delivers a different state.
    let mut quarantined: Option<u64> = None;
    let mut last_fps_report = Instant::now();
    let mut live = LiveLayers::default();
    loop {
        let frame_started = Instant::now();
        setup.refresh();

        // Hold the read lock only long enough to build the frame input;
        // the prepared-config Arc covers the heavy parse path.
        let built = {
            let snapshot = state.read();
            let layers = live.poll(live_rx, snapshot.panel.is_off, frame_started);
            let panel_state = PanelState {
                is_paused: snapshot.panel.is_paused,
                is_off: snapshot.panel.is_off,
                flash: snapshot.panel.flash.clone(),
                brightness: snapshot.panel.brightness,
                overlay: layers.overlay,
                doodle: layers.doodle,
            };
            let step = clock.tick(panel_state.is_paused || panel_state.is_off);
            let key = FrameKey {
                step,
                state_version: snapshot.version,
                unix_second: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs()),
                setup_generation: setup.generation,
                live: layers.key,
            };
            if last_key == Some(key) {
                None
            } else {
                last_key = Some(key);
                let mode = if quarantined == Some(snapshot.version) {
                    Ok(None)
                } else {
                    catch_unwind(AssertUnwindSafe(|| {
                        frame.build_mode(&snapshot, step, setup.scene.as_ref())
                    }))
                    .map(Some)
                };
                Some((
                    mode,
                    panel_state,
                    step,
                    snapshot.version,
                    snapshot.panel.mode.clone(),
                ))
            }
        };

        let is_off = if let Some((mode, panel_state, step, version, mode_name)) = built {
            let is_off = panel_state.is_off;
            let render_started = Instant::now();
            let panicked = match mode {
                Ok(Some(mode)) => {
                    let scene = Scene {
                        mode,
                        panel: panel_state,
                    };
                    catch_unwind(AssertUnwindSafe(|| {
                        display_core::render_with_sims(&scene, step, &mut frame.sims, &mut buffer)
                    }))
                    .is_err()
                }
                // Quarantined: the buffer already holds black.
                Ok(None) => false,
                Err(_) => true,
            };
            if panicked {
                quarantined = Some(version);
                frame.recover_from_panic(&mut buffer, &mode_name, version);
            }
            buffer.mark_repainted();
            metrics.render_time_ms.record(
                render_started.elapsed().as_secs_f64() * 1000.0,
                &[opentelemetry::KeyValue::new("mode", mode_name)],
            );
            is_off
        } else {
            state.read().panel.is_off
        };

        let present_started = Instant::now();
        sink.present(&buffer)?;
        metrics
            .present_time_ms
            .record(present_started.elapsed().as_secs_f64() * 1000.0, &[]);
        metrics
            .frame_time_ms
            .record(frame_started.elapsed().as_secs_f64() * 1000.0, &[]);
        if last_fps_report.elapsed() >= Duration::from_secs(10) {
            last_fps_report = Instant::now();
            if let Some(fps) = sink.framerate() {
                metrics.panel_fps.record(fps as u64, &[]);
            }
        }

        if is_off {
            std::thread::sleep(OFF_PRESENT_INTERVAL);
        }
    }
}

/// Per-loop render state that persists across frames.
#[derive(Default)]
struct FrameState {
    life_state: Option<LifeState>,
    /// Persistent state for the simulation modes (physarum, rd, fluid,
    /// sand, swarm) — display-core owns the stepping; we just keep the
    /// host alive across frames.
    sims: SimHost,
    config_cache: ConfigCache,
    /// Most recent clock sample. Frozen while the panel is paused so
    /// the displayed time doesn't advance even though `render()` is
    /// still running.
    last_clock_now: Option<ClockTime>,
    /// Same freeze-on-pause idea for the millisecond-resolution local
    /// time the tetris/aquarium/city scenes consume.
    last_local_now: Option<LocalTime>,
}

impl FrameState {
    fn build_mode(&mut self, snapshot: &State, step: usize, setup: Option<&SetupScene>) -> Mode {
        build_mode(
            snapshot,
            step,
            setup,
            &mut self.life_state,
            &mut self.config_cache,
            &mut self.last_clock_now,
            &mut self.last_local_now,
        )
    }

    /// A renderer panicked for this state: show black, and drop the
    /// per-mode state (it may be mid-update). Logged once per state
    /// version — the frame is quarantined, so this runs once.
    fn recover_from_panic(&mut self, buffer: &mut PixelBuffer, mode: &str, version: u64) {
        use embedded_graphics::{pixelcolor::Rgb888, prelude::*};
        tracing::error!(
            mode,
            state_version = version,
            "renderer panicked; showing black until the panel state changes"
        );
        let _ = buffer.clear(Rgb888::BLACK);
        self.life_state = None;
        self.sims = SimHost::default();
        self.config_cache = ConfigCache::default();
    }
}

/// Cached view of the wifi-setup marker file, re-read at most once a
/// second instead of an `open()` (plus two String allocations while
/// in setup) on every frame.
#[derive(Default)]
struct SetupMarker {
    scene: Option<SetupScene>,
    checked: Option<Instant>,
    generation: u64,
}

const SETUP_MARKER_POLL: Duration = Duration::from_secs(1);

impl SetupMarker {
    fn refresh(&mut self) {
        if self
            .checked
            .is_some_and(|t| t.elapsed() < SETUP_MARKER_POLL)
        {
            return;
        }
        self.checked = Some(Instant::now());
        let scene = read_setup_marker();
        let changed = match (&self.scene, &scene) {
            (None, None) => false,
            (Some(a), Some(b)) => a.ssid != b.ssid || a.portal_url != b.portal_url,
            _ => true,
        };
        if changed {
            self.generation = self.generation.wrapping_add(1);
            self.scene = scene;
        }
    }
}

/// Read the wifi-setup marker file. wifi-setup writes this when it
/// brings the AP up and removes it on successful STA connect; the
/// content is two lines: the AP SSID and the portal URL. Absence =
/// not in setup mode.
fn read_setup_marker() -> Option<SetupScene> {
    let path = Path::new("/run/led-wifi-setup.active");
    let raw = std::fs::read_to_string(path).ok()?;
    let mut lines = raw.lines();
    let ssid = lines.next()?.trim().to_string();
    let portal_url = lines
        .next()
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "10.42.0.1".to_string());
    if ssid.is_empty() {
        return None;
    }
    Some(SetupScene {
        color: Rgb {
            r: 0xff,
            g: 0xb8,
            b: 0x4d,
        },
        ssid,
        portal_url,
        note: None,
    })
}

/// Driver-local state for life mode. Held across frames so the
/// lattice can evolve between renders. Reset to None when the panel
/// switches away from life mode.
struct LifeState {
    lattice: Lattice,
    /// Scene step at which the lattice last advanced. Generation
    /// pacing is measured in (wall-clock-derived) steps, not loop
    /// iterations — the loop runs at the sink's refresh rate, which
    /// varies by hardware.
    last_step: usize,
    /// Generations since last reseed.
    generations: u32,
    /// Last few populations — used to detect a stalled simulation
    /// (still life or short-period oscillator) so we can reseed.
    recent_populations: [u32; 4],
}

/// Reseed after this many generations; period-1/2 checks below catch
/// shorter stalls (oscillators, still-lifes).
const LIFE_RESEED_GENERATIONS: u32 = 1500;

/// Look up an IANA timezone (e.g. "America/Los_Angeles") and return
/// the current local time there. Falls back to system local time
/// when the timezone string is missing or doesn't parse.
fn sample_time(timezone: Option<&str>) -> ClockTime {
    let (h, m, s) = if let Some(tz_str) = timezone.filter(|s| !s.is_empty()) {
        match tz_str.parse::<Tz>() {
            Ok(tz) => {
                let now = chrono::Utc::now().with_timezone(&tz);
                (now.hour(), now.minute(), now.second())
            }
            Err(_) => {
                let now = Local::now();
                (now.hour(), now.minute(), now.second())
            }
        }
    } else {
        let now = Local::now();
        (now.hour(), now.minute(), now.second())
    };
    // chrono returns u32 for HMS but they fit in u8 (max 59). `try_from`
    // here documents the invariant and avoids a silent wrap if chrono
    // ever returns something pathological.
    ClockTime {
        hour: u8::try_from(h).unwrap_or(0),
        minute: u8::try_from(m).unwrap_or(0),
        second: u8::try_from(s).unwrap_or(0),
    }
}

/// Local wall-clock sample with milliseconds, in `timezone` (IANA)
/// or the Pi's system zone. Feeds the scenes that animate off the
/// wall clock (tetris's drop sequence) or follow the time of day.
fn sample_local(timezone: Option<&str>) -> LocalTime {
    let tz = timezone
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<Tz>().ok());
    let (h, m, s, ms) = if let Some(tz) = tz {
        let now = chrono::Utc::now().with_timezone(&tz);
        (
            now.hour(),
            now.minute(),
            now.second(),
            now.timestamp_subsec_millis(),
        )
    } else {
        let now = Local::now();
        (
            now.hour(),
            now.minute(),
            now.second(),
            now.timestamp_subsec_millis(),
        )
    };
    LocalTime {
        hour: u8::try_from(h).unwrap_or(0),
        minute: u8::try_from(m).unwrap_or(0),
        // Leap-second representations can push these past 59/999.
        second: u8::try_from(s.min(59)).unwrap_or(0),
        millis: u16::try_from(ms.min(999)).unwrap_or(0),
    }
}

/// [`sample_local`], frozen while the panel is paused (mirrors the
/// clock arm) so time-driven animation holds still with everything
/// else.
fn local_now(paused: bool, timezone: Option<&str>, last: &mut Option<LocalTime>) -> LocalTime {
    if paused {
        if let Some(t) = *last {
            return t;
        }
    }
    let sampled = sample_local(timezone);
    *last = Some(sampled);
    sampled
}

impl LifeState {
    fn new(width: u8, height: u8, step: usize) -> Self {
        let mut s = Self {
            lattice: Lattice::new(width, height),
            // Anchor to the current step so a panel that switches into
            // life mode after days of uptime doesn't try to "catch up"
            // millions of generations.
            last_step: step,
            generations: 0,
            recent_populations: [0; 4],
        };
        s.reseed();
        s
    }

    fn reseed(&mut self) {
        let w = i32::from(self.lattice.width);
        let h = i32::from(self.lattice.height);
        for y in 0..h {
            for x in 0..w {
                // ~28% live density seeds interesting evolutions
                // without immediately collapsing.
                self.lattice.set(x, y, fastrand::f32() < 0.28);
            }
        }
        self.generations = 0;
        self.recent_populations = [0; 4];
    }

    fn advance(&mut self) {
        self.lattice = self.lattice.step();
        self.generations += 1;
        // Shift populations and record current.
        self.recent_populations.rotate_left(1);
        self.recent_populations[3] = self.lattice.population();
        // Reseed if stagnant. Two patterns to catch:
        //   - period-1 (still life, blinker that's somehow off): all
        //     four samples equal.
        //   - period-2 (e.g. blinker oscillating 4↔5): even-indexed
        //     samples equal AND odd-indexed samples equal.
        let pops = self.recent_populations;
        let warmed_up = pops[0] != 0;
        let period_one = pops[0] == pops[1] && pops[1] == pops[2] && pops[2] == pops[3];
        let period_two = pops[0] == pops[2] && pops[1] == pops[3] && pops[0] != pops[1];
        let stalled = warmed_up && (period_one || period_two);
        if stalled || self.generations >= LIFE_RESEED_GENERATIONS || self.lattice.population() < 5 {
            self.reseed();
        }
    }
}

/// Parse a config straight from the borrowed JSON tree. Unlike
/// `serde_json::from_value(v.clone())` this never deep-copies the tree
/// (for a gif, a 3.5 MB payload is a ~16 MB `Value` on 32-bit; the
/// clone alone was ~9 ms on x86, most of a second on a Zero W).
fn parse_config<'a, T: Deserialize<'a> + Default>(value: &'a JsonValue) -> T {
    T::deserialize(value).unwrap_or_default()
}

/// Parsed config for the immutable, potentially large payload modes
/// (image / paint / gif / shapes / test).
#[derive(Clone, Debug)]
pub enum CachedConfig {
    Image(Arc<ImageScene>),
    Gif(Arc<GifScene>),
    Shapes(ShapesScene),
    Test(TestScene),
}

/// A [`CachedConfig`] together with the mode it was parsed for.
/// Built by sync (off the render thread) whenever the panel's mode or
/// `mode_config` changes, so the render loop never stalls on a
/// multi-MB parse: on the BCM backend the panel is only refreshed
/// between frames, so a long render-thread stall blanks the panel.
#[derive(Debug)]
pub struct PreparedConfig {
    pub mode: String,
    pub config: CachedConfig,
}

impl PreparedConfig {
    /// Parse `mode_config` for the modes whose payload is cached;
    /// `None` for every other mode (they parse per frame — tiny).
    #[must_use]
    pub fn parse(mode: &str, mode_config: &JsonValue) -> Option<Self> {
        let config = match mode {
            "gif" => CachedConfig::Gif(Arc::new(parse_config(mode_config))),
            "image" | "paint" => CachedConfig::Image(Arc::new(parse_config(mode_config))),
            "shapes" => CachedConfig::Shapes(parse_config(mode_config)),
            "test" => CachedConfig::Test(parse_config(mode_config)),
            _ => return None,
        };
        Some(Self {
            mode: mode.to_owned(),
            config,
        })
    }
}

/// `State`'s handle on the prepared config. Equality is identity:
/// it's derived data, and comparing parsed bitmaps would be wasteful.
#[derive(Clone, Default)]
pub struct PreparedSlot(pub Option<Arc<PreparedConfig>>);

impl PartialEq for PreparedSlot {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl std::fmt::Debug for PreparedSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(p) => write!(f, "PreparedSlot({})", p.mode),
            None => f.write_str("PreparedSlot(None)"),
        }
    }
}

/// Render-side fallback for the cached modes when sync hasn't
/// prepared the config (it always should; this keeps the loop correct
/// regardless). Keyed on `(mode, config_generation)` — the generation
/// only moves when the mode or `mode_config` actually changes, so a
/// pause/brightness toggle never triggers a re-parse.
#[derive(Default)]
struct ConfigCache {
    key: Option<(String, u64)>,
    parsed: Option<CachedConfig>,
}

impl ConfigCache {
    fn fetch(&mut self, snapshot: &State) -> Option<CachedConfig> {
        let mode = snapshot.panel.mode.as_str();
        if let Some(prepared) = snapshot.prepared.0.as_ref().filter(|p| p.mode == mode) {
            return Some(prepared.config.clone());
        }
        let generation = snapshot.config_generation;
        let hit = self
            .key
            .as_ref()
            .is_some_and(|(m, g)| m == mode && *g == generation);
        if !hit {
            self.parsed =
                PreparedConfig::parse(mode, &snapshot.panel.mode_config).map(|p| p.config);
            self.key = Some((mode.to_owned(), generation));
        }
        self.parsed.clone()
    }
}

/// Pick the per-mode render input based on the panel's `mode`. Two
/// pre-conditions short-circuit the configured mode:
///   1. wifi-setup is running its onboarding AP — show the setup
///      frame (SSID + portal URL) so the user can join from a phone.
///   2. State sync hasn't resolved a panel id yet — show the boot
///      frame as a "we're alive, just waking up" indicator.
/// Falls back to text mode on unknown modes so a misconfigured
/// panel doesn't black out.
fn build_mode(
    snapshot: &State,
    step: usize,
    setup: Option<&SetupScene>,
    life_state: &mut Option<LifeState>,
    config_cache: &mut ConfigCache,
    last_clock_now: &mut Option<ClockTime>,
    last_local_now: &mut Option<LocalTime>,
) -> Mode {
    if let Some(setup_frame) = setup {
        *life_state = None;
        return Mode::Setup(setup_frame.clone());
    }
    if snapshot.panel.id.is_empty() {
        *life_state = None;
        return Mode::Boot(BootScene::default());
    }
    let panel_tz = snapshot.panel.timezone.as_deref();
    match snapshot.panel.mode.as_str() {
        "clock" => {
            *life_state = None;
            // Tiny payload — cheaper to parse than to manage in the
            // cache, and `now` shifts every frame anyway so we'd
            // rebuild Mode::Clock either way.
            let config: ClockSceneConfig =
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default();
            // Freeze the clock when the panel is paused — without
            // this, sample_time runs every frame and the displayed
            // time keeps advancing even though every other animated
            // mode honours the freeze via the static `step`.
            let now = if snapshot.panel.is_paused {
                last_clock_now
                    .unwrap_or_else(|| sample_time(config.timezone.as_deref().or(panel_tz)))
            } else {
                let sampled = sample_time(config.timezone.as_deref().or(panel_tz));
                *last_clock_now = Some(sampled);
                sampled
            };
            Mode::Clock(config.into_frame(now))
        }
        "life" => {
            let config: LifeSceneConfig =
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default();
            let interval = (config.step_interval_frames.max(1)) as usize;
            let s = life_state.get_or_insert_with(|| LifeState::new(64, 64, step));
            // Advance one generation per elapsed interval of scene
            // steps. StepClock clamps per-frame elapsed time, so this
            // catch-up loop is bounded (~15 steps worst case).
            while step.saturating_sub(s.last_step) >= interval {
                s.last_step += interval;
                s.advance();
            }
            Mode::Life(config.into_frame(&s.lattice))
        }
        "image" | "paint" => {
            *life_state = None;
            match config_cache.fetch(snapshot) {
                Some(CachedConfig::Image(arc)) => Mode::Image(arc),
                _ => unreachable!("cache returns the variant we asked for"),
            }
        }
        "gif" => {
            *life_state = None;
            match config_cache.fetch(snapshot) {
                Some(CachedConfig::Gif(arc)) => Mode::Gif(arc),
                _ => unreachable!("cache returns the variant we asked for"),
            }
        }
        "shapes" => {
            *life_state = None;
            match config_cache.fetch(snapshot) {
                Some(CachedConfig::Shapes(frame)) => Mode::Shapes(frame),
                _ => unreachable!("cache returns the variant we asked for"),
            }
        }
        "test" => {
            *life_state = None;
            match config_cache.fetch(snapshot) {
                Some(CachedConfig::Test(frame)) => Mode::Test(frame),
                _ => unreachable!("cache returns the variant we asked for"),
            }
        }
        // Stateless ambient scenes — pure functions of (config, step).
        // Configs are a handful of scalars, so per-frame parse (like
        // clock) is cheaper than threading them through ConfigCache.
        "plasma" => {
            *life_state = None;
            Mode::Plasma(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        "fire" => {
            *life_state = None;
            Mode::Fire(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        "rain" => {
            *life_state = None;
            Mode::Rain(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        "starfield" => {
            *life_state = None;
            Mode::Starfield(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        "lava" => {
            *life_state = None;
            Mode::Lava(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        "warp" => {
            *life_state = None;
            Mode::Warp(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        "fx" => {
            *life_state = None;
            Mode::Fx(serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default())
        }
        // Time-injected scenes (mirrors clock): config persisted,
        // `now` sampled here each frame. Sky math is UTC-based; pong
        // shows local wall-clock score.
        "sky" => {
            *life_state = None;
            let config: SkySceneConfig =
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default();
            let utc = chrono::Utc::now();
            #[allow(clippy::cast_possible_truncation)]
            let now = SkyTime {
                year: chrono::Datelike::year(&utc),
                month: chrono::Datelike::month(&utc) as u8,
                day: chrono::Datelike::day(&utc) as u8,
                hour: chrono::Timelike::hour(&utc) as u8,
                minute: chrono::Timelike::minute(&utc) as u8,
            };
            Mode::Sky(config.into_frame(now))
        }
        "pong" => {
            *life_state = None;
            let config: PongSceneConfig =
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default();
            let local = sample_time(panel_tz);
            Mode::Pong(config.into_frame(PongTime {
                hour: local.hour,
                minute: local.minute,
                second: local.second,
            }))
        }
        // Third-wave time-of-day scenes: persisted config carries an
        // optional timezone; `now` (with millis) is sampled here and
        // frozen while paused, like the clock arm.
        "tetris" => {
            *life_state = None;
            let config: TetrisSceneConfig =
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default();
            let now = local_now(
                snapshot.panel.is_paused,
                config.timezone.as_deref().or(panel_tz),
                last_local_now,
            );
            Mode::Tetris(config.into_frame(now))
        }
        "aquarium" => {
            *life_state = None;
            let config: AquariumSceneConfig =
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default();
            let now = local_now(
                snapshot.panel.is_paused,
                config.timezone.as_deref().or(panel_tz),
                last_local_now,
            );
            Mode::Aquarium(config.into_frame(now))
        }
        "city" => {
            *life_state = None;
            let config: CitySceneConfig =
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default();
            let now = local_now(
                snapshot.panel.is_paused,
                config.timezone.as_deref().or(panel_tz),
                last_local_now,
            );
            Mode::City(config.into_frame(now))
        }
        "fireworks" => {
            *life_state = None;
            Mode::Fireworks(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        // Stateful sims: payload is just the parsed config; the
        // render path advances state via the SimHost.
        "physarum" => {
            *life_state = None;
            Mode::Physarum(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        "rd" => {
            *life_state = None;
            Mode::Rd(serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default())
        }
        "fluid" => {
            *life_state = None;
            Mode::Fluid(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        "sand" => {
            *life_state = None;
            Mode::Sand(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        "swarm" => {
            *life_state = None;
            Mode::Swarm(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        "maze" => {
            *life_state = None;
            Mode::Maze(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        "sort" => {
            *life_state = None;
            Mode::Sort(
                serde_json::from_value(snapshot.panel.mode_config.clone()).unwrap_or_default(),
            )
        }
        _ => {
            *life_state = None;
            Mode::Text(TextScene {
                entries: snapshot.entries.clone(),
                scroll: snapshot.panel.scroll,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn panel_state(mode: &str, config: JsonValue) -> State {
        let prepared = PreparedSlot(PreparedConfig::parse(mode, &config).map(Arc::new));
        State {
            panel: Panel {
                id: "p".into(),
                mode: mode.into(),
                mode_config: config,
                last_updated: "t1".into(),
                ..Panel::default()
            },
            entries: vec![],
            version: 1,
            config_generation: 1,
            prepared,
        }
    }

    fn gif_config() -> JsonValue {
        serde_json::json!({
            "width": 1, "height": 1,
            "frames": [{ "bitmap": [255, 0, 0, 255], "delay_ms": 100 }]
        })
    }

    #[test]
    fn cached_modes_use_the_config_prepared_by_sync() {
        let state = panel_state("gif", gif_config());
        let mut frame = FrameState::default();
        let Mode::Gif(gif) = frame.build_mode(&state, 0, None) else {
            panic!("expected gif mode");
        };
        let Some(CachedConfig::Gif(prepared)) = state.prepared.0.as_ref().map(|p| &p.config) else {
            panic!("expected prepared gif");
        };
        assert!(Arc::ptr_eq(&gif, prepared), "render loop must not re-parse");
        assert_eq!(gif.frames.len(), 1);
    }

    #[test]
    fn config_cache_fallback_parses_once_per_generation() {
        let mut state = panel_state("gif", gif_config());
        state.prepared = PreparedSlot::default();
        let mut cache = ConfigCache::default();
        let Some(CachedConfig::Gif(a)) = cache.fetch(&state) else {
            panic!()
        };
        // A pause/brightness change bumps last_updated but not the
        // config generation: same parsed Arc.
        state.panel.last_updated = "t2".into();
        state.panel.is_paused = true;
        let Some(CachedConfig::Gif(b)) = cache.fetch(&state) else {
            panic!()
        };
        assert!(Arc::ptr_eq(&a, &b));
        state.config_generation += 1;
        let Some(CachedConfig::Gif(c)) = cache.fetch(&state) else {
            panic!()
        };
        assert!(!Arc::ptr_eq(&a, &c));
    }

    #[test]
    fn setup_marker_overrides_the_configured_mode() {
        let state = panel_state("gif", gif_config());
        let setup = SetupScene {
            color: Rgb { r: 1, g: 2, b: 3 },
            ssid: "led-setup".into(),
            portal_url: "10.42.0.1".into(),
            note: None,
        };
        let mut frame = FrameState::default();
        assert!(matches!(
            frame.build_mode(&state, 0, Some(&setup)),
            Mode::Setup(_)
        ));
    }

    #[test]
    fn step_clock_freezes_while_frozen() {
        let mut clock = StepClock::new();
        clock.acc = 100.0;
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(clock.tick(true), 100, "frozen clock must not advance");
        std::thread::sleep(Duration::from_millis(30));
        assert!(clock.tick(false) > 100, "unfrozen clock advances");
    }

    /// Sink that records the buffer generation of every present and
    /// stops the loop after `limit` presents.
    struct RecordingSink {
        presents: Arc<Mutex<Vec<u64>>>,
        limit: usize,
    }

    impl MatrixSink for RecordingSink {
        fn dimensions(&self) -> (u32, u32) {
            (64, 64)
        }

        fn present(&mut self, buffer: &PixelBuffer) -> anyhow::Result<()> {
            let mut p = self.presents.lock().unwrap();
            p.push(buffer.generation());
            if p.len() >= self.limit {
                anyhow::bail!("done");
            }
            // Pace like a fast panel refresh (~500 Hz).
            std::thread::sleep(Duration::from_millis(2));
            Ok(())
        }
    }

    fn run_loop(state: State, presents: usize) -> Vec<u64> {
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = RecordingSink {
            presents: log.clone(),
            limit: presents,
        };
        let (_tx, rx) = crate::live::channel();
        let result = drive(
            Box::new(sink),
            &RwLock::new(state),
            &Metrics::detached(),
            &rx,
        );
        assert!(result.is_err(), "loop only ends via the sink error");
        let log = log.lock().unwrap();
        log.clone()
    }

    fn repaints(generations: &[u64]) -> usize {
        let mut distinct: Vec<u64> = generations.to_vec();
        distinct.dedup();
        distinct.len()
    }

    #[test]
    fn static_frames_are_not_re_rendered() {
        let mut state = panel_state("gif", gif_config());
        state.panel.is_paused = true;
        let generations = run_loop(state, 60);
        // Paused: the frame only changes when the wall-clock second
        // ticks over (at most once in this ~120 ms run, plus the first
        // render).
        assert!(
            repaints(&generations) <= 3,
            "paused panel repainted {} times in {} presents",
            repaints(&generations),
            generations.len()
        );
    }

    #[test]
    fn animated_frames_render_at_most_once_per_step() {
        let state = panel_state("plasma", serde_json::json!({}));
        let generations = run_loop(state, 100);
        // ~2 ms per present ⇒ ~200+ ms ⇒ ~13 scene steps at 60/s; the
        // loop presents ~100 times but only re-renders on step changes.
        let n = repaints(&generations);
        assert!(n >= 3, "animated scene should keep repainting (got {n})");
        assert!(n < 60, "re-rendered {n} times for ~13 scene steps");
    }

    #[test]
    fn local_now_freezes_while_paused() {
        let frozen = LocalTime {
            hour: 1,
            minute: 2,
            second: 3,
            millis: 4,
        };
        let mut last = Some(frozen);
        assert_eq!(local_now(true, None, &mut last), frozen);
        // Unpaused: samples fresh and remembers it.
        let fresh = local_now(false, Some("UTC"), &mut last);
        assert_eq!(last, Some(fresh));
        assert!(fresh.millis < 1000 && fresh.second < 60);
        // Paused with nothing remembered yet: sample once, then hold.
        let mut none = None;
        let first = local_now(true, Some("not/a-zone"), &mut none);
        assert_eq!(none, Some(first));
    }
}
