//! `tapeta`: TUI-style statistics wallpaper for Wayland / KDE Plasma.
//!
//! Usage:
//!   tapeta [--output NAME] [--layer background|bottom] [--font PATH] [--columns N]
//!          [--opacity 0-100] [--panel-opacity 0-100]
//!          [--city NAME --lat X --lon Y] [--stop "STOP NAME"]...
//!          [--direction "NEXT STOP=LABEL"]...
//!   tapeta --list-outputs

mod dashboard;
mod format;
mod theme;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use tapeta_render::{Canvas, Rgb, TextRenderer};
use tapeta_wayland::{Frame, LayerKind, Options};

use crate::dashboard::{Config, Dashboard};

const DEFAULT_FONT: &str = "/usr/share/fonts/source-foundry-hack-fonts/Hack-Regular.ttf";
const DEFAULT_COLUMNS: usize = 72;
/// Stops shown when no `--stop` is given (repeat `--stop` for several).
const DEFAULT_STOPS: &[&str] = &["Pl. Strzegomski (Muzeum Współczesne)", "Smolecka"];
/// Direction labels by next stop (`--direction "NEXT STOP=LABEL"` adds more).
/// Order sets the panel order: city centre first.
const DEFAULT_DIRECTIONS: &[(&str, &str)] = &[
    ("Młodych Techników Akademia Sztuk Teatralnych", "→ centrum"),
    ("Dworzec Świebodzki", "→ centrum"),
    ("Wrocław Mikołajów (Zachodnia)", "→ Magnolia"),
    ("Dolmed", "→ Magnolia"),
    ("Śrubowa", "→ Magnolia"),
];
/// Fallback fonts for symbols missing from the main font (weather icons).
const FALLBACK_FONTS: &[&str] = &["/usr/share/fonts/google-noto-emoji-fonts/NotoEmoji-Regular.ttf"];

struct Args {
    output: Option<String>,
    layer: LayerKind,
    font: PathBuf,
    columns: usize,
    /// Whole-screen background opacity, %.
    opacity: u8,
    /// Panel background opacity, %.
    panel_opacity: u8,
    city: String,
    location: (f64, f64),
    stops: Vec<String>,
    directions: Vec<(String, String)>,
    list_outputs: bool,
}

fn parse_args() -> Result<Args> {
    let mut args = Args {
        output: None,
        layer: LayerKind::Bottom,
        font: PathBuf::from(DEFAULT_FONT),
        columns: DEFAULT_COLUMNS,
        opacity: 0,
        panel_opacity: 80,
        city: "Wrocław".into(),
        location: (51.11, 17.03),
        stops: Vec::new(),
        directions: Vec::new(),
        list_outputs: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = || it.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--output" => args.output = Some(value()?),
            "--layer" => {
                args.layer = match value()?.as_str() {
                    "background" => LayerKind::Background,
                    "bottom" => LayerKind::Bottom,
                    other => bail!("unknown layer {other:?} (use background or bottom)"),
                }
            }
            "--font" => args.font = PathBuf::from(value()?),
            "--columns" => args.columns = value()?.parse().context("--columns must be a number")?,
            "--opacity" => args.opacity = percent(&value()?)?,
            "--panel-opacity" => args.panel_opacity = percent(&value()?)?,
            "--city" => args.city = value()?,
            "--lat" => args.location.0 = value()?.parse().context("--lat must be a number")?,
            "--lon" => args.location.1 = value()?.parse().context("--lon must be a number")?,
            "--stop" => args.stops.push(value()?),
            "--direction" => {
                let v = value()?;
                let (next, label) = v
                    .split_once('=')
                    .context("--direction needs NEXT STOP=LABEL")?;
                args.directions
                    .push((next.trim().to_string(), label.trim().to_string()));
            }
            "--list-outputs" => args.list_outputs = true,
            other => bail!("unknown argument {other:?}"),
        }
    }
    args.directions.extend(
        DEFAULT_DIRECTIONS
            .iter()
            .map(|(n, l)| ((*n).to_string(), (*l).to_string())),
    );
    if args.stops.is_empty() {
        args.stops = DEFAULT_STOPS.iter().map(|s| (*s).to_string()).collect();
    }
    Ok(args)
}

