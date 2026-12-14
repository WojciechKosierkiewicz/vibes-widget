//! Dashboard state and panels, rendered with ratatui widgets into a cell buffer.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use chrono::{Local, Locale, NaiveDateTime};
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Cell, LineGauge, Paragraph, Row, Sparkline, Table, Widget,
};
use tapeta_sources::spawn_periodic;
use tapeta_sources::system::{Sampler, SystemSnapshot};
use tapeta_sources::transit::{self, Query, Timetable};
use tapeta_sources::weather::{self, Weather};
use tui_big_text::{BigText, PixelSize};

use crate::format;
use crate::theme::{self, ACCENT, CRIT, DIM, FG, OK, PANEL, WARN};

/// How many samples the history sparklines keep (2 s each → 2 min at 60 columns).
const HISTORY: usize = 120;
/// System stats refresh interval.
const SYSTEM_EVERY: Duration = Duration::from_secs(2);

/// Where the dashboard gets its data.
pub struct Config {
    /// Weather location (lat, lon).
    pub location: (f64, f64),
    /// City name shown in the weather title.
    pub city: String,
    /// Stop names for departures (one column each).
    pub stops: Vec<String>,
    /// Direction labels: (next stop name, label). Departures are grouped by
    /// the stop they go to next, which is unique per platform.
    pub directions: Vec<(String, String)>,
    /// GTFS cache directory.
    pub gtfs_cache: PathBuf,
}

/// All live data.
pub struct Dashboard {
    city: String,
    stops: Vec<String>,
    directions: Vec<(String, String)>,
    sampler: Option<Sampler>,
    sys: SystemSnapshot,
    last_sample: Option<Instant>,
    cpu_hist: VecDeque<u64>,
    rx_hist: VecDeque<u64>,
    tx_hist: VecDeque<u64>,
    weather: Option<Weather>,
    weather_rx: Receiver<Weather>,
    timetables: Vec<Timetable>,
    timetable_rx: Receiver<Vec<Timetable>>,
}

impl Dashboard {
    /// Starts background sources.
    pub fn new(cfg: Config) -> Self {
        let (lat, lon) = cfg.location;
        let weather_rx = spawn_periodic(
            "weather",
            Duration::from_mins(15),
            Duration::from_mins(2),
            move || weather::fetch(lat, lon),
        );

        let cache = cfg.gtfs_cache.clone();
        let stops = cfg.stops.clone();
        let timetable_rx = spawn_periodic(
            "timetable",
            Duration::from_hours(3),
            Duration::from_mins(10),
            move || {
                let zip = transit::ensure_latest_feed(&cache).or_else(|e| {
                    tracing::warn!("timetable download failed, using cache: {e}");
                    transit::newest_cached(&cache).ok_or(e)
                })?;
                let today = Local::now().date_naive();
                // Start yesterday: trips after midnight belong to the previous service day.
                let from = today.pred_opt().unwrap_or(today);
                transit::load(
                    &zip,
                    &Query {
                        stop_names: &stops,
                        route_types: &[0],
                        from,
                        days: 3,
                    },
                )
            },
        );

        let sampler = Sampler::new()
            .inspect_err(|e| tracing::error!("system stats unavailable: {e}"))
            .ok();

        Self {
            city: cfg.city,
            stops: cfg.stops,
            directions: cfg.directions,
            sampler,
            sys: SystemSnapshot::default(),
            last_sample: None,
            cpu_hist: VecDeque::with_capacity(HISTORY),
            rx_hist: VecDeque::with_capacity(HISTORY),
            tx_hist: VecDeque::with_capacity(HISTORY),
            weather: None,
            weather_rx,
            timetables: Vec::new(),
            timetable_rx,
        }
    }

    /// Pulls new data. Call once per tick.
    pub fn update(&mut self) {
        if let Some(w) = self.weather_rx.try_iter().last() {
            self.weather = Some(w);
        }
        if let Some(t) = self.timetable_rx.try_iter().last() {
            for tt in &t {
                tracing::info!(
                    "timetable {}: {} departures from {}",
                    tt.feed,
                    tt.departures.len(),
                    tt.stop_name
                );
            }
            self.timetables = t;
        }
        let due = self.last_sample.is_none_or(|t| t.elapsed() >= SYSTEM_EVERY);
        if due && let Some(sampler) = &mut self.sampler {
            self.sys = sampler.sample();
            self.last_sample = Some(Instant::now());
            push(
                &mut self.cpu_hist,
                to_u64(self.sys.cpu_total * 100.0).max(13),
            );
            push(&mut self.rx_hist, to_u64(self.sys.net_rx));
            push(&mut self.tx_hist, to_u64(self.sys.net_tx));
        }
    }

