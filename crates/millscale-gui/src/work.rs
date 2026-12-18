//! Bounded background work: directory scans, metadata batches, text previews.
//!
//! Millscale's UI thread never enumerates, stats or reads a file. Requests carry
//! the tab identity and the tab's generation; workers drop stale work before any
//! filesystem access, and the event loop discards results whose generation has
//! moved on. All pools are fixed-size and all channels are bounded by their
//! consumers (the scheduler only submits while a pool is below its limit).

use std::collections::HashMap;
use std::io::Read;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use millscale_index::SortedIndex;
use millscale_io::NameTable;

/// One metadata row: index, size, mtime seconds, mode, uid, gid, stat-ok,
/// device identity and inode identity.
pub type StatRow = (u32, u64, i64, u32, u32, u32, bool, u64, u64);

#[derive(Clone)]
pub struct GifFrame {
    pub px: std::sync::Arc<Vec<crate::gfx::Px>>,
    pub w: u32,
    pub h: u32,
    pub delay_ms: u32,
}

pub struct GifPlayback {
    pub frames: Vec<GifFrame>,
    /// 0 means infinite; otherwise the number of repeats after the first play.
    repeat: u16,
    loops: u16,
    pub idx: usize,
    next_at: std::time::Instant,
}

impl GifPlayback {
    fn new(frames: Vec<GifFrame>, repeat: u16) -> Self {
        Self {
            frames,
            repeat,
            loops: 0,
            idx: 0,
            next_at: std::time::Instant::now(),
        }
    }

    pub fn advance(&mut self, now: std::time::Instant) -> bool {
        if self.frames.is_empty() {
            return false;
        }
        let mut changed = false;
        while now >= self.next_at {
            self.next_at +=
                std::time::Duration::from_millis(self.frames[self.idx].delay_ms.max(20) as u64);
            if self.idx + 1 < self.frames.len() {
                self.idx += 1;
            } else {
                self.idx = 0;
                self.loops = self.loops.saturating_add(1);
                if self.repeat != 0 && self.loops > self.repeat {
                    self.idx = self.frames.len() - 1;
                    self.next_at = now + std::time::Duration::from_secs(86_400);
                    break;
                }
            }
            changed = true;
            if self.frames[self.idx].delay_ms == 0 {
                break;
            }
        }
        changed
    }

    pub fn next_at(&self) -> Option<std::time::Instant> {
        (!self.frames.is_empty()).then_some(self.next_at)
    }
}

pub enum Msg {
    Scanned {
        key: u64,
        generation: u64,
        table: NameTable,
        order: Vec<u32>,
        enum_ms: f64,
        err: Option<String>,
    },
    Meta {
        key: u64,
        generation: u64,
        items: Vec<StatRow>,
        meta_ms: f64,
    },
    Text {
        key: u64,
        generation: u64,
        nonce: u64,
        path: PathBuf,
        result: Result<(String, bool), String>,
    },
    Children {
        key: u64,
        nonce: u64,
        path: PathBuf,
        result: Result<Vec<(String, u8)>, String>,
    },
    Gif {
        key: u64,
        nonce: u64,
        path: PathBuf,
        result: Result<GifPlayback, String>,
    },
    Ancestors {
        key: u64,
        nonce: u64,
        rows: Vec<Vec<(String, u8)>>,
    },
    Bookmarks {
        generation: u64,
        items: Vec<(usize, bool)>,
    },
    BookmarkImport {
        generation: u64,
        result: Result<Vec<crate::config::Bookmark>, String>,
    },
    Terminal {
        result: Result<crate::terminal::Launch, String>,
    },
    /// Coalesced directory-change batches from the scoped inotify watcher.
    /// An `error` with no paths means the watcher could not start; the app
    /// falls back to manual refresh.
    FsEvents {
        paths: Vec<PathBuf>,
        error: Option<String>,
    },
    /// Completion of an explicit custom action (MS-210) run on its own
    /// detached worker.
    Action {
        result: crate::actions::ActionOutcome,
    },
    /// A background worker panicked or could not be started. The pool keeps
    /// its remaining workers; the app reports the failure instead of aborting.
    WorkerFailed { pool: &'static str, detail: String },
    /// A worker has held one request for longer than [`WORKER_STALL`]. The
    /// request is not preemptible (a blocked kernel call cannot be cancelled),
    /// but the UI reports the condition instead of waiting silently forever.
    WorkerStalled { pool: &'static str, seconds: u64 },
    /// Completion of one PolicyKit-authorized file operation.
    Admin {
        id: u64,
        label: String,
        result: Result<Box<crate::admin::Outcome>, String>,
    },
    /// Completion of one bounded removable-device operation.
    Device {
        id: u64,
        op: crate::devices::Op,
        result: Result<crate::devices::Outcome, String>,
    },
    /// Completion of one bounded GVFS connect/disconnect operation.
    Gvfs {
        id: u64,
        op: crate::gvfs::Op,
        result: Result<crate::gvfs::Outcome, String>,
    },
    /// One virtual-location listing (Recent, Computer, Network or Trash)
    /// resolved on the auxiliary pool (ADR-0032).
    VirtualList {
        key: u64,
        generation: u64,
        kind: crate::ipc::VirtualLocation,
        rows: Vec<crate::model::VirtualRow>,
        error: Option<String>,
    },
    /// Resolution or mount of one validated remote location. The result is a
    /// local GVFS/mount directory, never a fabricated path.
    VirtualRemote {
        key: u64,
        generation: u64,
        result: Result<PathBuf, String>,
    },
    /// Rebuilt sidebar sections. Building them reads `/proc/self/mounts` and
    /// probes mount paths, so it runs here rather than in `App::new`.
    Sidebar {
        generation: u64,
        places: Vec<crate::app::SidebarItem>,
        devices: Vec<crate::app::SidebarItem>,
        networks: Vec<crate::app::SidebarItem>,
    },
}

enum AuxReq {
    Probe {
        generation: u64,
        paths: Vec<PathBuf>,
    },
    Import {
        generation: u64,
    },
    Terminal {
        dir: PathBuf,
        program: Option<PathBuf>,
    },
    BuildSidebar {
        generation: u64,
        network_paths: Vec<String>,
    },
    Gvfs {
        id: u64,
        op: crate::gvfs::Op,
        target: String,
    },
    Device {
        id: u64,
        op: crate::devices::Op,
        device: String,
        mount_point: Option<PathBuf>,
    },
    VirtualList {
        key: u64,
        generation: u64,
        kind: crate::ipc::VirtualLocation,
        network_paths: Vec<String>,
    },
    VirtualRemote {
        key: u64,
        generation: u64,
        uri: String,
    },
    Admin {
        id: u64,
        request: crate::admin::Request,
    },
    Children {
        key: u64,
        nonce: u64,
        path: PathBuf,
    },
    Ancestors {
        key: u64,
        nonce: u64,
        paths: Vec<PathBuf>,
    },
    Gif {
        key: u64,
        nonce: u64,
        path: PathBuf,
    },
}

pub struct ScanReq {
    pub key: u64,
    pub generation: u64,
    pub path: PathBuf,
    /// Build the worker-side name index only when the tab will use it. Size,
    /// modified-time and type sorts apply their own order on the UI side.
    pub sort_by_name: bool,
}

pub struct MetaReq {
    pub key: u64,
    pub generation: u64,
    pub dir: Arc<PathBuf>,
    /// `(entry index, NUL-terminated name)`
    pub items: Vec<(u32, Box<[u8]>)>,
}

pub struct TextReq {
    pub key: u64,
    pub generation: u64,
    pub nonce: u64,
    pub path: PathBuf,
    pub max_bytes: usize,
    /// Render a bounded hex dump instead of rejecting binary content.
    pub hex: bool,
}

/// Current generation per tab key. Entries are removed when a tab closes, so a
/// long-lived session cannot grow this map without bound.
pub struct Generations {
    map: Mutex<HashMap<u64, u64>>,
}

impl Generations {
    pub fn new() -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
        }
    }
    pub fn bump(&self, key: u64) -> u64 {
        let mut m = self.map.lock().unwrap();
        let g = m.entry(key).or_insert(0);
        *g += 1;
        *g
    }
    pub fn current(&self, key: u64) -> u64 {
        *self.map.lock().unwrap().get(&key).unwrap_or(&0)
    }
    pub fn is_current(&self, key: u64, generation: u64) -> bool {
        self.current(key) == generation
    }
    pub fn remove(&self, key: u64) {
        self.map.lock().unwrap().remove(&key);
    }
}