fn percent(s: &str) -> Result<u8> {
    let v: u8 = s.parse().context("opacity must be 0..=100")?;
    if v > 100 {
        bail!("opacity must be 0..=100");
    }
    Ok(v)
}

fn percent_to_alpha(percent: u8) -> u8 {
    u8::try_from(u16::from(percent.min(100)) * 255 / 100).unwrap_or(u8::MAX)
}

/// `Hack-Regular.ttf` → `Hack-Bold.ttf`, if that file exists.
fn bold_variant(regular: &std::path::Path) -> Option<PathBuf> {
    let name = regular.file_name()?.to_str()?;
    let bold = regular.with_file_name(name.replace("Regular", "Bold"));
    (bold != regular && bold.exists()).then_some(bold)
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();

    let args = parse_args()?;

    if args.list_outputs {
        for o in tapeta_wayland::list_outputs()? {
            let size = o
                .logical_size
                .map_or("?".into(), |(w, h)| format!("{w}x{h}"));
            tracing::info!("{:<10} {:>10}  {}", o.name, size, o.model);
        }
        return Ok(());
    }

    let gtfs_cache = dirs::cache_dir()
        .context("no cache directory ($XDG_CACHE_HOME / ~/.cache)")?
        .join("tapeta/gtfs");
    let mut dash = Dashboard::new(Config {
        location: args.location,
        city: args.city,
        stops: args.stops,
        directions: args.directions,
        gtfs_cache,
    });

    let options = Options {
        output: args.output,
        layer: args.layer,
        tick: Duration::from_secs(1),
    };
    let bg_alpha = percent_to_alpha(args.opacity);
    let panel_alpha = percent_to_alpha(args.panel_opacity);
    let bold = bold_variant(&args.font);
    let font = args.font;
    let columns = args.columns;
    let mut renderer: Option<TextRenderer> = None;
    let bg = theme::to_rgb(theme::PANEL).unwrap_or(Rgb(0, 0, 0));
    let fg = theme::to_rgb(theme::FG).unwrap_or(Rgb(255, 255, 255));

    tapeta_wayland::run(&options, move |frame: Frame<'_>| {
        // Font size depends on the surface width, so the renderer is created lazily.
        if renderer.is_none() {
            match TextRenderer::fit_columns(&font, bold.as_deref(), frame.width, columns) {
                Ok(r) => {
                    let fallbacks = FALLBACK_FONTS
                        .iter()
                        .map(std::path::Path::new)
                        .filter(|p| p.exists());
                    renderer = Some(r.with_fallbacks(fallbacks));
                }
                Err(e) => tracing::error!("{e:#}"),
            }
        }
        let t0 = std::time::Instant::now();
        dash.update();
        let t1 = std::time::Instant::now();
        let mut canvas = Canvas::new(frame.pixels, frame.width, frame.height);
        canvas.fill(bg, bg_alpha);
        let Some(r) = renderer.as_mut() else { return };
        let (cols, rows) = r.grid_size(&canvas);
        let area = Rect::new(0, 0, to_u16(cols), to_u16(rows));
        let mut buf = Buffer::empty(area);
        dash.render(&mut buf);
        let t2 = std::time::Instant::now();
        r.draw_buffer(&mut canvas, &buf, panel_alpha, fg, theme::to_rgb);
        tracing::debug!(
            update_us = (t1 - t0).as_micros(),
            layout_us = (t2 - t1).as_micros(),
            draw_us = t2.elapsed().as_micros(),
            "frame"
        );
    })?;
    Ok(())
}

fn to_u16(v: usize) -> u16 {
    u16::try_from(v).unwrap_or(u16::MAX)
}
