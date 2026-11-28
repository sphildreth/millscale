//! The content engine: a bounded queue, a bounded pool, a bounded memory budget.
//!
//! Every limit is enforced rather than documented:
//!
//! * **Queue** — `queue_max` requests; beyond that, submissions are refused and the
//!   caller retries next tick. Nothing is silently buffered forever.
//! * **Workers** — fixed thread count, `workers`.
//! * **Memory** — a permit system: a worker reserves an *estimate* of the decoder's
//!   peak allocation before decoding and blocks if the budget is exhausted. The UI
//!   thread never blocks, because it never reserves.
//! * **Abandonment** — requests carry the viewport generation they were created
//!   for. A worker drops a request that is stale before touching the filesystem, and
//!   a second "still wanted" set catches the case where the user scrolled within the
//!   same generation.
//!
//! Failures are *never* terminal: they are reported with a backoff hint so the UI can
//! retry. Only a format that the prober does not recognise is refused outright.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::cache::{DiskCache, Key};
use crate::decode::{self, DecodePath, Quality};
use crate::probe::{self, Probe};

#[derive(Clone, Copy)]
pub struct Limits {
    pub workers: usize,
    pub queue_max: usize,
    pub mem_max: u64,
    pub source_max_pixels: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            workers: 3,
            queue_max: 256,
            mem_max: 320 << 20,
            source_max_pixels: decode::MAX_SOURCE_PIXELS,
        }
    }
}

#[derive(Clone)]
pub struct Request {
    /// Stable caller identifier (pane and entry packed together).
    pub id: u64,
    /// Viewport generation; stale requests are dropped before I/O.
    pub generation: u64,
    pub path: PathBuf,
    pub src_size: u64,
    pub src_mtime: i64,
    pub tw: u32,
    pub th: u32,
    pub quality: Quality,
    /// 0 visible, 1 prefetch, 2 preview.
    pub priority: u8,
    /// Video representative-frame position, percent.
    pub frame_pct: u8,
}

pub struct Msg {
    pub id: u64,
    pub generation: u64,
    pub outcome: Outcome,
}

pub enum Outcome {
    Ready {
        w: u32,
        h: u32,
        src_w: u32,
        src_h: u32,
        /// 0 = still image, 1 = video.
        kind: u8,
        /// Video duration in milliseconds, 0 for stills.
        duration_ms: u32,
        /// Container/built-in decoder codec name when the decoder reports it.
        codec: String,
        px: Arc<Vec<u32>>,
        path: DecodePath,
        from_cache: bool,
        probe_us: f64,
        decode_ms: f64,
        total_ms: f64,
        src_bytes: u64,
    },
    /// Transient: retry after this long.
    Retry {
        reason: String,
        after: Duration,
        attempts_hint: u8,
    },
}

#[derive(Default)]
pub struct Stats {
    pub submitted: AtomicU64,
    pub refused_queue: AtomicU64,
    pub dropped_stale: AtomicU64,
    pub dropped_unwanted: AtomicU64,
    pub dedup: AtomicU64,
    pub cache_hits: AtomicU64,
    pub decoded: AtomicU64,
    pub from_exif: AtomicU64,
    pub jpeg_scaled: AtomicU64,
    pub full: AtomicU64,
    pub failed: AtomicU64,
    pub bytes_read: AtomicU64,
    pub decode_us: AtomicU64,
    pub mem_wait_us: AtomicU64,
    pub queue_len: AtomicU64,
}

#[derive(Clone, Copy, Default)]
pub struct StatsSnapshot {
    pub submitted: u64,
    pub refused_queue: u64,
    pub dropped_stale: u64,
    pub dropped_unwanted: u64,
    pub dedup: u64,
    pub cache_hits: u64,
    pub decoded: u64,
    pub from_exif: u64,
    pub jpeg_scaled: u64,
    pub full: u64,
    pub failed: u64,
    pub bytes_read: u64,
    pub decode_us: u64,
    pub mem_wait_us: u64,
    pub queue_len: u64,
}

pub struct MemoryBudget {
    used: Mutex<u64>,
    cv: Condvar,
    max: u64,
    waited_us: AtomicU64,
}

