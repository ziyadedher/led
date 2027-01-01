//! Hardware-agnostic LED-matrix render core.
//!
//! Whatever ends up on the panel comes from [`render`]. The Pi driver
//! and the in-browser simulator both call into here — same code, same
//! pixels, modulo the underlying [`DrawTarget`].
//!
//! Architecture: each render mode (text, clock, image, …) lives in
//! its own module and exposes its own per-mode frame type. The
//! top-level [`Scene`] tags which mode to dispatch to and carries
//! mode-independent panel state (flash, pause).

use std::sync::Arc;

use embedded_graphics::{
    pixelcolor::Rgb888,
    prelude::*,
    primitives::{PrimitiveStyleBuilder, Rectangle},
    Pixel,
};
use serde::{Deserialize, Serialize};

pub mod frames;
pub mod overlay;
pub mod sims;

pub use frames::{
    aquarium, boot, city, clock, fire, fireworks, fluid, fx, gif, image, lava, life, maze, physarum,
    plasma, pong, rain, rd, sand, setup, shapes, sky, sort, starfield, swarm, test, tetris, text,
    warp,
};
pub use frames::kit::LocalTime;
pub use sims::SimHost;
pub use frames::text::{
    MarqueeOptions, RainbowOptions, Rgb, TextEntry, TextEntryColor, TextEntryOptions,
};

#[derive(PartialEq, Eq, Clone, Debug, Default, Deserialize, Serialize)]
pub struct FlashState {
    pub is_active: bool,
    pub on_steps: usize,
    pub total_steps: usize,
}

/// Mode-independent panel state. Flash + pause behave the same no
/// matter which mode is active — overlay applied after the per-mode
/// renderer runs. `is_off` short-circuits the dispatch entirely
/// (panel renders fully black) without disturbing the configured
/// mode — flipping back gives you the same scene you left.
/// `brightness` is a final 0.0–1.0 multiplier applied to every pixel.
// Not `Eq`: `brightness` is an f32.
#[derive(PartialEq, Clone, Debug, Deserialize, Serialize)]
pub struct PanelState {
    pub is_paused: bool,
    pub is_off: bool,
    pub flash: FlashState,
    /// Final brightness multiplier in [0, 1] applied to every pixel
    /// before output. 1.0 = full. Missing in older persisted scenes,
    /// so it defaults to full rather than black.
    #[serde(default = "full_brightness")]
    pub brightness: f32,
    /// Reaction animation playing over the scene (see [`overlay`]).
    /// Ephemeral, injected per frame by the driver / WASM preview from
    /// Realtime Broadcast events — never persisted, so not on the wire.
    #[serde(skip)]
    pub overlay: Option<overlay::ActiveOverlay>,
    /// Live finger-drawn doodle layer, same story as `overlay`.
    #[serde(skip)]
    pub doodle: Option<overlay::DoodleLayer>,
}

fn full_brightness() -> f32 {
    1.0
}

impl Default for PanelState {
    fn default() -> Self {
        Self {
            is_paused: false,
            is_off: false,
            flash: FlashState::default(),
            brightness: 1.0,
            overlay: None,
            doodle: None,
        }
    }
}

/// Tagged union over render modes. Externally-tagged so JSON looks
/// like `{ "Text": {...} }` — easy for the dash to construct
/// directly.
///
/// Image/Gif payloads are `Arc`-wrapped so the driver's per-frame
/// scene rebuild is an atomic-increment instead of a 720KB Vec
/// memcpy on cache hits. The wire format is unchanged — serde
/// transparently (de)serializes `Arc<T>` as `T`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub enum Mode {
    Text(text::TextScene),
    Clock(clock::ClockScene),
    Life(life::LifeScene),
    Image(Arc<image::ImageScene>),
    Gif(Arc<gif::GifScene>),
    Shapes(shapes::ShapesScene),
    Test(test::TestScene),
    Plasma(plasma::PlasmaScene),
    Fire(fire::FireScene),
    Rain(rain::RainScene),
    Starfield(starfield::StarfieldScene),
    Lava(lava::LavaScene),
    Warp(warp::WarpScene),
    Fx(fx::FxScene),
    Sky(sky::SkyScene),
    Pong(pong::PongScene),
    Tetris(tetris::TetrisScene),
    Fireworks(fireworks::FireworksScene),
    Aquarium(aquarium::AquariumScene),
    City(city::CityScene),
    // Stateful sims — the payload is just config; per-frame state
    // lives in the caller's SimHost (see `sims`).
    Physarum(physarum::PhysarumConfig),
    Rd(rd::RdConfig),
    Fluid(fluid::FluidConfig),
    Sand(sand::SandConfig),
    Swarm(swarm::SwarmConfig),
    Maze(maze::MazeConfig),
    Sort(sort::SortConfig),
    Boot(boot::BootScene),
    Setup(setup::SetupScene),
}