/// Sender wrapper that wakes the GUI after a successful message send.
#[derive(Clone)]
struct MsgTx {
    tx: mpsc::Sender<Msg>,
    notify: Option<crate::platform::Notify>,
}

impl MsgTx {
    fn send(&self, msg: Msg) -> Result<(), mpsc::SendError<Msg>> {
        let r = self.tx.send(msg);
        if r.is_ok()
            && let Some(n) = &self.notify
        {
            n();
        }
        r
    }
}

/// A single request that runs longer than this is surfaced as stalled. Five
/// minutes is well beyond any local scan or metadata batch, and still short
/// enough that a hung network mount is reported while the app is in use.
const WORKER_STALL: Duration = Duration::from_secs(300);
const MONITOR_TICK: Duration = Duration::from_millis(100);

#[derive(Default)]
struct PoolState {
    busy: usize,
    since: Option<Instant>,
    reported: bool,
}

/// Watches one pool for a request that never comes back. It cannot preempt a
/// blocked kernel call (Linux offers no safe way to cancel one), but it stops
/// the UI from waiting silently forever and names the pool.
struct PoolMonitor {
    pool: &'static str,
    state: Mutex<PoolState>,
    timeout: Duration,
    shutdown: Arc<AtomicBool>,
    tx: MsgTx,
}

impl PoolMonitor {
    fn new(pool: &'static str, tx: MsgTx, timeout: Duration, shutdown: Arc<AtomicBool>) -> Self {
        Self {
            pool,
            state: Mutex::new(PoolState::default()),
            timeout,
            shutdown,
            tx,
        }
    }

    fn enter(&self) -> BusyGuard<'_> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.busy += 1;
        if state.busy == 1 {
            state.since = Some(Instant::now());
            state.reported = false;
        }
        BusyGuard(self)
    }

    fn leave(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.busy = state.busy.saturating_sub(1);
        if state.busy == 0 {
            state.since = None;
            state.reported = false;
        }
    }

    /// Returns the stalled duration once per busy episode.
    fn check(&self) -> Option<u64> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let start = state.since?;
        if !state.reported && start.elapsed() >= self.timeout {
            state.reported = true;
            return Some(start.elapsed().as_secs());
        }
        None
    }

    fn failure(&self, payload: Box<dyn std::any::Any + Send>) {
        let _ = self.tx.send(Msg::WorkerFailed {
            pool: self.pool,
            detail: panic_detail(payload),
        });
    }
}

struct BusyGuard<'a>(&'a PoolMonitor);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.leave();
    }
}

fn spawn_monitor(monitor: Arc<PoolMonitor>) {
    let _ = std::thread::Builder::new()
        .name(format!("ms-watch-{}", monitor.pool))
        .spawn(move || {
            while !monitor.shutdown.load(Ordering::Relaxed) {
                std::thread::sleep(MONITOR_TICK);
                if let Some(seconds) = monitor.check() {
                    let _ = monitor.tx.send(Msg::WorkerStalled {
                        pool: monitor.pool,
                        seconds,
                    });
                }
            }
        });
}

fn panic_detail(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "unknown panic".to_string()
    }
}

/// Take the next request without poisoning the pool when a worker panicked
/// while holding the receiver lock.
fn lock_recv<T>(rx: &Mutex<mpsc::Receiver<T>>) -> Option<T> {
    rx.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .recv()
        .ok()
}

pub struct Work {
    scan_tx: mpsc::Sender<ScanReq>,
    msg_tx: mpsc::Sender<Msg>,
    notify: Option<crate::platform::Notify>,
    meta_tx: mpsc::Sender<MetaReq>,
    text_tx: mpsc::Sender<TextReq>,
    aux_tx: mpsc::Sender<AuxReq>,
    pub gens: Arc<Generations>,
    pending_scan: Arc<AtomicUsize>,
    pending_meta: Arc<AtomicUsize>,
    pending_text: Arc<AtomicUsize>,
    pending_probe: Arc<AtomicUsize>,
    pending_sidebar: Arc<AtomicUsize>,
    shutdown: Arc<AtomicBool>,
    pub scan_cap: usize,
    pub meta_cap: usize,
}

impl Drop for Work {
    fn drop(&mut self) {
        // Watchdog threads exit within one tick. They are detached because the
        // app is ending; joining here would block the last frame for no gain.
        self.shutdown.store(true, Ordering::Relaxed);
    }
}

impl Work {
    /// Result channel sender, shared with auxiliary workers such as the
    /// scoped filesystem watcher.
    pub fn msg_tx(&self) -> mpsc::Sender<Msg> {
        self.msg_tx.clone()
    }

    pub fn notify(&self) -> Option<crate::platform::Notify> {
        self.notify.clone()
    }