    /// Draws the whole dashboard into `buf`.
    pub fn render(&self, buf: &mut Buffer) {
        let area = buf.area;
        let [clock, cpu, mem_gpu, net_disk, procs, weather, trams] = Layout::vertical([
            Constraint::Length(6),
            Constraint::Length(7),
            Constraint::Length(6),
            Constraint::Length(6),
            Constraint::Length(7),
            Constraint::Length(10),
            Constraint::Min(6),
        ])
        .areas(area);

        self.clock(clock, buf);
        self.cpu(cpu, buf);
        let [mem, gpu] = Layout::horizontal([Constraint::Ratio(1, 2); 2]).areas(mem_gpu);
        self.memory(mem, buf);
        self.gpu(gpu, buf);
        let [net, disk] = Layout::horizontal([Constraint::Ratio(1, 2); 2]).areas(net_disk);
        self.network(net, buf);
        self.disks(disk, buf);
        self.processes(procs, buf);
        self.weather(weather, buf);
        // Stops side by side.
        let n = u32::try_from(self.stops.len().max(1)).unwrap_or(1);
        let stop_areas =
            Layout::horizontal(vec![Constraint::Ratio(1, n); self.stops.len().max(1)]).split(trams);
        for (i, name) in self.stops.iter().enumerate() {
            self.trams(stop_areas[i], buf, name, self.timetables.get(i));
        }
    }

    fn clock(&self, area: Rect, buf: &mut Buffer) {
        let now = Local::now();
        let block = panel("");
        let inner = block.inner(area);
        block.render(area, buf);
        let [big, side] =
            Layout::horizontal([Constraint::Length(42), Constraint::Min(0)]).areas(inner);
        BigText::builder()
            .pixel_size(PixelSize::HalfHeight)
            .style(Style::new().fg(ACCENT))
            .lines(vec![now.format("%H:%M").to_string().into()])
            .build()
            .render(big.inner(ratatui::layout::Margin::new(1, 0)), buf);
        let lines = vec![
            Line::styled(
                now.format_localized("%A", Locale::pl_PL).to_string(),
                theme::value(),
            ),
            Line::styled(
                now.format_localized("%-d %b %Y", Locale::pl_PL).to_string(),
                theme::text(),
            ),
            Line::styled(now.format(":%S").to_string(), theme::label()),
            Line::styled(
                format!("up {}", format::uptime(self.sys.uptime_secs)),
                theme::label(),
            ),
        ];
        Paragraph::new(lines).render(side, buf);
    }

