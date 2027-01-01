//! Setup mode. Shown by the driver while wifi-setup is running its
//! AP + captive portal — gives the user something to do while the
//! Pi waits for credentials. Renders the AP SSID and the portal URL
//! so they can join from a phone without already knowing them.

use embedded_graphics::{
    mono_font::{ascii::FONT_5X8, MonoTextStyleBuilder},
    pixelcolor::Rgb888,
    prelude::*,
    primitives::Rectangle,
    text::Text,
};
use qrcodegen::{Mask, QrCode, QrCodeEcc, QrSegment, Version};
use serde::{Deserialize, Serialize};

use crate::text::Rgb;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SetupScene {
    pub color: Rgb,
    pub ssid: String,
    pub portal_url: String,
    /// Scrolls under a QR code that joins the (open) AP when scanned with
    /// a phone camera. `None`, or an SSID too long for a scannable code,
    /// shows the plain text layout.
    #[serde(default)]
    pub note: Option<String>,
}

/// Gray of the light modules and quiet zone: bright enough to scan,
/// without blooming into the dark modules.
const QR_LIGHT: Rgb888 = Rgb888::new(0xa0, 0xa0, 0xa0);
/// Pixels per module, and rows left to the QR code above the note.
const QR_SCALE: i32 = 2;
const QR_AREA: i32 = 56;

