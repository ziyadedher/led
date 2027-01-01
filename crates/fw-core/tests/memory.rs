//! Heap budgets for boards without PSRAM, where Wi-Fi, two TLS sessions
//! and the panel buffers leave about 55 KB for the scene and everything
//! else. An allocation failure reboots the board, into the same scene.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use display_core::{render_with_sims, PanelState, Scene, SimHost};
use fw_core::hub75::Canvas;
use fw_core::realtime::{classify, Frame};
use fw_core::scene::{needs_psram, PanelView, PreparedMode, SceneBuilder, MODES};

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// Largest single allocation.
static BLOCK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        PEAK.fetch_max(NOW.fetch_add(l.size(), SeqCst) + l.size(), SeqCst);
        BLOCK.fetch_max(l.size(), SeqCst);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), SeqCst);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static A: Counting = Counting;

const SCENE_BUDGET: usize = 24 * 1024;
/// The heap is fragmented: bigger single blocks fail with 40 KB free.
const BLOCK_BUDGET: usize = 12 * 1024;

fn every_scene_fits_without_psram() {
    let with = |key: &str, values: &[&str]| -> Vec<String> {
        values.iter().map(|v| format!("{{\"{key}\":\"{v}\"}}")).collect()
    };
    let mut over = Vec::new();
    for mode in MODES {
        let configs = match *mode {
            "fx" => with(
                "effect",
                &["Tunnel", "Rotozoom", "Twister", "Copper", "Moire", "Kefrens", "Julia", "Chladni", "Aurora", "BlackHole"],
            ),
            "sky" => with("face", &["Moon", "Sun", "Terminator"]),
            _ => vec!["{}".into()],
        };
        for config in configs {
            let view = PanelView {
                resolved: true,
                mode: std::sync::Arc::new(PreparedMode::parse(mode, Some(&config))),
                ..PanelView::default()
            };
            let mut canvas = Canvas::default();
            let base = NOW.load(SeqCst);
            PEAK.store(base, SeqCst);
            BLOCK.store(0, SeqCst);
            let (mut builder, mut sims) = (SceneBuilder::default(), SimHost::default());
            let mut skipped = false;
            for step in (0..3000).step_by(7) {
                let scene = Scene {
                    mode: builder.build(&view, step, 1_795_968_062_345 + step as i64 * 16, None),
                    panel: PanelState { brightness: 0.6, ..PanelState::default() },
                };
                if needs_psram(&scene.mode) {
                    skipped = true;
                    break;
                }
                render_with_sims(&scene, step, &mut sims, &mut canvas).unwrap();
            }
            let used = PEAK.load(SeqCst) - base;
            let block = BLOCK.load(SeqCst);
            println!("{mode} {config}: {used}, largest block {block}{}", if skipped { " (needs PSRAM)" } else { "" });
            if !skipped && (used > SCENE_BUDGET || block > BLOCK_BUDGET) {
                over.push(format!("{mode} {config}: {used}, block {block}"));
            }
        }
    }
    assert!(over.is_empty(), "over {SCENE_BUDGET} bytes, or {BLOCK_BUDGET} in one block: {over:#?}");
}

fn heartbeat_echo_costs_under_a_kilobyte() {
    let held = "2026-11-28T10:00:00.123456+00:00";
    let text = std::fs::read_to_string(format!(
        "{}/tests/fixtures/realtime_panel_update_heartbeat.json",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let base = NOW.load(SeqCst);
    PEAK.store(base, SeqCst);
    assert_eq!(classify(&text, held), Frame::Ignore);
    let used = PEAK.load(SeqCst) - base;
    assert!(used < 1024, "peak {used} bytes");
}

/// One test: the counters are global, and a second test thread (or the
/// harness reporting on one) would be counted too.
#[test]
fn memory_budgets() {
    heartbeat_echo_costs_under_a_kilobyte();
    every_scene_fits_without_psram();
}
