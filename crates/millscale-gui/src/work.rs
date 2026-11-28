//! Background work: directory scan, metadata, thumbnails.
//!
//! Three bounded pools. Nothing here ever touches the UI thread. Cancellation is
//! cooperative and *cheap*: every request carries the pane generation it was
//! created for, workers drop stale requests before doing any I/O, and results
//! whose generation has moved on are discarded by the event loop. Navigating or
//! scrolling therefore abandons obsolete work instead of queueing behind it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

use millscale_index::SortedIndex;
use millscale_io::NameTable;

use crate::gfx::Px;
use crate::model::{Meta, ThumbState};

pub enum Msg {
    Scanned {
        pane: usize,
        generation: u64,
        table: NameTable,
        order: Vec<u32>,
        enum_ms: f64,
        err: Option<String>,
    },
    Meta {
        pane: usize,
        generation: u64,
        items: Vec<(u32, u64, i64)>,
        meta_ms: f64,
    },
    Thumb {
        pane: usize,
        generation: u64,
        idx: u32,
        w: u32,
        h: u32,
        px: Arc<Vec<Px>>,
        decode_ms: f64,
        probe_ms: f64,
    },
    ThumbFail {
        pane: usize,
        generation: u64,
        idx: u32,
    },
}

pub struct ScanReq {
    pub pane: usize,
    pub generation: u64,
    pub path: PathBuf,
}

pub struct MetaReq {
    pub pane: usize,
    pub generation: u64,
    pub dir: Arc<PathBuf>,
    /// `(entry index, NUL-terminated name)`
    pub items: Vec<(u32, Box<[u8]>)>,
}

pub struct ThumbReq {
    pub pane: usize,
    pub generation: u64,
    pub idx: u32,
    pub path: Arc<PathBuf>,
    pub mtime: i64,
    pub cw: u32,
    pub ch: u32,
}

// ---------------------------------------------------------------- cache

#[derive(PartialEq, Eq, Hash, Clone)]
struct CacheKey {
    path: Arc<PathBuf>,
    mtime: i64,
    w: u32,
    h: u32,
}

struct CacheEnt {
    px: Arc<Vec<Px>>,
    w: u32,
    h: u32,
    last: u64,
}

pub struct ThumbCache {
    map: HashMap<CacheKey, CacheEnt>,
    bytes: usize,
    pub budget: usize,
    tick: u64,
    pub hits: u64,
    pub misses: u64,
}

impl ThumbCache {
    pub fn new(budget: usize) -> Self {
        Self {
            map: HashMap::new(),
            bytes: 0,
            budget,
            tick: 0,
            hits: 0,
            misses: 0,
        }
    }

    pub fn get(
        &mut self,
        path: &Arc<PathBuf>,
        mtime: i64,
        w: u32,
        h: u32,
    ) -> Option<(Arc<Vec<Px>>, u32, u32)> {
        self.tick += 1;
        let k = CacheKey {
            path: path.clone(),
            mtime,
            w,
            h,
        };
        match self.map.get_mut(&k) {
            Some(e) => {
                e.last = self.tick;
                self.hits += 1;
                Some((e.px.clone(), e.w, e.h))
            }
            None => {
                self.misses += 1;
                None
            }
        }
    }

    pub fn put(&mut self, path: Arc<PathBuf>, mtime: i64, w: u32, h: u32, px: Vec<Px>) {
        self.tick += 1;
        let bytes = px.len() * 4;
        if bytes > self.budget {
            return;
        }
        let key = CacheKey { path, mtime, w, h };
        if let Some(old) = self.map.insert(
            key,
            CacheEnt {
                px: Arc::new(px),
                w,
                h,
                last: self.tick,
            },
        ) {
            self.bytes -= old.px.len() * 4;
        }
        self.bytes += bytes;
        // Evict oldest until under budget. Bounded, and the map is small.
        while self.bytes > self.budget && self.map.len() > 1 {
            let victim = self
                .map
                .iter()
                .min_by_key(|(_, e)| e.last)
                .map(|(k, _)| k.clone());
            if let Some(k) = victim {
                if let Some(e) = self.map.remove(&k) {
                    self.bytes -= e.px.len() * 4;
                }
            } else {
                break;
            }
        }
    }

