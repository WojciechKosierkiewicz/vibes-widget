//! Public transport departures from a GTFS feed.
//!
//! The feed comes from Wrocław open data (`api.open-data.cui.wroclaw.pl`,
//! dataset `od2/6`, "Rozkład jazdy transportu publicznego"). A new file is
//! published every few days and is valid for about a week, so
//! [`ensure_latest_feed`] downloads it only when the dataset lists a newer one.
//!
//! [`load`] streams the zip with `csv` + `serde` and keeps only the trips that
//! stop at the chosen stop, so memory stays small even though
//! `stop_times.txt` is ~50 MB.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{Datelike, NaiveDate, NaiveDateTime, Weekday};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::Error;

const API: &str = "https://api.open-data.cui.wroclaw.pl";
/// Open data dataset id of the GTFS timetable archive.
const GTFS_DATASET: u32 = 6;

/// One scheduled departure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Departure {
    /// Local date and time.
    pub when: NaiveDateTime,
    /// Line name, e.g. `10`.
    pub line: String,
    /// Destination shown on the vehicle.
    pub headsign: String,
    /// Name of the next stop. Each platform has exactly one, so it tells
    /// the direction apart even when headsigns differ.
    pub next_stop: String,
}

/// Departures from one stop.
#[derive(Debug, Clone)]
pub struct Timetable {
    /// Stop name as written in the feed.
    pub stop_name: String,
    /// Feed file name.
    pub feed: String,
    /// Last day the feed covers.
    pub valid_until: Option<NaiveDate>,
    /// Sorted departures.
    pub departures: Vec<Departure>,
}

#[derive(Deserialize)]
struct DatasetMeta {
    pliki: Vec<u32>,
}

#[derive(Deserialize)]
struct FileMeta {
    nazwa_pliku_bez_rozszerzenia: String,
    download_url: String,
}

/// Makes sure the newest GTFS zip is in `cache_dir` and returns its path.
/// Older zips are removed after a successful download.
///
/// # Errors
///
/// Returns an error if the API or download fails. Callers can fall back to
/// [`newest_cached`].
pub fn ensure_latest_feed(cache_dir: &Path) -> Result<PathBuf, Error> {
    let agent = crate::http_agent(Duration::from_secs(120));
    let meta: DatasetMeta = agent
        .get(format!("{API}/od2/{GTFS_DATASET}/"))
        .call()?
        .body_mut()
        .read_json()?;
    let newest = meta
        .pliki
        .iter()
        .max()
        .ok_or(Error::Data("dataset has no files"))?;
    let file: FileMeta = agent
        .get(format!("{API}/od2-files/{newest}/"))
        .call()?
        .body_mut()
        .read_json()?;

    fs::create_dir_all(cache_dir)?;
    let target = cache_dir.join(format!("{}.zip", file.nazwa_pliku_bez_rozszerzenia));
    if target.exists() {
        return Ok(target);
    }

    tracing::info!(
        "downloading timetable {}",
        file.nazwa_pliku_bez_rozszerzenia
    );
    let tmp = target.with_extension("part");
    let mut resp = agent.get(&file.download_url).call()?;
    std::io::copy(&mut resp.body_mut().as_reader(), &mut File::create(&tmp)?)?;
    fs::rename(&tmp, &target)?;

    for entry in fs::read_dir(cache_dir)?.flatten() {
        let p = entry.path();
        if p != target && p.extension().is_some_and(|e| e == "zip") {
            let _ = fs::remove_file(p);
        }
    }
    Ok(target)
}

/// The most recently modified zip in `cache_dir`, if any.
pub fn newest_cached(cache_dir: &Path) -> Option<PathBuf> {
    fs::read_dir(cache_dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "zip"))
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}

// GTFS rows. Files start with a UTF-8 BOM, hence the aliases on the first column.

#[derive(Deserialize)]
struct StopRow {
    #[serde(alias = "\u{feff}stop_id")]
    stop_id: String,
    stop_name: String,
}

#[derive(Deserialize)]
struct StopTimeRow {
    #[serde(alias = "\u{feff}trip_id")]
    trip_id: String,
    departure_time: String,
    stop_id: String,
    stop_sequence: u32,
}

