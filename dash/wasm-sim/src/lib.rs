//! WASM glue around `display-core`. Browser side calls
//! [`Renderer::tick`] each rAF; tick returns RGBA bytes the JS side
//! paints onto a 64×64 ImageData.

use std::sync::Arc;

use display_core::{
    overlay::{ActiveOverlay, DoodleLayer, OverlayEvent},
    render_with_sims, LocalTime, Mode, Scene, SimHost,
};
use embedded_graphics::{
    pixelcolor::Rgb888, prelude::*, draw_target::DrawTarget, geometry::Size,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn init() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
pub struct Renderer {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    scene: Scene,
    /// Fractional scene steps accumulated from wall time. The scene
    /// `step` unit is a nominal 60/s (mirroring the driver's
    /// StepClock); deriving it from the rAF timestamp instead of
    /// counting callbacks keeps animation speed identical on 60Hz and
    /// 144Hz displays — and identical to the physical panel.
    step_acc: f64,
    last_ms: Option<f64>,
    /// Persistent state for simulation modes — the SAME display-core
    /// code the Pi driver runs, so the preview needs no TS reimpl.
    sims: SimHost,
    /// Reaction playing over the scene, and the rAF time it started
    /// (`None` until the first tick after it was triggered).
    overlay: Option<(OverlayEvent, Option<f64>)>,
    /// Live doodle layer pushed by the dash (RGB, black = clear).
    doodle: Option<DoodleLayer>,
}

#[wasm_bindgen]
impl Renderer {
    /// Create a renderer for a `width × height` matrix. Sized to match
    /// the panel (default 64×64).
    #[wasm_bindgen(constructor)]
    pub fn new(width: u32, height: u32) -> Renderer {
        Renderer {
            width,
            height,
            pixels: vec![0; (width * height * 4) as usize],
            scene: Scene::default(),
            step_acc: 0.0,
            last_ms: None,
            sims: SimHost::default(),
            overlay: None,
            doodle: None,
        }
    }

    /// Start a reaction overlay (`display_core::overlay::OverlayEvent`
    /// JSON — the same payload broadcast to the panel). Replaces any
    /// overlay already playing. Returns its length in milliseconds so
    /// the caller knows how long to keep the render loop running.
    #[wasm_bindgen(js_name = triggerOverlay)]
    pub fn trigger_overlay(&mut self, json: &str) -> Result<f64, JsError> {
        let event: OverlayEvent =
            serde_json::from_str(json).map_err(|e| JsError::new(&format!("overlay parse: {e}")))?;
        let event = event.sanitized();
        let ms = f64::from(event.duration_steps()) * (1000.0 / 60.0);
        self.overlay = Some((event, None));
        Ok(ms)
    }

    /// Replace the doodle layer: 64×64×3 RGB bytes (black =
    /// transparent) at `alpha` 0–255. An empty slice or zero alpha
    /// hides it.
    #[wasm_bindgen(js_name = setDoodle)]
    pub fn set_doodle(&mut self, rgb: &[u8], alpha: u8) {
        self.doodle = (alpha > 0 && rgb.len() == 64 * 64 * 3).then(|| DoodleLayer {
            px: Arc::new(rgb.to_vec()),
            alpha,
        });
    }

    /// Replace the renderable state (entries + panel scroll/pause/flash).
    /// Pass a JSON string; we parse here so the JS shape is whatever
    /// `serde` accepts on `Scene`.
    #[wasm_bindgen(js_name = setSceneJson)]
    pub fn set_scene_json(&mut self, json: &str) -> Result<(), JsError> {
        self.scene =
            serde_json::from_str(json).map_err(|e| JsError::new(&format!("frame parse: {e}")))?;
        Ok(())
    }

    /// Patch the injected local wall-clock time of the active scene
    /// without a JSON round-trip. The time-of-day scenes (tetris,
    /// aquarium, city) read `now` — tetris animates its drop sequence
    /// off `millis` — so call this every frame, before `tick`, with
    /// the browser's local `Date` (hours/minutes/seconds/ms). A no-op
    /// for other modes, and while the panel is paused/off (the frame
    /// freezes, mirroring the driver's freeze-on-pause).
    #[wasm_bindgen(js_name = setLocalTime)]
    pub fn set_local_time(&mut self, hour: u8, minute: u8, second: u8, millis: u16) {
        if self.scene.panel.is_paused || self.scene.panel.is_off {
            return;
        }
        let now = LocalTime { hour, minute, second, millis };
        match &mut self.scene.mode {
            Mode::Tetris(t) => t.now = now,
            Mode::Aquarium(a) => a.now = now,
            Mode::City(c) => c.now = now,
            _ => {}
        }
    }

    /// Render the current frame into the pixel buffer and return the
    /// RGBA bytes. `now_ms` is the caller's monotonic clock — pass the
    /// requestAnimationFrame timestamp (or `performance.now()`); steps
    /// advance from elapsed time unless the panel is paused/off, so
    /// animations resume exactly where they froze. JS wraps the result
    /// as a Uint8ClampedArray and feeds it to ImageData; wasm-bindgen
    /// copies the bytes once on return — 16KiB at rAF is negligible.
    #[allow(clippy::cast_possible_truncation)]
    #[allow(clippy::cast_sign_loss)]
    pub fn tick(&mut self, now_ms: f64) -> Result<Vec<u8>, JsError> {
        // Clamp gaps (hidden tab, debugger) so resuming doesn't
        // fast-forward the scene; mirrors the driver's StepClock.
        let dt = match self.last_ms {
            Some(last) => (now_ms - last).clamp(0.0, 250.0),
            None => 0.0,
        };
        self.last_ms = Some(now_ms);
        if !self.scene.panel.is_paused && !self.scene.panel.is_off {
            self.step_acc += dt * (60.0 / 1000.0);
        }
        let step = self.step_acc as usize;

        // Overlays age in wall time, independent of pause (as on the
        // panel), and vanish while the panel is off.
        let overlay = match &mut self.overlay {
            Some((event, start)) if !self.scene.panel.is_off => {
                let t0 = *start.get_or_insert(now_ms);
                let age = ((now_ms - t0).max(0.0) * (60.0 / 1000.0)) as u32;
                Some(ActiveOverlay { event: event.clone(), age })
            }
            _ => None,
        };
        if overlay.as_ref().is_some_and(ActiveOverlay::finished) || self.scene.panel.is_off {
            self.overlay = None;
        }
        self.scene.panel.overlay = overlay.filter(|o| !o.finished());
        self.scene.panel.doodle.clone_from(&self.doodle);

        let mut target = PixelBuffer {
            width: self.width,
            height: self.height,
            pixels: &mut self.pixels,
        };
        render_with_sims(&self.scene, step, &mut self.sims, &mut target)
            .map_err(|_| JsError::new("render error"))?;
        Ok(self.pixels.clone())
    }

}

struct PixelBuffer<'a> {
    width: u32,
    height: u32,
    pixels: &'a mut [u8],
}

impl DrawTarget for PixelBuffer<'_> {
    type Color = Rgb888;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = embedded_graphics::Pixel<Self::Color>>,
    {
        let w = self.width as i32;
        let h = self.height as i32;
        for embedded_graphics::Pixel(pt, color) in pixels {
            if pt.x < 0 || pt.y < 0 || pt.x >= w || pt.y >= h {
                continue;
            }
            let idx = ((pt.y as u32 * self.width + pt.x as u32) * 4) as usize;
            self.pixels[idx] = color.r();
            self.pixels[idx + 1] = color.g();
            self.pixels[idx + 2] = color.b();
            self.pixels[idx + 3] = 255;
        }
        Ok(())
    }
}

impl embedded_graphics::geometry::OriginDimensions for PixelBuffer<'_> {
    fn size(&self) -> Size {
        Size::new(self.width, self.height)
    }
}