    fn cpu(&self, area: Rect, buf: &mut Buffer) {
        let s = &self.sys;
        let block = panel("CPU · Ryzen 7 7800X3D");
        let inner = block.inner(area);
        block.render(area, buf);
        let [total, hist, cores, info] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(2),
            Constraint::Length(1),
        ])
        .areas(inner);

        gauge_row(
            total,
            buf,
            "użycie",
            s.cpu_total,
            0.7,
            0.9,
            &format!(
                "{} {} GHz {}",
                format::percent(s.cpu_total),
                format::decimal(s.cpu_freq_ghz, 1),
                format::temp(s.cpu_temp)
            ),
        );
        let hist_data: Vec<u64> = self.cpu_hist.iter().copied().collect();
        Sparkline::default()
            .data(&hist_data)
            .max(100)
            .style(Style::new().fg(ACCENT))
            .render(right_aligned(hist, hist_data.len()), buf);

        // Per-core mini bars: one column per core with a gap, 2 rows tall.
        let [label, bars] =
            Layout::horizontal([Constraint::Length(8), Constraint::Min(0)]).areas(cores);
        Paragraph::new(vec![Line::styled("rdzenie", theme::label())]).render(label, buf);
        let core_data: Vec<u64> = s
            .cpu_cores
            .iter()
            // Floor at 7 so idle cores still show a ▁ baseline.
            .flat_map(|c| [to_u64(c * 100.0).max(7), 0])
            .collect();
        Sparkline::default()
            .data(&core_data)
            .max(100)
            .absent_value_symbol(" ")
            .style(Style::new().fg(OK))
            .render(bars, buf);

        Paragraph::new(Line::from(vec![
            Span::styled("load ", theme::label()),
            Span::styled(
                format!(
                    "{} {} {}",
                    format::decimal(s.load[0], 2),
                    format::decimal(s.load[1], 2),
                    format::decimal(s.load[2], 2)
                ),
                theme::text(),
            ),
            Span::styled("   procesy ", theme::label()),
            Span::styled(s.processes.to_string(), theme::text()),
        ]))
        .render(info, buf);
    }

    fn memory(&self, area: Rect, buf: &mut Buffer) {
        let s = &self.sys;
        let block = panel("PAMIĘĆ");
        let inner = block.inner(area);
        block.render(area, buf);
        let [ram, ram_txt, swap, temp] = Layout::vertical([Constraint::Length(1); 4]).areas(inner);
        let ram_f = ratio(s.mem.0, s.mem.1);
        gauge_row(ram, buf, "RAM", ram_f, 0.75, 0.9, &format::percent(ram_f));
        Paragraph::new(Line::styled(
            format!("{} / {}", format::bytes(s.mem.0), format::bytes(s.mem.1)),
            theme::text(),
        ))
        .render(ram_txt, buf);
        let swap_f = ratio(s.swap.0, s.swap.1);
        gauge_row(
            swap,
            buf,
            "SWAP",
            swap_f,
            0.3,
            0.7,
            &format::percent(swap_f),
        );
        kv(temp, buf, "temp ", &format::temp(s.ram_temp));
    }

    fn gpu(&self, area: Rect, buf: &mut Buffer) {
        let block = panel("GPU");
        let inner = block.inner(area);
        block.render(area, buf);
        let Some(g) = &self.sys.gpu else {
            Paragraph::new(Line::styled("—", theme::label())).render(inner, buf);
            return;
        };
        let [busy, vram, temps, power] = Layout::vertical([Constraint::Length(1); 4]).areas(inner);
        gauge_row(
            busy,
            buf,
            "użycie",
            g.busy,
            0.7,
            0.9,
            &format::percent(g.busy),
        );
        let vram_f = ratio(g.vram.0, g.vram.1);
        gauge_row(
            vram,
            buf,
            "VRAM",
            vram_f,
            0.8,
            0.95,
            &format::percent(vram_f),
        );
        kv(
            temps,
            buf,
            "temp ",
            &format!(
                "{}  hot {}",
                format::temp(g.temp),
                format::temp(g.temp_hotspot)
            ),
        );
        let watts = g
            .power_w
            .map_or_else(|| "—".into(), |w| format!("{} W", format::decimal(w, 0)));
        let fan = g
            .fan_rpm
            .map_or_else(String::new, |r| format!("  went. {r}"));
        kv(power, buf, "moc  ", &format!("{watts}{fan}"));
    }

    fn network(&self, area: Rect, buf: &mut Buffer) {
        let s = &self.sys;
        let block = panel("SIEĆ");
        let inner = block.inner(area);
        block.render(area, buf);
        let [down, down_hist, up, up_hist, _] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(inner);
        kv(down, buf, "↓ ", &format::rate(s.net_rx));
        kv(up, buf, "↑ ", &format::rate(s.net_tx));
        for (rect, hist, color) in [
            (down_hist, &self.rx_hist, OK),
            (up_hist, &self.tx_hist, ACCENT),
        ] {
            let data: Vec<u64> = hist.iter().copied().collect();
            Sparkline::default()
                .data(&data)
                .style(Style::new().fg(color))
                .render(right_aligned(rect, data.len()), buf);
        }
    }

    fn disks(&self, area: Rect, buf: &mut Buffer) {
        let s = &self.sys;
        let block = panel("DYSKI");
        let inner = block.inner(area);
        block.render(area, buf);
        let mut rows = vec![
            Line::from(vec![
                Span::styled("R ", theme::label()),
                Span::styled(format::rate(s.disk_read), theme::text()),
            ]),
            Line::from(vec![
                Span::styled("W ", theme::label()),
                Span::styled(format::rate(s.disk_write), theme::text()),
            ]),
            Line::from(vec![
                Span::styled("nvme ", theme::label()),
                Span::styled(format::temp(s.nvme_temp), theme::text()),
            ]),
        ];
        let used = Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).split(inner);
        Paragraph::new(std::mem::take(&mut rows)).render(used[0], buf);
        let fs_area = used[1];
        for (i, fs) in s
            .filesystems
            .iter()
            .take(usize::from(fs_area.height))
            .enumerate()
        {
            let row = Rect {
                y: fs_area.y + u16::try_from(i).unwrap_or(0),
                height: 1,
                ..fs_area
            };
            let f = ratio(fs.used, fs.total);
            gauge_row(
                row,
                buf,
                &short_mount(&fs.mount),
                f,
                0.8,
                0.95,
                &format::percent(f),
            );
        }
    }

    fn processes(&self, area: Rect, buf: &mut Buffer) {
        let rows = self.sys.top.iter().map(|p| {
            let cpu_color = theme::level(p.cpu, 0.5, 1.0);
            Row::new(vec![
                Cell::from(p.name.clone()).style(theme::text()),
                Cell::from(format::percent(p.cpu)).style(Style::new().fg(cpu_color)),
                Cell::from(format::bytes(p.rss)).style(theme::label()),
            ])
        });
        Table::new(
            rows,
            [
                Constraint::Min(10),
                Constraint::Length(5),
                Constraint::Length(10),
            ],
        )
        .header(Row::new(vec!["proces", " CPU", "RAM"]).style(theme::label()))
        .block(panel("PROCESY"))
        .render(area, buf);
    }

    fn weather(&self, area: Rect, buf: &mut Buffer) {
        let block = panel(&format!("POGODA · {}", self.city.to_uppercase()));
        let inner = block.inner(area);
        block.render(area, buf);
        let Some(w) = &self.weather else {
            Paragraph::new(Line::styled("pobieranie…", theme::label())).render(inner, buf);
            return;
        };
        let n = &w.now;
        let [now, details, sun, chart, chart_axis, days] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(0),
            Constraint::Length(2),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .areas(inner);

        let temp_color = if n.temp <= 0.0 {
            ACCENT
        } else if n.temp >= 28.0 {
            CRIT
        } else {
            FG
        };
        Paragraph::new(Line::from(vec![
            Span::styled(
                format!("{} ", weather::icon(n.weather_code)),
                Style::new().fg(WARN),
            ),
            Span::styled(
                format!("{}°C", format::decimal(n.temp, 1)),
                Style::new().fg(temp_color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  odczuwalna {}°C  ", format::decimal(n.feels_like, 0)),
                theme::label(),
            ),
            Span::styled(weather::describe(n.weather_code), theme::text()),
        ]))
        .render(now, buf);
        if let Some(today) = w.daily.first() {
            let hm = |t: Option<NaiveDateTime>| {
                t.map_or_else(|| "—".into(), |t| t.format("%H:%M").to_string())
            };
            Paragraph::new(
                Line::styled(
                    format!("☀ {}–{}", hm(today.sunrise), hm(today.sunset)),
                    theme::label(),
                )
                .right_aligned(),
            )
            .render(details, buf);
        }

        Paragraph::new(Line::from(vec![
            Span::styled("wiatr ", theme::label()),
            Span::styled(
                format!(
                    "{} km/h {}",
                    format::decimal(n.wind_kmh, 0),
                    weather::compass(n.wind_dir)
                ),
                theme::text(),
            ),
            Span::styled("  wilg. ", theme::label()),
            Span::styled(format!("{:.0}%", n.humidity), theme::text()),
            Span::styled("  ", theme::label()),
            Span::styled(format!("{:.0} hPa", n.pressure), theme::text()),
        ]))
        .render(details, buf);
        let _ = sun;

        temperature_chart(w, chart, chart_axis, buf);

        let day_lines: Vec<Line<'_>> = w
            .daily
            .iter()
            .skip(1)
            .map(|d| {
                Line::from(vec![
                    Span::styled(
                        format!("{:<4}", d.date.format_localized("%a", Locale::pl_PL)),
                        theme::label(),
                    ),
                    Span::styled(
                        format!("{:<3}", weather::icon(d.weather_code)),
                        Style::new().fg(WARN),
                    ),
                    Span::styled(
                        format!(
                            "{:>4}° / {:>3}°",
                            format::decimal(d.temp_min, 0),
                            format::decimal(d.temp_max, 0)
                        ),
                        theme::text(),
                    ),
                    Span::styled(format!("  ☂ {:>3.0}%  ", d.precip_prob), theme::label()),
                    Span::styled(weather::describe(d.weather_code), theme::label()),
                ])
            })
            .collect();
        Paragraph::new(day_lines).render(days, buf);
    }

    /// One column per stop, split into one panel per direction.
    fn trams(&self, area: Rect, buf: &mut Buffer, stop: &str, timetable: Option<&Timetable>) {
        let Some(t) = timetable else {
            let block = panel(&short_stop(stop));
            let inner = block.inner(area);
            block.render(area, buf);
            Paragraph::new(Line::styled("wczytywanie rozkładu…", theme::label()))
                .render(inner, buf);
            return;
        };
        let now = Local::now().naive_local();
        let labels = self.direction_labels(t);
        let n = u32::try_from(labels.len().max(1)).unwrap_or(1);
        let areas =
            Layout::vertical(vec![Constraint::Ratio(1, n); labels.len().max(1)]).split(area);
        let expired = t.valid_until.is_some_and(|d| d < now.date());

        for (label, rect) in labels.iter().zip(areas.iter()) {
            let block = panel(&format!("{} {label}", short_stop(stop)));
            let limit = usize::from(block.inner(*rect).height);
            let deps = transit::upcoming_where(t, now, limit, |d| {
                self.direction_of(&d.next_stop) == *label
            });
            let rows = deps.into_iter().map(|d| {
                let mins = transit::minutes_until(d.when, now);
                let (txt, color) = match mins {
                    0 => ("teraz".to_string(), CRIT),
                    1..=4 => (format!("{mins} min"), WARN),
                    5..=59 => (format!("{mins} min"), FG),
                    _ => (d.when.format("%H:%M").to_string(), DIM),
                };
                Row::new(vec![
                    Cell::from(d.line.clone())
                        .style(Style::new().fg(ACCENT).add_modifier(Modifier::BOLD)),
                    Cell::from(title_case(&d.headsign)).style(theme::text()),
                    Cell::from(Line::from(txt).right_aligned()).style(Style::new().fg(color)),
                ])
            });
            let footer = if expired {
                " rozkład nieaktualny "
            } else {
                ""
            };
            Table::new(
                rows,
                [
                    Constraint::Length(3),
                    Constraint::Min(10),
                    Constraint::Length(6),
                ],
            )
            .column_spacing(1)
            .block(block.title_bottom(Line::styled(footer, Style::new().fg(CRIT))))
            .render(*rect, buf);
        }
    }

    /// Direction label for departures whose next stop is `next_stop`.
    fn direction_of(&self, next_stop: &str) -> String {
        self.directions
            .iter()
            .find(|(n, _)| n.to_lowercase() == next_stop.to_lowercase())
            .map_or_else(|| format!("→ {next_stop}"), |(_, l)| l.clone())
    }

    /// Directions served by a stop: configured ones first (in config order), then the rest.
    fn direction_labels(&self, t: &Timetable) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        for d in &t.departures {
            let l = self.direction_of(&d.next_stop);
            if !found.contains(&l) {
                found.push(l);
            }
        }
        let rank = |l: &String| {
            self.directions
                .iter()
                .position(|(_, x)| x == l)
                .unwrap_or(usize::MAX)
        };
        found.sort_by_key(rank);
        found
    }
}

