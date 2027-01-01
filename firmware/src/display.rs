//! Render loop, pinned to core 1.
//!
//! Panel refresh is DMA (see hub75.rs), so this loop only produces new
//! frames: display-core renders into a 64x64 canvas, the current
//! limiter picks a dim for the frame's estimated current, the
//! encoder writes bit planes into the back buffer, and `present` swaps
//! at the next refresh boundary. A slow scene lowers its own animation
//! rate; it can never cause flicker.

use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Duration;

use display_core::{test::TestScene, Mode, PanelState, Scene, SimHost};
use fw_core::{
    gamma::Lut,
    hub75::{Canvas, ColorOrder, Encoder, Plan, DIM_FULL},
    live::{LiveEvent, LiveLayers},
    pins::Hub75Pins,
    power::{CurrentModel, Limiter},
    scene::{low_memory_notice, needs_psram, SceneBuilder, StepClock},
};

use crate::hub75::Hub75;
use crate::shared::{now_ms, now_us, unix_ms, Shared};
use crate::stats::{has_psram, Stats};

pub struct DisplayConfig {
    pub pins: Hub75Pins,
    pub clk_div: u8,
    pub drive: u8,
    pub color_order: ColorOrder,
    pub gamma: f32,
    pub model: CurrentModel,
}

/// Colour bars shown for this long at boot (wiring check).
const BOOT_TEST_MS: u64 = 3_000;
/// Frame period target (~60 fps); scene steps are 60/s.
const FRAME_MS: u64 = 16;

/// Canvas to panel: current limit, encode, flip.
struct Output {
    hub: Hub75,
    enc: Encoder,
    lut: Lut,
    limiter: Limiter,
    /// Load and hash of the last canvas shown. (A hash, not a 12 KB copy:
    /// RAM is tight without PSRAM.)
    load: f32,
    shown: Option<u64>,
}

impl Output {
    fn start(cfg: &DisplayConfig) -> anyhow::Result<Self> {
        let plan = Plan::DEFAULT;
        let enc = Encoder::new(plan, cfg.color_order);
        let lut = Lut::new(cfg.gamma);
        let hub = Hub75::start(&cfg.pins, cfg.clk_div, cfg.drive, &plan, |buf| {
            enc.encode(&Canvas::default(), &lut.table, buf);
        })?;
        log::info!(
            "HUB75 running: PCLK {} MHz, drive {}, ~{:.0} Hz refresh",
            160 / u32::from(cfg.clk_div),
            cfg.drive,
            hub.refresh_hz
        );
        Ok(Self { hub, enc, lut, limiter: Limiter::new(cfg.model), load: 0.0, shown: None })
    }

    /// Show `canvas` if it, or the brightness it may be shown at, changed.
    /// `redrawn`: whether the canvas was rendered since the last call.
    fn update(&mut self, canvas: &Canvas, redrawn: bool, shared: &Shared, stats: &mut Stats) {
        let mut stale = false;
        if redrawn {
            self.load = self.lut.linear_load(&canvas.px);
            let hash = Some(picture_hash(&canvas.px));
            stale = self.shown != hash;
            self.shown = hash;
        }
        let budget = shared.budget_ma.load(Ordering::Relaxed);
        // The limiter releases over several frames, so the same picture
        // may have to be encoded again with a new dim.
        let want = self.limiter.model.max_dim(budget, self.load).min(DIM_FULL);
        if !stale && self.limiter.dim() == want {
            return;
        }
        let t = now_us();
        let logic_on_supply = shared.logic_on_supply.load(Ordering::Relaxed);
        self.enc.set_dim(self.limiter.update(budget, self.load, logic_on_supply));
        self.enc.encode(canvas, &self.lut.table, self.hub.back_mut());
        stats.encoded(now_us() - t);
        if !self.hub.present() {
            log::warn!("HUB75 flip timed out (DMA stalled?)");
        }
    }
}

pub fn run(shared: Arc<Shared>, live_rx: Receiver<LiveEvent>, cfg: DisplayConfig) {
    let mut out = match Output::start(&cfg) {
        Ok(o) => o,
        Err(e) => {
            log::error!("HUB75 init failed: {e:#}; display disabled");
            return;
        }
    };
    let mut canvas = Canvas::default();
    let mut clock = StepClock::default();
    let mut builder = SceneBuilder::default();
    let mut sims = SimHost::default();
    let mut live = LiveLayers::default();
    let mut stats = Stats::new();
    let psram = has_psram();
    let started = now_ms();
    let mut last_key = None;
    let mut last_mode = core::ptr::null();

    loop {
        let t0 = now_ms();
        let unix = unix_ms();
        let boot_test = t0 - started < BOOT_TEST_MS;
        let (view, is_off, brightness, flash, version, setup, name) = {
            let p = shared.panel.lock().unwrap();
            let mode = Arc::as_ptr(&p.view.mode);
            let name = (mode != last_mode).then(|| p.mode.clone());
            last_mode = mode;
            (p.view.clone(), p.is_off, p.brightness, p.flash.clone(), p.version, p.setup.clone(), name)
        };
        stats.tick(name);
        let layers = live.poll(live_rx.try_iter(), is_off, t0);
        let step = clock.tick(t0, view.is_paused || is_off);

        let key = Some((step, version, unix / 1000, layers.key, boot_test));
        let redraw = last_key != key;
        if redraw {
            last_key = key;
            let mode = if boot_test {
                Mode::Test(TestScene::default())
            } else {
                match builder.build(&view, step, unix, setup.as_ref()) {
                    m if !psram && needs_psram(&m) => low_memory_notice(),
                    m => m,
                }
            };
            let scene = Scene {
                mode,
                panel: PanelState {
                    is_paused: view.is_paused,
                    is_off: is_off && !boot_test,
                    flash,
                    brightness: if boot_test { 1.0 } else { brightness },
                    overlay: layers.overlay,
                    doodle: layers.doodle,
                },
            };
            let t = now_us();
            let _ = display_core::render_with_sims(&scene, step, &mut sims, &mut canvas);
            stats.rendered(now_us() - t);
            shared.frames.fetch_add(1, Ordering::Relaxed);
        }
        out.update(&canvas, redraw, &shared, &mut stats);

        // Always yield at least a tick so core 1's idle task (and the
        // task watchdog) get to run.
        let spent = now_ms() - t0;
        std::thread::sleep(Duration::from_millis(FRAME_MS.saturating_sub(spent).max(1)));
    }
}

/// FNV-1a over whole pixels: tells changed frames from unchanged ones.
fn picture_hash(px: &[[u8; 3]]) -> u64 {
    px.iter().fold(0xcbf2_9ce4_8422_2325, |h, &[r, g, b]| {
        (h ^ u64::from(u32::from_le_bytes([r, g, b, 0]))).wrapping_mul(0x0100_0000_01b3)
    })
}
