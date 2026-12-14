//! Weather from [Open-Meteo](https://open-meteo.com) (free, no API key).

use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime};
use serde::Deserialize;

use crate::Error;

/// Current conditions plus short-term forecast.
#[derive(Debug, Clone)]
pub struct Weather {
    /// Conditions right now.
    pub now: Current,
    /// Next 24 hours.
    pub hourly: Vec<Hour>,
    /// Next days, today first.
    pub daily: Vec<Day>,
}

/// Current conditions.
#[derive(Debug, Clone, Deserialize)]
pub struct Current {
    /// Temperature in °C.
    #[serde(rename = "temperature_2m")]
    pub temp: f64,
    /// Feels-like temperature in °C.
    #[serde(rename = "apparent_temperature")]
    pub feels_like: f64,
    /// Relative humidity in %.
    #[serde(rename = "relative_humidity_2m")]
    pub humidity: f64,
    /// Precipitation in mm (last 15 min).
    pub precipitation: f64,
    /// WMO weather code.
    pub weather_code: u8,
    /// Wind speed in km/h.
    #[serde(rename = "wind_speed_10m")]
    pub wind_kmh: f64,
    /// Wind direction in degrees (where it blows from).
    #[serde(rename = "wind_direction_10m")]
    pub wind_dir: f64,
    /// Surface pressure in hPa.
    #[serde(rename = "surface_pressure")]
    pub pressure: f64,
    /// Cloud cover in %.
    pub cloud_cover: f64,
}

/// One forecast hour.
#[derive(Debug, Clone)]
pub struct Hour {
    /// Local time.
    pub time: NaiveDateTime,
    /// Temperature in °C.
    pub temp: f64,
    /// Precipitation probability in %.
    pub precip_prob: f64,
}

/// One forecast day.
#[derive(Debug, Clone)]
pub struct Day {
    /// Date.
    pub date: NaiveDate,
    /// WMO weather code.
    pub weather_code: u8,
    /// Minimum temperature in °C.
    pub temp_min: f64,
    /// Maximum temperature in °C.
    pub temp_max: f64,
    /// Max precipitation probability in %.
    pub precip_prob: f64,
    /// Sunrise, local time.
    pub sunrise: Option<NaiveDateTime>,
    /// Sunset, local time.
    pub sunset: Option<NaiveDateTime>,
}

#[derive(Deserialize)]
struct Response {
    current: Current,
    hourly: HourlyRaw,
    daily: DailyRaw,
}

#[derive(Deserialize)]
struct HourlyRaw {
    time: Vec<String>,
    temperature_2m: Vec<Option<f64>>,
    precipitation_probability: Vec<Option<f64>>,
}

#[derive(Deserialize)]
struct DailyRaw {
    time: Vec<NaiveDate>,
    weather_code: Vec<Option<u8>>,
    temperature_2m_min: Vec<Option<f64>>,
    temperature_2m_max: Vec<Option<f64>>,
    precipitation_probability_max: Vec<Option<f64>>,
    sunrise: Vec<String>,
    sunset: Vec<String>,
}

/// Fetches weather for a location.
///
/// # Errors
///
/// Returns an error on network failure or an unexpected response.
pub fn fetch(lat: f64, lon: f64) -> Result<Weather, Error> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}\
         &current=temperature_2m,apparent_temperature,relative_humidity_2m,precipitation,\
         weather_code,wind_speed_10m,wind_direction_10m,surface_pressure,cloud_cover\
         &hourly=temperature_2m,precipitation_probability\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,\
         precipitation_probability_max,sunrise,sunset\
         &timezone=Europe%2FWarsaw&forecast_days=5&forecast_hours=24"
    );
    let resp: Response = crate::http_agent(Duration::from_secs(15))
        .get(&url)
        .call()?
        .body_mut()
        .read_json()?;
    Ok(parse(resp))
}

