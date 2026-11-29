//! Text-sign mode. Renders an ordered list of text entries, each with
//! its own color (solid or rainbow) and optional marquee scroll.
//! Lines are stacked top-to-bottom in `panel.scroll`-shifted positions
//! so the panel can scroll through more entries than fit at once.

use embedded_graphics::{
    mono_font::{ascii::FONT_5X8, MonoTextStyle, MonoTextStyleBuilder},
    pixelcolor::Rgb888,
    prelude::*,
    text::Text,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl From<Rgb> for Rgb888 {
    fn from(rgb: Rgb) -> Self {
        Rgb888::new(rgb.r, rgb.g, rgb.b)
    }
}

#[derive(PartialEq, Eq, Clone, Debug, Deserialize, Serialize)]
pub struct RainbowOptions {
    pub is_per_letter: bool,
    pub speed: u32,
}

#[derive(PartialEq, Eq, Clone, Debug, Deserialize, Serialize)]
pub enum TextEntryColor {
    Rgb(Rgb),
    Rainbow(RainbowOptions),
}

#[derive(PartialEq, Eq, Clone, Debug, Deserialize, Serialize)]
pub struct MarqueeOptions {
    pub speed: u32,
}

#[derive(PartialEq, Eq, Clone, Debug, Deserialize, Serialize)]
pub struct TextEntryOptions {
    pub color: TextEntryColor,
    pub marquee: MarqueeOptions,
}

#[derive(PartialEq, Eq, Clone, Debug, Deserialize, Serialize)]
pub struct TextEntry {
    pub text: String,
    pub options: TextEntryOptions,
}

/// Per-frame text-mode payload.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct TextScene {
    pub entries: Vec<TextEntry>,
    /// Index of the first entry rendered at the top of the panel.
    /// Subsequent entries are stacked below; entries before this
    /// index are not drawn (they've scrolled off the top).
    #[serde(default)]
    pub scroll: i32,
}

#[allow(clippy::cast_possible_truncation)]
#[allow(clippy::cast_possible_wrap)]
#[allow(clippy::cast_sign_loss)]
#[allow(clippy::cast_lossless)]
#[allow(clippy::cast_precision_loss)]
pub fn render<D>(frame: &TextScene, step: usize, canvas: &mut D) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888> + OriginDimensions,
{
    let font = FONT_5X8;
    let canvas_w = canvas.size().width as i32;
    let canvas_h = canvas.size().height as i32;
    let pitch = (font.character_size.width + font.character_spacing) as i32;
    let line_h = font.character_size.height as i32 + 1;
    // Glyphs reach a few px above (and one below) the baseline, so a
    // line whose baseline is more than two lines outside the canvas
    // can't light a pixel. Text is the default mode and queues can be
    // long: drawing every queued line and letter (clipped pixel by
    // pixel downstream) made a 30-entry queue cost as much as the
    // heaviest sims.
    let margin = i64::from(2 * line_h);

    for (i, entry) in frame.entries.iter().enumerate() {
        // i64: `scroll` comes straight from the DB.
        let line_offset = (i as i64 + 1 - i64::from(frame.scroll)) * i64::from(line_h) - 1;
        if line_offset < -margin || line_offset > i64::from(canvas_h) + margin {
            continue;
        }
        let line_offset = line_offset as i32;
        let n_chars = entry.text.chars().count();
        let marquee_offset = compute_marquee_offset(entry, n_chars, step, canvas_w, &font);
        let line = Line {
            x: marquee_offset,
            y: line_offset,
            pitch,
            canvas_w,
        };

        match &entry.options.color {
            TextEntryColor::Rgb(rgb) => {
                line.draw_visible(canvas, &entry.text, n_chars, style(&font, (*rgb).into()))?;
            }
            TextEntryColor::Rainbow(RainbowOptions {
                is_per_letter: true,
                speed,
            }) => {
                let phase = rainbow_phase(step, *speed);
                let mut buf = [0u8; 4];
                for (j, c) in entry.text.chars().enumerate() {
                    let x = marquee_offset.saturating_add((j as i32).saturating_mul(pitch));
                    // Letters wholly off-canvas can't land a pixel.
                    if x <= -pitch || x >= canvas_w {
                        continue;
                    }
                    let progress = (((255 * 3) as f64 * (j as f64 / n_chars.max(1) as f64))
                        as usize
                        + phase)
                        % (255 * 3);
                    draw_text(
                        canvas,
                        c.encode_utf8(&mut buf),
                        Point::new(x, line_offset),
                        style(&font, rainbow_color(progress)),
                    )?;
                }
            }
            TextEntryColor::Rainbow(RainbowOptions {
                is_per_letter: false,
                speed,
            }) => {
                let color = rainbow_color(rainbow_phase(step, *speed));
                line.draw_visible(canvas, &entry.text, n_chars, style(&font, color))?;
            }
        }
    }

    Ok(())
}

