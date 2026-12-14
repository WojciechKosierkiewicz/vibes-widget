//! Data sources (system stats, weather, exchange rates, ...).
//!
//! Each source has its own refresh interval and caches its last value,
//! so a slow or offline source never blocks drawing.
