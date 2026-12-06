//! Live telemetry: latency series, memory, CPU, cache and queue depth.
//!
//! Everything here is measured, nothing is estimated. RSS comes from
//! `/proc/self/statm`, CPU from `/proc/self/stat` deltas, latencies from
//! timestamps taken at the exact points named.

use std::collections::VecDeque;
use std::time::Instant;

pub struct Series {
    pub v: VecDeque<f64>,
    cap: usize,
}

impl Series {
    pub fn new(cap: usize) -> Self {
        Self {
            v: VecDeque::with_capacity(cap),
            cap,
        }
    }
    pub fn push(&mut self, x: f64) {
        if self.v.len() == self.cap {
            self.v.pop_front();
        }
        self.v.push_back(x);
    }
    pub fn last(&self) -> f64 {
        self.v.back().copied().unwrap_or(0.0)
    }
    pub fn p(&self, q: f64) -> f64 {
        if self.v.is_empty() {
            return 0.0;
        }
        let mut s: Vec<f64> = self.v.iter().copied().collect();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let i = ((s.len() as f64 - 1.0) * q).round() as usize;
        s[i.min(s.len() - 1)]
    }
    pub fn p50(&self) -> f64 {
        self.p(0.50)
    }
    pub fn p95(&self) -> f64 {
        self.p(0.95)
    }
    pub fn p99(&self) -> f64 {
        self.p(0.99)
    }
    pub fn mean(&self) -> f64 {
        if self.v.is_empty() {
            0.0
        } else {
            self.v.iter().sum::<f64>() / self.v.len() as f64
        }
    }
    pub fn max(&self) -> f64 {
        self.v.iter().copied().fold(0.0f64, f64::max)
    }
}

pub struct Telemetry {
    pub enum_ms: Series,
    /// Time to stat one batch of visible entries.
    pub meta_ms: Series,
    /// Cost of one metadata call, per entry (batch time / batch size).
    pub meta_per_entry_us: Series,
    pub probe_ms: Series,
    pub decode_ms: Series,
    /// Per-frame application time (compose + upload), milliseconds.
    pub frame_ms: Series,
    /// Frame-to-frame interval, milliseconds.
    pub frame_interval_ms: Series,
    /// process start → first frame on screen (empty window)
    pub first_paint_ms: Option<f64>,
    /// Navigation start to the first frame that actually shows the listing.
    pub listing_paint_ms: Option<f64>,
    /// scan start → frame containing the listing, per pane
    pub content_paint_ms: [Option<f64>; 2],
    /// enumeration duration measured inside the scan worker
    pub enum_last_ms: f64,
    pub paints: u64,
    pub frames: u64,
    pub rss_kb: u64,
    pub rss_peak_kb: u64,
    /// Aggregate RSS of the application plus its decoder worker processes.
    pub worker_rss_kb: u64,
    pub worker_peak_kb: u64,
    pub cpu_pct: f64,
    /// Mean CPU utilisation over the whole run, in percent of one core.
    start_cpu: (u64, u64),
    last_cpu: (u64, u64),
    last_cpu_wall: Instant,
    pub thumb_count: usize,
    pub thumb_bytes: usize,
    pub thumb_hit_rate: f64,
    pub pending: usize,
    pub started: Instant,
    pub scroll_frames: u64,
    pub scroll_frame_ms_sum: f64,

    // ---- content engine
    pub first_thumb_ms: Option<f64>,
    pub viewport_done_ms: Option<f64>,
    pub c_submitted: u64,
    pub c_decoded: u64,
    pub c_exif: u64,
    pub c_scaled: u64,
    pub c_full: u64,
    pub c_cache_hits: u64,
    pub c_failed: u64,
    pub c_stale: u64,
    pub c_unwanted: u64,
    pub c_refused: u64,
    pub c_bytes_read: u64,
    pub c_decode_us: u64,
    pub c_mem_wait_us: u64,
    pub worker_crashes: u64,
    pub worker_restarts: u64,
    pub worker_timeouts: u64,
    pub worker_spawn_failures: u64,
    pub cache_entries: usize,
    pub cache_bytes: usize,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub cache_corrupt: u64,
    pub cache_stale: u64,
    pub cache_writes: u64,
    pub cache_budget: usize,