/// 24 h temperature curve (offset so the coldest hour is the baseline) with an hour axis.
fn temperature_chart(w: &Weather, chart: Rect, chart_axis: Rect, buf: &mut Buffer) {
    let min = w
        .hourly
        .iter()
        .map(|h| h.temp)
        .fold(f64::INFINITY, f64::min);
    let max = w
        .hourly
        .iter()
        .map(|h| h.temp)
        .fold(f64::NEG_INFINITY, f64::max);
    let data: Vec<u64> = w
        .hourly
        .iter()
        .flat_map(|h| [to_u64((h.temp - min) * 10.0 + 1.0); 2])
        .collect();
    let [chart_label, chart_bars] =
        Layout::horizontal([Constraint::Length(8), Constraint::Min(0)]).areas(chart);
    Paragraph::new(vec![
        Line::styled(format!("{}°", format::decimal(max, 0)), theme::label()),
        Line::styled(format!("{}°", format::decimal(min, 0)), theme::label()),
    ])
    .render(chart_label, buf);
    Sparkline::default()
        .data(&data)
        .style(Style::new().fg(WARN))
        .render(chart_bars, buf);
    let axis = w
        .hourly
        .iter()
        .step_by(3)
        .fold(String::new(), |mut acc, h| {
            let _ = write!(acc, "{:<6}", h.time.format("%H"));
            acc
        });
    Paragraph::new(Line::styled(format!("{:8}{axis}", "24 h"), theme::label()))
        .render(chart_axis, buf);
}