#[derive(Deserialize)]
struct TripRow {
    #[serde(alias = "\u{feff}route_id")]
    route_id: String,
    service_id: String,
    trip_id: String,
    #[serde(default)]
    trip_headsign: String,
}

#[derive(Deserialize)]
#[expect(clippy::struct_field_names, reason = "names mirror GTFS columns")]
struct RouteRow {
    #[serde(alias = "\u{feff}route_id")]
    route_id: String,
    route_short_name: String,
    route_type: u16,
}

#[derive(Deserialize)]
struct CalendarRow {
    #[serde(alias = "\u{feff}service_id")]
    service_id: String,
    monday: u8,
    tuesday: u8,
    wednesday: u8,
    thursday: u8,
    friday: u8,
    saturday: u8,
    sunday: u8,
    start_date: String,
    end_date: String,
}

#[derive(Deserialize)]
struct CalendarDateRow {
    #[serde(alias = "\u{feff}service_id")]
    service_id: String,
    date: String,
    exception_type: u8,
}

#[derive(Deserialize)]
struct FeedInfoRow {
    #[serde(alias = "\u{feff}feed_publisher_name")]
    #[expect(dead_code, reason = "only present to anchor the BOM alias")]
    feed_publisher_name: String,
    feed_end_date: String,
}

/// What to load.
#[derive(Debug, Clone)]
pub struct Query<'a> {
    /// Stop names, matched case-insensitively (all platforms with each name).
    pub stop_names: &'a [String],
    /// GTFS `route_type`s to keep (0 = tram, 3 = bus). Empty keeps all.
    pub route_types: &'a [u16],
    /// First service day to include.
    pub from: NaiveDate,
    /// Number of service days to include.
    pub days: u32,
}

/// Reads departures for every stop in `query` from a GTFS zip, in one pass
/// over `stop_times.txt`. Returns one timetable per stop name, in order.
///
/// # Errors
///
/// Returns an error if the zip or one of its files cannot be read, or if
/// none of the stops exist in the feed.
pub fn load(zip_path: &Path, query: &Query<'_>) -> Result<Vec<Timetable>, Error> {
    let mut zip = zip::ZipArchive::new(BufReader::new(File::open(zip_path)?))?;
    let wanted: Vec<String> = query.stop_names.iter().map(|n| n.to_lowercase()).collect();

    let mut names = query.stop_names.to_vec();
    // stop_id -> index of the stop name in the query.
    let mut stop_ids: HashMap<String, usize> = HashMap::new();
    // Every stop's name, to label directions by the next stop.
    let mut all_names: HashMap<String, String> = HashMap::new();
    for row in rows::<StopRow>(&mut zip, "stops.txt")? {
        let row = row?;
        if let Some(i) = wanted
            .iter()
            .position(|w| *w == row.stop_name.to_lowercase())
        {
            stop_ids.insert(row.stop_id.clone(), i);
            names[i].clone_from(&row.stop_name);
        }
        all_names.insert(row.stop_id, row.stop_name);
    }
    if stop_ids.is_empty() {
        return Err(Error::Data("none of the stops found in timetable"));
    }

    let mut times = read_stop_times(&mut zip, &stop_ids)?;

    let mut trips = Vec::new();
    for row in rows::<TripRow>(&mut zip, "trips.txt")? {
        let row = row?;
        if let Some(t) = times.remove(&row.trip_id) {
            trips.push((row, t));
        }
    }

    let mut routes = HashMap::new();
    for row in rows::<RouteRow>(&mut zip, "routes.txt")? {
        let row = row?;
        routes.insert(row.route_id, (row.route_short_name, row.route_type));
    }

    let calendar: Vec<CalendarRow> = rows(&mut zip, "calendar.txt")?.collect::<Result<_, _>>()?;
    let exceptions: Vec<CalendarDateRow> =
        rows(&mut zip, "calendar_dates.txt").map_or(Ok(Vec::new()), Iterator::collect)?;
    let valid_until = rows::<FeedInfoRow>(&mut zip, "feed_info.txt")
        .ok()
        .and_then(|mut it| it.next())
        .and_then(Result::ok)
        .and_then(|f| gtfs_date(&f.feed_end_date));

    let mut per_stop: Vec<Vec<Departure>> = vec![Vec::new(); names.len()];
    for day in
        (0..query.days).filter_map(|d| query.from.checked_add_days(chrono::Days::new(d.into())))
    {
        let active = active_services(&calendar, &exceptions, day);
        let Some(midnight) = day.and_hms_opt(0, 0, 0) else {
            continue;
        };
        for (trip, stops) in &trips {
            let Some((line, route_type)) = routes.get(&trip.route_id) else {
                continue;
            };
            if !query.route_types.is_empty() && !query.route_types.contains(route_type) {
                continue;
            }
            if !active.contains(trip.service_id.as_str()) {
                continue;
            }
            for (i, secs, next) in stops {
                // A trip's last stop has no next stop: nobody boards there.
                let Some(next_stop) = all_names.get(next) else {
                    continue;
                };
                // GTFS times can exceed 24:00 for trips that run past midnight.
                per_stop[*i].push(Departure {
                    when: midnight + chrono::Duration::seconds((*secs).into()),
                    line: line.clone(),
                    headsign: trip.trip_headsign.clone(),
                    next_stop: next_stop.clone(),
                });
            }
        }
    }

    let feed = zip_path
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    Ok(names
        .into_iter()
        .zip(per_stop)
        .map(|(stop_name, mut departures)| {
            departures.sort_by(|a, b| a.when.cmp(&b.when).then_with(|| a.line.cmp(&b.line)));
            departures.dedup();
            Timetable {
                stop_name,
                feed: feed.clone(),
                valid_until,
                departures,
            }
        })
        .collect())
}