    // ---- recursive search (MS-115); only the live run is reported
    pub search_running: bool,
    pub search_hits: usize,
    pub search_visited: u64,
    pub search_binary: u64,
    pub search_too_large: u64,
    pub search_elapsed_ms: f64,
    pub search_content_mode: bool,
    pub search_recursive: bool,
}

fn proc_stat_cpu() -> (u64, u64) {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    // Field 2 (comm) may contain spaces and parens; everything after the last
    // ')' is unambiguous.
    let tail = match s.rfind(')') {
        Some(i) => &s[i + 1..],
        None => return (0, 0),
    };
    let f: Vec<&str> = tail.split_whitespace().collect();
    // tail starts at field 3 (state); utime is field 14, stime field 15.
    let utime = f.get(11).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
    let stime = f.get(12).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
    (utime, stime)
}

fn proc_rss_kb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    let pages: u64 = s
        .split_whitespace()
        .nth(1)
        .and_then(|x| x.parse().ok())
        .unwrap_or(0);
    pages * 4
}

impl Telemetry {
    pub fn new() -> Self {
        let (u, s) = proc_stat_cpu();
        Self {
            enum_ms: Series::new(120),
            meta_ms: Series::new(240),
            meta_per_entry_us: Series::new(240),
            probe_ms: Series::new(240),
            decode_ms: Series::new(240),
            frame_ms: Series::new(600),
            frame_interval_ms: Series::new(600),
            first_paint_ms: None,
            listing_paint_ms: None,
            content_paint_ms: [None, None],
            enum_last_ms: 0.0,
            paints: 0,
            frames: 0,
            rss_kb: proc_rss_kb(),
            rss_peak_kb: proc_rss_kb(),
            worker_rss_kb: 0,
            worker_peak_kb: 0,
            cpu_pct: 0.0,
            start_cpu: (u, s),
            last_cpu: (u, s),
            last_cpu_wall: Instant::now(),
            thumb_count: 0,
            thumb_bytes: 0,
            thumb_hit_rate: 0.0,
            pending: 0,
            started: Instant::now(),
            scroll_frames: 0,
            scroll_frame_ms_sum: 0.0,
            first_thumb_ms: None,
            viewport_done_ms: None,
            c_submitted: 0,
            c_decoded: 0,
            c_exif: 0,
            c_scaled: 0,
            c_full: 0,
            c_cache_hits: 0,
            c_failed: 0,
            c_stale: 0,
            c_unwanted: 0,
            c_refused: 0,
            c_bytes_read: 0,
            c_decode_us: 0,
            c_mem_wait_us: 0,
            worker_crashes: 0,
            worker_restarts: 0,
            worker_timeouts: 0,
            worker_spawn_failures: 0,
            cache_entries: 0,
            cache_bytes: 0,
            cache_hits: 0,
            cache_misses: 0,
            cache_corrupt: 0,
            cache_stale: 0,
            cache_writes: 0,
            cache_budget: 0,
            search_running: false,
            search_hits: 0,
            search_visited: 0,
            search_binary: 0,
            search_too_large: 0,
            search_elapsed_ms: 0.0,
            search_content_mode: false,
            search_recursive: false,
        }
    }

    pub fn sample_system(&mut self) {
        let rss = proc_rss_kb();
        self.rss_kb = rss;
        self.rss_peak_kb = self.rss_peak_kb.max(rss);
        let workers = millscale_content::worker::aggregate_rss_bytes() as u64 / 1024;
        self.worker_rss_kb = workers;
        self.worker_peak_kb = self.worker_peak_kb.max(workers);

        let (u, s) = proc_stat_cpu();
        let now = Instant::now();
        let dt = now.duration_since(self.last_cpu_wall).as_secs_f64();
        if dt > 0.05 {
            let du = (u.saturating_sub(self.last_cpu.0) + s.saturating_sub(self.last_cpu.1)) as f64;
            // 100 clock ticks per second on every Linux default.
            self.cpu_pct = (du / 100.0) / dt * 100.0;
            self.last_cpu = (u, s);
            self.last_cpu_wall = now;
        }
    }