impl Default for Mode {
    fn default() -> Self {
        Self::Text(text::TextScene::default())
    }
}

/// One frame of input — what to render plus how the panel as a whole
/// is configured (paused, flashing).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Scene {
    pub mode: Mode,
    pub panel: PanelState,
}

/// Render one frame onto `canvas` without sim state — stateful sim
/// modes render their initial frame. Convenience wrapper for callers
/// (tests, tooling) that never show sims; the driver and the WASM
/// simulator use [`render_with_sims`].
pub fn render<D>(frame: &Scene, step: usize, canvas: &mut D) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    let mut sims = SimHost::default();
    render_with_sims(frame, step, &mut sims, canvas)
}

/// Render one frame onto `canvas`. `step` is the scene-animation
/// counter (a nominal 60/s wall clock — see the driver's StepClock).
/// `sims` carries the persistent state for simulation modes; keep one
/// per render loop and pass it every frame.
pub fn render_with_sims<D>(
    frame: &Scene,
    step: usize,
    sims: &mut SimHost,
    canvas: &mut D,
) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    canvas.clear(Rgb888::BLACK)?;

    if frame.panel.is_off {
        // Skip mode dispatch + flash overlay. The black canvas is the
        // entire output.
        return Ok(());
    }

    let brightness = finite_unit(frame.panel.brightness);
    // A visible doodle dims the scene underneath so the drawing reads.
    let scene_scale = brightness * overlay::backdrop_scale(frame.panel.doodle.as_ref());
    if scene_scale >= 0.999 {
        outlined(|| dispatch(frame, step, sims, canvas))?;
    } else {
        // Render through a wrapper that scales every drawn pixel.
        // embedded-graphics' fill_*/clear default impls all route
        // through draw_iter, so this catches every mode + the flash
        // overlay without each renderer knowing about brightness.
        outlined(|| dispatch(frame, step, sims, &mut BrightnessTarget::new(canvas, scene_scale)))?;
    }

    // Live layers go on top at the panel's own brightness.
    let (ov, doodle) = (frame.panel.overlay.as_ref(), frame.panel.doodle.as_ref());
    if ov.is_some() || doodle.is_some() {
        if brightness >= 0.999 {
            outlined(|| overlay::draw(ov, doodle, canvas))?;
        } else {
            outlined(|| overlay::draw(ov, doodle, &mut BrightnessTarget::new(canvas, brightness)))?;
        }
    }
    Ok(())
}

