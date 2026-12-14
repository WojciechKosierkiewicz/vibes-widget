//! Rasterizes monospace text into an ARGB8888 pixel buffer.
//!
//! Glyphs are rasterized once per character and cached. This crate knows
//! nothing about Wayland: it only writes pixels into a byte slice.

use std::collections::HashMap;
use std::path::Path;

use fontdue::{Font, FontSettings, Metrics};

/// Errors returned while loading a font.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The font file could not be read.
    #[error("failed to read font file {path}")]
    Read {
        /// Path that was tried.
        path: String,
        /// Underlying I/O error.
        #[source]
        source: std::io::Error,
    },
    /// The font file could not be parsed.
    #[error("failed to parse font: {0}")]
    Parse(&'static str),
}

/// An opaque RGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Parses `#rrggbb`.
    pub fn from_hex(hex: &str) -> Option<Self> {
        let hex = hex.strip_prefix('#')?;
        if hex.len() != 6 {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
        Some(Self(byte(0)?, byte(2)?, byte(4)?))
    }
}

/// A mutable view of an ARGB8888 (little-endian: B, G, R, A) pixel buffer.
pub struct Canvas<'a> {
    pixels: &'a mut [u8],
    width: usize,
    height: usize,
}

impl<'a> Canvas<'a> {
    /// Wraps a buffer of `width * height * 4` bytes.
    ///
    /// # Panics
    ///
    /// Panics if the buffer is smaller than `width * height * 4`.
    pub fn new(pixels: &'a mut [u8], width: usize, height: usize) -> Self {
        assert!(
            pixels.len() >= width * height * 4,
            "canvas buffer too small"
        );
        Self {
            pixels,
            width,
            height,
        }
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Fills the whole canvas with one color at the given opacity
    /// (0 = fully transparent, 255 = opaque).
    ///
    /// Wayland expects premultiplied alpha, so color channels are scaled by opacity.
    pub fn fill(&mut self, color: Rgb, opacity: u8) {
        let premul = |c: u8| -> u8 {
            u8::try_from(u16::from(c) * u16::from(opacity) / 255).unwrap_or(u8::MAX)
        };
        let px = [premul(color.2), premul(color.1), premul(color.0), opacity];
        for chunk in self.pixels.as_chunks_mut::<4>().0 {
            *chunk = px;
        }
    }

    /// Draws opaque `color` with coverage `alpha` (0..=255) over the pixel at (x, y).
    ///
    /// Premultiplied "source over": every channel, alpha included, is
    /// `src * a + dst * (1 - a)`, where the opaque source has alpha 255.
    fn blend(&mut self, px_x: usize, px_y: usize, color: Rgb, alpha: u8) {
        if px_x >= self.width || px_y >= self.height || alpha == 0 {
            return;
        }
        let i = (px_y * self.width + px_x) * 4;
        let a = u16::from(alpha);
        let mix = |dst: u8, src: u8| -> u8 {
            let v = (u16::from(src) * a + u16::from(dst) * (255 - a)) / 255;
            u8::try_from(v).unwrap_or(u8::MAX)
        };
        let px = &mut self.pixels[i..i + 4];
        px[0] = mix(px[0], color.2);
        px[1] = mix(px[1], color.1);
        px[2] = mix(px[2], color.0);
        px[3] = mix(px[3], 0xff);
    }
}

/// Draws text on a fixed grid of monospace cells.
pub struct TextRenderer {
    font: Font,
    px: f32,
    cell_w: usize,
    cell_h: usize,
    ascent: f32,
    cache: HashMap<char, (Metrics, Vec<u8>)>,
}

impl TextRenderer {
    /// Loads a font and picks the pixel size so that `columns` cells fill `width_px`.
    ///
    /// # Errors
    ///
    /// Returns an error if the font cannot be read or parsed.
    pub fn fit_columns(path: &Path, width_px: usize, columns: usize) -> Result<Self, Error> {
        let bytes = std::fs::read(path).map_err(|source| Error::Read {
            path: path.display().to_string(),
            source,
        })?;
        let font = Font::from_bytes(bytes, FontSettings::default()).map_err(Error::Parse)?;

        // Advance width scales linearly with size: measure at 100 px, then solve.
        let advance_at_100 = font.metrics('M', 100.0).advance_width;
        let px = (to_f32(width_px) / to_f32(columns.max(1))) / advance_at_100 * 100.0;

        let line = font.horizontal_line_metrics(px);
        let ascent = line.map_or(px * 0.8, |l| l.ascent);
        let line_h = line.map_or(px * 1.2, |l| l.new_line_size);

        Ok(Self {
            cell_w: to_usize(font.metrics('M', px).advance_width),
            cell_h: to_usize(line_h.ceil()),
            font,
            px,
            ascent,
            cache: HashMap::new(),
        })
    }