impl MemoryBudget {
    fn new(max: u64) -> Self {
        Self {
            used: Mutex::new(0),
            cv: Condvar::new(),
            max,
            waited_us: AtomicU64::new(0),
        }
    }

    /// Block until `n` bytes are available. Worker threads only.
    fn reserve(&self, n: u64) -> Permit<'_> {
        let n = n.min(self.max);
        let t0 = Instant::now();
        let mut used = self.used.lock().unwrap();
        while *used + n > self.max {
            let (g, _) = self
                .cv
                .wait_timeout(used, Duration::from_millis(50))
                .unwrap();
            used = g;
        }
        *used += n;
        let waited = t0.elapsed().as_micros() as u64;
        if waited > 200 {
            self.waited_us.fetch_add(waited, Ordering::Relaxed);
        }
        Permit {
            budget: self,
            n,
            armed: true,
        }
    }
}

pub struct Permit<'a> {
    budget: &'a MemoryBudget,
    n: u64,
    armed: bool,
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        if self.armed {
            let mut used = self.budget.used.lock().unwrap();
            *used = used.saturating_sub(self.n);
            drop(used);
            self.budget.cv.notify_all();
        }
    }
}

type InFlightKey = (u64, u32, u32, u8);
type InFlight = Arc<Mutex<HashSet<InFlightKey>>>;

pub struct Engine {
    tx: Option<Sender<Request>>,
    pub cache: Option<Arc<DiskCache>>,
    generation: Arc<AtomicU64>,
    wanted: Arc<Mutex<HashSet<u64>>>,
    inflight: InFlight,
    pub stats: Arc<Stats>,
    limits: Limits,
    /// Kept alive for the lifetime of the engine; workers hold their own handle.
    #[allow(dead_code)]
    mem: Arc<MemoryBudget>,
}

impl Engine {
    pub fn new(limits: Limits, cache: Option<Arc<DiskCache>>) -> (Self, Receiver<Msg>) {
        let (tx, rx) = mpsc::channel::<Request>();
        let rx = Arc::new(Mutex::new(rx));
        let (out_tx, out_rx) = mpsc::channel::<Msg>();
        let generation = Arc::new(AtomicU64::new(1));
        let wanted = Arc::new(Mutex::new(HashSet::new()));
        let inflight = Arc::new(Mutex::new(HashSet::new()));
        let stats = Arc::new(Stats::default());
        let mem = Arc::new(MemoryBudget::new(limits.mem_max));

        for i in 0..limits.workers {
            let rx = rx.clone();
            let out = out_tx.clone();
            let generation = generation.clone();
            let wanted = wanted.clone();
            let inflight = inflight.clone();
            let stats = stats.clone();
            let mem = mem.clone();
            let cache = cache.clone();
            let lim = limits;
            std::thread::Builder::new()
                .name(format!("ms-content-{i}"))
                .spawn(move || {
                    worker(
                        rx, out, generation, wanted, inflight, stats, mem, cache, lim,
                    )
                })
                .expect("spawn content worker");
        }
        drop(out_tx);

        (
            Self {
                tx: Some(tx),
                cache,
                generation,
                wanted,
                inflight,
                stats,
                limits,
                mem,
            },
            out_rx,
        )
    }

    /// Start a new epoch. Requests from earlier epochs are abandoned before they
    /// touch the filesystem. The "wanted" set is intentionally *not* cleared: it is
    /// replaced by `set_wanted` on every scheduling tick, and clearing it here would
    /// make the ordering of `bump_generation`/`set_wanted` a trap.
    pub fn bump_generation(&self) -> u64 {
        let g = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut f) = self.inflight.lock() {
            f.clear();
        }
        g
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Replace the set of identifiers currently worth computing.
    pub fn set_wanted(&self, ids: impl IntoIterator<Item = u64>) {
        if let Ok(mut w) = self.wanted.lock() {
            w.clear();
            w.extend(ids);
        }
    }