/// (index of the stop in the query, departure seconds after midnight, next `stop_id`).
type StopVisit = (usize, u32, String);

/// `trip_id` -> stops of that trip at our stops, with their next stop.
/// `stop_times.txt` lists each trip's stops in order, so the next stop is the
/// following row of the same trip.
fn read_stop_times(
    zip: &mut zip::ZipArchive<BufReader<File>>,
    stop_ids: &HashMap<String, usize>,
) -> Result<HashMap<String, Vec<StopVisit>>, Error> {
    let mut times: HashMap<String, Vec<StopVisit>> = HashMap::new();
    let mut pending: Option<(String, u32)> = None; // (trip, sequence) awaiting its next stop
    for row in rows::<StopTimeRow>(zip, "stop_times.txt")? {
        let row = row?;
        if let Some((trip, seq)) = pending.take()
            && trip == row.trip_id
            && row.stop_sequence > seq
            && let Some(last) = times.get_mut(&trip).and_then(|v| v.last_mut())
        {
            last.2.clone_from(&row.stop_id);
        }
        if let Some(&i) = stop_ids.get(&row.stop_id)
            && let Some(secs) = gtfs_time(&row.departure_time)
        {
            times
                .entry(row.trip_id.clone())
                .or_default()
                .push((i, secs, String::new()));
            pending = Some((row.trip_id, row.stop_sequence));
        }
    }

    Ok(times)
}

fn rows<'z, T: DeserializeOwned + 'z>(
    zip: &'z mut zip::ZipArchive<BufReader<File>>,
    name: &str,
) -> Result<impl Iterator<Item = Result<T, csv::Error>> + 'z, Error> {
    let file: Box<dyn Read + 'z> = Box::new(zip.by_name(name)?);
    Ok(csv::Reader::from_reader(file).into_deserialize())
}

/// Service ids running on `day` according to `calendar.txt` and `calendar_dates.txt`.
fn active_services<'a>(
    calendar: &'a [CalendarRow],
    exceptions: &'a [CalendarDateRow],
    day: NaiveDate,
) -> HashSet<&'a str> {
    let mut active: HashSet<&str> = calendar
        .iter()
        .filter(|c| {
            let runs = match day.weekday() {
                Weekday::Mon => c.monday,
                Weekday::Tue => c.tuesday,
                Weekday::Wed => c.wednesday,
                Weekday::Thu => c.thursday,
                Weekday::Fri => c.friday,
                Weekday::Sat => c.saturday,
                Weekday::Sun => c.sunday,
            } == 1;
            let in_range = gtfs_date(&c.start_date).is_some_and(|s| s <= day)
                && gtfs_date(&c.end_date).is_some_and(|e| day <= e);
            runs && in_range
        })
        .map(|c| c.service_id.as_str())
        .collect();
    for e in exceptions
        .iter()
        .filter(|e| gtfs_date(&e.date) == Some(day))
    {
        match e.exception_type {
            1 => {
                active.insert(&e.service_id);
            }
            2 => {
                active.remove(e.service_id.as_str());
            }
            _ => {}
        }
    }
    active
}

