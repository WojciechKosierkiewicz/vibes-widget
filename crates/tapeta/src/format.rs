//! Polish number and unit formatting (docs/STYLE.md §16: decimal comma, SI units).

use humansize::{DECIMAL, format_size};

/// `14,5 GB`
pub fn bytes(b: u64) -> String {
    comma(&format_size(b, DECIMAL))
}

/// `1,2 MB/s`
pub fn rate(bytes_per_sec: f64) -> String {
    format!("{}/s", bytes(to_u64(bytes_per_sec)))
}

/// `42%`, right-aligned to 4 chars.
pub fn percent(fraction: f64) -> String {
    format!("{:>3.0}%", (fraction * 100.0).clamp(0.0, 999.0))
}

/// `-1,5°C`; `—` when unknown.
pub fn temp(t: Option<f64>) -> String {
    t.filter(|v| v.is_finite())
        .map_or_else(|| "—".into(), |v| format!("{}°C", decimal(v, 0)))
}

/// Formats with `digits` decimals and a decimal comma.
pub fn decimal(v: f64, digits: usize) -> String {
    comma(&format!("{v:.digits$}"))
}

/// `3 d 4 h`, `5 h 12 min`, `7 min`
pub fn uptime(secs: u64) -> String {
    let (d, h, m) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    match (d, h) {
        (0, 0) => format!("{m} min"),
        (0, _) => format!("{h} h {m} min"),
        _ => format!("{d} d {h} h"),
    }
}

fn comma(s: &str) -> String {
    s.replace('.', ",")
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "display only"
)]
fn to_u64(v: f64) -> u64 {
    if v.is_finite() { v.max(0.0) as u64 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_decimal_comma() {
        assert_eq!(bytes(14_500_000_000), "14,50 GB");
        assert_eq!(decimal(3.25, 1), "3,2");
        assert_eq!(temp(Some(-1.5)), "-2°C");
        assert_eq!(temp(None), "—");
    }

    #[test]
    fn percent_is_fixed_width() {
        assert_eq!(percent(0.07), "  7%");
        assert_eq!(percent(1.0), "100%");
    }

    #[test]
    fn uptime_picks_units() {
        assert_eq!(uptime(7 * 60), "7 min");
        assert_eq!(uptime(5 * 3600 + 12 * 60), "5 h 12 min");
        assert_eq!(uptime(3 * 86_400 + 4 * 3600), "3 d 4 h");
    }
}