    #[allow(dead_code)] // compatibility wrapper; the GUI uses spawn_with_waker
    pub fn spawn(
        scan_workers: usize,
        meta_workers: usize,
        text_workers: usize,
    ) -> (Work, mpsc::Receiver<Msg>) {
        Self::spawn_with_waker(scan_workers, meta_workers, text_workers, None)
    }

    pub fn spawn_with_waker(
        scan_workers: usize,
        meta_workers: usize,
        text_workers: usize,
        notify: Option<crate::platform::Notify>,
    ) -> (Work, mpsc::Receiver<Msg>) {
        let (tx, rx) = mpsc::channel::<Msg>();
        let msg_tx = tx.clone();
        let shutdown = Arc::new(AtomicBool::new(false));
        let monitor_tx = MsgTx {
            tx: msg_tx.clone(),
            notify: notify.clone(),
        };
        let fail_tx = MsgTx {
            tx: msg_tx.clone(),
            notify: notify.clone(),
        };
        let gens = Arc::new(Generations::new());
        let pending_scan = Arc::new(AtomicUsize::new(0));
        let pending_meta = Arc::new(AtomicUsize::new(0));
        let pending_text = Arc::new(AtomicUsize::new(0));
        let scan_cap = scan_workers * 8;
        let meta_cap = meta_workers * 4;

        let (scan_tx, scan_rx) = mpsc::channel::<ScanReq>();
        let scan_rx = Arc::new(Mutex::new(scan_rx));
        let scan_monitor = Arc::new(PoolMonitor::new(
            "scan",
            monitor_tx.clone(),
            WORKER_STALL,
            shutdown.clone(),
        ));
        spawn_monitor(scan_monitor.clone());
        for i in 0..scan_workers.max(1) {
            let rx = scan_rx.clone();
            let tx = MsgTx {
                tx: tx.clone(),
                notify: notify.clone(),
            };
            let gens = gens.clone();
            let pending = pending_scan.clone();
            let monitor = scan_monitor.clone();
            let fail = fail_tx.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("ms-scan-{i}"))
                .spawn(move || {
                    let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
                        loop {
                            let Some(req) = lock_recv(&rx) else { return };
                            pending.fetch_sub(1, Ordering::Relaxed);
                            if !gens.is_current(req.key, req.generation) {
                                continue;
                            }
                            let _busy = monitor.enter();
                            let t0 = Instant::now();
                            let (table, err) = match scan_dir(&req.path) {
                                Ok(t) => (t, None),
                                Err(e) => (NameTable::default(), Some(e)),
                            };
                            let enum_ms = t0.elapsed().as_secs_f64() * 1000.0;
                            let order: Vec<u32> = if req.sort_by_name {
                                // Move the built order: no clone of a million-entry index.
                                SortedIndex::build(&table).order
                            } else {
                                (0..table.len() as u32).collect()
                            };
                            if tx
                                .send(Msg::Scanned {
                                    key: req.key,
                                    generation: req.generation,
                                    table,
                                    order,
                                    enum_ms,
                                    err,
                                })
                                .is_err()
                            {
                                return;
                            }
                        }
                    }));
                    if let Err(payload) = outcome {
                        monitor.failure(payload);
                    }
                });
            if let Err(e) = spawned {
                let _ = fail.send(Msg::WorkerFailed {
                    pool: "scan",
                    detail: e.to_string(),
                });
            }
        }

        let (meta_tx, meta_rx) = mpsc::channel::<MetaReq>();
        let meta_rx = Arc::new(Mutex::new(meta_rx));
        let meta_monitor = Arc::new(PoolMonitor::new(
            "metadata",
            monitor_tx.clone(),
            WORKER_STALL,
            shutdown.clone(),
        ));
        spawn_monitor(meta_monitor.clone());
        for i in 0..meta_workers.max(1) {
            let rx = meta_rx.clone();
            let tx = MsgTx {
                tx: tx.clone(),
                notify: notify.clone(),
            };
            let gens = gens.clone();
            let pending = pending_meta.clone();
            let monitor = meta_monitor.clone();
            let fail = fail_tx.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("ms-meta-{i}"))
                .spawn(move || {
                    let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
                        loop {
                            let Some(req) = lock_recv(&rx) else { return };
                            pending.fetch_sub(1, Ordering::Relaxed);
                            if !gens.is_current(req.key, req.generation) {
                                continue;
                            }
                            let _busy = monitor.enter();
                            let t0 = Instant::now();
                            let items = stat_batch(&req.dir, &req.items);
                            let meta_ms = t0.elapsed().as_secs_f64() * 1000.0;
                            if tx
                                .send(Msg::Meta {
                                    key: req.key,
                                    generation: req.generation,
                                    items,
                                    meta_ms,
                                })
                                .is_err()
                            {
                                return;
                            }
                        }
                    }));
                    if let Err(payload) = outcome {
                        monitor.failure(payload);
                    }
                });
            if let Err(e) = spawned {
                let _ = fail.send(Msg::WorkerFailed {
                    pool: "metadata",
                    detail: e.to_string(),
                });
            }
        }

        let (text_tx, text_rx) = mpsc::channel::<TextReq>();
        let text_rx = Arc::new(Mutex::new(text_rx));
        let text_monitor = Arc::new(PoolMonitor::new(
            "preview",
            monitor_tx.clone(),
            WORKER_STALL,
            shutdown.clone(),
        ));
        spawn_monitor(text_monitor.clone());
        for i in 0..text_workers.max(1) {
            let rx = text_rx.clone();
            let tx = MsgTx {
                tx: tx.clone(),
                notify: notify.clone(),
            };
            let gens = gens.clone();
            let pending = pending_text.clone();
            let monitor = text_monitor.clone();
            let fail = fail_tx.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("ms-preview-{i}"))
                .spawn(move || {
                    let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
                        loop {
                            let Some(req) = lock_recv(&rx) else { return };
                            pending.fetch_sub(1, Ordering::Relaxed);
                            if !gens.is_current(req.key, req.generation) {
                                continue;
                            }
                            let _busy = monitor.enter();
                            let result = if req.hex {
                                read_hex_preview(&req.path, req.max_bytes)
                            } else {
                                read_text_preview(&req.path, req.max_bytes)
                            };
                            if tx
                                .send(Msg::Text {
                                    key: req.key,
                                    generation: req.generation,
                                    nonce: req.nonce,
                                    path: req.path,
                                    result,
                                })
                                .is_err()
                            {
                                return;
                            }
                        }
                    }));
                    if let Err(payload) = outcome {
                        monitor.failure(payload);
                    }
                });
            if let Err(e) = spawned {
                let _ = fail.send(Msg::WorkerFailed {
                    pool: "preview",
                    detail: e.to_string(),
                });
            }
        }

        let pending_probe = Arc::new(AtomicUsize::new(0));
        let pending_sidebar = Arc::new(AtomicUsize::new(0));
        let (aux_tx, aux_rx) = mpsc::channel::<AuxReq>();
        let aux_rx = Arc::new(Mutex::new(aux_rx));
        let aux_monitor = Arc::new(PoolMonitor::new(
            "auxiliary",
            monitor_tx,
            WORKER_STALL,
            shutdown.clone(),
        ));
        spawn_monitor(aux_monitor.clone());
        for i in 0..2 {
            let rx = aux_rx.clone();
            let tx = MsgTx {
                tx: tx.clone(),
                notify: notify.clone(),
            };
            let monitor = aux_monitor.clone();
            let fail = fail_tx.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("ms-aux-{i}"))
                .spawn(move || {
                    let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
                        loop {
                            let Some(req) = lock_recv(&rx) else { return };
                            let _busy = monitor.enter();
                            match req {
                                AuxReq::Probe { generation, paths } => {
                                    let items = paths
                                        .iter()
                                        .enumerate()
                                        .map(|(i, p)| {
                                            (
                                                i,
                                                std::fs::metadata(p)
                                                    .map(|m| m.is_dir())
                                                    .unwrap_or(false),
                                            )
                                        })
                                        .collect();
                                    if tx.send(Msg::Bookmarks { generation, items }).is_err() {
                                        return;
                                    }
                                }
                                AuxReq::Import { generation } => {
                                    let result = import_bookmarks();
                                    if tx.send(Msg::BookmarkImport { generation, result }).is_err()
                                    {
                                        return;
                                    }
                                }
                                AuxReq::BuildSidebar {
                                    generation,
                                    network_paths,
                                } => {
                                    let (places, devices, networks) =
                                        crate::app::build_sidebar(network_paths);
                                    if tx
                                        .send(Msg::Sidebar {
                                            generation,
                                            places,
                                            devices,
                                            networks,
                                        })
                                        .is_err()
                                    {
                                        return;
                                    }
                                }
                                AuxReq::Terminal { dir, program } => {
                                    let result =
                                        crate::terminal::spawn_in(&dir, program.as_deref());
                                    if tx.send(Msg::Terminal { result }).is_err() {
                                        return;
                                    }
                                }
                                AuxReq::Gvfs { id, op, target } => {
                                    let result = crate::gvfs::run(op, &target);
                                    if tx.send(Msg::Gvfs { id, op, result }).is_err() {
                                        return;
                                    }
                                }
                                AuxReq::Gif { key, nonce, path } => {
                                    let result = decode_gif(&path);
                                    if tx
                                        .send(Msg::Gif {
                                            key,
                                            nonce,
                                            path,
                                            result,
                                        })
                                        .is_err()
                                    {
                                        return;
                                    }
                                }
                                AuxReq::Ancestors { key, nonce, paths } => {
                                    let rows = paths
                                        .iter()
                                        .map(|p| read_parent_rows(p).unwrap_or_default())
                                        .collect();
                                    if tx.send(Msg::Ancestors { key, nonce, rows }).is_err() {
                                        return;
                                    }
                                }
                                AuxReq::Children { key, nonce, path } => {
                                    let result = read_parent_rows(&path);
                                    if tx
                                        .send(Msg::Children {
                                            key,
                                            nonce,
                                            path,
                                            result,
                                        })
                                        .is_err()
                                    {
                                        return;
                                    }
                                }
                                AuxReq::Admin { id, request } => {
                                    let label = request.label.clone();
                                    let result = crate::admin::run(&request).map(Box::new);
                                    if tx.send(Msg::Admin { id, label, result }).is_err() {
                                        return;
                                    }
                                }
                                AuxReq::Device {
                                    id,
                                    op,
                                    device,
                                    mount_point,
                                } => {
                                    let result =
                                        crate::devices::run(op, &device, mount_point.as_deref());
                                    if tx.send(Msg::Device { id, op, result }).is_err() {
                                        return;
                                    }
                                }
                                AuxReq::VirtualList {
                                    key,
                                    generation,
                                    kind,
                                    network_paths,
                                } => {
                                    let (rows, error) =
                                        crate::app::build_virtual_rows(&kind, &network_paths);
                                    if tx
                                        .send(Msg::VirtualList {
                                            key,
                                            generation,
                                            kind,
                                            rows,
                                            error,
                                        })
                                        .is_err()
                                    {
                                        return;
                                    }
                                }
                                AuxReq::VirtualRemote {
                                    key,
                                    generation,
                                    uri,
                                } => {
                                    let result = crate::app::resolve_remote_launch(&uri);
                                    if tx
                                        .send(Msg::VirtualRemote {
                                            key,
                                            generation,
                                            result,
                                        })
                                        .is_err()
                                    {
                                        return;
                                    }
                                }
                            }
                        }
                    }));
                    if let Err(payload) = outcome {
                        monitor.failure(payload);
                    }
                });
            if let Err(e) = spawned {
                let _ = fail.send(Msg::WorkerFailed {
                    pool: "auxiliary",
                    detail: e.to_string(),
                });
            }
        }

        (
            Work {
                scan_tx,
                msg_tx,
                notify,
                meta_tx,
                text_tx,
                aux_tx,
                gens,
                pending_scan,
                pending_meta,
                pending_text,
                pending_probe,
                pending_sidebar,
                shutdown,
                scan_cap,
                meta_cap,
            },
            rx,
        )
    }

    /// Returns false when the bounded pool is saturated; the caller retries.
    pub fn scan(&self, key: u64, generation: u64, path: PathBuf, sort_by_name: bool) -> bool {
        if self.pending_scan.load(Ordering::Relaxed) >= self.scan_cap {
            return false;
        }
        self.pending_scan.fetch_add(1, Ordering::Relaxed);
        if self
            .scan_tx
            .send(ScanReq {
                key,
                generation,
                path,
                sort_by_name,
            })
            .is_err()
        {
            self.pending_scan.fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        true
    }

    pub fn meta(&self, req: MetaReq) -> bool {
        if self.pending_meta.load(Ordering::Relaxed) >= self.meta_cap {
            return false;
        }
        self.pending_meta.fetch_add(1, Ordering::Relaxed);
        if self.meta_tx.send(req).is_err() {
            self.pending_meta.fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        true
    }

    pub fn text(&self, req: TextReq) -> bool {
        if self.pending_text.load(Ordering::Relaxed) >= 2 {
            return false;
        }
        self.pending_text.fetch_add(1, Ordering::Relaxed);
        if self.text_tx.send(req).is_err() {
            self.pending_text.fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        true
    }

    /// Resolve bookmark availability on the aux workers. At most one probe is
    /// queued; a dead network mount therefore occupies one worker and cannot
    /// block terminal launch or import on the other.
    pub fn probe_bookmarks(&self, generation: u64, paths: Vec<PathBuf>) -> bool {
        if self.pending_probe.load(Ordering::Relaxed) > 0 {
            return false;
        }
        self.pending_probe.fetch_add(1, Ordering::Relaxed);
        if self
            .aux_tx
            .send(AuxReq::Probe { generation, paths })
            .is_err()
        {
            self.pending_probe.fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        true
    }

    pub fn mark_probe_done(&self) {
        self.pending_probe.fetch_sub(1, Ordering::Relaxed);
    }

    /// Rebuild the sidebar without touching the UI thread. At most one build
    /// is in flight; a slow mount therefore delays only the sidebar contents,
    /// never input or first paint.
    /// Submit one PolicyKit-authorized operation. The caller enforces one-at-a-time.
    pub fn gif(&self, key: u64, nonce: u64, path: PathBuf) -> bool {
        self.aux_tx.send(AuxReq::Gif { key, nonce, path }).is_ok()
    }

    pub fn ancestors(&self, key: u64, nonce: u64, paths: Vec<PathBuf>) -> bool {
        self.aux_tx
            .send(AuxReq::Ancestors { key, nonce, paths })
            .is_ok()
    }

    pub fn children(&self, key: u64, nonce: u64, path: PathBuf) -> bool {
        self.aux_tx
            .send(AuxReq::Children { key, nonce, path })
            .is_ok()
    }

    pub fn admin(&self, id: u64, request: crate::admin::Request) -> bool {
        self.aux_tx.send(AuxReq::Admin { id, request }).is_ok()
    }

    /// Submit one removable-device operation. The caller enforces one-at-a-time.
    pub fn device(
        &self,
        id: u64,
        op: crate::devices::Op,
        device: String,
        mount_point: Option<PathBuf>,
    ) -> bool {
        self.aux_tx
            .send(AuxReq::Device {
                id,
                op,
                device,
                mount_point,
            })
            .is_ok()
    }

    /// Submit one GVFS operation. The caller enforces one-at-a-time.
    pub fn gvfs(&self, id: u64, op: crate::gvfs::Op, target: String) -> bool {
        self.aux_tx.send(AuxReq::Gvfs { id, op, target }).is_ok()
    }

    /// Submit one virtual-location listing. The caller checks the tab
    /// generation when the result arrives.
    pub fn virtual_list(
        &self,
        key: u64,
        generation: u64,
        kind: crate::ipc::VirtualLocation,
        network_paths: Vec<String>,
    ) -> bool {
        self.aux_tx
            .send(AuxReq::VirtualList {
                key,
                generation,
                kind,
                network_paths,
            })
            .is_ok()
    }

    /// Submit resolution/mount of one remote URI.
    pub fn virtual_remote(&self, key: u64, generation: u64, uri: String) -> bool {
        self.aux_tx
            .send(AuxReq::VirtualRemote {
                key,
                generation,
                uri,
            })
            .is_ok()
    }

    pub fn build_sidebar(&self, generation: u64, network_paths: Vec<String>) -> bool {
        if self.pending_sidebar.load(Ordering::Relaxed) > 0 {
            return false;
        }
        self.pending_sidebar.fetch_add(1, Ordering::Relaxed);
        if self
            .aux_tx
            .send(AuxReq::BuildSidebar {
                generation,
                network_paths,
            })
            .is_err()
        {
            self.pending_sidebar.fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        true
    }

    pub fn mark_sidebar_done(&self) {
        // A synthetic or already-failed request must not wrap the counter.
        let _ = self
            .pending_sidebar
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
    }

    pub fn import_bookmarks(&self, generation: u64) -> bool {
        self.aux_tx.send(AuxReq::Import { generation }).is_ok()
    }

    pub fn open_terminal(&self, dir: PathBuf, program: Option<PathBuf>) -> bool {
        self.aux_tx.send(AuxReq::Terminal { dir, program }).is_ok()
    }
}

// ---------------------------------------------------------------- scan

fn scan_dir(path: &Path) -> Result<NameTable, String> {
    use millscale_io::{consts::*, fs};
    let mut c = path.as_os_str().as_encoded_bytes().to_vec();
    c.push(0);
    let fd = unsafe { fs::openat(AT_FDCWD, c.as_ptr(), O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0) }
        .map_err(|e| format!("{}: {}", path.display(), e))?;
    let mut buf = vec![0u8; 512 * 1024];
    let mut table = NameTable::with_capacity(4096);
    let r = millscale_io::dirent::scan(fd, &mut buf, &mut table);
    let _ = fs::close(fd);
    r.map_err(|e| format!("{}: {}", path.display(), e))?;
    Ok(table)
}

fn stat_batch(dir: &Arc<PathBuf>, items: &[(u32, Box<[u8]>)]) -> Vec<StatRow> {
    use millscale_io::{consts::*, fs, stat::Statx};
    let mut c = dir.as_os_str().as_encoded_bytes().to_vec();
    c.push(0);
    let fd =
        match unsafe { fs::openat(AT_FDCWD, c.as_ptr(), O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0) } {
            Ok(fd) => fd,
            // Report every requested entry as unknown rather than leaving them
            // permanently "unloaded" and re-requesting forever.
            Err(_) => {
                return items
                    .iter()
                    .map(|(idx, _)| (*idx, 0, 0, 0, 0, 0, false, 0, 0))
                    .collect();
            }
        };
    let mut out = Vec::with_capacity(items.len());
    for (idx, name) in items {
        let mut stx = Statx::zeroed();
        let r = unsafe {
            millscale_sys::raw::syscall5(
                SYS_statx,
                fd as usize,
                name.as_ptr() as usize,
                (AT_SYMLINK_NOFOLLOW | AT_STATX_DONT_SYNC) as usize,
                STATX_BASIC_STATS as usize,
                &mut stx as *mut Statx as usize,
            )
        };
        if millscale_sys::check(r).is_ok() {
            out.push((
                *idx,
                stx.stx_size,
                stx.stx_mtime.tv_sec,
                stx.stx_mode as u32,
                stx.stx_uid,
                stx.stx_gid,
                true,
                encode_dev(stx.stx_dev_major, stx.stx_dev_minor),
                stx.stx_ino,
            ));
        } else {
            out.push((*idx, 0, 0, 0, 0, 0, false, 0, 0));
        }
    }
    let _ = fs::close(fd);
    out
}

// ---------------------------------------------------------------- preview

fn decode_gif(path: &Path) -> Result<GifPlayback, String> {
    const MAX_FRAMES: usize = 256;
    const MAX_TOTAL_PIXELS: u64 = 64_000_000;
    const MAX_SIDE: u32 = 1600;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    let mut dec = opts.read_info(file).map_err(|e| format!("gif: {e}"))?;
    let (w, h) = (dec.width() as u32, dec.height() as u32);
    if w == 0 || h == 0 || (w as u64) * (h as u64) > 64_000_000 {
        return Err("gif: dimensions out of bounds".into());
    }
    let repeat = match dec.repeat() {
        gif::Repeat::Infinite => 0,
        gif::Repeat::Finite(n) => n,
    };
    let mut canvas = vec![0u8; (w as usize) * (h as usize) * 4];
    let mut previous: Option<Vec<u8>> = None;
    let mut frames = Vec::new();
    let mut total_px = 0u64;
    while let Some(frame) = dec.read_next_frame().map_err(|e| format!("gif: {e}"))? {
        if frame.width == 0 || frame.height == 0 {
            continue;
        }
        if matches!(frame.dispose, gif::DisposalMethod::Previous) {
            previous = Some(canvas.clone());
        }
        let (fw, fh) = (frame.width as usize, frame.height as usize);
        if frame.buffer.len() < fw * fh * 4 {
            return Err("gif: truncated frame buffer".into());
        }
        for y in 0..fh {
            for x in 0..fw {
                let si = (y * fw + x) * 4;
                if frame.buffer[si + 3] == 0 {
                    continue;
                }
                let dx = frame.left as usize + x;
                let dy = frame.top as usize + y;
                if dx >= w as usize || dy >= h as usize {
                    continue;
                }
                let di = (dy * w as usize + dx) * 4;
                canvas[di..di + 4].copy_from_slice(&frame.buffer[si..si + 4]);
            }
        }
        let (ow, oh) = if w > MAX_SIDE || h > MAX_SIDE {
            let s = MAX_SIDE as f64 / w.max(h) as f64;
            (
                ((w as f64 * s).round() as u32).max(1),
                ((h as f64 * s).round() as u32).max(1),
            )
        } else {
            (w, h)
        };
        let rgba = image::RgbaImage::from_raw(w, h, canvas.clone())
            .ok_or_else(|| "gif: bad canvas".to_string())?;
        let resized = if (ow, oh) != (w, h) {
            image::imageops::resize(&rgba, ow, oh, image::imageops::FilterType::Triangle)
        } else {
            rgba
        };
        let mut px = Vec::with_capacity((ow as usize) * (oh as usize));
        for c in resized.as_chunks::<4>().0 {
            let a = c[3] as u32;
            px.push((a << 24) | ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32);
        }
        total_px = total_px.saturating_add((ow as u64) * (oh as u64));
        if total_px > MAX_TOTAL_PIXELS {
            break;
        }
        frames.push(GifFrame {
            px: std::sync::Arc::new(px),
            w: ow,
            h: oh,
            delay_ms: (frame.delay as u32).max(2) * 10,
        });
        match frame.dispose {
            gif::DisposalMethod::Background => {
                for y in 0..fh {
                    let dy = frame.top as usize + y;
                    if dy >= h as usize {
                        break;
                    }
                    let x0 = frame.left as usize;
                    let x1 = (x0 + fw).min(w as usize);
                    let start = (dy * w as usize + x0) * 4;
                    let end = (dy * w as usize + x1) * 4;
                    canvas[start..end].fill(0);
                }
            }
            gif::DisposalMethod::Previous => {
                if let Some(prev) = previous.take() {
                    canvas = prev;
                }
            }
            _ => {}
        }
        if frames.len() >= MAX_FRAMES {
            break;
        }
    }
    if frames.is_empty() {
        return Err("gif: no frames".into());
    }
    Ok(GifPlayback::new(frames, repeat))
}

fn read_parent_rows(path: &Path) -> Result<Vec<(String, u8)>, String> {
    let rd = std::fs::read_dir(path).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for entry in rd.take(10_000) {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name = String::from_utf8_lossy(name.as_encoded_bytes()).into_owned();
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        let dtype = entry.file_type().map(|t| t.is_dir()).unwrap_or(false) as u8;
        rows.push((name, dtype));
    }
    rows.sort_by(|a, b| crate::model::cmp_ci(a.0.as_bytes(), b.0.as_bytes()));
    Ok(rows)
}

/// Read at most `max_bytes` from the head of a regular file and return it as
/// lossy UTF-8. Rejects binary content rather than spraying control bytes into
/// the UI. The read is bounded and happens on a worker thread.
fn read_text_preview(path: &Path, max_bytes: usize) -> Result<(String, bool), String> {
    let md = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !md.file_type().is_file() {
        return Err("not a regular file".into());
    }
    if millscale_content::audio::is_audio_extension(path) {
        return Ok((audio_metadata_text(path)?, false));
    }
    if let Some(text) = read_office_text(path, max_bytes)? {
        return Ok(text);
    }
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; max_bytes + 1];
    let mut n = 0usize;
    loop {
        match f.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => {
                n += k;
                if n >= buf.len() {
                    break;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    let truncated = n > max_bytes;
    buf.truncate(n.min(max_bytes));
    if buf.iter().take(8192).any(|&b| b == 0) {
        return Err("binary file".into());
    }
    Ok((String::from_utf8_lossy(&buf).into_owned(), truncated))
}

/// Format the audio tag metadata already parsed by the content crate. Quick
/// Look shows this in its metadata column alongside the cover image.
fn audio_metadata_text(path: &Path) -> Result<String, String> {
    let info = millscale_content::audio::probe(path)?;
    let mut lines = Vec::new();
    if let Some(title) = info.title {
        lines.push(format!("Title: {title}"));
    }
    if let Some(artist) = info.artist {
        lines.push(format!("Artist: {artist}"));
    }
    if let Some(album) = info.album {
        lines.push(format!("Album: {album}"));
    }
    if info.duration_ms > 0 {
        let secs = info.duration_ms / 1000;
        lines.push(format!("Duration: {:02}:{:02}", secs / 60, secs % 60));
    }
    if info.cover_width > 0 && info.cover_height > 0 {
        lines.push(format!(
            "Cover: {} × {}",
            info.cover_width, info.cover_height
        ));
    }
    if lines.is_empty() {
        return Err("audio: no metadata tags".into());
    }
    Ok(lines.join("\n"))
}

/// Extract a bounded plain-text preview from a DOCX/XLSX/PPTX ZIP package.
/// Office files are ZIP containers, not text; without this the preview path
/// would report "binary file". Only the text runs are extracted; layout,
/// images, formulas and comments are deliberately not rendered.
fn read_office_text(path: &Path, max_bytes: usize) -> Result<Option<(String, bool)>, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let (entry, tag) = match ext.as_str() {
        "docx" => ("word/document.xml", "w:t"),
        "xlsx" => ("xl/sharedStrings.xml", "t"),
        "pptx" => ("ppt/slides/slide1.xml", "a:t"),
        _ => return Ok(None),
    };
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("office: {e}"))?;
    let mut part = zip
        .by_name(entry)
        .map_err(|_| format!("office: missing {entry}"))?;
    let mut data = Vec::new();
    part.by_ref()
        .take(4 << 20)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    let xml = String::from_utf8_lossy(&data);
    let text = collect_xml_text(&xml, tag);
    let truncated = text.len() > max_bytes;
    let mut text = text;
    if truncated {
        let cut = text.floor_char_boundary(max_bytes);
        text.truncate(cut);
    }
    Ok(Some((text, truncated)))
}

fn collect_xml_text(xml: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = String::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(gt) = after.find('>') else { break };
        let after = &after[gt + 1..];
        let Some(end) = after.find(&close) else { break };
        let raw = &after[..end];
        out.push_str(&decode_xml_entities(raw));
        out.push(' ');
        rest = &after[end + close.len()..];
    }
    out.trim().to_string()
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// A bounded hex dump for the viewer. Sixteen bytes per line with an ASCII
/// gutter; the caller caps `max_bytes` at 64 KiB.
fn read_hex_preview(path: &Path, max_bytes: usize) -> Result<(String, bool), String> {
    let md = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !md.file_type().is_file() {
        return Err("not a regular file".into());
    }
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; max_bytes.saturating_add(1)];
    let mut n = 0usize;
    loop {
        match f.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => {
                n += k;
                if n >= buf.len() {
                    break;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    let truncated = n > max_bytes;
    let data = &buf[..n.min(max_bytes)];
    let mut out = String::with_capacity(data.len() * 4 + 32);
    for (offset, chunk) in data.chunks(16).enumerate() {
        out.push_str(&format!("{:08x}  ", offset * 16));
        for i in 0..16 {
            if let Some(byte) = chunk.get(i) {
                out.push_str(&format!("{byte:02x} "));
            } else {
                out.push_str("   ");
            }
            if i == 7 {
                out.push(' ');
            }
        }
        out.push(' ');
        for byte in chunk {
            out.push(if byte.is_ascii_graphic() || *byte == b' ' {
                *byte as char
            } else {
                '.'
            });
        }
        out.push('\n');
    }
    Ok((out, truncated))
}

/// Linux `new_encode_dev` representation, matching the `st_dev` returned by
/// `stat`/`statx`-derived `MetadataExt::dev()`. Encoding the major directly in
/// the high 32 bits is only correct for device major 0.
fn encode_dev(major: u32, minor: u32) -> u64 {
    ((minor & 0xff) as u64)
        | (((major & 0xfff) as u64) << 8)
        | (((minor & !0xff) as u64) << 12)
        | (((major & !0xfff) as u64) << 32)
}

/// Read documented GTK/Nemo bookmark files on a worker. Import is explicit and
/// read-only; the caller applies deduplication and the 64-entry cap. A missing
/// candidate file is not an error.
fn import_bookmarks() -> Result<Vec<crate::config::Bookmark>, String> {
    const MAX_BYTES: u64 = 1 << 20;
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    let candidates = [
        config_home.join("gtk-3.0/bookmarks"),
        config_home.join("gtk-4.0/bookmarks"),
        config_home.join("nemo/bookmarks"),
        home.join(".local/share/gtk-3.0/bookmarks"),
    ];
    let mut out = Vec::new();
    let mut found_any = false;
    for path in candidates {
        let Ok(md) = std::fs::metadata(&path) else {
            continue;
        };
        if !md.is_file() || md.len() > MAX_BYTES {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        found_any = true;
        out.extend(parse_gtk_bookmarks(&text));
    }
    if !found_any {
        return Ok(out);
    }
    Ok(out)
}

/// Parse the documented GTK/Nemo line format: `file:///path Label`.
fn parse_gtk_bookmarks(text: &str) -> Vec<crate::config::Bookmark> {
    let mut out = Vec::new();
    for line in text.lines().take(256) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (uri, label) = match line.split_once(' ') {
            Some((u, l)) => (u, Some(l.trim().to_string()).filter(|l| !l.is_empty())),
            None => (line, None),
        };
        if let Some(p) = crate::x11::uri_to_path(uri) {
            out.push(crate::config::Bookmark::new(label, p));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_batch_marks_missing_entries_unknown() {
        let dir = std::env::temp_dir().join(format!("ms-stat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("present"), b"x").unwrap();
        let items = vec![
            (0u32, b"present\0".to_vec().into_boxed_slice()),
            (1u32, b"missing\0".to_vec().into_boxed_slice()),
        ];
        let got = stat_batch(&Arc::new(dir.clone()), &items);
        assert_eq!(got.len(), 2);
        assert!(got.iter().find(|r| r.0 == 0).unwrap().6);
        assert!(!got.iter().find(|r| r.0 == 1).unwrap().6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hex_preview_is_bounded_and_formats_offsets_and_ascii() {
        let dir = std::env::temp_dir().join(format!("ms-hex-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.bin");
        std::fs::write(&path, b"AB\x00C").unwrap();
        let (text, truncated) = read_hex_preview(&path, 64).unwrap();
        assert!(!truncated);
        assert!(text.contains("00000000  41 42 00 43"), "{text}");
        assert!(text.contains("AB.C"), "{text}");
        let (text, truncated) = read_hex_preview(&path, 2).unwrap();
        assert!(truncated);
        assert!(text.contains("00000000  41 42"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_preview_is_bounded_and_rejects_binary() {
        let dir = std::env::temp_dir().join(format!("ms-work-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let txt = dir.join("a.txt");
        std::fs::write(&txt, "hello world").unwrap();
        assert_eq!(read_text_preview(&txt, 4).unwrap(), ("hell".into(), true));
        assert_eq!(
            read_text_preview(&txt, 400).unwrap(),
            ("hello world".into(), false)
        );
        let bin = dir.join("a.bin");
        std::fs::write(&bin, [1u8, 0, 2]).unwrap();
        assert!(read_text_preview(&bin, 100).is_err());
        assert!(read_text_preview(&dir, 100).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn monitor(seconds: u64) -> (Arc<PoolMonitor>, mpsc::Receiver<Msg>) {
        let (tx, rx) = mpsc::channel();
        let shutdown = Arc::new(AtomicBool::new(false));
        let monitor = Arc::new(PoolMonitor::new(
            "test",
            MsgTx { tx, notify: None },
            Duration::from_secs(seconds),
            shutdown,
        ));
        (monitor, rx)
    }

    #[test]
    fn a_panicking_handler_is_reported_without_poisoning_the_pool() {
        let (monitor, rx) = monitor(60);
        let payload = panic::catch_unwind(|| panic!("boom")).unwrap_err();
        monitor.failure(payload);
        match rx.recv_timeout(Duration::from_secs(1)).unwrap() {
            Msg::WorkerFailed { pool, detail } => {
                assert_eq!(pool, "test");
                assert!(detail.contains("boom"), "{detail}");
            }
            other => panic!("unexpected message: {:?}", std::mem::discriminant(&other)),
        }
    }

    #[test]
    fn a_poisoned_receiver_still_serves_queued_requests() {
        let (tx, rx) = mpsc::channel::<u8>();
        tx.send(7).unwrap();
        let rx = Arc::new(Mutex::new(rx));
        let poisoned = rx.clone();
        let _ = panic::catch_unwind(AssertUnwindSafe(|| {
            let _guard = poisoned.lock().unwrap();
            panic!("poison the receiver");
        }));
        assert_eq!(lock_recv(&rx), Some(7));
    }

    #[test]
    fn a_handler_past_the_deadline_reports_one_stall() {
        let (monitor, rx) = monitor(0);
        // A zero timeout makes the check deterministic without sleeping for
        // the production five-minute budget.
        spawn_monitor(monitor.clone());
        let _busy = monitor.enter();
        match rx.recv_timeout(Duration::from_secs(2)).unwrap() {
            Msg::WorkerStalled { pool, .. } => assert_eq!(pool, "test"),
            other => panic!("unexpected message: {:?}", std::mem::discriminant(&other)),
        }
        // One report per busy episode: the monitor must not spam the status bar.
        assert!(rx.recv_timeout(Duration::from_millis(150)).is_err());
    }

    #[test]
    fn gtk_bookmark_import_parses_labels_and_percent_encoding() {
        let got = parse_gtk_bookmarks(
            "# comment\nfile:///tmp/a%20b Work\nfile:///tmp/plain\nhttps://example.com no\nfile://host/remote no\n",
        );
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].path, PathBuf::from("/tmp/a b"));
        assert_eq!(got[0].display_label(), "Work");
        assert_eq!(got[1].path, PathBuf::from("/tmp/plain"));
        assert_eq!(got[1].display_label(), "plain");
    }

    #[test]
    fn audio_preview_returns_tag_metadata() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .find(|p| p.join("crates/millscale-content").is_dir())
            .expect("workspace root");
        let p = root.join("crates/millscale-content/fixtures/audio_cover.mp3");
        let (text, truncated) = read_text_preview(&p, 1024).unwrap();
        assert!(!truncated);
        assert!(text.contains("Cover: 64 × 64"), "{text}");
    }

    #[test]
    fn office_text_preview_extracts_xlsx_and_pptx_runs() {
        use std::io::Write as _;
        let dir = std::env::temp_dir().join(format!(
            "ms-office-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let cases = [
            (
                "sample.xlsx",
                "xl/sharedStrings.xml",
                "<sst><si><t>SheetCell</t></si></sst>",
            ),
            (
                "sample.pptx",
                "ppt/slides/slide1.xml",
                "<p:sld><a:t>SlideText</a:t></p:sld>",
            ),
        ];
        for (name, entry, xml) in cases {
            let path = dir.join(name);
            let file = std::fs::File::create(&path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            zip.start_file(entry, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
            zip.finish().unwrap();
            let (text, _) = read_text_preview(&path, 1024).unwrap();
            assert!(
                text.contains("SheetCell") || text.contains("SlideText"),
                "{text}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Optional real-world corpus check; set MILLSCALE_GIF_CORPUS to a
    /// directory of GIFs to run it. Not part of the default gate.
    #[test]
    #[ignore]
    fn gif_corpus_decodes() {
        let Ok(dir) = std::env::var("MILLSCALE_GIF_CORPUS") else {
            return;
        };
        let mut checked = 0usize;
        for entry in std::fs::read_dir(dir).unwrap().flatten().take(200) {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("gif") {
                continue;
            }
            match decode_gif(&path) {
                Ok(g) => {
                    assert!(!g.frames.is_empty());
                    checked += 1;
                }
                Err(e) => eprintln!("skipped {}: {e}", path.display()),
            }
        }
        assert!(checked > 0, "no GIFs found");
        eprintln!("decoded {checked} GIFs");
    }

    #[test]
    fn animated_gif_decodes_frames_and_advances() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .find(|p| p.join("crates/millscale-content").is_dir())
            .expect("workspace root");
        let path = root.join("crates/millscale-content/fixtures/anim_red_green.gif");
        let mut g = decode_gif(&path).expect("gif decode");
        assert!(g.frames.len() >= 2, "frames {}", g.frames.len());
        assert_eq!((g.frames[0].w, g.frames[0].h), (32, 32));
        let a = g.frames[0].px[16 * 32 + 16];
        let b = g.frames[1].px[16 * 32 + 16];
        assert_ne!(a, b, "frames should differ");
        assert_ne!(a & 0x00FF_FFFF, 0, "first frame is not blank");
        assert!(g.frames[0].delay_ms >= 20);
        let at = g.next_at().unwrap() + std::time::Duration::from_millis(1);
        assert!(g.advance(at));
        assert_eq!(g.idx, 1);
    }

    #[test]
    fn parent_rows_are_name_sorted_and_bounded() {
        let dir = std::env::temp_dir().join(format!(
            "ms-parent-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("file.txt"), b"x").unwrap();
        let rows = read_parent_rows(&dir).unwrap();
        assert!(rows.iter().any(|(n, d)| n == "sub" && *d == 1));
        assert!(rows.iter().any(|(n, d)| n == "file.txt" && *d == 0));
        assert!(rows.windows(2).all(|w| w[0].0 <= w[1].0));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn office_text_preview_extracts_docx_runs() {
        use std::io::Write as _;
        let dir = std::env::temp_dir().join(format!(
            "ms-docx-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.docx");
        let file = std::fs::File::create(&path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(
            b"<w:document><w:body><w:p><w:r><w:t>Hello</w:t></w:r>              <w:r><w:t>World</w:t></w:r></w:p></w:body></w:document>",
        )
        .unwrap();
        zip.finish().unwrap();
        let (text, truncated) = read_text_preview(&path, 1024).unwrap();
        assert!(!truncated);
        assert!(text.contains("Hello") && text.contains("World"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