    pub fn frame(&mut self, app_ms: f64, interval_ms: f64) {
        self.frames += 1;
        self.frame_ms.push(app_ms);
        self.frame_interval_ms.push(interval_ms);
    }

    pub fn set_content(
        &mut self,
        s: millscale_content::StatsSnapshot,
        c: millscale_content::CacheStats,
        first_thumb: Option<f64>,
        viewport_done: Option<f64>,
    ) {
        self.c_submitted = s.submitted;
        self.c_decoded = s.decoded;
        self.c_exif = s.from_exif;
        self.c_scaled = s.jpeg_scaled;
        self.c_full = s.full;
        self.c_cache_hits = s.cache_hits;
        self.c_failed = s.failed;
        self.c_stale = s.dropped_stale;
        self.c_unwanted = s.dropped_unwanted;
        self.c_refused = s.refused_queue;
        self.c_bytes_read = s.bytes_read;
        self.c_decode_us = s.decode_us;
        self.c_mem_wait_us = s.mem_wait_us;
        self.worker_crashes = s.worker_crashes;
        self.worker_restarts = s.worker_restarts;
        self.worker_timeouts = s.worker_timeouts;
        self.worker_spawn_failures = s.worker_spawn_failures;
        self.cache_entries = c.entries;
        self.cache_bytes = c.bytes;
        self.cache_hits = c.hits;
        self.cache_misses = c.misses;
        self.cache_corrupt = c.corrupt;
        self.cache_stale = c.stale;
        self.cache_writes = c.writes;
        self.cache_budget = c.budget;
        self.first_thumb_ms = first_thumb;
        self.viewport_done_ms = viewport_done;
    }