    /// Cell size in pixels: (width, height).
    pub fn cell_size(&self) -> (usize, usize) {
        (self.cell_w, self.cell_h)
    }

    /// Draws `text` starting at grid cell (`col`, `row`). One char per cell.
    pub fn draw_text(
        &mut self,
        canvas: &mut Canvas<'_>,
        col: usize,
        row: usize,
        text: &str,
        fg: Rgb,
    ) {
        for (i, ch) in text.chars().enumerate() {
            self.draw_char(canvas, col + i, row, ch, fg);
        }
    }

    fn draw_char(&mut self, canvas: &mut Canvas<'_>, col: usize, row: usize, ch: char, fg: Rgb) {
        if ch == ' ' {
            return;
        }
        let px = self.px;
        let font = &self.font;
        let (m, bitmap) = self
            .cache
            .entry(ch)
            .or_insert_with(|| font.rasterize(ch, px));

        let origin_x = to_f32(col * self.cell_w);
        let baseline = to_f32(row * self.cell_h) + self.ascent;
        // fontdue: ymin is the offset of the bitmap bottom from the baseline (y up).
        let left = origin_x + to_f32_i(m.xmin);
        let top = baseline - to_f32_i(m.ymin) - to_f32(m.height);
        let (Some(left), Some(top)) = (to_pos(left), to_pos(top)) else {
            return;
        };

        for gy in 0..m.height {
            for gx in 0..m.width {
                let alpha = bitmap[gy * m.width + gx];
                canvas.blend(left + gx, top + gy, fg, alpha);
            }
        }
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "pixel counts are far below 2^23"
)]
fn to_f32(v: usize) -> f32 {
    v as f32
}

#[expect(clippy::cast_precision_loss, reason = "glyph offsets are small")]
fn to_f32_i(v: i32) -> f32 {
    v as f32
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "cell sizes are small and positive"
)]
fn to_usize(v: f32) -> usize {
    v.max(0.0).round() as usize
}

/// Converts a pixel coordinate to an index; `None` if it is off-canvas (negative).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "checked non-negative; screen coordinates fit in usize"
)]
fn to_pos(v: f32) -> Option<usize> {
    let v = v.round();
    if v < 0.0 { None } else { Some(v as usize) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_colors() {
        assert_eq!(Rgb::from_hex("#61afef"), Some(Rgb(0x61, 0xaf, 0xef)));
        assert_eq!(Rgb::from_hex("61afef"), None);
        assert_eq!(Rgb::from_hex("#61af"), None);
    }

    #[test]
    fn fill_writes_bgra() {
        let mut buf = vec![0u8; 8];
        Canvas::new(&mut buf, 2, 1).fill(Rgb(1, 2, 3), 255);
        assert_eq!(buf, [3, 2, 1, 255, 3, 2, 1, 255]);
    }

    #[test]
    fn fill_premultiplies_alpha() {
        let mut buf = vec![0u8; 4];
        Canvas::new(&mut buf, 1, 1).fill(Rgb(200, 100, 0), 128);
        assert_eq!(buf, [0, 50, 100, 128]);
    }

    #[test]
    fn text_over_transparent_background_becomes_opaque() {
        let mut buf = vec![0u8; 4];
        let mut canvas = Canvas::new(&mut buf, 1, 1);
        canvas.fill(Rgb(0, 0, 0), 0);
        canvas.blend(0, 0, Rgb(10, 20, 30), 255);
        assert_eq!(buf, [30, 20, 10, 255]);
    }
}
