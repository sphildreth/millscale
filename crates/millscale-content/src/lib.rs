//! MillScale content engine.
//!
//! Thumbnails and previews from compiled-in Rust decoders, with no external
//! process, no desktop thumbnail service, no dynamically loaded plugin and no
//! CLI tool anywhere in the path.
//!
//! Layers:
//!
//! * [`probe`] — header-only inspection: format, dimensions, EXIF orientation and
//!   the location of an embedded thumbnail.
//! * [`decode`] — the decoder ladder (embedded EXIF thumb → reduced-resolution
//!   JPEG → full decode) and a SIMD resize.
//! * [`cache`] — a bounded, self-healing on-disk cache owned by MillScale.
//! * [`engine`] — a bounded queue, pool and memory budget with cooperative
//!   abandonment of obsolete work.

pub mod audio;
pub mod avif;
pub mod cache;
pub mod decode;
pub mod engine;
pub mod heic;
pub mod jxl;
pub mod pdf;
pub mod probe;
pub mod svg;
pub mod video;
pub mod worker;

pub use cache::{CacheStats, CachedImage, DiskCache, Key, hash_path};
pub use decode::{DecodePath, Quality};
pub use engine::{Engine, Limits, Msg, Outcome, Request, StatsSnapshot};
pub use probe::{Format, Probe};

use std::path::PathBuf;

/// `$XDG_CACHE_HOME/millscale/thumbs`, falling back to `~/.cache/...`.
pub fn default_cache_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("millscale").join("thumbs")
}

/// Formats this PoC claims to support. Anything else is refused by the prober.
pub const SUPPORTED: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff"];

/// Minimal process introspection shared by the GUI and the benchmark.
pub mod sys {
    fn field(path: &str, idx: usize) -> u64 {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| {
                s.split_whitespace()
                    .nth(idx)
                    .and_then(|v| v.parse::<u64>().ok())
            })
            .unwrap_or(0)
    }

    /// Resident set size in KiB.
    pub fn rss_kb() -> u64 {
        field("/proc/self/statm", 1) * 4
    }

    /// Total process CPU time in clock ticks (100 Hz).
    pub fn cpu_ticks() -> u64 {
        let s = match std::fs::read_to_string("/proc/self/stat") {
            Ok(s) => s,
            Err(_) => return 0,
        };
        let tail = match s.rfind(')') {
            Some(i) => &s[i + 1..],
            None => return 0,
        };
        let f: Vec<&str> = tail.split_whitespace().collect();
        let u = f.get(11).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
        let st = f.get(12).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
        u + st
    }

    /// Bytes actually fetched from storage (page-cache misses), from /proc/self/io.
    pub fn read_bytes() -> u64 {
        std::fs::read_to_string("/proc/self/io")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("read_bytes:"))
                    .and_then(|l| l.split(':').nth(1))
                    .and_then(|v| v.trim().parse::<u64>().ok())
            })
            .unwrap_or(0)
    }
}