/// A panel: thin rounded border, accent title, panel background.
fn panel(title: &str) -> Block<'static> {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(DIM))
        .style(Style::new().bg(PANEL).fg(FG));
    if title.is_empty() {
        block
    } else {
        block.title(Line::styled(
            format!(" {title} "),
            Style::new().fg(ACCENT).add_modifier(Modifier::BOLD),
        ))
    }
}

/// `label ████████░░░░ value` on one row, colored by thresholds.
fn gauge_row(
    area: Rect,
    buf: &mut Buffer,
    label: &str,
    fraction: f64,
    warn: f64,
    crit: f64,
    value: &str,
) {
    let label_w = 8;
    let value_w = u16::try_from(value.chars().count() + 1).unwrap_or(0);
    let [l, g, v] = Layout::horizontal([
        Constraint::Length(label_w),
        Constraint::Min(4),
        Constraint::Length(value_w),
    ])
    .areas(area);
    Paragraph::new(Line::styled(label.to_string(), theme::label())).render(l, buf);
    let color = theme::level(fraction, warn, crit);
    LineGauge::default()
        .ratio(fraction.clamp(0.0, 1.0))
        .label("")
        .filled_symbol("█")
        .unfilled_symbol("░")
        .filled_style(Style::new().fg(color))
        .unfilled_style(Style::new().fg(DIM))
        .render(g, buf);
    Paragraph::new(Line::styled(value.to_string(), theme::value()).right_aligned()).render(v, buf);
}