    /// Returns false when the bounded queue is full; the caller retries next tick.
    pub fn submit(&self, r: Request) -> bool {
        if self.stats.queue_len.load(Ordering::Relaxed) as usize >= self.limits.queue_max {
            self.stats.refused_queue.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        let dk = (crate::cache::hash_path(&r.path), r.tw, r.th, r.frame_pct);
        {
            let mut f = match self.inflight.lock() {
                Ok(f) => f,
                Err(_) => return false,
            };
            if !f.insert(dk) {
                self.stats.dedup.fetch_add(1, Ordering::Relaxed);
                return true; // already in flight: nothing to do, not a failure
            }
        }
        self.stats.queue_len.fetch_add(1, Ordering::Relaxed);
        self.stats.submitted.fetch_add(1, Ordering::Relaxed);
        let tx = self.tx.as_ref().expect("engine used after shutdown");
        match tx.send(r) {
            Ok(()) => true,
            Err(_) => {
                self.stats.queue_len.fetch_sub(1, Ordering::Relaxed);
                false
            }
        }
    }

    pub fn queue_len(&self) -> usize {
        self.stats.queue_len.load(Ordering::Relaxed) as usize
    }

    pub fn snapshot(&self) -> StatsSnapshot {
        let g = |a: &AtomicU64| a.load(Ordering::Relaxed);
        StatsSnapshot {
            submitted: g(&self.stats.submitted),
            refused_queue: g(&self.stats.refused_queue),
            dropped_stale: g(&self.stats.dropped_stale),
            dropped_unwanted: g(&self.stats.dropped_unwanted),
            dedup: g(&self.stats.dedup),
            cache_hits: g(&self.stats.cache_hits),
            decoded: g(&self.stats.decoded),
            from_exif: g(&self.stats.from_exif),
            jpeg_scaled: g(&self.stats.jpeg_scaled),
            full: g(&self.stats.full),
            failed: g(&self.stats.failed),
            bytes_read: g(&self.stats.bytes_read),
            decode_us: g(&self.stats.decode_us),
            mem_wait_us: g(&self.stats.mem_wait_us),
            queue_len: g(&self.stats.queue_len),
        }
    }

    pub fn shutdown(&mut self) {
        self.tx = None;
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.tx = None;
    }
}

/// Run an untrusted decoder entry point and turn a panic into a bounded error.
/// The release profile deliberately uses unwind for exactly this boundary.
fn contained<T>(f: impl FnOnce() -> T) -> std::result::Result<T, String> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => Ok(v),
        Err(_) => Err("contained decoder panic on malformed input".into()),
    }
}

