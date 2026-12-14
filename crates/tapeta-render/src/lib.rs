//! Rasterizes monospace text into an ARGB8888 pixel buffer.
//!
//! Glyphs are rasterized once per character and cached. Fonts are parsed
//! lazily by `ab_glyph`, so a large symbol font costs about its file size. This crate knows
//! nothing about Wayland: it only writes pixels into a byte slice.

use std::collections::HashMap;
use std::path::Path;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};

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

    /// Draws `color` at `opacity` over a rectangle (premultiplied "source over").
    pub fn fill_rect(
        &mut self,
        x: usize,
        y: usize,
        width: usize,
        height: usize,
        color: Rgb,
        opacity: u8,
    ) {
        for py in y..(y + height).min(self.height) {
            for px in x..(x + width).min(self.width) {
                self.blend(px, py, color, opacity);
            }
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

/// A rasterized glyph: coverage bitmap and its offset from the cell's top-left corner.
struct Raster {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    alpha: Vec<u8>,
}

/// Draws text on a fixed grid of monospace cells.
pub struct TextRenderer {
    regular: FontVec,
    bold: Option<FontVec>,
    /// Tried in order for characters the main font lacks (e.g. weather symbols).
    fallbacks: Vec<FontVec>,
    scale: PxScale,
    cell_w: usize,
    cell_h: usize,
    ascent: f32,
    cache: HashMap<(char, bool), Raster>,
}

impl TextRenderer {
    /// Loads a font (and optionally its bold face) and picks the pixel size so
    /// that `columns` cells fill `width_px`.
    ///
    /// # Errors
    ///
    /// Returns an error if a font cannot be read or parsed.
    pub fn fit_columns(
        regular: &Path,
        bold: Option<&Path>,
        width_px: usize,
        columns: usize,
    ) -> Result<Self, Error> {
        let font = load_font(regular)?;
        let bold = bold.map(load_font).transpose()?;

        // Advance width scales linearly with size: measure at 100 px, then solve.
        let m = font.glyph_id('M');
        let advance_at_100 = font.as_scaled(PxScale::from(100.0)).h_advance(m);
        let px = (to_f32(width_px) / to_f32(columns.max(1))) / advance_at_100 * 100.0;
        let scale = PxScale::from(px);
        let scaled = font.as_scaled(scale);

        Ok(Self {
            cell_w: to_usize(scaled.h_advance(m)),
            cell_h: to_usize((scaled.height() + scaled.line_gap()).ceil()),
            ascent: scaled.ascent(),
            regular: font,
            bold,
            fallbacks: Vec::new(),
            scale,
            cache: HashMap::new(),
        })
    }

    /// Adds fallback fonts, tried in order for characters missing from the main font.
    /// Fonts that fail to load are skipped with a warning.
    #[must_use]
    pub fn with_fallbacks<'p>(mut self, paths: impl IntoIterator<Item = &'p Path>) -> Self {
        for p in paths {
            match load_font(p) {
                Ok(f) => self.fallbacks.push(f),
                Err(e) => tracing::warn!("fallback font skipped: {e}"),
            }
        }
        self
    }

    /// Cell size in pixels: (width, height).
    pub fn cell_size(&self) -> (usize, usize) {
        (self.cell_w, self.cell_h)
    }

    /// Grid size in cells that fits a canvas: (columns, rows).
    pub fn grid_size(&self, canvas: &Canvas<'_>) -> (usize, usize) {
        (
            canvas.width / self.cell_w.max(1),
            canvas.height / self.cell_h.max(1),
        )
    }

    /// Draws a ratatui buffer: cell backgrounds (at `bg_opacity`) then glyphs.
    ///
    /// `color` maps ratatui colors to RGB; returning `None` for a background
    /// leaves it transparent, for a foreground it falls back to `default_fg`.
    pub fn draw_buffer(
        &mut self,
        canvas: &mut Canvas<'_>,
        buf: &Buffer,
        bg_opacity: u8,
        default_fg: Rgb,
        color: impl Fn(Color) -> Option<Rgb>,
    ) {
        let area = buf.area;
        // Pass 1: backgrounds. Done first so wide glyphs (symbols from fallback
        // fonts) are not painted over by the next cell's background.
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                let Some(cell) = buf.cell((x, y)) else {
                    continue;
                };
                if let Some(bg) = color(cell.bg) {
                    let (col, row) = (usize::from(x), usize::from(y));
                    canvas.fill_rect(
                        col * self.cell_w,
                        row * self.cell_h,
                        self.cell_w,
                        self.cell_h,
                        bg,
                        bg_opacity,
                    );
                }
            }
        }
        // Pass 2: glyphs.
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                let Some(cell) = buf.cell((x, y)) else {
                    continue;
                };
                let Some(ch) = cell.symbol().chars().next() else {
                    continue;
                };
                let (col, row) = (usize::from(x), usize::from(y));
                let fg = color(cell.fg).unwrap_or(default_fg);
                if self.draw_block(canvas, col, row, ch, fg) {
                    continue;
                }
                let bold = cell.modifier.contains(Modifier::BOLD);
                self.draw_char(canvas, col, row, ch, fg, bold);
            }
        }
    }

    /// Draws block elements (`█ ▀ ▄ ▌ ▐ ▁…▇ ▏…▉ ▖…▟`) as exact rectangles
    /// filling the cell, like terminal emulators do. Font glyphs for these
    /// rarely span the full line height, which leaves stripes between rows.
    /// Returns `false` for any other character.
    fn draw_block(
        &self,
        canvas: &mut Canvas<'_>,
        col: usize,
        row: usize,
        ch: char,
        fg: Rgb,
    ) -> bool {
        let (w, h) = (self.cell_w, self.cell_h);
        let (x0, y0) = (col * w, row * h);
        let mut rect =
            |fx0: usize, fy0: usize, fx1: usize, fy1: usize, den_x: usize, den_y: usize| {
                let (ax, bx) = (x0 + w * fx0 / den_x, x0 + w * fx1 / den_x);
                let (ay, by) = (y0 + h * fy0 / den_y, y0 + h * fy1 / den_y);
                canvas.fill_rect(ax, ay, bx - ax, by - ay, fg, 0xff);
            };
        let code = u32::from(ch);
        match code {
            0x2588 => rect(0, 0, 1, 1, 1, 1), // █ full
            0x2580 => rect(0, 0, 1, 1, 1, 2), // ▀ upper half
            0x2594 => rect(0, 0, 1, 1, 1, 8), // ▔ upper eighth
            0x2590 => rect(1, 0, 2, 1, 2, 1), // ▐ right half
            0x2595 => rect(7, 0, 8, 1, 8, 1), // ▕ right eighth
            // ▁▂▃▄▅▆▇ lower n/8
            0x2581..=0x2587 => {
                let n = (code - 0x2580) as usize;
                rect(0, 8 - n, 1, 8, 1, 8);
            }
            // ▉▊▋▌▍▎▏ left n/8
            0x2589..=0x258F => {
                let n = (0x2590 - code) as usize;
                rect(0, 0, n, 1, 8, 1);
            }
            // Quadrants ▖▗▘▙▚▛▜▝▞▟: bits = upper-left, upper-right, lower-left, lower-right.
            0x2596..=0x259F => {
                const Q: [u8; 10] = [
                    0b0010, 0b0001, 0b1000, 0b1011, 0b1001, 0b1110, 0b1101, 0b0100, 0b0110, 0b0111,
                ];
                let bits = Q[(code - 0x2596) as usize];
                if bits & 0b1000 != 0 {
                    rect(0, 0, 1, 1, 2, 2);
                }
                if bits & 0b0100 != 0 {
                    rect(1, 0, 2, 1, 2, 2);
                }
                if bits & 0b0010 != 0 {
                    rect(0, 1, 1, 2, 2, 2);
                }
                if bits & 0b0001 != 0 {
                    rect(1, 1, 2, 2, 2, 2);
                }
            }
            _ => return false,
        }
        true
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
            self.draw_char(canvas, col + i, row, ch, fg, false);
        }
    }

    fn draw_char(
        &mut self,
        canvas: &mut Canvas<'_>,
        col: usize,
        row: usize,
        ch: char,
        fg: Rgb,
        bold: bool,
    ) {
        if ch == ' ' {
            return;
        }
        if !self.cache.contains_key(&(ch, bold)) {
            let raster = self.rasterize(ch, bold);
            self.cache.insert((ch, bold), raster);
        }
        let Some(g) = self.cache.get(&(ch, bold)) else {
            return;
        };

        let x0 = i64::try_from(col * self.cell_w).unwrap_or(0) + i64::from(g.left);
        let y0 = i64::try_from(row * self.cell_h).unwrap_or(0) + i64::from(g.top);
        for gy in 0..g.height {
            for gx in 0..g.width {
                let (Ok(x), Ok(y)) = (
                    usize::try_from(x0 + i64::try_from(gx).unwrap_or(0)),
                    usize::try_from(y0 + i64::try_from(gy).unwrap_or(0)),
                ) else {
                    continue;
                };
                canvas.blend(x, y, fg, g.alpha[gy * g.width + gx]);
            }
        }
    }

    fn rasterize(&self, ch: char, bold: bool) -> Raster {
        let main = match (&self.bold, bold) {
            (Some(b), true) => b,
            _ => &self.regular,
        };
        let (font, scale) = if main.glyph_id(ch).0 != 0 {
            (main, self.scale)
        } else if let Some(f) = self.fallbacks.iter().find(|f| f.glyph_id(ch).0 != 0) {
            // Symbol fonts are often wider than a cell: shrink to fit about 1.6 cells.
            let advance = f.as_scaled(self.scale).h_advance(f.glyph_id(ch));
            let limit = to_f32(self.cell_w) * 1.6;
            let k = if advance > limit {
                limit / advance
            } else {
                1.0
            };
            (f, PxScale::from(self.scale.y * k))
        } else {
            (main, self.scale)
        };
        // Baseline at the main font's ascent so all fonts line up.
        let glyph = font
            .glyph_id(ch)
            .with_scale_and_position(scale, point(0.0, self.ascent));
        let Some(outline) = font.outline_glyph(glyph) else {
            return Raster {
                left: 0,
                top: 0,
                width: 0,
                height: 0,
                alpha: Vec::new(),
            };
        };
        let b = outline.px_bounds();
        let (width, height) = (to_usize(b.width()), to_usize(b.height()));
        let mut alpha = vec![0u8; width * height];
        outline.draw(|x, y, c| {
            let i = usize::try_from(y).unwrap_or(0) * width + usize::try_from(x).unwrap_or(0);
            if let Some(a) = alpha.get_mut(i) {
                *a = to_u8(c * 255.0);
            }
        });
        Raster {
            left: to_i32(b.min.x),
            top: to_i32(b.min.y),
            width,
            height,
            alpha,
        }
    }
}

fn load_font(path: &Path) -> Result<FontVec, Error> {
    let bytes = std::fs::read(path).map_err(|source| Error::Read {
        path: path.display().to_string(),
        source,
    })?;
    FontVec::try_from_vec(bytes).map_err(|_| Error::Parse("invalid font file"))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..=255"
)]
fn to_u8(v: f32) -> u8 {
    v.clamp(0.0, 255.0).round() as u8
}

#[expect(clippy::cast_possible_truncation, reason = "glyph offsets are small")]
fn to_i32(v: f32) -> i32 {
    v.floor() as i32
}

#[expect(
    clippy::cast_precision_loss,
    reason = "pixel counts are far below 2^23"
)]
fn to_f32(v: usize) -> f32 {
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