/// Rainbow hue offset in [0, 765). Computed in u64 so `step * speed`
/// can't wrap a 32-bit usize (armv6) after ~82 days of uptime.
#[allow(clippy::cast_possible_truncation)]
fn rainbow_phase(step: usize, speed: u32) -> usize {
    ((step as u64 * u64::from(speed) / 10) % (255 * 3)) as usize
}

/// Where one text line starts, plus the grid it's laid out on.
struct Line {
    x: i32,
    y: i32,
    pitch: i32,
    canvas_w: i32,
}

impl Line {
    /// Draw `text` from `(x, y)`, skipping characters that fall
    /// wholly outside the canvas horizontally. Monospace glyphs sit
    /// on a fixed `pitch` grid, so drawing the visible substring at
    /// its own origin produces exactly the pixels the whole line
    /// would. Text with line breaks (which `Text` lays out specially)
    /// is drawn whole.
    #[allow(clippy::cast_sign_loss)]
    #[allow(clippy::cast_possible_truncation)]
    #[allow(clippy::cast_possible_wrap)]
    fn draw_visible<D>(
        &self,
        canvas: &mut D,
        text: &str,
        n_chars: usize,
        style: MonoTextStyle<'_, Rgb888>,
    ) -> Result<(), D::Error>
    where
        D: DrawTarget<Color = Rgb888>,
    {
        let (x, pitch) = (i64::from(self.x), i64::from(self.pitch));
        if text.contains(['\n', '\r']) || pitch <= 0 {
            return draw_text(canvas, text, Point::new(self.x, self.y), style);
        }
        // First char whose cell reaches x > -pitch, and one past the
        // last char starting left of the right edge.
        let first = if x >= 0 { 0 } else { ((-x) / pitch) as usize };
        let span = i64::from(self.canvas_w) - x;
        let end = if span <= 0 {
            0
        } else {
            (((span + pitch - 1) / pitch) as usize).min(n_chars)
        };
        if first >= end {
            return Ok(());
        }
        let mut bounds = text
            .char_indices()
            .map(|(b, _)| b)
            .chain(std::iter::once(text.len()));
        let start_byte = bounds.nth(first).unwrap_or(text.len());
        let end_byte = bounds.nth(end - first - 1).unwrap_or(text.len());
        let origin = (x + first as i64 * pitch) as i32;
        draw_text(canvas, &text[start_byte..end_byte], Point::new(origin, self.y), style)
    }
}

fn style<'a>(
    font: &'a embedded_graphics::mono_font::MonoFont<'a>,
    color: Rgb888,
) -> MonoTextStyle<'a, Rgb888> {
    MonoTextStyleBuilder::new()
        .font(font)
        .text_color(color)
        .build()
}

fn draw_text<D>(
    canvas: &mut D,
    text: &str,
    point: Point,
    style: MonoTextStyle<'_, Rgb888>,
) -> Result<(), D::Error>
where
    D: DrawTarget<Color = Rgb888>,
{
    Text::new(text, point, style).draw(canvas)?;
    Ok(())
}

#[allow(clippy::cast_possible_truncation)]
#[allow(clippy::cast_possible_wrap)]
#[allow(clippy::cast_sign_loss)]
fn compute_marquee_offset(
    entry: &TextEntry,
    n_chars: usize,
    step: usize,
    canvas_w: i32,
    font: &embedded_graphics::mono_font::MonoFont<'_>,
) -> i32 {
    if entry.options.marquee.speed == 0 {
        return 0;
    }
    let text_size: i32 =
        n_chars as i32 * (font.character_size.width + font.character_spacing) as i32;
    // u64 before reducing modulo the cycle: `step as i32 * speed`
    // overflowed after ~41 days at speed 10 (blank frames in release,
    // a panic in debug). Identical to the old i32 math until then.
    let cycle = i64::from(text_size + canvas_w).max(1) as u64;
    let raw = ((step as u64 * u64::from(entry.options.marquee.speed) / 10) % cycle) as i32;
    if raw < text_size {
        -raw
    } else {
        -raw + canvas_w + text_size
    }
}

#[allow(clippy::cast_possible_truncation)]
fn rainbow_color(progress: usize) -> Rgb888 {
    if progress < 255 {
        Rgb888::new((255 - progress) as u8, progress as u8, 0)
    } else if progress < 255 * 2 {
        Rgb888::new(0, (255 - (progress - 255)) as u8, (progress - 255) as u8)
    } else {
        Rgb888::new(
            (progress - 255 * 2) as u8,
            0,
            (255 - (progress - 255 * 2)) as u8,
        )
    }
}