#[allow(clippy::too_many_arguments)]
fn worker(
    rx: Arc<Mutex<Receiver<Request>>>,
    out: Sender<Msg>,
    generation: Arc<AtomicU64>,
    wanted: Arc<Mutex<HashSet<u64>>>,
    inflight: InFlight,
    stats: Arc<Stats>,
    mem: Arc<MemoryBudget>,
    cache: Option<Arc<DiskCache>>,
    lim: Limits,
) {
    loop {
        let req = match rx.lock().ok().and_then(|r| r.recv().ok()) {
            Some(r) => r,
            None => return,
        };
        stats.queue_len.fetch_sub(1, Ordering::Relaxed);
        let dk = (
            crate::cache::hash_path(&req.path),
            req.tw,
            req.th,
            req.frame_pct,
        );
        let clear = || {
            if let Ok(mut f) = inflight.lock() {
                f.remove(&dk);
            }
        };

        // Abandon obsolete work before any filesystem access.
        if req.generation != generation.load(Ordering::SeqCst) {
            stats.dropped_stale.fetch_add(1, Ordering::Relaxed);
            clear();
            continue;
        }
        let still_wanted = wanted.lock().map(|w| w.contains(&req.id)).unwrap_or(true);
        if !still_wanted {
            stats.dropped_unwanted.fetch_add(1, Ordering::Relaxed);
            clear();
            continue;
        }

        let t0 = Instant::now();
        let key = Key::new(
            &req.path,
            req.src_size,
            req.src_mtime,
            req.tw,
            req.th,
            req.frame_pct,
        );

        // Cache first: a warm hit is ~0.2 ms and must not be re-decoded.
        if let Some(c) = &cache {
            let t = Instant::now();
            if let Some((px, cw, ch, kk, dd, sw, sh)) = c.get(&key) {
                stats.cache_hits.fetch_add(1, Ordering::Relaxed);
                let (w, h) = (cw, ch);
                let _ = out.send(Msg {
                    id: req.id,
                    generation: req.generation,
                    outcome: Outcome::Ready {
                        w,
                        h,
                        src_w: sw,
                        src_h: sh,
                        kind: kk,
                        duration_ms: dd,
                        codec: String::new(),
                        px: Arc::new(px),
                        path: DecodePath::Cache,
                        from_cache: true,
                        probe_us: t.elapsed().as_secs_f64() * 1e6,
                        decode_ms: 0.0,
                        total_ms: t0.elapsed().as_secs_f64() * 1e3,
                        src_bytes: 0,
                    },
                });
                clear();
                continue;
            }
        }

        // Video containers take a different path entirely: one representative
        // frame from the pure-Rust media engine, with the duration for the overlay.
        if let Some(_container) = crate::video::is_video(&req.path) {
            // Video memory is dominated by container sample-table materialisation,
            // which scales with duration (and therefore with file size): a
            // 319-minute file peaks at ~280 MiB, a 279-minute one at ~167 MiB,
            // while a 1.1 GiB file peaks at ~30 MiB. Reserving from the source
            // size lets the existing budget bound total concurrency instead of
            // letting three large files decode at once.
            let est = (req.src_size / 8).clamp(24 << 20, 300 << 20);
            let _permit = mem.reserve(est);
            let td = Instant::now();
            let res = contained(|| {
                crate::video::decode(&req.path, req.tw, req.th, req.frame_pct.clamp(1, 99) as u32)
            })
            .and_then(|r| r);
            let decode_ms = td.elapsed().as_secs_f64() * 1e3;
            stats
                .decode_us
                .fetch_add((decode_ms * 1000.0) as u64, Ordering::Relaxed);
            match res {
                Ok(v) => {
                    let dur = contained(|| crate::video::duration_hint(&req.path))
                        .ok()
                        .flatten()
                        .unwrap_or(0);
                    stats.decoded.fetch_add(1, Ordering::Relaxed);
                    stats.full.fetch_add(1, Ordering::Relaxed);
                    if let Some(c) = &cache {
                        c.put(
                            &key,
                            v.width,
                            v.height,
                            &v.px,
                            1,
                            dur,
                            v.src_width,
                            v.src_height,
                        );
                    }
                    let _ = out.send(Msg {
                        id: req.id,
                        generation: req.generation,
                        outcome: Outcome::Ready {
                            w: v.width,
                            h: v.height,
                            src_w: v.src_width,
                            src_h: v.src_height,
                            kind: 1,
                            duration_ms: dur,
                            codec: v.codec,
                            px: Arc::new(v.px),
                            path: DecodePath::Full,
                            from_cache: false,
                            probe_us: 0.0,
                            decode_ms,
                            total_ms: t0.elapsed().as_secs_f64() * 1e3,
                            src_bytes: 0,
                        },
                    });
                }
                Err(e) => {
                    stats.failed.fetch_add(1, Ordering::Relaxed);
                    let _ = out.send(Msg {
                        id: req.id,
                        generation: req.generation,
                        outcome: Outcome::Retry {
                            reason: e,
                            after: Duration::from_secs(45),
                            attempts_hint: 1,
                        },
                    });
                }
            }
            clear();
            continue;
        }

        // Probe (bounded head read) then reserve memory against the estimate.
        let probe_result = contained(|| probe::probe_path(&req.path))
            .and_then(|r| r.map_err(|e| format!("probe: {e}")));
        let probe = match probe_result {
            Ok(p) => p,
            Err(e) => {
                stats.failed.fetch_add(1, Ordering::Relaxed);
                let _ = out.send(Msg {
                    id: req.id,
                    generation: req.generation,
                    outcome: Outcome::Retry {
                        reason: e,
                        after: Duration::from_millis(1500),
                        attempts_hint: 1,
                    },
                });
                clear();
                continue;
            }
        };
        if !probe.format.is_supported() {
            stats.failed.fetch_add(1, Ordering::Relaxed);
            let _ = out.send(Msg {
                id: req.id,
                generation: req.generation,
                outcome: Outcome::Retry {
                    reason: "unsupported format".into(),
                    // Long, but finite: a format we do not know today may appear
                    // after the file is replaced.
                    after: Duration::from_secs(60),
                    attempts_hint: 1,
                },
            });
            clear();
            continue;
        }
        if (probe.width as u64) * (probe.height as u64) > lim.source_max_pixels {
            stats.failed.fetch_add(1, Ordering::Relaxed);
            let _ = out.send(Msg {
                id: req.id,
                generation: req.generation,
                outcome: Outcome::Retry {
                    reason: "image too large".into(),
                    after: Duration::from_secs(30),
                    attempts_hint: 1,
                },
            });
            clear();
            continue;
        }

        let est = estimate_bytes(&probe, req.tw, req.th);
        let _permit = mem.reserve(est);

        let td = Instant::now();
        let res = contained(|| decode::decode(&req.path, &probe, req.tw, req.th, req.quality))
            .and_then(|r| r.map_err(|e| e.to_string()));
        let decode_ms = td.elapsed().as_secs_f64() * 1e3;
        stats
            .decode_us
            .fetch_add((decode_ms * 1000.0) as u64, Ordering::Relaxed);

        match res {
            Ok(d) => {
                stats.decoded.fetch_add(1, Ordering::Relaxed);
                stats.bytes_read.fetch_add(d.src_bytes, Ordering::Relaxed);
                match d.path {
                    DecodePath::ExifThumb => stats.from_exif.fetch_add(1, Ordering::Relaxed),
                    DecodePath::JpegScaled => stats.jpeg_scaled.fetch_add(1, Ordering::Relaxed),
                    DecodePath::Full => stats.full.fetch_add(1, Ordering::Relaxed),
                    DecodePath::Cache => 0,
                };
                if let Some(c) = &cache {
                    c.put(&key, d.w, d.h, &d.px, 0, 0, probe.width, probe.height);
                }
                let _ = out.send(Msg {
                    id: req.id,
                    generation: req.generation,
                    outcome: Outcome::Ready {
                        w: d.w,
                        h: d.h,
                        src_w: probe.width,
                        src_h: probe.height,
                        kind: 0,
                        duration_ms: 0,
                        codec: String::new(),
                        px: Arc::new(d.px),
                        path: d.path,
                        from_cache: false,
                        probe_us: 0.0,
                        decode_ms,
                        total_ms: t0.elapsed().as_secs_f64() * 1e3,
                        src_bytes: d.src_bytes,
                    },
                });
            }
            Err(e) => {
                stats.failed.fetch_add(1, Ordering::Relaxed);
                let after = if e.contains("unsupported") {
                    Duration::from_secs(60)
                } else if e.contains("too large") {
                    Duration::from_secs(30)
                } else {
                    Duration::from_millis(2000)
                };
                let _ = out.send(Msg {
                    id: req.id,
                    generation: req.generation,
                    outcome: Outcome::Retry {
                        reason: e,
                        after,
                        attempts_hint: 1,
                    },
                });
            }
        }
        clear();
    }
}

/// Conservative peak-allocation estimate for one request, used to keep the total
/// decoder footprint bounded regardless of what arrives.
fn estimate_bytes(p: &Probe, tw: u32, th: u32) -> u64 {
    if p.exif_thumb.is_some() {
        // A DECODE of the embedded thumb is a few hundred KiB; allow 8 MiB.
        return 8 << 20;
    }
    let px = (p.width as u64) * (p.height as u64);
    if p.format == probe::Format::Jpeg {
        // jpeg-decoder picks the smallest scale >= the request, so the decoded
        // buffer is at most (w/2)*(h/2)*3 for a thumbnail-sized request.
        let s = ((p.width.max(1) as u64).div_ceil(tw.max(1) as u64))
            .min((p.height.max(1) as u64).div_ceil(th.max(1) as u64))
            .next_power_of_two()
            .clamp(1, 8);
        return (px / (s * s)).saturating_mul(3).max(1 << 20);
    }
    px.saturating_mul(4).min(decode::MAX_DECODE_BYTES)
}

/// Convenience for callers that only have a path: probe once and return the
/// dimensions, used by the UI to reserve a cell before the image arrives.
pub fn quick_probe(path: &std::path::Path) -> Option<Probe> {
    probe::probe_path(path).ok()
}