    pub fn dump_json(&self, path: &str) -> std::io::Result<()> {
        let mut s = String::new();
        s.push_str("{\n");
        s.push_str(&format!(
            "  \"uptime_s\": {:.3},\n",
            self.started.elapsed().as_secs_f64()
        ));
        s.push_str(&format!("  \"paints\": {},\n", self.paints));
        s.push_str(&format!("  \"frames\": {},\n", self.frames));
        let fp = self.first_paint_ms.unwrap_or(f64::NAN);
        s.push_str(&format!("  \"first_paint_ms\": {fp:.3},\n"));
        let lp = self.listing_paint_ms.unwrap_or(f64::NAN);
        s.push_str(&format!("  \"listing_paint_ms\": {lp:.3},\n"));
        let cp = self.content_paint_ms[0].unwrap_or(f64::NAN);
        let cp1 = self.content_paint_ms[1].unwrap_or(f64::NAN);
        s.push_str(&format!("  \"content_paint_ms\": {cp:.3},\n"));
        s.push_str(&format!("  \"content_paint_ms_pane1\": {cp1:.3},\n"));
        s.push_str(&format!("  \"enum_last_ms\": {:.3},\n", self.enum_last_ms));
        let row = |name: &str, x: &Series| {
            format!(
                "  \"{name}\": {{\"n\": {}, \"p50\": {:.4}, \"p95\": {:.4}, \"p99\": {:.4}, \"mean\": {:.4}, \"max\": {:.4}}},\n",
                x.v.len(),
                x.p50(),
                x.p95(),
                x.p99(),
                x.mean(),
                x.max()
            )
        };
        s.push_str(&row("enumeration_ms", &self.enum_ms));
        s.push_str(&row("metadata_batch_ms", &self.meta_ms));
        s.push_str(&row("metadata_per_entry_us", &self.meta_per_entry_us));
        s.push_str(&row("header_probe_ms", &self.probe_ms));
        s.push_str(&row("thumbnail_decode_ms", &self.decode_ms));
        s.push_str(&row("frame_app_ms", &self.frame_ms));
        s.push_str(&row("frame_interval_ms", &self.frame_interval_ms));
        let scroll_avg = if self.scroll_frames > 0 {
            self.scroll_frame_ms_sum / self.scroll_frames as f64
        } else {
            0.0
        };
        s.push_str(&format!("  \"scroll_frames\": {},\n", self.scroll_frames));
        s.push_str(&format!("  \"scroll_frame_avg_ms\": {scroll_avg:.4},\n"));
        s.push_str(&format!("  \"rss_kb\": {},\n", self.rss_kb));
        s.push_str(&format!("  \"rss_peak_kb\": {},\n", self.rss_peak_kb));
        s.push_str(&format!("  \"worker_rss_kb\": {},\n", self.worker_rss_kb));
        s.push_str(&format!("  \"worker_peak_kb\": {},\n", self.worker_peak_kb));
        s.push_str(&format!(
            "  \"worker_crashes\": {}, \"worker_restarts\": {}, \"worker_timeouts\": {}, \"worker_spawn_failures\": {},\n",
            self.worker_crashes,
            self.worker_restarts,
            self.worker_timeouts,
            self.worker_spawn_failures
        ));
        let (eu, es) = proc_stat_cpu();
        let spent =
            (eu.saturating_sub(self.start_cpu.0) + es.saturating_sub(self.start_cpu.1)) as f64;
        let up = self.started.elapsed().as_secs_f64().max(0.001);
        let avg = (spent / 100.0) / up * 100.0;
        s.push_str(&format!("  \"cpu_pct\": {:.2},\n", self.cpu_pct));
        s.push_str(&format!("  \"cpu_avg_pct\": {avg:.2},\n"));
        s.push_str(&format!("  \"thumb_cache_count\": {},\n", self.thumb_count));
        s.push_str(&format!("  \"thumb_cache_bytes\": {},\n", self.thumb_bytes));
        s.push_str(&format!(
            "  \"thumb_hit_rate\": {:.4},\n",
            self.thumb_hit_rate
        ));
        s.push_str(&format!("  \"pending_work\": {},\n", self.pending));
        let ft = self.first_thumb_ms.unwrap_or(f64::NAN);
        let vd = self.viewport_done_ms.unwrap_or(f64::NAN);
        s.push_str(&format!("  \"first_thumbnail_ms\": {ft:.3},\n"));
        s.push_str(&format!("  \"viewport_complete_ms\": {vd:.3},\n"));
        s.push_str(&format!(
            "  \"content\": {{\"submitted\": {}, \"decoded\": {}, \"from_exif\": {}, \"jpeg_scaled\": {}, \"full\": {}, \"cache_hits\": {}, \"failed\": {}, \"dropped_stale\": {}, \"dropped_unwanted\": {}, \"queue_refused\": {}, \"src_bytes_read\": {}, \"decode_us\": {}, \"scheduler_mem_wait_us\": {}}},\n",
            self.c_submitted, self.c_decoded, self.c_exif, self.c_scaled, self.c_full,
            self.c_cache_hits, self.c_failed, self.c_stale, self.c_unwanted, self.c_refused,
            self.c_bytes_read, self.c_decode_us, self.c_mem_wait_us
        ));
        s.push_str(&format!(
            "  \"search\": {{\"running\": {}, \"hits\": {}, \"visited\": {}, \"binary\": {}, \"too_large\": {}, \"elapsed_ms\": {:.3}, \"content_mode\": {}, \"recursive\": {}}},\n",
            self.search_running,
            self.search_hits,
            self.search_visited,
            self.search_binary,
            self.search_too_large,
            self.search_elapsed_ms,
            self.search_content_mode,
            self.search_recursive
        ));
        s.push_str(&format!(
            "  \"thumb_cache\": {{\"entries\": {}, \"bytes\": {}, \"budget\": {}, \"hits\": {}, \"misses\": {}, \"corrupt\": {}, \"stale\": {}, \"writes\": {}}}\n",
            self.cache_entries, self.cache_bytes, self.cache_budget,
            self.cache_hits, self.cache_misses, self.cache_corrupt, self.cache_stale,
            self.cache_writes
        ));
        s.push_str("}\n");
        std::fs::write(path, s)
    }
}