/// The payload phone cameras turn into a "join network" prompt.
fn join_payload(ssid: &str) -> String {
    let mut out = String::from("WIFI:T:nopass;S:");
    for c in ssid.chars() {
        if matches!(c, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push_str(";;");
    out
}

/// Smallest code that fits [`QR_AREA`] (version 2: up to 32 bytes).
fn join_qr(ssid: &str) -> Option<QrCode> {
    // One fixed mask: scoring all eight every frame is wasted work.
    QrCode::encode_segments_advanced(
        &[QrSegment::make_bytes(join_payload(ssid).as_bytes())],
        QrCodeEcc::Low,
        Version::new(1),
        Version::new(2),
        Some(Mask::new(0)),
        true,
    )
    .ok()
}

fn draw_qr<D>(qr: &QrCode, canvas: &mut D) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    let width = canvas.size().width;
    #[allow(clippy::cast_sign_loss)]
    let area = Rectangle::new(Point::zero(), Size::new(width, QR_AREA as u32));
    canvas.fill_solid(&area, QR_LIGHT)?;
    #[allow(clippy::cast_possible_wrap)]
    let left = (width as i32 - qr.size() * QR_SCALE) / 2;
    let top = (QR_AREA - qr.size() * QR_SCALE) / 2;
    #[allow(clippy::cast_sign_loss)]
    let module = Size::new_equal(QR_SCALE as u32);
    for y in 0..qr.size() {
        for x in 0..qr.size() {
            if qr.get_module(x, y) {
                let at = Point::new(left + x * QR_SCALE, top + y * QR_SCALE);
                canvas.fill_solid(&Rectangle::new(at, module), Rgb888::BLACK)?;
            }
        }
    }
    Ok(())
}

impl Default for SetupScene {
    fn default() -> Self {
        Self {
            color: Rgb {
                r: 0xff,
                g: 0xb8,
                b: 0x4d,
            },
            ssid: String::new(),
            portal_url: "10.42.0.1".to_string(),
            note: None,
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
#[allow(clippy::cast_possible_wrap)]
pub fn render<D>(frame: &SetupScene, step: usize, canvas: &mut D) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    let font = FONT_5X8;
    let canvas_w = canvas.size().width as i32;
    let glyph_w = (font.character_size.width + font.character_spacing) as i32;
    let line_pitch = font.character_size.height as i32 + 1;

    // Lines stack from the top with one row of vertical padding.
    // Layout:
    //   row 1 (y=8):  WIFI SETUP   (header, accent color)
    //   row 3 (y=26): JOIN AP:
    //   row 4 (y=35): <SSID — marquees if it doesn't fit>
    //   row 6 (y=53): GO TO:
    //   row 7 (y=62): <PORTAL URL>
    let style_accent = MonoTextStyleBuilder::new()
        .font(&font)
        .text_color(frame.color.into())
        .build();
    let style_dim = MonoTextStyleBuilder::new()
        .font(&font)
        .text_color(Rgb888::new(0x80, 0x80, 0x80))
        .build();

    if let Some((note, qr)) = frame.note.as_ref().and_then(|n| Some((n, join_qr(&frame.ssid)?))) {
        draw_qr(&qr, canvas)?;
        return draw_scrolling(canvas, note, 62, canvas_w, glyph_w, step, style_accent);
    }

    // Row 1: WIFI SETUP, centered.
    let header = "WIFI SETUP";
    let header_w = header.len() as i32 * glyph_w;
    Text::new(
        header,
        Point::new((canvas_w - header_w) / 2, line_pitch),
        style_accent,
    )
    .draw(canvas)?;

    // Row 3: JOIN AP: (left-aligned, dim)
    let label_a = "JOIN AP:";
    Text::new(label_a, Point::new(1, line_pitch * 3), style_dim).draw(canvas)?;

    // Row 4: SSID. If wider than the canvas, marquee it with the
    // same offset math the text mode uses.
    draw_scrolling(
        canvas,
        &frame.ssid,
        line_pitch * 4,
        canvas_w,
        glyph_w,
        step,
        style_accent,
    )?;

    // Row 6: GO TO:
    let label_b = "GO TO:";
    Text::new(label_b, Point::new(1, line_pitch * 6), style_dim).draw(canvas)?;

    // Row 7: portal URL — usually short enough to fit, but marquee
    // if not (defensive).
    draw_scrolling(
        canvas,
        &frame.portal_url,
        line_pitch * 7,
        canvas_w,
        glyph_w,
        step,
        style_accent,
    )?;

    Ok(())
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::cast_possible_wrap)]
#[allow(clippy::cast_possible_truncation)]
fn draw_scrolling<D>(
    canvas: &mut D,
    text: &str,
    y: i32,
    canvas_w: i32,
    glyph_w: i32,
    step: usize,
    style: embedded_graphics::mono_font::MonoTextStyle<'_, Rgb888>,
) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888>,
{
    let text_w = text.chars().count() as i32 * glyph_w;
    if text_w <= canvas_w {
        let x = (canvas_w - text_w) / 2;
        Text::new(text, Point::new(x, y), style).draw(canvas)?;
        return Ok(());
    }
    // Marquee: 1px every 4 frames, looping with canvas-width gap.
    let cycle = text_w + canvas_w;
    // Reduce in usize: `step as i32` goes negative past 2^31 steps.
    #[allow(clippy::cast_sign_loss)]
    let raw = ((step / 4) % cycle as usize) as i32;
    let x = if raw < text_w { -raw } else { -raw + cycle };
    Text::new(text, Point::new(x, y), style).draw(canvas)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::convert::Infallible;

    struct Panel(Vec<Rgb888>);

    impl OriginDimensions for Panel {
        fn size(&self) -> Size {
            Size::new(64, 64)
        }
    }

    impl DrawTarget for Panel {
        type Color = Rgb888;
        type Error = Infallible;
        fn draw_iter<I: IntoIterator<Item = Pixel<Rgb888>>>(&mut self, px: I) -> Result<(), Infallible> {
            for Pixel(p, c) in px {
                if (0..64).contains(&p.x) && (0..64).contains(&p.y) {
                    self.0[(p.y * 64 + p.x) as usize] = c;
                }
            }
            Ok(())
        }
    }

    /// Decode what the panel shows, as a camera would see it: enlarged,
    /// with the black case around it.
    fn scan(ssid: &str) -> Option<String> {
        let scene = SetupScene {
            ssid: ssid.into(),
            note: Some("Scan to set up".into()),
            ..SetupScene::default()
        };
        let mut panel = Panel(vec![Rgb888::BLACK; 64 * 64]);
        render(&scene, 0, &mut panel).unwrap();
        const ZOOM: usize = 6;
        const BORDER: usize = 8;
        let side = (64 + 2 * BORDER) * ZOOM;
        let mut img = rqrr::PreparedImage::prepare_from_greyscale(side, side, |x, y| {
            let (x, y) = ((x / ZOOM).wrapping_sub(BORDER), (y / ZOOM).wrapping_sub(BORDER));
            if x < 64 && y < 64 { panel.0[y * 64 + x].g() } else { 0 }
        });
        img.detect_grids().first()?.decode().ok().map(|(_, text)| text)
    }

    #[test]
    fn the_drawn_code_joins_the_setup_network() {
        for ssid in ["LED-Setup-F524", "LED-Setup-0000", "LED-Setup-ABCD"] {
            assert_eq!(scan(ssid).as_deref(), Some(format!("WIFI:T:nopass;S:{ssid};;").as_str()));
        }
    }

    #[test]
    fn long_names_fall_back_to_text_and_specials_are_escaped() {
        assert!(join_qr("LED-Setup-F524").is_some());
        assert!(join_qr("a-much-longer-network-name").is_none());
        assert_eq!(join_payload("a;b"), "WIFI:T:nopass;S:a\\;b;;");
    }
}
