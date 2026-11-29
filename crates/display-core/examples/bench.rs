//! Host-side render benchmark + output fingerprint.
//!
//! ```text
//! cargo run -p display-core --release --example bench            # all scenes
//! cargo run -p display-core --release --example bench -- fluid   # filter by label
//! FRAMES=600 cargo run -p display-core --release --example bench
//! ```
//!
//! For every scene this renders `FRAMES` consecutive frames (one step
//! per frame, through a persistent `SimHost`, into a 64×64 row-major
//! buffer like the driver's `PixelBuffer`) and prints the mean µs per
//! frame plus an FNV-1a hash of every rendered pixel. Timings are host
//! numbers — scale by roughly 30-60x for a Pi Zero W (ARM1176, no
//! SIMD) — so compare runs on the same machine. The hash column lets a
//! perf change prove it left the output untouched: run before and
//! after, and diff the hashes.

use std::convert::Infallible;
use std::hint::black_box;
use std::time::Instant;

use display_core::{
    fx::{FxEffect, FxScene},
    gif::{GifFrame, GifScene},
    image::ImageScene,
    render_with_sims,
    shapes::{ShapeKind, ShapesScene},
    text::{MarqueeOptions, RainbowOptions, Rgb, TextEntry, TextEntryColor, TextEntryOptions, TextScene},
    Mode, PanelState, Scene, SimHost,
};
use embedded_graphics::{pixelcolor::Rgb888, prelude::*, Pixel};

const W: u32 = 64;
const H: u32 = 64;

struct Buffer {
    pixels: Vec<Rgb888>,
}

impl DrawTarget for Buffer {
    type Color = Rgb888;
    type Error = Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Infallible>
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

    fn clear(&mut self, color: Rgb888) -> Result<(), Infallible> {
        self.pixels.fill(color);
        Ok(())
    }
}

impl OriginDimensions for Buffer {
    fn size(&self) -> Size {
        Size::new(W, H)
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

fn orange() -> TextEntryColor {
    TextEntryColor::Rgb(Rgb { r: 255, g: 138, b: 44 })
}

fn scenes() -> Vec<(String, Mode, PanelState)> {
    let full = PanelState::default();
    let dim = PanelState {
        brightness: 0.5,
        ..PanelState::default()
    };
    let long = "the quick brown fox jumps over the lazy dog, 0123456789 ABCDEF";
    let mut v: Vec<(String, Mode, PanelState)> = Vec::new();

    v.push((
        "text/3x20".into(),
        Mode::Text(TextScene {
            entries: (0..3)
                .map(|i| entry(&long[..20], orange(), if i == 1 { 10 } else { 0 }))
                .collect(),
            scroll: 0,
        }),
        full.clone(),
    ));
    v.push((
        "text/30x60".into(),
        Mode::Text(TextScene {
            entries: (0..30)
                .map(|i| entry(&long[..60], orange(), if i % 2 == 0 { 10 } else { 0 }))
                .collect(),
            scroll: 0,
        }),
        full.clone(),
    ));
    v.push((
        "text/30x60-rainbow".into(),
        Mode::Text(TextScene {
            entries: (0..30)
                .map(|i| {
                    entry(
                        &long[..60],
                        TextEntryColor::Rainbow(RainbowOptions {
                            is_per_letter: i % 3 != 0,
                            speed: 7,
                        }),
                        if i % 2 == 0 { 10 } else { 0 },
                    )
                })
                .collect(),
            scroll: 1,
        }),
        full.clone(),
    ));

    let image = ImageScene {
        width: W,
        height: H,
        bitmap: (0..W * H * 4).map(|i| (i * 7 % 251) as u8).collect(),
    };
    v.push(("image".into(), Mode::Image(image.into()), full.clone()));
    let gif = GifScene {
        frames: (0..8)
            .map(|f| GifFrame {
                bitmap: (0..W * H * 4).map(|i| ((i + f * 13) % 256) as u8).collect(),
                delay_ms: 50,
            })
            .collect(),
        width: W,
        height: H,
        speed: 1.0,
    };
    v.push(("gif".into(), Mode::Gif(gif.into()), full.clone()));

    for kind in [ShapeKind::Cube, ShapeKind::Icosahedron] {
        v.push((
            format!("shapes/{kind:?}"),
            Mode::Shapes(ShapesScene {
                kind,
                ..ShapesScene::default()
            }),
            full.clone(),
        ));
    }

    // Every mode whose default config is meaningful, via its JSON tag
    // so this list doesn't need touching when configs grow fields.
    for tag in [
        "Plasma", "Fire", "Rain", "Starfield", "Lava", "Warp", "Physarum", "Rd", "Fluid", "Sand",
        "Swarm",
    ] {
        let mode: Mode = serde_json::from_str(&format!("{{\"{tag}\":{{}}}}"))
            .unwrap_or_else(|e| panic!("{tag}: {e}"));
        v.push((tag.to_lowercase(), mode, full.clone()));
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
        v.push((
            format!("fx/{effect:?}"),
            Mode::Fx(FxScene {
                effect,
                ..FxScene::default()
            }),
            full.clone(),
        ));
    }

    // Heavier configs the dash can set.
    let heavy = |tag: &str, json: &str| -> Mode {
        serde_json::from_str(&format!("{{\"{tag}\":{json}}}")).unwrap_or_else(|e| panic!("{tag}: {e}"))
    };
    v.push(("physarum/8000".into(), heavy("Physarum", r#"{"agents":8000}"#), full.clone()));
    v.push(("rd/speed4".into(), heavy("Rd", r#"{"speed":4.0}"#), full.clone()));
    v.push(("swarm/200".into(), heavy("Swarm", r#"{"count":200}"#), full.clone()));
    v.push(("plasma/dim".into(), heavy("Plasma", "{}"), dim));
    v.push(("boot".into(), Mode::Boot(display_core::boot::BootScene::default()), full.clone()));
    v
}

fn fnv(hash: &mut u64, pixels: &[Rgb888]) {
    for p in pixels {
        for b in [p.r(), p.g(), p.b()] {
            *hash ^= u64::from(b);
            *hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

fn main() {
    let filter = std::env::args().nth(1).unwrap_or_default();
    let frames: usize = std::env::var("FRAMES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    // Start mid-uptime-ish so marquees/clocks are past their t=0 edge.
    let start_step: usize = std::env::var("START")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1_000);

    println!("{:<22} {:>10} {:>18}", "scene", "us/frame", "fnv");
    let mut total_us = 0.0;
    for (label, mode, panel) in scenes() {
        if !label.contains(&filter) {
            continue;
        }
        let scene = Scene { mode, panel };
        let mut sims = SimHost::default();
        let mut buf = Buffer {
            pixels: vec![Rgb888::BLACK; (W * H) as usize],
        };
        // Warm-up (sim allocation, caches) outside the timed loop and
        // the hash.
        render_with_sims(&scene, start_step, &mut sims, &mut buf).unwrap();

        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut elapsed = 0.0;
        for i in 1..=frames {
            let t = Instant::now();
            render_with_sims(black_box(&scene), start_step + i, &mut sims, &mut buf).unwrap();
            elapsed += t.elapsed().as_secs_f64();
            fnv(&mut hash, &buf.pixels);
        }
        let us = elapsed * 1e6 / frames as f64;
        total_us += us;
        println!("{label:<22} {us:>10.1} {hash:>18x}");
    }
    println!("{:<22} {:>10.1}", "TOTAL", total_us);
}
