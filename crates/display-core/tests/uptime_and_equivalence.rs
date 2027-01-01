//! Long-uptime and optimisation-equivalence tests.
//!
//! * Every mode must keep rendering — without panicking under debug
//!   overflow checks — at step counts reached after weeks of uptime,
//!   and the rotating/scrolling scenes must keep animating smoothly.
//! * The text renderer's off-screen culling and the brightness LUT
//!   must produce exactly the pixels of the straightforward
//!   implementations they replaced.

use std::collections::HashSet;

use display_core::{
    fx::{FxEffect, FxScene},
    render, render_with_sims,
    setup::SetupScene,
    shapes::{ShapeKind, ShapesScene},
    text::{MarqueeOptions, RainbowOptions, Rgb, TextEntry, TextEntryColor, TextEntryOptions, TextScene},
    Mode, PanelState, Scene, SimHost,
};
use embedded_graphics::{
    mono_font::{ascii::FONT_5X8, MonoTextStyleBuilder},
    pixelcolor::Rgb888,
    prelude::*,
    text::Text,
    Pixel,
};

const W: u32 = 64;
const H: u32 = 64;

/// ~52 days of unpaused uptime at 60 steps/s.
const LONG_UPTIME: usize = 1 << 28;

#[derive(Clone, PartialEq, Eq)]
struct Canvas {
    pixels: Vec<Rgb888>,
}

impl Canvas {
    fn new() -> Self {
        Self {
            pixels: vec![Rgb888::BLACK; (W * H) as usize],
        }
    }

    fn lit(&self) -> usize {
        self.pixels.iter().filter(|p| **p != Rgb888::BLACK).count()
    }
}

impl DrawTarget for Canvas {
    type Color = Rgb888;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Rgb888>>,
    {
        for Pixel(p, c) in pixels {
            if p.x >= 0 && p.y >= 0 && (p.x as u32) < W && (p.y as u32) < H {
                self.pixels[(p.y as u32 * W + p.x as u32) as usize] = c;
            }
        }
        Ok(())
    }
}

impl OriginDimensions for Canvas {
    fn size(&self) -> Size {
        Size::new(W, H)
    }
}

fn scene(mode: Mode) -> Scene {
    Scene {
        mode,
        panel: PanelState::default(),
    }
}

fn entry(text: &str, color: TextEntryColor, marquee: u32) -> TextEntry {
    TextEntry {
        text: text.to_owned(),
        options: TextEntryOptions {
            color,
            marquee: MarqueeOptions { speed: marquee },
        },
    }
}

const ORANGE: Rgb = Rgb { r: 255, g: 138, b: 44 };

fn every_mode() -> Vec<(String, Mode)> {
    let mut modes: Vec<(String, Mode)> = vec![
        (
            "text".into(),
            Mode::Text(TextScene {
                entries: vec![
                    entry("marquee at max speed, long enough to scroll", TextEntryColor::Rgb(ORANGE), 10),
                    entry(
                        "per-letter rainbow marquee",
                        TextEntryColor::Rainbow(RainbowOptions { is_per_letter: true, speed: 10 }),
                        10,
                    ),
                    entry(
                        "rainbow",
                        TextEntryColor::Rainbow(RainbowOptions { is_per_letter: false, speed: 10 }),
                        0,
                    ),
                ],
                scroll: 0,
            }),
        ),
        (
            "setup".into(),
            Mode::Setup(SetupScene {
                color: ORANGE,
                ssid: "led-setup-a-rather-long-ssid".into(),
                portal_url: "http://10.42.0.1/".into(),
                note: None,
            }),
        ),
        ("boot".into(), Mode::Boot(display_core::boot::BootScene::default())),
    ];
    for kind in [
        ShapeKind::Cube,
        ShapeKind::Tetrahedron,
        ShapeKind::Octahedron,
        ShapeKind::Icosahedron,
        ShapeKind::Torus,
        ShapeKind::Hypercube,
    ] {
        modes.push((
            format!("shapes/{kind:?}"),
            Mode::Shapes(ShapesScene { kind, speed: 16.0, ..ShapesScene::default() }),
        ));
    }
    for tag in [
        "Plasma", "Fire", "Rain", "Starfield", "Lava", "Warp", "Physarum", "Rd", "Fluid", "Sand",
        "Swarm", "Tetris", "Fireworks", "Aquarium", "City", "Maze", "Sort",
    ] {
        let mode: Mode = serde_json::from_str(&format!("{{\"{tag}\":{{}}}}")).unwrap();
        modes.push((tag.to_lowercase(), mode));
    }
    for effect in [
        FxEffect::Tunnel,
        FxEffect::Rotozoom,
        FxEffect::Twister,
        FxEffect::Copper,
        FxEffect::Moire,
        FxEffect::Kefrens,
        FxEffect::Julia,
        FxEffect::Chladni,
        FxEffect::Aurora,
        FxEffect::BlackHole,
    ] {
        modes.push((
            format!("fx/{effect:?}"),
            Mode::Fx(FxScene { effect, speed: 8.0, ..FxScene::default() }),
        ));
    }
    modes
}

