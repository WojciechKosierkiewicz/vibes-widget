//! Rasterizes a character grid into an ARGB8888 pixel buffer.
//!
//! Glyphs are rasterized once and cached; drawing a frame only copies pixels
//! for cells marked as damaged.
