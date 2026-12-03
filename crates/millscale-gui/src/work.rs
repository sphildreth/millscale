//! Bounded background work: directory scans, metadata batches, text previews.
//!
//! Millscale's UI thread never enumerates, stats or reads a file. Requests carry
//! the tab identity and the tab's generation; workers drop stale work before any
//! filesystem access, and the event loop discards results whose generation has
//! moved on. All pools are fixed-size and all channels are bounded by their
//! consumers (the scheduler only submits while a pool is below its limit).

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

use millscale_index::SortedIndex;
use millscale_io::NameTable;

/// One metadata row: index, size, mtime seconds, mode, uid, gid, stat-ok,
/// device identity and inode identity.
pub type StatRow = (u32, u64, i64, u32, u32, u32, bool, u64, u64);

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
    pub scan_cap: usize,
    pub meta_cap: usize,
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
        let gens = Arc::new(Generations::new());
        let pending_scan = Arc::new(AtomicUsize::new(0));
        let pending_meta = Arc::new(AtomicUsize::new(0));
        let pending_text = Arc::new(AtomicUsize::new(0));
        let scan_cap = scan_workers * 8;
        let meta_cap = meta_workers * 4;

        let (scan_tx, scan_rx) = mpsc::channel::<ScanReq>();
        let scan_rx = Arc::new(Mutex::new(scan_rx));
        for i in 0..scan_workers.max(1) {
            let rx = scan_rx.clone();
            let tx = MsgTx {
                tx: tx.clone(),
                notify: notify.clone(),
            };
            let gens = gens.clone();
            let pending = pending_scan.clone();
            std::thread::Builder::new()
                .name(format!("ms-scan-{i}"))
                .spawn(move || {
                    loop {
                        let req = match rx.lock().unwrap().recv() {
                            Ok(r) => r,
                            Err(_) => return,
                        };
                        pending.fetch_sub(1, Ordering::Relaxed);
                        if !gens.is_current(req.key, req.generation) {
                            continue;
                        }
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
                })
                .expect("spawn scan worker");
        }

        let (meta_tx, meta_rx) = mpsc::channel::<MetaReq>();
        let meta_rx = Arc::new(Mutex::new(meta_rx));
        for i in 0..meta_workers.max(1) {
            let rx = meta_rx.clone();
            let tx = MsgTx {
                tx: tx.clone(),
                notify: notify.clone(),
            };
            let gens = gens.clone();
            let pending = pending_meta.clone();
            std::thread::Builder::new()
                .name(format!("ms-meta-{i}"))
                .spawn(move || {
                    loop {
                        let req = match rx.lock().unwrap().recv() {
                            Ok(r) => r,
                            Err(_) => return,
                        };
                        pending.fetch_sub(1, Ordering::Relaxed);
                        if !gens.is_current(req.key, req.generation) {
                            continue;
                        }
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
                })
                .expect("spawn meta worker");
        }

        let (text_tx, text_rx) = mpsc::channel::<TextReq>();
        let text_rx = Arc::new(Mutex::new(text_rx));
        for i in 0..text_workers.max(1) {
            let rx = text_rx.clone();
            let tx = MsgTx {
                tx: tx.clone(),
                notify: notify.clone(),
            };
            let gens = gens.clone();
            let pending = pending_text.clone();
            std::thread::Builder::new()
                .name(format!("ms-preview-{i}"))
                .spawn(move || {
                    loop {
                        let req = match rx.lock().unwrap().recv() {
                            Ok(r) => r,
                            Err(_) => return,
                        };
                        pending.fetch_sub(1, Ordering::Relaxed);
                        if !gens.is_current(req.key, req.generation) {
                            continue;
                        }
                        let result = read_text_preview(&req.path, req.max_bytes);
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
                })
                .expect("spawn text worker");
        }

        let pending_probe = Arc::new(AtomicUsize::new(0));
        let (aux_tx, aux_rx) = mpsc::channel::<AuxReq>();
        let aux_rx = Arc::new(Mutex::new(aux_rx));
        for i in 0..2 {
            let rx = aux_rx.clone();
            let tx = MsgTx {
                tx: tx.clone(),
                notify: notify.clone(),
            };
            std::thread::Builder::new()
                .name(format!("ms-aux-{i}"))
                .spawn(move || {
                    loop {
                        let req = match rx.lock().unwrap().recv() {
                            Ok(r) => r,
                            Err(_) => return,
                        };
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
                                if tx.send(Msg::BookmarkImport { generation, result }).is_err() {
                                    return;
                                }
                            }
                            AuxReq::Terminal { dir, program } => {
                                let result = crate::terminal::spawn_in(&dir, program.as_deref());
                                if tx.send(Msg::Terminal { result }).is_err() {
                                    return;
                                }
                            }
                        }
                    }
                })
                .expect("spawn aux worker");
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

/// Read at most `max_bytes` from the head of a regular file and return it as
/// lossy UTF-8. Rejects binary content rather than spraying control bytes into
/// the UI. The read is bounded and happens on a worker thread.
fn read_text_preview(path: &Path, max_bytes: usize) -> Result<(String, bool), String> {
    let md = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !md.file_type().is_file() {
        return Err("not a regular file".into());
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
}