#[test]
fn every_mode_renders_at_long_uptime() {
    // Run under the test profile's overflow checks: any `step as i32`
    // style cast that wraps panics here.
    // Up to the 32-bit usize ceiling the armv6 driver can reach (its
    // StepClock saturates there, ~828 days).
    for start in [LONG_UPTIME, (1 << 31) + 12_345, u32::MAX as usize - 8] {
        for (label, mode) in every_mode() {
            let s = scene(mode);
            let mut sims = SimHost::default();
            let mut canvas = Canvas::new();
            for step in start..start + 4 {
                render_with_sims(&s, step, &mut sims, &mut canvas)
                    .unwrap_or_else(|e| match e {});
            }
            let _ = label;
        }
    }
}

#[test]
fn shapes_keep_rotating_smoothly_at_long_uptime() {
    for start in [1_000, 1 << 24, LONG_UPTIME] {
        let s = scene(Mode::Shapes(ShapesScene {
            kind: ShapeKind::Cube,
            speed: 1.0,
            ..ShapesScene::default()
        }));
        let mut distinct = HashSet::new();
        for step in start..start + 60 {
            let mut c = Canvas::new();
            render(&s, step, &mut c).unwrap();
            distinct.insert(c.pixels);
        }
        // The old `step as f32` clock collapsed this to 3/60 by ~52
        // days. At ordinary uptimes it's ~55/60 (adjacent steps can
        // rasterize identically at this size).
        assert!(
            distinct.len() >= 45,
            "only {} distinct frames out of 60 at step {start}",
            distinct.len()
        );
    }
}

#[test]
fn text_marquee_keeps_scrolling_at_long_uptime() {
    let s = scene(Mode::Text(TextScene {
        entries: vec![entry("hello, long uptime", TextEntryColor::Rgb(ORANGE), 10)],
        scroll: 0,
    }));
    for start in [1_000, 300_000_000, LONG_UPTIME * 4] {
        let mut blank = 0;
        for step in start..start + 400 {
            let mut c = Canvas::new();
            render(&s, step, &mut c).unwrap();
            if c.lit() == 0 {
                blank += 1;
            }
        }
        // The line is off-screen only during the canvas-width gap of
        // each cycle (the overflowed i32 math blanked ~46% instead).
        assert!(blank < 40, "{blank}/400 blank frames at step {start}");
    }
}

/* ─── equivalence with the pre-optimisation implementations ───────── */

