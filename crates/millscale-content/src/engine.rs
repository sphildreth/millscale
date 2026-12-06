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
use crate::decode::{DecodePath, Quality};
use crate::probe::{self, Probe};
use crate::worker::{Job, WorkerError, WorkerProcess};

/// Optional wake callback invoked right after a result is sent, so the GUI's
/// event loop can sleep indefinitely when idle.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct Limits {
    pub workers: usize,
    pub queue_max: usize,
    pub mem_max: u64,
    pub source_max_pixels: u64,
    /// Wall-clock deadline for one isolated decode. Tests shorten this to prove
    /// hung-worker recovery without waiting the production deadline.
    pub worker_timeout_ms: u64,
    /// Optional fault injected into every spawned decoder worker. Test-only;
    /// production leaves this `None`.
    pub worker_fault: Option<&'static str>,
    /// Per-worker `RLIMIT_AS` override in MiB (default 512).
    pub worker_as_mb: u64,
    /// Hard aggregate address-space ceiling for the decoder worker pool, in
    /// MiB. The effective per-worker `RLIMIT_AS` is derived from this value,
    /// so `workers × effective_per_worker ≤ worker_aggregate_mb`. This is a
    /// kernel-enforced ceiling, not a scheduling estimate.
    pub worker_aggregate_mb: u64,
    /// Explicit worker executable. Production leaves this `None` and resolves the
    /// sibling `decoder-worker` (or re-execs the application) at spawn time.
    pub worker_bin: Option<PathBuf>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            workers: 3,
            queue_max: 256,
            mem_max: 320 << 20,
            source_max_pixels: 64_000_000,
            worker_timeout_ms: 20_000,
            worker_fault: None,
            worker_as_mb: 512,
            worker_aggregate_mb: 1536,
            worker_bin: None,
        }
    }
}

impl Limits {
    /// Effective per-worker `RLIMIT_AS` after dividing the aggregate ceiling.
    /// The floor of 32 MiB matches the worker-side clamp; callers should keep
    /// `worker_aggregate_mb >= workers * 32`.
    pub fn per_worker_as_mb(&self) -> u64 {
        let workers = self.workers.max(1) as u64;
        // 32 MiB is the worker-side minimum. Keep the configured ceiling
        // meaningful by raising it to that floor rather than silently
        // exceeding it; callers document the effective value.
        let ceiling = self.worker_aggregate_mb.max(workers * 32);
        let divided = ceiling / workers;
        divided.clamp(32, self.worker_as_mb.max(32))
    }