    pub fn count(&self) -> usize {
        self.map.len()
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    pub fn hit_rate(&self) -> f64 {
        let t = self.hits + self.misses;
        if t == 0 {
            0.0
        } else {
            self.hits as f64 / t as f64
        }
    }
}

// ---------------------------------------------------------------- dispatcher

pub struct Work {
    pub tx: mpsc::Sender<Msg>,
    scan_tx: mpsc::Sender<ScanReq>,
    meta_tx: mpsc::Sender<MetaReq>,
    thumb_tx: mpsc::Sender<ThumbReq>,
    pub gens: Arc<Vec<AtomicU64>>,
    pub pending_thumbs: Arc<AtomicUsize>,
    pub cache: Arc<Mutex<ThumbCache>>,
    pub thumb_queue_cap: usize,
    pub stop: Arc<AtomicBool>,
}

impl Work {
    pub fn spawn(
        scan_workers: usize,
        meta_workers: usize,
        thumb_workers: usize,
        cache_budget: usize,
        thumb_queue_cap: usize,
    ) -> (Work, mpsc::Receiver<Msg>) {
        let (tx, rx) = mpsc::channel::<Msg>();
        let gens = Arc::new(vec![AtomicU64::new(0), AtomicU64::new(0)]);
        let pending_thumbs = Arc::new(AtomicUsize::new(0));
        let cache = Arc::new(Mutex::new(ThumbCache::new(cache_budget)));
        let stop = Arc::new(AtomicBool::new(false));

        // --- scan
        let (scan_tx, scan_rx) = mpsc::channel::<ScanReq>();
        let scan_rx = Arc::new(Mutex::new(scan_rx));
        for _ in 0..scan_workers {
            let rx = scan_rx.clone();
            let tx = tx.clone();
            let gens = gens.clone();
            std::thread::Builder::new()
                .name("ms-scan".into())
                .spawn(move || {
                    loop {
                        let req = match rx.lock().unwrap().recv() {
                            Ok(r) => r,
                            Err(_) => return,
                        };
                        if req.generation != gens[req.pane].load(Ordering::Relaxed) {
                            continue;
                        }
                        let t0 = Instant::now();
                        let (table, err) = match scan_dir(&req.path) {
                            Ok(t) => (t, None),
                            Err(e) => (NameTable::default(), Some(e)),
                        };
                        let enum_ms = t0.elapsed().as_secs_f64() * 1000.0;
                        let order: Vec<u32> = SortedIndex::build(&table).order.clone();
                        if tx
                            .send(Msg::Scanned {
                                pane: req.pane,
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

        // --- metadata
        let (meta_tx, meta_rx) = mpsc::channel::<MetaReq>();
        let meta_rx = Arc::new(Mutex::new(meta_rx));
        for _ in 0..meta_workers {
            let rx = meta_rx.clone();
            let tx = tx.clone();
            let gens = gens.clone();
            std::thread::Builder::new()
                .name("ms-meta".into())
                .spawn(move || {
                    loop {
                        let req = match rx.lock().unwrap().recv() {
                            Ok(r) => r,
                            Err(_) => return,
                        };
                        if req.generation != gens[req.pane].load(Ordering::Relaxed) {
                            continue;
                        }
                        let t0 = Instant::now();
                        let items = stat_batch(&req.dir, &req.items);
                        let meta_ms = t0.elapsed().as_secs_f64() * 1000.0;
                        if tx
                            .send(Msg::Meta {
                                pane: req.pane,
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

        // --- thumbnails
        let (thumb_tx, thumb_rx) = mpsc::channel::<ThumbReq>();
        let thumb_rx = Arc::new(Mutex::new(thumb_rx));
        for _ in 0..thumb_workers {
            let rx = thumb_rx.clone();
            let tx = tx.clone();
            let gens = gens.clone();
            let cache = cache.clone();
            let pending = pending_thumbs.clone();
            std::thread::Builder::new()
                .name("ms-thumb".into())
                .spawn(move || {
                    loop {
                        let req = match rx.lock().unwrap().recv() {
                            Ok(r) => r,
                            Err(_) => return,
                        };
                        pending.fetch_sub(1, Ordering::Relaxed);
                        if req.generation != gens[req.pane].load(Ordering::Relaxed) {
                            continue;
                        }
                        let (probe_ms, res) = decode_thumb(&req.path, req.cw, req.ch);
                        match res {
                            Ok((px, w, h, decode_ms)) => {
                                let arc = Arc::new(px);
                                cache.lock().unwrap().put(
                                    req.path.clone(),
                                    req.mtime,
                                    w,
                                    h,
                                    (*arc).clone(),
                                );
                                if tx
                                    .send(Msg::Thumb {
                                        pane: req.pane,
                                        generation: req.generation,
                                        idx: req.idx,
                                        w,
                                        h,
                                        px: arc,
                                        decode_ms,
                                        probe_ms,
                                    })
                                    .is_err()
                                {
                                    return;
                                }
                            }
                            Err(_) => {
                                if tx
                                    .send(Msg::ThumbFail {
                                        pane: req.pane,
                                        generation: req.generation,
                                        idx: req.idx,
                                    })
                                    .is_err()
                                {
                                    return;
                                }
                            }
                        }
                    }
                })
                .expect("spawn thumb worker");
        }

        (
            Work {
                tx,
                scan_tx,
                meta_tx,
                thumb_tx,
                gens,
                pending_thumbs,
                cache,
                thumb_queue_cap,
                stop,
            },
            rx,
        )
    }

    pub fn scan(&self, pane: usize, generation: u64, path: PathBuf) {
        let _ = self.scan_tx.send(ScanReq {
            pane,
            generation,
            path,
        });
    }

    pub fn meta(&self, req: MetaReq) {
        let _ = self.meta_tx.send(req);
    }

    /// Returns false when the bounded queue is full (caller retries next tick).
    pub fn thumb(&self, req: ThumbReq) -> bool {
        if self.pending_thumbs.load(Ordering::Relaxed) >= self.thumb_queue_cap {
            return false;
        }
        self.pending_thumbs.fetch_add(1, Ordering::Relaxed);
        if self.thumb_tx.send(req).is_err() {
            self.pending_thumbs.fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        true
    }

    pub fn bump_gen(&self, pane: usize) -> u64 {
        self.gens[pane].fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn pending(&self) -> usize {
        self.pending_thumbs.load(Ordering::Relaxed)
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

fn stat_batch(dir: &Arc<PathBuf>, items: &[(u32, Box<[u8]>)]) -> Vec<(u32, u64, i64)> {
    use millscale_io::{consts::*, fs, stat::Statx};
    let mut c = dir.as_os_str().as_encoded_bytes().to_vec();
    c.push(0);
    let fd =
        match unsafe { fs::openat(AT_FDCWD, c.as_ptr(), O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0) } {
            Ok(fd) => fd,
            Err(_) => return Vec::new(),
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
            out.push((*idx, stx.stx_size, stx.stx_mtime.tv_sec));
        }
    }
    let _ = fs::close(fd);
    out
}

// ---------------------------------------------------------------- thumbs

/// Read only the header to learn the dimensions. Cheap enough to do for every
/// visible cell, which is what lets the grid reserve layout without decoding.
fn probe_dims(path: &Path) -> Result<(u32, u32), String> {
    let reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    reader.into_dimensions().map_err(|e| e.to_string())
}

/// Decoded thumbnail plus source width/height and decode time, or an error.
type DecodedThumb = Result<(Vec<Px>, u32, u32, f64), String>;

fn decode_thumb(path: &Path, cw: u32, ch: u32) -> (f64, DecodedThumb) {
    let t0 = Instant::now();
    let dims = probe_dims(path);
    let probe_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let (iw, ih) = match dims {
        Ok(d) => d,
        Err(e) => return (probe_ms, Err(e)),
    };
    // Bound the decoder's allocation: 40 MP is ~120 MB as RGB8, and refusing
    // absurd dimensions is better than an OOM during a scroll.
    if iw == 0 || ih == 0 || (iw as u64) * (ih as u64) > 40_000_000 {
        return (probe_ms, Err("dimensions out of bounds".into()));
    }

    let t1 = Instant::now();
    let decoded = std::panic::catch_unwind(|| {
        let img = image::ImageReader::open(path)
            .ok()?
            .with_guessed_format()
            .ok()?
            .decode()
            .ok()?;
        Some(img.to_rgb8())
    });

    let rgb = match decoded {
        Ok(Some(rgb)) => rgb,
        _ => return (probe_ms, Err("decode failed".into())),
    };

    let scale = (cw as f64 / rgb.width() as f64).min(ch as f64 / rgb.height() as f64);
    let tw = ((rgb.width() as f64 * scale).round() as u32).clamp(1, cw);
    let th = ((rgb.height() as f64 * scale).round() as u32).clamp(1, ch);
    let small = image::imageops::thumbnail(&rgb, tw, th);
    drop(rgb);

    let mut px = Vec::with_capacity((tw * th) as usize);
    for p in small.pixels() {
        px.push((((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32) as Px);
    }
    let decode_ms = t1.elapsed().as_secs_f64() * 1000.0;
    (probe_ms, Ok((px, tw, th, decode_ms)))
}

pub fn meta_from(m: &Meta) -> (u64, i64) {
    (m.size, m.mtime)
}

pub fn thumb_state_ready() -> ThumbState {
    ThumbState::Ready
}