/// Brightness clamped to [0, 1]; NaN (a corrupt persisted value)
/// renders at full rather than black.
fn finite_unit(v: f32) -> f32 {
    if v.is_nan() {
        1.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

/// Run `f` in its own stack frame. Without this LLVM inlines every
/// scene into [`dispatch`], whose frame then reserves stack for all of
/// them at once (30+ KB): an overflow on the ESP32's render thread.
#[inline(never)]
fn outlined<R>(f: impl FnOnce() -> R) -> R {
    f()
}

fn dispatch<D>(frame: &Scene, step: usize, sims: &mut SimHost, canvas: &mut D) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    match &frame.mode {
        Mode::Text(t) => outlined(|| text::render(t, step, canvas))?,
        Mode::Clock(c) => outlined(|| clock::render(c, canvas))?,
        Mode::Life(l) => outlined(|| life::render(l, canvas))?,
        Mode::Image(i) => outlined(|| image::render(i.as_ref(), canvas))?,
        Mode::Gif(g) => outlined(|| gif::render(g.as_ref(), step, canvas))?,
        Mode::Shapes(s) => outlined(|| shapes::render(s, step, canvas))?,
        Mode::Test(t) => outlined(|| test::render(t, canvas))?,
        Mode::Plasma(p) => outlined(|| plasma::render(p, step, canvas))?,
        Mode::Fire(f) => outlined(|| fire::render(f, step, canvas))?,
        Mode::Rain(r) => outlined(|| rain::render(r, step, canvas))?,
        Mode::Starfield(s) => outlined(|| starfield::render(s, step, canvas))?,
        Mode::Lava(l) => outlined(|| lava::render(l, step, canvas))?,
        Mode::Warp(w) => outlined(|| warp::render(w, step, canvas))?,
        Mode::Fx(f) => outlined(|| fx::render(f, step, canvas))?,
        Mode::Sky(s) => outlined(|| sky::render(s, step, canvas))?,
        Mode::Pong(p) => outlined(|| pong::render(p, step, canvas))?,
        Mode::Tetris(t) => outlined(|| tetris::render(t, step, canvas))?,
        Mode::Fireworks(f) => outlined(|| fireworks::render(f, step, canvas))?,
        Mode::Aquarium(a) => outlined(|| aquarium::render(a, step, canvas))?,
        Mode::City(c) => outlined(|| city::render(c, step, canvas))?,
        Mode::Physarum(c) => outlined(|| physarum::render(sims.physarum(c, step), c, canvas))?,
        Mode::Rd(c) => outlined(|| rd::render(sims.rd(c, step), c, canvas))?,
        Mode::Fluid(c) => outlined(|| fluid::render(sims.fluid(c, step), c, canvas))?,
        Mode::Sand(c) => outlined(|| sand::render(sims.sand(c, step), c, canvas))?,
        Mode::Swarm(c) => outlined(|| swarm::render(sims.swarm(c, step), c, canvas))?,
        Mode::Maze(c) => outlined(|| maze::render(sims.maze(c, step), c, canvas))?,
        Mode::Sort(c) => outlined(|| sort::render(sims.sort(c, step), c, canvas))?,
        Mode::Boot(b) => outlined(|| boot::render(b, step, canvas))?,
        Mode::Setup(s) => outlined(|| setup::render(s, step, canvas))?,
    }
    outlined(|| apply_flash(canvas, &frame.panel, step))?;
    Ok(())
}

/// `DrawTarget` wrapper that scales every pixel's color by `scale`
/// before forwarding to the real canvas. Used to apply the panel's
/// global brightness as a final multiply.
///
/// The multiply is precomputed into a 256-entry LUT once per frame:
/// `(c as f32 * scale) as u8` per channel per pixel was ~12k float
/// multiplies + saturating float→int conversions a frame, which on
/// the Pi Zero W's VFPv2 cost several times the render of a cheap
/// scene. The table holds exactly those values, so output is
/// bit-identical.
struct BrightnessTarget<'a, D> {
    inner: &'a mut D,
    lut: [u8; 256],
}

impl<'a, D> BrightnessTarget<'a, D> {
    #[allow(clippy::cast_possible_truncation)]
    #[allow(clippy::cast_sign_loss)]
    fn new(inner: &'a mut D, scale: f32) -> Self {
        let mut lut = [0u8; 256];
        for (c, out) in (0u8..=255).zip(lut.iter_mut()) {
            *out = (f32::from(c) * scale) as u8;
        }
        Self { inner, lut }
    }
}

#[inline]
fn scale_rgb(lut: &[u8; 256], c: Rgb888) -> Rgb888 {
    Rgb888::new(
        lut[usize::from(c.r())],
        lut[usize::from(c.g())],
        lut[usize::from(c.b())],
    )
}

impl<D> DrawTarget for BrightnessTarget<'_, D>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    type Color = Rgb888;
    type Error = D::Error;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Rgb888>>,
    {
        let lut = &self.lut;
        self.inner
            .draw_iter(pixels.into_iter().map(|Pixel(p, c)| Pixel(p, scale_rgb(lut, c))))
    }

    fn fill_contiguous<I>(&mut self, area: &Rectangle, colors: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Rgb888>,
    {
        let lut = &self.lut;
        self.inner
            .fill_contiguous(area, colors.into_iter().map(|c| scale_rgb(lut, c)))
    }

    fn fill_solid(&mut self, area: &Rectangle, color: Rgb888) -> Result<(), Self::Error> {
        let c = scale_rgb(&self.lut, color);
        self.inner.fill_solid(area, c)
    }
}

impl<D> OriginDimensions for BrightnessTarget<'_, D>
where
    D: OriginDimensions,
{
    fn size(&self) -> Size {
        self.inner.size()
    }
}

fn apply_flash<D>(canvas: &mut D, panel: &PanelState, step: usize) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    if !panel.flash.is_active || panel.is_paused || panel.flash.total_steps == 0 {
        return Ok(());
    }
    let progress = step % panel.flash.total_steps;
    if progress >= panel.flash.on_steps {
        return Ok(());
    }
    let style = PrimitiveStyleBuilder::new()
        .fill_color(Rgb888::WHITE)
        .build();
    Rectangle::new(Point::zero(), canvas.size())
        .into_styled(style)
        .draw(canvas)?;
    Ok(())
}
