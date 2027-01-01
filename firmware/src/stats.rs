//! Render timing, stack and heap figures for the log. `scripts/fw-soak.py`
//! reads these lines, so keep the two in step.

use esp_idf_svc::sys;

use crate::shared::now_us;

/// Log period; a scene change also closes the running interval.
const PERIOD_US: u64 = 30_000_000;
/// Threads whose unused stack is worth watching.
const THREADS: [&core::ffi::CStr; 8] =
    [c"display", c"main", c"sync", c"realtime", c"controls", c"improv", c"ota", c"websocket_task"];

#[derive(Default)]
struct Timing {
    total_us: u64,
    max_us: u64,
}

impl Timing {
    fn add(&mut self, us: u64) {
        self.total_us += us;
        self.max_us = self.max_us.max(us);
    }

    fn describe(&self, n: u32) -> String {
        let ms = |us: u64| us as f32 / 1000.0;
        format!("{:.1} ms avg {:.1} max", ms(self.total_us / u64::from(n.max(1))), ms(self.max_us))
    }
}

pub struct Stats {
    scene: String,
    since_us: u64,
    frames: u32,
    encodes: u32,
    render: Timing,
    encode: Timing,
}

impl Stats {
    pub fn new() -> Self {
        Self {
            scene: String::new(),
            since_us: now_us(),
            frames: 0,
            encodes: 0,
            render: Timing::default(),
            encode: Timing::default(),
        }
    }

    pub fn rendered(&mut self, us: u64) {
        self.frames += 1;
        self.render.add(us);
    }

    pub fn encoded(&mut self, us: u64) {
        self.encodes += 1;
        self.encode.add(us);
    }

    /// Call once per loop, with the scene's name when it or its settings
    /// changed.
    pub fn tick(&mut self, changed: Option<String>) {
        let now = now_us();
        if changed.is_none() && now - self.since_us < PERIOD_US {
            return;
        }
        if self.frames > 0 {
            log::info!(
                "scene {}: {:.0} fps, render {}, encode {}",
                self.scene,
                self.frames as f32 * 1e6 / (now - self.since_us) as f32,
                self.render.describe(self.frames),
                self.encode.describe(self.encodes),
            );
            log_memory();
        }
        let scene = changed.unwrap_or_else(|| std::mem::take(&mut self.scene));
        *self = Self { scene, since_us: now, ..Self::new() };
    }
}

fn log_memory() {
    // SAFETY: plain heap queries.
    let (free, low, block) = unsafe {
        (
            sys::heap_caps_get_free_size(sys::MALLOC_CAP_INTERNAL),
            sys::heap_caps_get_minimum_free_size(sys::MALLOC_CAP_INTERNAL),
            sys::heap_caps_get_largest_free_block(sys::MALLOC_CAP_INTERNAL),
        )
    };
    let stacks: Vec<String> = THREADS
        .iter()
        .filter_map(|name| {
            // SAFETY: NUL-terminated name; NULL (no such task) is skipped.
            unsafe {
                let task = sys::xTaskGetHandle(name.as_ptr());
                (!task.is_null()).then(|| {
                    format!("{} {}", name.to_string_lossy(), sys::uxTaskGetStackHighWaterMark(task))
                })
            }
        })
        .collect();
    log::info!("memory: {free} free, {low} lowest, {block} largest block; unused stack: {}", stacks.join(", "));
}

/// Whether the board has PSRAM (the DevKitC N8 doesn't).
pub fn has_psram() -> bool {
    // SAFETY: plain heap query.
    unsafe { sys::heap_caps_get_total_size(sys::MALLOC_CAP_SPIRAM) > 0 }
}