fn gtfs_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y%m%d").ok()
}

/// Parses `HH:MM:SS` into seconds after midnight; hours may be ≥ 24.
fn gtfs_time(s: &str) -> Option<u32> {
    let mut it = s.trim().split(':').map(str::parse::<u32>);
    let (h, m, sec) = (it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?);
    Some(h * 3600 + m * 60 + sec)
}

/// Departures at or after `now`, at most `limit`.
pub fn upcoming(t: &Timetable, now: NaiveDateTime, limit: usize) -> Vec<&Departure> {
    upcoming_where(t, now, limit, |_| true)
}

/// Departures at or after `now` matching `keep`, at most `limit`.
pub fn upcoming_where(
    t: &Timetable,
    now: NaiveDateTime,
    limit: usize,
    keep: impl Fn(&Departure) -> bool,
) -> Vec<&Departure> {
    let start = t.departures.partition_point(|d| d.when < now);
    t.departures[start..]
        .iter()
        .filter(|d| keep(d))
        .take(limit)
        .collect()
}

/// Minutes until `when` (rounded down, never negative).
pub fn minutes_until(when: NaiveDateTime, now: NaiveDateTime) -> i64 {
    (when - now).num_minutes().max(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gtfs_time_allows_hours_past_midnight() {
        assert_eq!(gtfs_time("06:12:00"), Some(6 * 3600 + 12 * 60));
        assert_eq!(gtfs_time("25:01:30"), Some(25 * 3600 + 60 + 30));
        assert_eq!(gtfs_time("bad"), None);
    }

    #[test]
    fn calendar_exceptions_add_and_remove_services() {
        let cal = vec![CalendarRow {
            service_id: "WD".into(),
            monday: 1,
            tuesday: 1,
            wednesday: 1,
            thursday: 1,
            friday: 1,
            saturday: 0,
            sunday: 0,
            start_date: "20261214".into(),
            end_date: "20261220".into(),
        }];
        let mon = NaiveDate::from_ymd_opt(2026, 12, 14).expect("valid date");
        let sat = NaiveDate::from_ymd_opt(2026, 12, 19).expect("valid date");
        assert!(active_services(&cal, &[], mon).contains("WD"));
        assert!(!active_services(&cal, &[], sat).contains("WD"));

        let ex = vec![
            CalendarDateRow {
                service_id: "WD".into(),
                date: "20261214".into(),
                exception_type: 2,
            },
            CalendarDateRow {
                service_id: "HOL".into(),
                date: "20261214".into(),
                exception_type: 1,
            },
        ];
        let active = active_services(&cal, &ex, mon);
        assert!(!active.contains("WD"));
        assert!(active.contains("HOL"));
    }

    #[test]
    fn upcoming_skips_past_departures() {
        let at = |h, m| {
            NaiveDate::from_ymd_opt(2026, 12, 14)
                .and_then(|d| d.and_hms_opt(h, m, 0))
                .expect("valid")
        };
        let dep = |h, m| Departure {
            when: at(h, m),
            line: "10".into(),
            headsign: "Biskupin".into(),
            next_stop: "Młodych Techników".into(),
        };
        let t = Timetable {
            stop_name: String::new(),
            feed: String::new(),
            valid_until: None,
            departures: vec![dep(20, 0), dep(20, 10), dep(20, 20)],
        };
        let next = upcoming(&t, at(20, 5), 5);
        assert_eq!(next.len(), 2);
        assert_eq!(minutes_until(next[0].when, at(20, 5)), 5);
    }
}
