//! Render a scene natively to a PPM contact sheet — handy for eyeballing
//! scenes without the dash, and for baking static posters (the no-WASM
//! preview fallback).
//!
//! ```text
//! cargo run -p display-core --example snapshot -- '<Scene or Mode JSON>' 0,60,600 out.ppm [scale]
//! ```
//!
//! The JSON may be a full `Scene` (`{"mode":{...},"panel":{...}}`) or
//! just a `Mode` (`{"Fireworks":{}}`). Frames are rendered through one
//! persistent `SimHost`, stepping every 2 steps from 0 up to the
//! largest requested step, so stateful sims evolve exactly as on the
//! panel (with the host's catch-up clamp).

use display_core::{render_with_sims, Mode, Scene, SimHost};
use embedded_graphics::{pixelcolor::Rgb888, prelude::*, Pixel};
use std::io::Write;

struct Buf {
    px: Vec<Rgb888>,
}

impl DrawTarget for Buf {
    type Color = Rgb888;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Rgb888>>,
    {
        for Pixel(p, c) in pixels {
            if (0..64).contains(&p.x) && (0..64).contains(&p.y) {
                #[allow(clippy::cast_sign_loss)]
                let i = (p.y * 64 + p.x) as usize;
                self.px[i] = c;
            }
        }
        Ok(())
    }
}

impl OriginDimensions for Buf {
    fn size(&self) -> Size {
        Size::new(64, 64)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: snapshot '<scene/mode json>' <step,step,...> <out.ppm> [scale]");
        std::process::exit(2);
    }
    let scene: Scene = serde_json::from_str(&args[1]).unwrap_or_else(|_| Scene {
        mode: serde_json::from_str::<Mode>(&args[1]).expect("JSON is neither a Scene nor a Mode"),
        panel: display_core::PanelState::default(),
    });
    let mut steps: Vec<usize> = args[2].split(',').map(|s| s.trim().parse().expect("step")).collect();
    steps.sort_unstable();
    let scale: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(4);

    let mut sims = SimHost::default();
    let mut buf = Buf { px: vec![Rgb888::BLACK; 64 * 64] };
    let mut frames = Vec::new();
    let last = *steps.last().unwrap_or(&0);
    let mut want = steps.iter().peekable();
    let mut s = 0;
    while s <= last {
        render_with_sims(&scene, s, &mut sims, &mut buf).expect("infallible");
        while want.peek().is_some_and(|&&w| w <= s) {
            frames.push(buf.px.clone());
            want.next();
        }
        s += if want.peek().is_some_and(|&&w| w - s < 2) { 1 } else { 2 };
    }

    let gap = 4;
    let (fw, fh) = (64 * scale, 64 * scale);
    let w = frames.len() * (fw + gap);
    let mut out = vec![30u8; w * fh * 3];
    for (fi, f) in frames.iter().enumerate() {
        for y in 0..fh {
            for x in 0..fw {
                let c = f[(y / scale) * 64 + x / scale];
                let o = (y * w + fi * (fw + gap) + x) * 3;
                out[o..o + 3].copy_from_slice(&[c.r(), c.g(), c.b()]);
            }
        }
    }
    let mut file = std::fs::File::create(&args[3]).expect("create");
    write!(file, "P6\n{w} {fh}\n255\n").expect("write");
    file.write_all(&out).expect("write");
}