/// `label value` on one row.
fn kv(area: Rect, buf: &mut Buffer, label: &str, value: &str) {
    Paragraph::new(Line::from(vec![
        Span::styled(label.to_string(), theme::label()),
        Span::styled(value.to_string(), theme::text()),
    ]))
    .render(area, buf);
}

/// Shrinks `area` to its rightmost `len` columns so short histories grow from the right.
fn right_aligned(area: Rect, len: usize) -> Rect {
    let w = u16::try_from(len).unwrap_or(u16::MAX).min(area.width);
    Rect {
        x: area.x + area.width - w,
        width: w,
        ..area
    }
}

/// `Pl. Strzegomski (Muzeum Współczesne)` → `Pl. Strzegomski`: the part in
/// parentheses does not fit a half-width panel title.
fn short_stop(name: &str) -> String {
    name.split(" (").next().unwrap_or(name).to_string()
}

/// `ZAJEZDNIA BOREK` → `Zajezdnia Borek`; the feed mixes cases, panels read better uniform.
fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next().map_or_else(String::new, |f| {
                // Keep mixed-case words and short codes like "(P+R)".
                if w.chars().any(char::is_lowercase)
                    || w.chars().filter(|c| c.is_alphabetic()).count() < 3
                {
                    w.to_string()
                } else {
                    f.to_uppercase()
                        .chain(c.flat_map(char::to_lowercase))
                        .collect()
                }
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn short_mount(m: &str) -> String {
    match m {
        "/" => "/".into(),
        _ => m.rsplit('/').next().unwrap_or(m).chars().take(7).collect(),
    }
}

fn ratio(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        to_f64(used) / to_f64(total)
    }
}

fn push(hist: &mut VecDeque<u64>, v: u64) {
    if hist.len() == HISTORY {
        hist.pop_front();
    }
    hist.push_back(v);
}

#[expect(clippy::cast_precision_loss, reason = "display only")]
fn to_f64(v: u64) -> f64 {
    v as f64
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "display only"
)]
fn to_u64(v: f64) -> u64 {
    if v.is_finite() { v.max(0.0) as u64 } else { 0 }
}