fn parse(r: Response) -> Weather {
    let dt = |s: &str| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").ok();
    let hourly = r
        .hourly
        .time
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            Some(Hour {
                time: dt(t)?,
                temp: r.hourly.temperature_2m.get(i).copied().flatten()?,
                precip_prob: r
                    .hourly
                    .precipitation_probability
                    .get(i)
                    .copied()
                    .flatten()
                    .unwrap_or(0.0),
            })
        })
        .collect();
    let d = &r.daily;
    let daily = d
        .time
        .iter()
        .enumerate()
        .map(|(i, date)| Day {
            date: *date,
            weather_code: d.weather_code.get(i).copied().flatten().unwrap_or(0),
            temp_min: d
                .temperature_2m_min
                .get(i)
                .copied()
                .flatten()
                .unwrap_or(f64::NAN),
            temp_max: d
                .temperature_2m_max
                .get(i)
                .copied()
                .flatten()
                .unwrap_or(f64::NAN),
            precip_prob: d
                .precipitation_probability_max
                .get(i)
                .copied()
                .flatten()
                .unwrap_or(0.0),
            sunrise: d.sunrise.get(i).and_then(|s| dt(s)),
            sunset: d.sunset.get(i).and_then(|s| dt(s)),
        })
        .collect();
    Weather {
        now: r.current,
        hourly,
        daily,
    }
}

/// Polish description of a WMO weather code.
pub fn describe(code: u8) -> &'static str {
    match code {
        0 => "bezchmurnie",
        1 => "prawie bezchmurnie",
        2 => "częściowe zachmurzenie",
        3 => "pochmurno",
        45 | 48 => "mgła",
        51 | 53 | 55 => "mżawka",
        56 | 57 => "marznąca mżawka",
        61 => "słaby deszcz",
        63 => "deszcz",
        65 => "ulewa",
        66 | 67 => "marznący deszcz",
        71 => "słaby śnieg",
        73 => "śnieg",
        75 => "intensywny śnieg",
        77 => "ziarna śniegu",
        80..=82 => "przelotny deszcz",
        85 | 86 => "przelotny śnieg",
        95 => "burza",
        96 | 99 => "burza z gradem",
        _ => "—",
    }
}

/// Short text icon (fits in 2 cells) for a WMO weather code.
pub fn icon(code: u8) -> &'static str {
    match code {
        0 | 1 => "☀",
        2 => "⛅",
        3 => "☁",
        45 | 48 => "≡",
        51..=67 | 80..=82 => "☂",
        71..=77 | 85 | 86 => "❄",
        95..=99 => "⚡",
        _ => "?",
    }
}

/// Compass direction (Polish abbreviations) for wind blowing from `deg`.
pub fn compass(deg: f64) -> &'static str {
    const DIRS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let idx = ((deg.rem_euclid(360.0) + 22.5) / 45.0).floor();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "0..=8"
    )]
    let i = idx as usize % 8;
    DIRS[i]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compass_rounds_to_nearest_octant() {
        assert_eq!(compass(0.0), "N");
        assert_eq!(compass(350.0), "N");
        assert_eq!(compass(180.0), "S");
        assert_eq!(compass(225.0), "SW");
    }

    #[test]
    fn parses_open_meteo_response() {
        let json = r#"{
          "current": {"temperature_2m": -1.5, "apparent_temperature": -4.6, "relative_humidity_2m": 88,
            "precipitation": 0.0, "weather_code": 3, "wind_speed_10m": 3.2, "wind_direction_10m": 180,
            "surface_pressure": 1006.5, "cloud_cover": 96},
          "hourly": {"time": ["2026-12-14T20:00", "2026-12-14T21:00"],
            "temperature_2m": [-1.4, null], "precipitation_probability": [10, 20]},
          "daily": {"time": ["2026-12-14"], "weather_code": [77], "temperature_2m_max": [0.4],
            "temperature_2m_min": [-2.3], "precipitation_probability_max": [93],
            "sunrise": ["2026-12-14T07:47"], "sunset": ["2026-12-14T15:44"]}
        }"#;
        let w = parse(serde_json::from_str(json).expect("valid json"));
        assert!((w.now.temp + 1.5).abs() < 1e-9);
        assert_eq!(w.hourly.len(), 1, "hour with null temperature is skipped");
        assert_eq!(w.daily[0].weather_code, 77);
        assert_eq!(describe(w.daily[0].weather_code), "ziarna śniegu");
    }
}
