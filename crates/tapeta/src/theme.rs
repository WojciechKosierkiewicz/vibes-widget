//! Palette tokens (docs/STYLE.md §16) and ratatui styles built from them.

use ratatui::style::{Color, Modifier, Style};
use tapeta_render::Rgb;

/// Primary text.
pub const FG: Color = Color::Rgb(0xd7, 0xda, 0xe0);
/// Labels, borders, missing data. Brighter than a terminal "dim" so it stays
/// readable over a photo wallpaper.
pub const DIM: Color = Color::Rgb(0x8b, 0x93, 0xa1);
/// Panel titles, clock.
pub const ACCENT: Color = Color::Rgb(0x61, 0xaf, 0xef);
/// Within normal range.
pub const OK: Color = Color::Rgb(0x98, 0xc3, 0x79);
/// Elevated.
pub const WARN: Color = Color::Rgb(0xe5, 0xc0, 0x7b);
/// Critical.
pub const CRIT: Color = Color::Rgb(0xe0, 0x6c, 0x75);
/// Panel background (drawn with the panel opacity).
pub const PANEL: Color = Color::Rgb(0x0f, 0x11, 0x15);

/// Converts a palette color to renderer RGB. `Reset` (no color) maps to `None`.
pub fn to_rgb(c: Color) -> Option<Rgb> {
    match c {
        Color::Rgb(r, g, b) => Some(Rgb(r, g, b)),
        Color::Reset => None,
        // Only palette RGB colors are used; anything else falls back to text color.
        _ => Some(Rgb(0xd7, 0xda, 0xe0)),
    }
}

/// Plain text.
pub fn text() -> Style {
    Style::new().fg(FG)
}

/// Label text.
pub fn label() -> Style {
    Style::new().fg(DIM)
}

/// Important value.
pub fn value() -> Style {
    Style::new().fg(FG).add_modifier(Modifier::BOLD)
}

/// Color for a value by thresholds (docs/STYLE.md §16: thresholds belong to the metric).
pub fn level(value: f64, warn: f64, crit: f64) -> Color {
    if value >= crit {
        CRIT
    } else if value >= warn {
        WARN
    } else {
        OK
    }
}
