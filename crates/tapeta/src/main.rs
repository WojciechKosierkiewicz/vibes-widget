//! `tapeta`: entry point.
//!
//! Step 1 (docs/ARCHITECTURE.md): a test screen that shows which output the
//! surface landed on, its size and a ticking clock.
//!
//! Usage:
//!   tapeta [--output NAME] [--layer background|bottom] [--font PATH] [--columns N]
//!          [--opacity 0-100]
//!   tapeta --list-outputs

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tapeta_render::{Canvas, Rgb, TextRenderer};
use tapeta_wayland::{Frame, LayerKind, Options};

const DEFAULT_FONT: &str = "/usr/share/fonts/source-foundry-hack-fonts/Hack-Regular.ttf";
const DEFAULT_COLUMNS: usize = 56;
/// Background opacity in percent: 0 shows the desktop wallpaper through.
const DEFAULT_OPACITY: u8 = 0;

// Palette tokens (docs/STYLE.md §16).
const BG: Rgb = Rgb(0x0f, 0x11, 0x15);
const FG: Rgb = Rgb(0xc8, 0xcc, 0xd4);
const DIM: Rgb = Rgb(0x5c, 0x63, 0x70);
const ACCENT: Rgb = Rgb(0x61, 0xaf, 0xef);
const OK: Rgb = Rgb(0x98, 0xc3, 0x79);

struct Args {
    output: Option<String>,
    layer: LayerKind,
    font: PathBuf,
    columns: usize,
    /// Background opacity, 0..=100 %.
    opacity: u8,
    list_outputs: bool,
}

fn parse_args() -> Result<Args> {
    let mut args = Args {
        output: None,
        layer: LayerKind::Bottom,
        font: PathBuf::from(DEFAULT_FONT),
        columns: DEFAULT_COLUMNS,
        opacity: DEFAULT_OPACITY,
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
            "--opacity" => {
                let v: u8 = value()?.parse().context("--opacity must be 0..=100")?;
                if v > 100 {
                    bail!("--opacity must be 0..=100");
                }
                args.opacity = v;
            }
            "--list-outputs" => args.list_outputs = true,
            other => bail!("unknown argument {other:?}"),
        }
    }
    Ok(args)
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

    let layer_name = match args.layer {
        LayerKind::Background => "background",
        LayerKind::Bottom => "bottom",
    };
    let options = Options {
        output: args.output,
        layer: args.layer,
        tick: Duration::from_secs(1),
    };

    let mut renderer: Option<TextRenderer> = None;
    let font = args.font;
    let columns = args.columns;
    let bg_alpha = percent_to_alpha(args.opacity);

    tapeta_wayland::run(&options, move |frame: Frame<'_>| {
        // (Re)create the renderer lazily: font size depends on the surface width.
        if renderer.is_none() {
            match TextRenderer::fit_columns(&font, frame.width, columns) {
                Ok(r) => renderer = Some(r),
                Err(e) => tracing::error!("{e:#}"),
            }
        }
        let mut canvas = Canvas::new(frame.pixels, frame.width, frame.height);
        canvas.fill(BG, bg_alpha);
        if let Some(r) = renderer.as_mut() {
            draw_test_screen(r, &mut canvas, frame.output, layer_name);
        }
    })?;
    Ok(())
}

fn percent_to_alpha(percent: u8) -> u8 {
    u8::try_from(u16::from(percent.min(100)) * 255 / 100).unwrap_or(u8::MAX)
}

fn draw_test_screen(r: &mut TextRenderer, c: &mut Canvas<'_>, output: &str, layer: &str) {
    let (cw, ch) = r.cell_size();
    let cols = c.width() / cw.max(1);
    let rows = c.height() / ch.max(1);
    if cols < 4 || rows < 4 {
        return;
    }

    // Frame around the whole screen: proves the surface covers the output.
    let title = "TAPETA · TEST";
    let pad = " ".repeat(title.chars().count());
    let top = format!("┌─ {pad} {}┐", "─".repeat(cols - 5 - title.chars().count()));
    let bottom = format!("└{}┘", "─".repeat(cols - 2));
    r.draw_text(c, 0, 0, &top, DIM);
    r.draw_text(c, 3, 0, title, ACCENT);
    for row in 1..rows - 1 {
        r.draw_text(c, 0, row, "│", DIM);
        r.draw_text(c, cols - 1, row, "│", DIM);
    }
    r.draw_text(c, 0, rows - 1, &bottom, DIM);

    let now = chrono::Local::now();
    let lines: [(&str, String); 5] = [
        ("monitor", output.to_string()),
        ("rozmiar", format!("{}×{} px", c.width(), c.height())),
        ("siatka", format!("{cols}×{rows} znaków ({cw}×{ch} px)")),
        ("warstwa", layer.to_string()),
        ("godzina", now.format("%H:%M:%S").to_string()),
    ];
    for (i, (label, value)) in lines.iter().enumerate() {
        let row = 2 + i * 2;
        r.draw_text(c, 3, row, &label.to_uppercase(), DIM);
        r.draw_text(
            c,
            14,
            row,
            value,
            if *label == "godzina" { ACCENT } else { FG },
        );
    }

    r.draw_text(c, 3, 13, "Jeśli to widzisz na monitorze 16:9 — działa.", OK);
    r.draw_text(
        c,
        3,
        15,
        "Przeciągnij tu okno: powinno być NAD tym tekstem.",
        FG,
    );
    r.draw_text(
        c,
        3,
        16,
        "Prawy klik w tekst: menu pulpitu = click-through.",
        FG,
    );
    r.draw_text(
        c,
        3,
        18,
        "Pasek: ████████████▌░░░░░░░  Sparkline: ▁▂▃▅▇▆▄▂▁",
        DIM,
    );
}
