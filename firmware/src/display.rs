//! Render loop, pinned to core 1.
//!
//! Panel refresh is DMA (see hub75.rs), so this loop only produces new
//! frames: display-core renders into a 64x64 canvas, the current
//! limiter picks an OE dim for the frame's estimated current, the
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
    power::Limiter,
    power::CurrentModel,
    scene::{low_memory_notice, needs_psram, SceneBuilder, StepClock},
};

use crate::hub75::Hub75;
use crate::shared::{now_ms, unix_ms, Shared};

pub struct DisplayConfig {
    pub pins: Hub75Pins,
    pub clk_div: u8,
    pub color_order: ColorOrder,
    pub gamma: f32,
    pub model: CurrentModel,
}

/// Colour bars shown for this long at boot (wiring check).
const BOOT_TEST_MS: u64 = 3_000;
/// Frame period target (~60 fps); scene steps are 60/s.
const FRAME_MS: u64 = 16;
/// Stats log period.
const STATS_MS: u64 = 30_000;

pub fn run(shared: Arc<Shared>, live_rx: Receiver<LiveEvent>, cfg: DisplayConfig) {
    let plan = Plan::DEFAULT;
    let mut enc = Encoder::new(plan, cfg.color_order);
    let lut = Lut::new(cfg.gamma);
    let mut canvas = Canvas::default();

    let mut hub = match Hub75::start(&cfg.pins, cfg.clk_div, &plan, |buf| enc.encode(&canvas, &lut.table, buf)) {
        Ok(h) => h,
        Err(e) => {
            log::error!("HUB75 init failed: {e:#}; display disabled");
            loop {
                std::thread::sleep(Duration::from_secs(60));
            }
        }
    };
    // SAFETY: plain heap query.
    log::info!(
        "heap after HUB75: {} bytes free, largest block {}",
        unsafe { esp_idf_svc::sys::heap_caps_get_free_size(esp_idf_svc::sys::MALLOC_CAP_8BIT) },
        unsafe { esp_idf_svc::sys::heap_caps_get_largest_free_block(esp_idf_svc::sys::MALLOC_CAP_8BIT) },
    );
    log::info!(
        "HUB75 running: PCLK {} MHz, {} words/frame, ~{:.0} Hz refresh",
        160 / u32::from(cfg.clk_div),
        plan.words_per_frame(),
        hub.refresh_hz
    );

    let mut clock = StepClock::default();
    let mut builder = SceneBuilder::default();
    let mut sims = SimHost::default();
    let mut live = LiveLayers::default();
    let mut limiter = Limiter::new(cfg.model);
    // SAFETY: plain heap query.
    let psram = unsafe { esp_idf_svc::sys::heap_caps_get_total_size(esp_idf_svc::sys::MALLOC_CAP_SPIRAM) } > 0;
    let mut last_key = None;
    let mut last_load = 0.0f32;
    // The last picture actually pushed, so an unchanged frame (static
    // scenes, the clock between ticks) doesn't re-encode or touch DMA.
    // (A hash, not a 12 KB copy: RAM is tight without PSRAM.)
    let mut shown = None;
    let started = now_ms();
    let mut stats_at = started;
    let mut renders = 0u32;
    let mut render_ms = 0u64;

    loop {
        let t0 = now_ms();
        let unix = unix_ms();
        let budget = shared.budget_ma.load(Ordering::Relaxed);
        let logic_on_supply = shared.logic_on_supply.load(Ordering::Relaxed);

        let (view, is_off, brightness, flash, version, setup) = {
            let p = shared.panel.lock().unwrap();
            (p.view.clone(), p.is_off, p.brightness, p.flash.clone(), p.version, p.setup.clone())
        };
        let layers = live.poll(live_rx.try_iter(), is_off, t0);
        let step = clock.tick(t0, view.is_paused || is_off);
        let boot_test = t0.saturating_sub(started) < BOOT_TEST_MS;
        let key = (step, version, unix / 1000, layers.key, boot_test, setup.is_some());

        if last_key != Some(key) {
            last_key = Some(key);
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
            let r0 = now_ms();
            let _ = display_core::render_with_sims(&scene, step, &mut sims, &mut canvas);
            render_ms += now_ms() - r0;
            renders += 1;
            last_load = lut.linear_load(&canvas.px);
            let want_dim = limiter.model.max_dim(budget, last_load).min(DIM_FULL);
            let frozen = option_env!("LED_FREEZE") == Some("1") && !boot_test && t0.saturating_sub(started) > BOOT_TEST_MS + 500;
            let picture = Some(picture_hash(&canvas.px));
            if !frozen && (picture != shown || limiter.dim() != want_dim) {
                push(&mut hub, &mut enc, &mut limiter, &lut, &canvas, budget, last_load, logic_on_supply);
                shown = picture;
            }
            shared.frames.fetch_add(1, Ordering::Relaxed);
        } else if limiter.dim() != limiter.model.max_dim(budget, last_load).min(DIM_FULL) {
            // Same picture, but the limiter is still releasing (or the
            // budget changed): re-encode with the new dim.
            push(&mut hub, &mut enc, &mut limiter, &lut, &canvas, budget, last_load, logic_on_supply);
        }

        if t0 - stats_at >= STATS_MS {
            log::info!(
                "display: {renders} renders in 30 s (avg {} ms), {} buffer flips confirmed by DMA, dim {}/256, budget {budget} mA",
                render_ms / u64::from(renders.max(1)),
                Hub75::scanned_frames(),
                limiter.dim(),
            );
            // SAFETY: plain queries (NULL = the calling task).
            let (stack, free, low) = unsafe {
                use esp_idf_svc::sys;
                (
                    sys::uxTaskGetStackHighWaterMark(core::ptr::null_mut()),
                    sys::heap_caps_get_free_size(sys::MALLOC_CAP_INTERNAL),
                    sys::heap_caps_get_minimum_free_size(sys::MALLOC_CAP_INTERNAL),
                )
            };
            log::info!("memory: display stack never below {stack} bytes free; internal heap {free} free, {low} at its lowest");
            let stacks: Vec<String> = [c"main", c"sync", c"realtime", c"controls", c"improv", c"websocket_task"]
                .iter()
                .filter_map(|n| {
                    // SAFETY: NUL-terminated name; NULL (no such task) is skipped.
                    unsafe {
                        let h = esp_idf_svc::sys::xTaskGetHandle(n.as_ptr());
                        (!h.is_null()).then(|| {
                            format!("{} {}", n.to_string_lossy(), esp_idf_svc::sys::uxTaskGetStackHighWaterMark(h))
                        })
                    }
                })
                .collect();
            log::info!("memory: unused stack: {}", stacks.join(", "));
            stats_at = t0;
            renders = 0;
            render_ms = 0;
        }

        // Always yield at least a tick so core 1's idle task (and the
        // task watchdog) get to run.
        let spent = now_ms() - t0;
        std::thread::sleep(Duration::from_millis(FRAME_MS.saturating_sub(spent).max(1)));
    }
}

#[allow(clippy::too_many_arguments)]
fn push(
    hub: &mut Hub75,
    enc: &mut Encoder,
    limiter: &mut Limiter,
    lut: &Lut,
    canvas: &Canvas,
    budget: u32,
    load: f32,
    logic_on_supply: bool,
) {
    let dim = limiter.update(budget, load, logic_on_supply);
    enc.set_dim(dim);
    enc.encode(canvas, &lut.table, hub.back_mut());
    if !hub.present() {
        log::warn!("HUB75 flip timed out (DMA stalled?)");
    }
}

/// FNV-1a over whole pixels: tells changed frames from unchanged ones.
fn picture_hash(px: &[[u8; 3]]) -> u64 {
    px.iter().fold(0xcbf2_9ce4_8422_2325, |h, &[r, g, b]| {
        (h ^ u64::from(u32::from_le_bytes([r, g, b, 0]))).wrapping_mul(0x0100_0000_01b3)
    })
}