/// The text renderer as it was before off-screen culling: every entry
/// and every character drawn, clipped pixel by pixel by the target.
fn reference_text(frame: &TextScene, step: usize, canvas: &mut Canvas) {
    let font = FONT_5X8;
    let canvas_w = W as i32;
    let pitch = (font.character_size.width + font.character_spacing) as i32;
    let rainbow = |progress: usize| -> Rgb888 {
        if progress < 255 {
            Rgb888::new((255 - progress) as u8, progress as u8, 0)
        } else if progress < 510 {
            Rgb888::new(0, (510 - progress) as u8, (progress - 255) as u8)
        } else {
            Rgb888::new((progress - 510) as u8, 0, (765 - progress) as u8)
        }
    };
    for (i, entry) in frame.entries.iter().enumerate() {
        let n = entry.text.chars().count() as i32;
        let marquee = if entry.options.marquee.speed == 0 {
            0
        } else {
            let size = n * pitch;
            let raw = (step as i32 * entry.options.marquee.speed as i32 / 10) % (size + canvas_w).max(1);
            if raw < size { -raw } else { -raw + canvas_w + size }
        };
        let y = (i as i32 + 1 - frame.scroll) * (font.character_size.height as i32 + 1) - 1;
        let style = |c: Rgb888| MonoTextStyleBuilder::new().font(&font).text_color(c).build();
        match &entry.options.color {
            TextEntryColor::Rgb(rgb) => {
                Text::new(&entry.text, Point::new(marquee, y), style((*rgb).into()))
                    .draw(canvas)
                    .unwrap();
            }
            TextEntryColor::Rainbow(RainbowOptions { is_per_letter: true, speed }) => {
                for (j, c) in entry.text.chars().enumerate() {
                    let progress = ((765.0 * (j as f64 / n.max(1) as f64)) as usize
                        + ((step * *speed as usize / 10) % 765))
                        % 765;
                    Text::new(
                        &c.to_string(),
                        Point::new(marquee + j as i32 * pitch, y),
                        style(rainbow(progress)),
                    )
                    .draw(canvas)
                    .unwrap();
                }
            }
            TextEntryColor::Rainbow(RainbowOptions { is_per_letter: false, speed }) => {
                let progress = (step * *speed as usize / 10) % 765;
                Text::new(&entry.text, Point::new(marquee, y), style(rainbow(progress)))
                    .draw(canvas)
                    .unwrap();
            }
        }
    }
}

#[test]
fn text_culling_matches_drawing_everything() {
    let texts = [
        "",
        "a",
        "exactly-ten",
        "the quick brown fox jumps over the lazy dog 0123456789",
        "ünïcödé → glyphs ✓ fall back to '?'",
        "line\nbreak and\r\ncrlf",
    ];
    let mut entries = Vec::new();
    for (k, t) in texts.iter().enumerate() {
        for (m, marquee) in [0u32, 1, 7, 10].into_iter().enumerate() {
            let color = match (k + m) % 3 {
                0 => TextEntryColor::Rgb(ORANGE),
                1 => TextEntryColor::Rainbow(RainbowOptions { is_per_letter: true, speed: 3 }),
                _ => TextEntryColor::Rainbow(RainbowOptions { is_per_letter: false, speed: 9 }),
            };
            entries.push(entry(t, color, marquee));
        }
    }
    for scroll in [-3, 0, 2, 9, 30] {
        let frame = TextScene { entries: entries.clone(), scroll };
        let s = scene(Mode::Text(frame.clone()));
        for step in (0..2_000).step_by(7) {
            let mut got = Canvas::new();
            render(&s, step, &mut got).unwrap();
            let mut want = Canvas::new();
            reference_text(&frame, step, &mut want);
            assert!(
                got == want,
                "text culling changed pixels at scroll {scroll}, step {step}"
            );
        }
    }
}

#[test]
fn brightness_lut_matches_float_scaling() {
    let modes = [
        Mode::Plasma(display_core::plasma::PlasmaScene::default()),
        Mode::Text(TextScene {
            entries: vec![entry("dim me", TextEntryColor::Rgb(ORANGE), 0)],
            scroll: 0,
        }),
    ];
    for mode in modes {
        for brightness in [0.0_f32, 0.013, 0.25, 0.5, 0.731, 0.998] {
            let full = scene(mode.clone());
            let dim = Scene {
                mode: mode.clone(),
                panel: PanelState { brightness, ..PanelState::default() },
            };
            let mut a = Canvas::new();
            render(&full, 321, &mut a).unwrap();
            let mut b = Canvas::new();
            render(&dim, 321, &mut b).unwrap();
            let scale = |c: u8| (f32::from(c) * brightness) as u8;
            let want: Vec<Rgb888> = a
                .pixels
                .iter()
                .map(|p| Rgb888::new(scale(p.r()), scale(p.g()), scale(p.b())))
                .collect();
            assert!(b.pixels == want, "brightness {brightness} differs from float scaling");
        }
    }
}