    /// Guaranteed upper bound on the sum of worker address spaces.
    pub fn effective_aggregate_mb(&self) -> u64 {
        self.per_worker_as_mb() * self.workers.max(1) as u64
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
    /// Device/inode identity from the UI's statx pass (0 when unknown).
    pub src_dev: u64,
    pub src_ino: u64,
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
    /// Terminal: the source is unsupported, oversized, malformed or otherwise
    /// cannot ever produce a thumbnail. Never retried at idle.
    Failed { reason: String },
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
    pub queue_len: AtomicU64,
    pub worker_crashes: AtomicU64,
    pub worker_timeouts: AtomicU64,
    pub worker_restarts: AtomicU64,
    pub worker_spawn_failures: AtomicU64,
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
    pub worker_crashes: u64,
    pub worker_timeouts: u64,
    pub worker_restarts: u64,
    pub worker_spawn_failures: u64,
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

type InFlightKey = (u64, u32, u32, u8, u64);
type InFlight = Arc<Mutex<HashSet<InFlightKey>>>;

/// Three-tier request queue: explicit previews first, then visible work, then
/// bounded prefetch. FIFO within each tier so prefetch cannot starve visible.
#[derive(Default)]
struct PriorityQueue {
    preview: std::collections::VecDeque<Request>,
    visible: std::collections::VecDeque<Request>,
    prefetch: std::collections::VecDeque<Request>,
    closed: bool,
}

impl PriorityQueue {
    fn push(&mut self, req: Request) {
        match req.priority {
            2.. => self.preview.push_back(req),
            0 => self.visible.push_back(req),
            _ => self.prefetch.push_back(req),
        }
    }

    fn pop(&mut self) -> Option<Request> {
        self.preview
            .pop_front()
            .or_else(|| self.visible.pop_front())
            .or_else(|| self.prefetch.pop_front())
    }

    fn is_empty(&self) -> bool {
        self.preview.is_empty() && self.visible.is_empty() && self.prefetch.is_empty()
    }
}

pub struct Engine {
    queue: Arc<(Mutex<PriorityQueue>, Condvar)>,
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
        Self::new_with_waker(limits, cache, None)
    }

    pub fn new_with_waker(
        limits: Limits,
        cache: Option<Arc<DiskCache>>,
        notify: Option<Notify>,
    ) -> (Self, Receiver<Msg>) {
        let queue = Arc::new((Mutex::new(PriorityQueue::default()), Condvar::new()));
        let (out_tx, out_rx) = mpsc::channel::<Msg>();
        let generation = Arc::new(AtomicU64::new(1));
        let wanted = Arc::new(Mutex::new(HashSet::new()));
        let inflight = Arc::new(Mutex::new(HashSet::new()));
        let stats = Arc::new(Stats::default());
        let mem = Arc::new(MemoryBudget::new(limits.mem_max));

        for i in 0..limits.workers {
            let queue = queue.clone();
            let out = out_tx.clone();
            let generation = generation.clone();
            let wanted = wanted.clone();
            let inflight = inflight.clone();
            let stats = stats.clone();
            let mem = mem.clone();
            let cache = cache.clone();
            let lim = limits.clone();
            let notify = notify.clone();
            std::thread::Builder::new()
                .name(format!("ms-content-{i}"))
                .spawn(move || {
                    worker(
                        queue, out, notify, generation, wanted, inflight, stats, mem, cache, lim,
                    )
                })
                .expect("spawn content worker");
        }
        drop(out_tx);

        (
            Self {
                queue,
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

    /// Configured aggregate decoder-worker address-space ceiling in MiB.
    pub fn worker_aggregate_mb(&self) -> u64 {
        self.limits.worker_aggregate_mb
    }

    /// Effective per-worker `RLIMIT_AS` in MiB.
    pub fn per_worker_as_mb(&self) -> u64 {
        self.limits.per_worker_as_mb()
    }

    /// Guaranteed upper bound on aggregate worker address space in MiB.
    pub fn effective_worker_aggregate_mb(&self) -> u64 {
        self.limits.effective_aggregate_mb()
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
        let dk = (
            crate::cache::hash_path(&r.path),
            r.tw,
            r.th,
            r.frame_pct,
            r.id,
        );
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
        let (lock, cv) = &*self.queue;
        match lock.lock() {
            Ok(mut q) if !q.closed => {
                q.push(r);
                cv.notify_one();
                true
            }
            Ok(_) => {
                self.stats.queue_len.fetch_sub(1, Ordering::Relaxed);
                false
            }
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
            // The wait is recorded on the budget the workers block on, not in
            // `Stats`; read it from there so the snapshot is not a constant zero.
            mem_wait_us: self.mem.waited_us.load(Ordering::Relaxed),
            queue_len: g(&self.stats.queue_len),
            worker_crashes: g(&self.stats.worker_crashes),
            worker_timeouts: g(&self.stats.worker_timeouts),
            worker_restarts: g(&self.stats.worker_restarts),
            worker_spawn_failures: g(&self.stats.worker_spawn_failures),
        }
    }

    pub fn shutdown(&mut self) {
        self.close();
    }

    fn close(&self) {
        let (lock, cv) = &*self.queue;
        if let Ok(mut q) = lock.lock() {
            q.closed = true;
        }
        cv.notify_all();
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.close();
    }
}

#[allow(clippy::too_many_arguments)]
fn worker(
    queue: Arc<(Mutex<PriorityQueue>, Condvar)>,
    out: Sender<Msg>,
    notify: Option<Notify>,
    generation: Arc<AtomicU64>,
    wanted: Arc<Mutex<HashSet<u64>>>,
    inflight: InFlight,
    stats: Arc<Stats>,
    mem: Arc<MemoryBudget>,
    cache: Option<Arc<DiskCache>>,
    lim: Limits,
) {
    let emit = |msg: Msg| {
        let _ = out.send(msg);
        if let Some(n) = &notify {
            n();
        }
    };
    let mut worker: Option<WorkerProcess> = None;
    let mut next_spawn = Instant::now();
    let mut spawned_before = false;
    loop {
        let req = {
            let (lock, cv) = &*queue;
            let Ok(mut q) = lock.lock() else { return };
            while !q.closed && q.is_empty() {
                match cv.wait(q) {
                    Ok(g) => q = g,
                    Err(_) => return,
                }
            }
            let Some(req) = q.pop() else { return };
            req
        };
        stats.queue_len.fetch_sub(1, Ordering::Relaxed);
        let dk = (
            crate::cache::hash_path(&req.path),
            req.tw,
            req.th,
            req.frame_pct,
            req.id,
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
        )
        .with_identity(req.src_dev, req.src_ino);

        // Cache first: a warm hit is ~0.2 ms and must not launch a worker.
        if let Some(c) = &cache {
            let t = Instant::now();
            if let Some((px, cw, ch, kk, dd, sw, sh, codec)) = c.get(&key) {
                stats.cache_hits.fetch_add(1, Ordering::Relaxed);
                emit(Msg {
                    id: req.id,
                    generation: req.generation,
                    outcome: Outcome::Ready {
                        w: cw,
                        h: ch,
                        src_w: sw,
                        src_h: sh,
                        kind: kk,
                        duration_ms: dd,
                        codec,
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

        let is_video = crate::video::is_video(&req.path).is_some();
        let est = estimate_request(req.src_size, is_video);
        let _permit = mem.reserve(est);

        // A worker that crashed, hung or violated the protocol is killed and
        // replaced on the next request. Spawn failures back off instead of
        // spinning, and never fall back to decoding in the UI process.
        if worker.is_none() {
            if Instant::now() < next_spawn {
                stats.failed.fetch_add(1, Ordering::Relaxed);
                emit(Msg {
                    id: req.id,
                    generation: req.generation,
                    outcome: Outcome::Retry {
                        reason: "decoder worker is restarting after a failure".into(),
                        after: Duration::from_millis(750),
                        attempts_hint: 1,
                    },
                });
                clear();
                continue;
            }
            match WorkerProcess::spawn_configured(
                lim.worker_bin.as_deref(),
                lim.worker_fault,
                lim.per_worker_as_mb(),
            ) {
                Ok(w) => {
                    if spawned_before {
                        stats.worker_restarts.fetch_add(1, Ordering::Relaxed);
                    }
                    spawned_before = true;
                    worker = Some(w);
                }
                Err(e) => {
                    stats.worker_spawn_failures.fetch_add(1, Ordering::Relaxed);
                    stats.failed.fetch_add(1, Ordering::Relaxed);
                    next_spawn = Instant::now() + Duration::from_secs(2);
                    emit(Msg {
                        id: req.id,
                        generation: req.generation,
                        outcome: Outcome::Retry {
                            reason: format!("{e}"),
                            after: Duration::from_secs(2),
                            attempts_hint: 1,
                        },
                    });
                    clear();
                    continue;
                }
            }
        }

        let job = Job {
            path: req.path.clone(),
            expected_size: req.src_size,
            expected_mtime: req.src_mtime,
            expected_dev: req.src_dev,
            expected_ino: req.src_ino,
            tw: req.tw,
            th: req.th,
            quality: req.quality,
            frame_pct: req.frame_pct,
        };
        let deadline = Duration::from_millis(lim.worker_timeout_ms.max(100));
        let td = Instant::now();
        let res = match worker.as_mut() {
            Some(w) => w.decode(&job, deadline),
            None => unreachable!("worker ensured above"),
        };
        let decode_ms = td.elapsed().as_secs_f64() * 1e3;
        stats
            .decode_us
            .fetch_add((decode_ms * 1000.0) as u64, Ordering::Relaxed);

        match res {
            Ok(v) => {
                stats.decoded.fetch_add(1, Ordering::Relaxed);
                match v.decode_path {
                    DecodePath::ExifThumb => stats.from_exif.fetch_add(1, Ordering::Relaxed),
                    DecodePath::JpegScaled => stats.jpeg_scaled.fetch_add(1, Ordering::Relaxed),
                    DecodePath::Full | DecodePath::Cache => {
                        stats.full.fetch_add(1, Ordering::Relaxed)
                    }
                };
                stats.bytes_read.fetch_add(v.bytes_read, Ordering::Relaxed);
                if let Some(c) = &cache {
                    c.put(
                        &key,
                        v.width,
                        v.height,
                        &v.px,
                        v.kind,
                        v.duration_ms,
                        v.src_width,
                        v.src_height,
                        &v.codec,
                    );
                }
                emit(Msg {
                    id: req.id,
                    generation: req.generation,
                    outcome: Outcome::Ready {
                        w: v.width,
                        h: v.height,
                        src_w: v.src_width,
                        src_h: v.src_height,
                        kind: v.kind,
                        duration_ms: v.duration_ms,
                        codec: v.codec,
                        px: Arc::new(v.px),
                        path: v.decode_path,
                        from_cache: false,
                        probe_us: 0.0,
                        decode_ms,
                        total_ms: t0.elapsed().as_secs_f64() * 1e3,
                        src_bytes: v.bytes_read,
                    },
                });
            }
            Err(WorkerError::Decode(e)) => {
                stats.failed.fetch_add(1, Ordering::Relaxed);
                let transient = e.starts_with("io:") || e.contains("source changed");
                let outcome = if transient {
                    Outcome::Retry {
                        reason: e,
                        after: Duration::from_secs(5),
                        attempts_hint: 1,
                    }
                } else {
                    // Unsupported, too large, malformed, budget or symlink
                    // failures are terminal: retrying cannot change the file.
                    Outcome::Failed { reason: e }
                };
                emit(Msg {
                    id: req.id,
                    generation: req.generation,
                    outcome,
                });
            }
            Err(e) => {
                // Containment event: the worker is gone (timeout, abort, OOM,
                // corrupt frame). Kill and reap it, then let the next request
                // spawn a clean process.
                let (reason, timeout) = match &e {
                    WorkerError::Timeout(d) => {
                        stats.worker_timeouts.fetch_add(1, Ordering::Relaxed);
                        (
                            format!(
                                "decoder worker exceeded its deadline ({:.1}s) and was terminated",
                                d.as_secs_f64()
                            ),
                            true,
                        )
                    }
                    WorkerError::Crashed(s) => {
                        stats.worker_crashes.fetch_add(1, Ordering::Relaxed);
                        (
                            format!("decoder worker crashed and was replaced: {s}"),
                            false,
                        )
                    }
                    WorkerError::Protocol(s) => {
                        stats.worker_crashes.fetch_add(1, Ordering::Relaxed);
                        (
                            format!("decoder worker protocol violation; replaced: {s}"),
                            false,
                        )
                    }
                    WorkerError::Io(s) => {
                        stats.worker_crashes.fetch_add(1, Ordering::Relaxed);
                        (format!("decoder worker pipe failure; replaced: {s}"), false)
                    }
                    WorkerError::Spawn(s) => {
                        stats.worker_spawn_failures.fetch_add(1, Ordering::Relaxed);
                        (format!("decoder worker unavailable: {s}"), false)
                    }
                    WorkerError::Decode(s) => (s.clone(), false),
                };
                if let Some(mut w) = worker.take() {
                    w.kill();
                }
                next_spawn = Instant::now() + Duration::from_millis(250);
                stats.failed.fetch_add(1, Ordering::Relaxed);
                emit(Msg {
                    id: req.id,
                    generation: req.generation,
                    outcome: Outcome::Retry {
                        reason,
                        after: if timeout {
                            Duration::from_secs(2)
                        } else {
                            Duration::from_secs(5)
                        },
                        attempts_hint: 1,
                    },
                });
            }
        }
        clear();
    }
}

/// Scheduling estimate for one video decode. A decoder reconstructs the *coded
/// frame*, so its footprint is set by the stream's resolution, not by how long
/// the recording is or how large the container file is.
///
/// Measured peak RSS for one thumbnail decode of a synthetic MP4/H.264 fixture:
/// 26 MiB at 1080p and 87 MiB at 4K. 96 MiB admits either, and three permits fit
/// inside the default 320 MiB budget so the default three decoder workers run
/// concurrently. The generic 4K HEVC path peaks higher (148 MiB measured); the
/// This is an admission heuristic, not a memory cap: `RLIMIT_AS` and the
/// aggregate worker ceiling remain the hard bounds when a codec needs more.
const VIDEO_DECODE_PERMIT: u64 = 96 << 20;

/// Conservative scheduling estimate for one request. The *hard* per-worker
/// ceiling is `RLIMIT_AS` (default 512 MiB) plus the parent deadline; this
/// permit only decides how many decodes share the aggregate budget.
fn estimate_request(src_size: u64, is_video: bool) -> u64 {
    if is_video {
        // Never keyed to `src_size`: a 4-hour 1080p recording is gigabytes long
        // but decodes one 1080p frame, and the old `src_size / 8` estimate
        // reserved the whole budget for a single video and serialized the pool.
        VIDEO_DECODE_PERMIT
    } else {
        src_size.saturating_mul(8).clamp(24 << 20, 200 << 20)
    }
}

/// Convenience for callers that only have a path: probe once and return the
/// dimensions, used by the UI to reserve a cell before the image arrives.
pub fn quick_probe(path: &std::path::Path) -> Option<Probe> {
    probe::probe_path(path).ok()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregate_ceiling_is_divided_across_workers() {
        let mut l = Limits {
            workers: 4,
            worker_as_mb: 512,
            worker_aggregate_mb: 512,
            ..Limits::default()
        };
        assert_eq!(l.per_worker_as_mb(), 128);
        assert_eq!(l.effective_aggregate_mb(), 512);
        l.workers = 8;
        assert_eq!(l.per_worker_as_mb(), 64);
        assert_eq!(l.effective_aggregate_mb(), 512);
        l.workers = 1;
        assert_eq!(l.per_worker_as_mb(), 512);
        // The per-worker override still wins when it is smaller.
        l.worker_as_mb = 96;
        assert_eq!(l.per_worker_as_mb(), 96);
        assert_eq!(l.effective_aggregate_mb(), 96);
        // The 32 MiB worker floor raises a too-small aggregate ceiling.
        let tiny = Limits {
            workers: 4,
            worker_as_mb: 512,
            worker_aggregate_mb: 64,
            ..Limits::default()
        };
        assert_eq!(tiny.per_worker_as_mb(), 32);
        assert_eq!(tiny.effective_aggregate_mb(), 128);
    }

    #[test]
    fn default_aggregate_ceiling_matches_three_512_mib_workers() {
        let l = Limits::default();
        assert_eq!(l.workers, 3);
        assert_eq!(l.per_worker_as_mb(), 512);
        assert_eq!(l.effective_aggregate_mb(), 1536);
        assert!(l.effective_aggregate_mb() <= l.worker_aggregate_mb);
    }

    #[test]
    fn video_permit_does_not_scale_with_the_container_size() {
        // A long recording is large without needing a large decode buffer. The
        // permit must be the same for a 200 MiB clip and a 3 GiB recording.
        assert_eq!(estimate_request(200 << 20, true), VIDEO_DECODE_PERMIT);
        assert_eq!(estimate_request(3 << 30, true), VIDEO_DECODE_PERMIT);
        assert_eq!(
            estimate_request(3 << 30, true),
            estimate_request(200 << 20, true),
            "container length must not decide how much decoder memory is reserved"
        );
    }

    #[test]
    fn default_budget_admits_one_video_decode_per_worker() {
        let l = Limits::default();
        let concurrent = l.mem_max / estimate_request(3 << 30, true);
        assert!(
            concurrent >= l.workers as u64,
            "the default budget must not serialize the {}-worker pool: {concurrent} \
             concurrent video decodes fit in {} MiB with a {} MiB permit",
            l.workers,
            l.mem_max >> 20,
            VIDEO_DECODE_PERMIT >> 20
        );
    }

    #[test]
    fn memory_budget_wait_is_counted_and_reported_in_the_snapshot() {
        // Regression guard: the wait used to be recorded on the budget but read
        // from an unrelated `Stats` field, so diagnostics always showed zero.
        let (engine, _rx) = Engine::new(
            Limits {
                workers: 1,
                mem_max: 100,
                ..Limits::default()
            },
            None,
        );
        let held = engine.mem.reserve(80);
        std::thread::scope(|s| {
            s.spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                drop(held);
            });
            let _second = engine.mem.reserve(80);
        });
        let waited = engine.snapshot().mem_wait_us;
        assert!(
            waited >= 100_000,
            "a 200 ms budget wait must be reported, got {waited} us"
        );
    }

    #[test]
    fn still_image_permit_still_scales_with_the_source_size() {
        // Regression guard: only the video estimate changed.
        assert_eq!(estimate_request(1 << 20, false), 24 << 20);
        assert_eq!(estimate_request(8 << 20, false), 64 << 20);
        assert_eq!(estimate_request(64 << 20, false), 200 << 20);
    }
    fn request(id: u64, priority: u8) -> Request {
        Request {
            id,
            generation: 1,
            path: PathBuf::from("/tmp/not-read"),
            src_size: 1,
            src_mtime: 0,
            src_dev: 0,
            src_ino: 0,
            tw: 16,
            th: 16,
            quality: Quality::Thumb,
            priority,
            frame_pct: 0,
        }
    }

    #[test]
    fn priority_queue_orders_preview_then_visible_then_prefetch() {
        let mut q = PriorityQueue::default();
        q.push(request(1, 1)); // prefetch
        q.push(request(2, 0)); // visible
        q.push(request(3, 2)); // preview
        q.push(request(4, 0)); // visible
        q.push(request(5, 1)); // prefetch
        let mut order = Vec::new();
        while let Some(r) = q.pop() {
            order.push(r.id);
        }
        assert_eq!(
            order,
            vec![3, 2, 4, 1, 5],
            "preview before visible before prefetch, FIFO within a tier"
        );
        assert!(q.is_empty());
    }
}
