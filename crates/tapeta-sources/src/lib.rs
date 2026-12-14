//! Data sources: system statistics, weather and public transport.
//!
//! Each network source runs in its own thread (see [`spawn_periodic`]) and
//! sends finished values over a channel, so a slow or offline source never
//! blocks drawing.

pub mod system;
pub mod transit;
pub mod weather;

use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

/// Errors from network sources.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// HTTP request failed.
    #[error("http: {0}")]
    Http(#[from] ureq::Error),
    /// File system error.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// Zip archive could not be read.
    #[error("zip: {0}")]
    Zip(#[from] zip::result::ZipError),
    /// CSV row could not be parsed.
    #[error("csv: {0}")]
    Csv(#[from] csv::Error),
    /// Data is valid but not what we expected.
    #[error("{0}")]
    Data(&'static str),
}

/// A blocking HTTP agent with a global timeout (docs/STYLE.md §9).
pub(crate) fn http_agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .user_agent("tapeta/0.1 (desktop wallpaper)")
        .build()
        .new_agent()
}

/// Runs `fetch` in a background thread every `interval` (or `retry` after an
/// error) and sends each successful result.
///
/// Errors are logged once when a source starts failing and once when it
/// recovers, not on every attempt (docs/STYLE.md §10).
pub fn spawn_periodic<T, F>(
    name: &'static str,
    interval: Duration,
    retry: Duration,
    mut fetch: F,
) -> Receiver<T>
where
    T: Send + 'static,
    F: FnMut() -> Result<T, Error> + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    let spawned = thread::Builder::new().name(name.into()).spawn(move || {
        let mut failing = false;
        loop {
            let wait = match fetch() {
                Ok(v) => {
                    if failing {
                        tracing::info!("{name}: recovered");
                        failing = false;
                    }
                    if tx.send(v).is_err() {
                        return; // receiver gone: app is shutting down
                    }
                    interval
                }
                Err(e) => {
                    if !failing {
                        tracing::warn!("{name}: {e}");
                        failing = true;
                    }
                    retry
                }
            };
            thread::sleep(wait);
        }
    });
    if let Err(e) = spawned {
        tracing::error!("{name}: cannot start thread: {e}");
    }
    rx
}
