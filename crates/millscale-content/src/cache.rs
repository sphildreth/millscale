//! Persistent thumbnail cache, owned by MillScale.
//!
//! Design constraints, in order:
//!
//! 1. **Self-healing.** Every entry carries a magic, a version, a header CRC and a
//!    payload CRC. Anything that fails validation is deleted and regenerated. There
//!    is no "clear your cache" instruction in the documentation, because there is
//!    nothing to clear.
//! 2. **Correct by construction.** The filename is a hash of the source path only,
//!    and the header records source size + mtime + geometry. A replaced image
//!    therefore misses and the entry is overwritten — no invalidation protocol.
//! 3. **Bounded.** A byte budget with LRU eviction, enforced on write.
//! 4. **Never on the UI thread.** All calls do file I/O and are made from workers.
//!
//! Layout: `<dir>/<ss>/<pathhash>-<w>x<h>.mst`, where `ss` is the first byte of the
//! hash. Sharding keeps directory sizes sane on 100k-photo collections.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

const MAGIC: &[u8; 4] = b"MST1";
/// Bumped whenever the header layout or CRC coverage changes. Older entries
/// fail validation and are removed by the normal self-healing path.
const VERSION: u16 = 9;
const HEADER: usize = 112;
const TMP_MAX_AGE_SECS: i64 = 3600;
/// Marker proving this directory belongs to Millscale. Without it the cache
/// refuses to sweep, evict or clear anything.
const MARKER: &str = ".millscale-cache";
const MARKER_TEXT: &[u8] = b"millscale thumbnail cache v1\n";
const MAX_ENTRY_BYTES: usize = 512 << 20;
static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct Key {
    pub path: PathBuf,
    pub hash: u64,
    pub src_size: u64,
    pub src_mtime: i64,
    /// Device/inode identity; 0 when the caller has no statx identity.
    pub src_dev: u64,
    pub src_ino: u64,
    pub tw: u32,
    pub th: u32,
    /// Video frame position in percent; part of the key so different positions
    /// do not alias in the persistent cache.
    pub pct: u8,
}

impl Key {
    pub fn new(path: &Path, size: u64, mtime: i64, tw: u32, th: u32, pct: u8) -> Self {
        Self {
            hash: hash_path(path),
            path: path.to_path_buf(),
            src_size: size,
            src_mtime: mtime,
            src_dev: 0,
            src_ino: 0,
            tw,
            th,
            pct,
        }
    }

    pub fn with_identity(mut self, dev: u64, ino: u64) -> Self {
        self.src_dev = dev;
        self.src_ino = ino;
        self
    }
}

/// Decoded pixels, stored dimensions, kind, duration, source dimensions and
/// the decoder's codec label. Codec text is part of the cache so a warm entry
/// shows the same metadata as a cold decode.
pub type CachedImage = (Vec<u32>, u32, u32, u8, u32, u32, u32, String);

/// FNV-1a. Fast, and only used to name a file; the header carries the same value
/// so a collision is detected rather than served.
pub fn hash_path(p: &Path) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in p.as_os_str().as_encoded_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x1000_0000_01b3);
    }
    h
}

// ---------------------------------------------------------------- crc32

fn crc_table() -> &'static [u32; 256] {
    use std::sync::OnceLock;
    static T: OnceLock<[u32; 256]> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = [0u32; 256];
        for i in 0..256u32 {
            let mut c = i;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            t[i as usize] = c;
        }
        t
    })
}

pub fn crc32(data: &[u8]) -> u32 {
    let t = crc_table();
    let mut c = 0xFFFF_FFFFu32;
    for b in data {
        c = t[((c ^ *b as u32) & 0xff) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

// ---------------------------------------------------------------- stats

#[derive(Default, Clone, Copy)]
pub struct CacheStats {
    pub trusted: bool,
    pub entries: usize,
    pub bytes: usize,
    pub hits: u64,
    pub misses: u64,
    pub corrupt: u64,
    pub stale: u64,
    pub writes: u64,
    pub evicted: u64,
    pub bytes_written: u64,
    pub bytes_read: u64,
    pub budget: usize,
}

pub struct Counters {
    hits: AtomicU64,
    misses: AtomicU64,
    corrupt: AtomicU64,
    stale: AtomicU64,
    writes: AtomicU64,
    evicted: AtomicU64,
    bytes_written: AtomicU64,
    bytes_read: AtomicU64,
}

impl Counters {
    fn new() -> Self {
        Self {
            hits: AtomicU64::new(0),
            misses: AtomicU64::new(0),
            corrupt: AtomicU64::new(0),
            stale: AtomicU64::new(0),
            writes: AtomicU64::new(0),
            evicted: AtomicU64::new(0),
            bytes_written: AtomicU64::new(0),
            bytes_read: AtomicU64::new(0),
        }
    }
    fn bump(a: &AtomicU64, n: u64) {
        a.fetch_add(n, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------- cache

struct Ent {
    bytes: u64,
    last: u64,
    path: PathBuf,
}

pub struct DiskCache {
    dir: PathBuf,
    budget: usize,
    idx: Mutex<Idx>,
    c: Counters,
    tick: AtomicU64,
    /// False when the directory is absent/unwritable or was not created by
    /// Millscale. In that state reads and writes are disabled and nothing is
    /// ever deleted.
    trusted: bool,
    /// `true` once the startup shard sweep has finished. `open_async` starts a
    /// background sweep so the first window paint never waits for it.
    sweep_done: (Mutex<bool>, Condvar),
}

type EntryId = (u64, u32, u32, u8);

struct Idx {
    map: HashMap<EntryId, Ent>,
    bytes: usize,
}

impl DiskCache {
    pub fn open(dir: PathBuf, budget: usize) -> Self {
        let trusted = prepare_owned_dir(&dir);
        let cache = Self {
            dir,
            budget,
            idx: Mutex::new(Idx {
                map: HashMap::new(),
                bytes: 0,
            }),
            c: Counters::new(),
            tick: AtomicU64::new(1),
            trusted,
            sweep_done: (Mutex::new(false), Condvar::new()),
        };
        if trusted {
            cache.sweep();
        } else {
            cache.mark_sweep_done();
        }
        cache
    }

    /// Open with the shard sweep on a background thread. `get()` and `put()`
    /// work immediately; eviction and temp cleanup finish behind the first
    /// frame instead of blocking it on tens of thousands of syscalls.
    pub fn open_async(dir: PathBuf, budget: usize) -> Arc<Self> {
        let trusted = prepare_owned_dir(&dir);
        let cache = Arc::new(Self {
            dir,
            budget,
            idx: Mutex::new(Idx {
                map: HashMap::new(),
                bytes: 0,
            }),
            c: Counters::new(),
            tick: AtomicU64::new(1),
            trusted,
            sweep_done: (Mutex::new(false), Condvar::new()),
        });
        if !trusted {
            cache.mark_sweep_done();
            return cache;
        }
        let worker = cache.clone();
        match std::thread::Builder::new()
            .name("ms-cache-sweep".into())
            .spawn(move || worker.sweep_merging())
        {
            Ok(_) => {}
            Err(_) => cache.mark_sweep_done(),
        }
        cache
    }

    /// Wait for the asynchronous sweep, for deterministic tests and orderly
    /// shutdown. Returns immediately when the synchronous `open` was used.
    pub fn wait_for_sweep(&self) {
        let (lock, cv) = &self.sweep_done;
        if let Ok(mut done) = lock.lock() {
            while !*done {
                done = match cv.wait(done) {
                    Ok(g) => g,
                    Err(_) => return,
                };
            }
        }
    }

    fn mark_sweep_done(&self) {
        let (lock, cv) = &self.sweep_done;
        if let Ok(mut done) = lock.lock() {
            *done = true;
        }
        cv.notify_all();
    }

    pub fn trusted(&self) -> bool {
        self.trusted
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn set_budget(&mut self, b: usize) {
        self.budget = b;
        self.enforce();
    }

    /// Startup maintenance: drop leftover temp files and bring the cache under
    /// budget. Also learns what is already there so eviction is cheap later.
    /// Only Millscale-owned shard directories are touched; foreign files and
    /// symlinks are left alone.
    pub fn sweep(&self) {
        if !self.trusted {
            self.mark_sweep_done();
            return;
        }
        if let Some(map) = self.scan_shards()
            && let Ok(mut idx) = self.idx.lock()
        {
            idx.map = map;
            idx.bytes = idx.map.values().map(|e| e.bytes as usize).sum();
        }
        self.enforce();
        self.mark_sweep_done();
    }

    /// Background variant of [`DiskCache::sweep`]. Scans without holding the
    /// index lock, then merges scanned entries so a fresher entry written by a
    /// concurrent `put()` during startup is never overwritten.
    fn sweep_merging(&self) {
        if !self.trusted {
            self.mark_sweep_done();
            return;
        }
        if let Some(scanned) = self.scan_shards()
            && let Ok(mut idx) = self.idx.lock()
        {
            for (id, ent) in scanned {
                idx.map.entry(id).or_insert(ent);
            }
            idx.bytes = idx.map.values().map(|e| e.bytes as usize).sum();
        }
        self.enforce();
        self.mark_sweep_done();
    }

    /// Scan owned shard directories and classify entries. Performs no index
    /// locking; the caller decides whether to replace or merge the result.
    fn scan_shards(&self) -> Option<HashMap<EntryId, Ent>> {
        let now = now_secs();
        let mut map: HashMap<EntryId, Ent> = HashMap::new();
        let shards = fs::read_dir(&self.dir).ok()?;
        for shard in shards.flatten() {
            let sp = shard.path();
            let Some(name) = sp.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_shard_name(name) {
                continue;
            }
            let Ok(sm) = fs::symlink_metadata(&sp) else {
                continue;
            };
            if !sm.file_type().is_dir() || sm.file_type().is_symlink() {
                continue;
            }
            let Ok(files) = fs::read_dir(&sp) else {
                continue;
            };
            for f in files.flatten() {
                let p = f.path();
                let name = f.file_name().to_string_lossy().to_string();
                let Ok(fm) = fs::symlink_metadata(&p) else {
                    continue;
                };
                if !fm.file_type().is_file() {
                    continue;
                }
                if name.ends_with(".tmp") {
                    if mtime_secs(&fm) + TMP_MAX_AGE_SECS < now {
                        let _ = fs::remove_file(&p);
                    }
                    continue;
                }
                // Files written before frame-position keys (no `pNN` suffix) can
                // never be reached again; remove them while sweeping an owned
                // cache rather than leaking budget.
                let stem = name.strip_suffix(".mst").unwrap_or("");
                if stem.is_empty() || !stem.contains('p') {
                    let _ = fs::remove_file(&p);
                    continue;
                }
                let Some(id) = parse_entry_name(&name) else {
                    continue;
                };
                let size = fm.len() as usize;
                map.insert(
                    id,
                    Ent {
                        bytes: size as u64,
                        last: mtime_secs(&fm).max(0) as u64,
                        path: p.clone(),
                    },
                );
            }
        }
        Some(map)
    }

    fn path_for(&self, key: &Key) -> PathBuf {
        let h = format!("{:016x}", key.hash);
        self.dir
            .join(&h[0..2])
            .join(format!("{h}-{}x{}p{}.mst", key.tw, key.th, key.pct))
    }

    /// Returns the pixels **and the dimensions they were stored with**, which may
    /// be smaller than `key.tw`/`key.th` because the image was aspect-fitted.
    /// Returns pixels, dimensions, kind (0 image / 1 video) and duration in ms.
    pub fn get(&self, key: &Key) -> Option<CachedImage> {
        if !self.trusted {
            Counters::bump(&self.c.misses, 1);
            return None;
        }
        let p = self.path_for(key);
        let id = entry_id(key);
        let mut f = match fs::File::open(&p) {
            Ok(f) => f,
            Err(_) => {
                Counters::bump(&self.c.misses, 1);
                return None;
            }
        };
        let Ok(meta) = f.metadata() else {
            Counters::bump(&self.c.misses, 1);
            return None;
        };
        if !meta.is_file() || meta.len() < HEADER as u64 {
            self.discard(&p, id);
            Counters::bump(&self.c.misses, 1);
            return None;
        }
        let mut hdr = [0u8; HEADER];
        if f.read_exact(&mut hdr).is_err() {
            self.discard(&p, id);
            Counters::bump(&self.c.misses, 1);
            return None;
        }
        if &hdr[0..4] != MAGIC {
            self.discard(&p, id);
            Counters::bump(&self.c.corrupt, 1);
            Counters::bump(&self.c.misses, 1);
            return None;
        }
        let ver = u16::from_le_bytes([hdr[4], hdr[5]]);
        let tw = u32::from_le_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]);
        let th = u32::from_le_bytes([hdr[12], hdr[13], hdr[14], hdr[15]]);
        let pw = u32::from_le_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]);
        let ph = u32::from_le_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]);
        let src_size = u64::from_le_bytes(hdr[24..32].try_into().unwrap());
        let src_mtime = i64::from_le_bytes(hdr[32..40].try_into().unwrap());
        let path_hash = u64::from_le_bytes(hdr[40..48].try_into().unwrap());
        let payload_len = u32::from_le_bytes([hdr[48], hdr[49], hdr[50], hdr[51]]) as usize;
        let crc_payload = u32::from_le_bytes([hdr[52], hdr[53], hdr[54], hdr[55]]);
        let crc_header = u32::from_le_bytes([hdr[56], hdr[57], hdr[58], hdr[59]]);
        let kind = hdr[6];
        let duration_ms = u32::from_le_bytes([hdr[60], hdr[61], hdr[62], hdr[63]]);
        let pct = hdr[7];
        let src_w = u32::from_le_bytes([hdr[64], hdr[65], hdr[66], hdr[67]]);
        let src_h = u32::from_le_bytes([hdr[68], hdr[69], hdr[70], hdr[71]]);
        let src_dev = u64::from_le_bytes(hdr[96..104].try_into().unwrap());
        let src_ino = u64::from_le_bytes(hdr[104..112].try_into().unwrap());
        let codec_len = hdr[72] as usize;
        let codec = if codec_len <= 23 {
            String::from_utf8_lossy(&hdr[73..73 + codec_len]).into_owned()
        } else {
            String::new()
        };

        // Validate everything before allocating or reading the payload. A corrupt
        // header cannot make us read an arbitrary amount of data.
        let bad_header = header_crc(&hdr) != crc_header
            || ver != VERSION
            || pw == 0
            || ph == 0
            || (pw as usize).saturating_mul(ph as usize).saturating_mul(4) != payload_len
            || codec_len > 23
            || payload_len > self.budget
            || payload_len > MAX_ENTRY_BYTES
            || meta.len() != (HEADER + payload_len) as u64;
        if bad_header {
            self.discard(&p, id);
            Counters::bump(&self.c.corrupt, 1);
            Counters::bump(&self.c.misses, 1);
            return None;
        }
        // Stale: same file path, different content or a different target.
        if path_hash != key.hash
            || src_size != key.src_size
            || src_mtime != key.src_mtime
            || (key.src_ino != 0 && (src_dev != key.src_dev || src_ino != key.src_ino))
            || tw != key.tw
            || th != key.th
            || pct != key.pct
        {
            self.discard(&p, id);
            Counters::bump(&self.c.stale, 1);
            Counters::bump(&self.c.misses, 1);
            return None;
        }
        let mut payload = vec![0u8; payload_len];
        if f.read_exact(&mut payload).is_err() {
            self.discard(&p, id);
            Counters::bump(&self.c.corrupt, 1);
            Counters::bump(&self.c.misses, 1);
            return None;
        }
        if crc32(&payload) != crc_payload {
            self.discard(&p, id);
            Counters::bump(&self.c.corrupt, 1);
            Counters::bump(&self.c.misses, 1);
            return None;
        }
        Counters::bump(&self.c.bytes_read, (HEADER + payload_len) as u64);

        let mut px = Vec::with_capacity((pw * ph) as usize);
        for c in payload.as_chunks::<4>().0 {
            px.push(u32::from_le_bytes(*c));
        }

        let t = self.tick.fetch_add(1, Ordering::Relaxed);
        let id = entry_id(key);
        if let Ok(mut idx) = self.idx.lock()
            && let Some(e) = idx.map.get_mut(&id)
        {
            e.last = t;
        }
        Counters::bump(&self.c.hits, 1);
        Some((px, pw, ph, kind, duration_ms, src_w, src_h, codec))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn put(
        &self,
        key: &Key,
        pw: u32,
        ph: u32,
        px: &[u32],
        kind: u8,
        duration_ms: u32,
        src_w: u32,
        src_h: u32,
        codec: &str,
    ) {
        if !self.trusted || px.is_empty() {
            return;
        }
        let payload_len = px.len() * 4;
        if HEADER + payload_len > self.budget {
            return; // one entry larger than the whole budget is not worth caching
        }
        let mut payload = Vec::with_capacity(payload_len);
        for v in px {
            payload.extend_from_slice(&v.to_le_bytes());
        }
        let mut hdr = [0u8; HEADER];
        hdr[0..4].copy_from_slice(MAGIC);
        hdr[4..6].copy_from_slice(&VERSION.to_le_bytes());
        hdr[8..12].copy_from_slice(&key.tw.to_le_bytes());
        hdr[12..16].copy_from_slice(&key.th.to_le_bytes());
        hdr[16..20].copy_from_slice(&pw.to_le_bytes());
        hdr[20..24].copy_from_slice(&ph.to_le_bytes());
        hdr[24..32].copy_from_slice(&key.src_size.to_le_bytes());
        hdr[32..40].copy_from_slice(&key.src_mtime.to_le_bytes());
        hdr[40..48].copy_from_slice(&key.hash.to_le_bytes());
        hdr[48..52].copy_from_slice(&(payload_len as u32).to_le_bytes());
        hdr[52..56].copy_from_slice(&crc32(&payload).to_le_bytes());
        hdr[6] = kind;
        hdr[7] = key.pct;
        hdr[60..64].copy_from_slice(&duration_ms.to_le_bytes());
        hdr[64..68].copy_from_slice(&src_w.to_le_bytes());
        hdr[68..72].copy_from_slice(&src_h.to_le_bytes());
        hdr[96..104].copy_from_slice(&key.src_dev.to_le_bytes());
        hdr[104..112].copy_from_slice(&key.src_ino.to_le_bytes());
        let cb = codec.as_bytes();
        let cb = &cb[..cb.len().min(23)];
        hdr[72] = cb.len() as u8;
        hdr[73..73 + cb.len()].copy_from_slice(cb);
        let hcrc = header_crc(&hdr);
        hdr[56..60].copy_from_slice(&hcrc.to_le_bytes());

        let p = self.path_for(key);
        let Some(dir) = p.parent() else { return };
        if fs::create_dir_all(dir).is_err() {
            return;
        }
        // Refuse to write through a symlinked shard planted inside the cache.
        let Ok(sm) = fs::symlink_metadata(dir) else {
            return;
        };
        if !sm.file_type().is_dir() || sm.file_type().is_symlink() {
            return;
        }
        let mut tmp = PathBuf::new();
        let mut file = None;
        for _ in 0..8 {
            let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            tmp = dir.join(format!(
                "{:016x}-{}x{}p{}.{}.{}.tmp",
                key.hash,
                key.tw,
                key.th,
                key.pct,
                std::process::id(),
                n
            ));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)
            {
                Ok(f) => {
                    file = Some(f);
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return,
            }
        }
        let Some(mut f) = file else { return };
        let ok = (|| -> std::io::Result<()> {
            f.write_all(&hdr)?;
            f.write_all(&payload)?;
            f.sync_data()?;
            drop(f);
            fs::rename(&tmp, &p)?;
            Ok(())
        })();
        if ok.is_err() {
            let _ = fs::remove_file(&tmp);
            return;
        }

        let total = HEADER + payload_len;
        let t = self.tick.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut idx) = self.idx.lock() {
            if let Some(old) = idx.map.insert(
                entry_id(key),
                Ent {
                    bytes: total as u64,
                    last: t,
                    path: p.clone(),
                },
            ) {
                idx.bytes -= old.bytes as usize;
            }
            idx.bytes += total;
        }
        Counters::bump(&self.c.writes, 1);
        Counters::bump(&self.c.bytes_written, total as u64);
        self.enforce();
    }

    fn discard(&self, p: &Path, id: EntryId) {
        if !self.trusted || !inside_cache(&self.dir, p) {
            return;
        }
        let _ = fs::remove_file(p);
        if let Ok(mut idx) = self.idx.lock()
            && let Some(e) = idx.map.remove(&id)
        {
            idx.bytes -= e.bytes as usize;
        }
    }

    /// Evict least-recently-used entries until under budget. Bounded by the
    /// in-memory index, so no directory walk is needed on the hot path.
    fn enforce(&self) {
        let mut victims: Vec<PathBuf> = Vec::new();
        {
            let mut idx = match self.idx.lock() {
                Ok(i) => i,
                Err(_) => return,
            };
            while idx.bytes > self.budget && idx.map.len() > 1 {
                let victim = idx
                    .map
                    .iter()
                    .min_by_key(|(_, e)| e.last)
                    .map(|(k, e)| (*k, e.bytes, e.path.clone()));
                match victim {
                    Some((id, bytes, path)) => {
                        idx.map.remove(&id);
                        idx.bytes -= bytes as usize;
                        victims.push(path);
                        Counters::bump(&self.c.evicted, 1);
                    }
                    None => break,
                }
            }
        }
        for v in victims {
            if inside_cache(&self.dir, &v) {
                let _ = fs::remove_file(v);
            }
        }
    }

    /// Remove only Millscale shard directories and cache files. The cache root
    /// must carry the ownership marker; foreign files, symlinks and unrelated
    /// directories are never traversed or deleted.
    pub fn clear(&self) {
        if !self.trusted {
            return;
        }
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            let name = match p.file_name().and_then(|s| s.to_str()) {
                Some(n) => n,
                None => continue,
            };
            if name == MARKER {
                continue;
            }
            let Ok(md) = fs::symlink_metadata(&p) else {
                continue;
            };
            if md.file_type().is_symlink() {
                continue;
            }
            if md.file_type().is_dir() {
                if is_shard_name(name) {
                    let _ = fs::remove_dir_all(&p);
                }
            } else if name.ends_with(".mst") || name.ends_with(".tmp") {
                let _ = fs::remove_file(&p);
            }
        }
        if let Ok(mut idx) = self.idx.lock() {
            idx.map.clear();
            idx.bytes = 0;
        }
    }

    pub fn stats(&self) -> CacheStats {
        let (entries, bytes) = match self.idx.lock() {
            Ok(i) => (i.map.len(), i.bytes),
            Err(_) => (0, 0),
        };
        CacheStats {
            trusted: self.trusted,
            entries,
            bytes,
            hits: self.c.hits.load(Ordering::Relaxed),
            misses: self.c.misses.load(Ordering::Relaxed),
            corrupt: self.c.corrupt.load(Ordering::Relaxed),
            stale: self.c.stale.load(Ordering::Relaxed),
            writes: self.c.writes.load(Ordering::Relaxed),
            evicted: self.c.evicted.load(Ordering::Relaxed),
            bytes_written: self.c.bytes_written.load(Ordering::Relaxed),
            bytes_read: self.c.bytes_read.load(Ordering::Relaxed),
            budget: self.budget,
        }
    }
}

fn entry_id(key: &Key) -> EntryId {
    (key.hash, key.tw, key.th, key.pct)
}

fn prepare_owned_dir(dir: &Path) -> bool {
    if let Ok(md) = fs::symlink_metadata(dir) {
        if md.file_type().is_symlink() || !md.is_dir() {
            return false;
        }
    } else {
        if fs::create_dir_all(dir).is_err() {
            return false;
        }
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    let marker = dir.join(MARKER);
    match fs::read(&marker) {
        Ok(text) => text == MARKER_TEXT,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // A directory is adopted only if it is empty or already has exactly
            // the shape this cache creates. Never adopt an arbitrary directory.
            let empty = fs::read_dir(dir)
                .map(|mut it| it.next().is_none())
                .unwrap_or(false);
            if !empty && !looks_like_owned_cache(dir) {
                return false;
            }
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&marker)
            {
                Ok(mut f) => f.write_all(MARKER_TEXT).is_ok(),
                Err(_) => false,
            }
        }
        Err(_) => false,
    }
}

fn looks_like_owned_cache(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for e in entries.flatten() {
        let p = e.path();
        let Some(name) = p.file_name().and_then(|s| s.to_str()) else {
            return false;
        };
        let Ok(md) = fs::symlink_metadata(&p) else {
            return false;
        };
        if md.file_type().is_symlink() {
            return false;
        }
        if md.file_type().is_dir() {
            if !is_shard_name(name) {
                return false;
            }
            let Ok(files) = fs::read_dir(&p) else {
                return false;
            };
            for f in files.flatten() {
                let n = f.file_name().to_string_lossy().to_string();
                if !n.ends_with(".mst") && !n.ends_with(".tmp") {
                    return false;
                }
            }
        } else if !name.ends_with(".mst") && !name.ends_with(".tmp") {
            return false;
        }
    }
    true
}

fn is_shard_name(s: &str) -> bool {
    s.len() == 2 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Accepted entry filename: `<16 hex>-<w>x<h>.mst`.
fn parse_entry_name(s: &str) -> Option<EntryId> {
    let stem = s.strip_suffix(".mst")?;
    let (hash, rest) = stem.split_once('-')?;
    if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let (w, rest) = rest.split_once('x')?;
    let (h, pct) = match rest.split_once('p') {
        Some((h, p)) => (h, p),
        None => (rest, "0"),
    };
    if w.is_empty()
        || h.is_empty()
        || pct.is_empty()
        || !w.bytes().all(|b| b.is_ascii_digit())
        || !h.bytes().all(|b| b.is_ascii_digit())
        || !pct.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((
        u64::from_str_radix(hash, 16).ok()?,
        w.parse().ok()?,
        h.parse().ok()?,
        pct.parse().ok()?,
    ))
}

fn inside_cache(root: &Path, p: &Path) -> bool {
    p.starts_with(root) && p != root
}

/// CRC over the whole header with the checksum field zeroed, so `kind` and
/// `duration_ms` are covered too.
fn header_crc(hdr: &[u8; HEADER]) -> u32 {
    let mut copy = *hdr;
    copy[56..60].fill(0);
    crc32(&copy)
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn mtime_secs(m: &fs::Metadata) -> i64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicU32;

    static SEQ: AtomicU32 = AtomicU32::new(1);

    fn root(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "ms-cache-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&p);
        p
    }

    fn key(path: &Path) -> Key {
        Key::new(path, 10, 20, 64, 48, 15)
    }

    #[test]
    fn fresh_directory_is_marked_and_trusted() {
        let r = root("fresh");
        let c = DiskCache::open(r.clone(), 1 << 20);
        assert!(c.trusted());
        assert_eq!(fs::read(r.join(MARKER)).unwrap(), MARKER_TEXT);
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn foreign_directory_is_never_adopted_swept_or_cleared() {
        let r = root("foreign");
        fs::create_dir_all(&r).unwrap();
        let keep = r.join("precious.txt");
        fs::write(&keep, b"do not delete").unwrap();
        fs::create_dir_all(r.join("aa")).unwrap();
        fs::write(r.join("aa").join("keep.bin"), b"keep").unwrap();
        let c = DiskCache::open(r.clone(), 1 << 20);
        assert!(!c.trusted());
        let k = key(Path::new("/tmp/whatever.jpg"));
        c.put(&k, 2, 2, &[1, 2, 3, 4], 0, 0, 4, 4, "");
        assert!(c.get(&k).is_none());
        c.clear();
        assert!(keep.exists());
        assert!(r.join("aa/keep.bin").exists());
        assert!(!r.join(MARKER).exists());
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn clear_removes_only_owned_shards_and_entries() {
        let r = root("clear");
        let c = DiskCache::open(r.clone(), 1 << 20);
        let k = key(Path::new("/tmp/a.jpg"));
        c.put(&k, 2, 2, &[1, 2, 3, 4], 0, 0, 4, 4, "");
        assert!(c.get(&k).is_some());
        let foreign = r.join("notes.txt");
        fs::write(&foreign, b"user file inside a cache root").unwrap();
        // A symlinked shard must not be traversed or deleted.
        let outside = root("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("survive"), b"x").unwrap();
        std::os::unix::fs::symlink(&outside, r.join("bb")).unwrap();
        c.clear();
        assert!(foreign.exists());
        assert!(outside.join("survive").exists());
        assert!(
            fs::symlink_metadata(r.join("bb"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        let _ = fs::remove_dir_all(&r);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn corrupt_and_truncated_entries_self_heal() {
        let r = root("corrupt");
        let c = DiskCache::open(r.clone(), 1 << 20);
        let k = key(Path::new("/tmp/b.jpg"));
        c.put(&k, 2, 2, &[1, 2, 3, 4], 0, 0, 4, 4, "");
        let p = c.path_for(&k);
        assert!(p.exists());
        let bytes = fs::read(&p).unwrap();
        fs::write(&p, &bytes[..HEADER + 2]).unwrap();
        assert!(c.get(&k).is_none());
        assert!(!p.exists());
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn oversized_payload_length_is_rejected_before_reading() {
        let r = root("oversize");
        let c = DiskCache::open(r.clone(), 1 << 20);
        let k = key(Path::new("/tmp/c.jpg"));
        c.put(&k, 2, 2, &[1, 2, 3, 4], 0, 0, 4, 4, "");
        let p = c.path_for(&k);
        let mut bytes = fs::read(&p).unwrap();
        let mut hdr: [u8; HEADER] = bytes[..HEADER].try_into().unwrap();
        hdr[48..52].copy_from_slice(&(u32::MAX).to_le_bytes());
        let hcrc = header_crc(&hdr);
        hdr[56..60].copy_from_slice(&hcrc.to_le_bytes());
        bytes[..HEADER].copy_from_slice(&hdr);
        fs::write(&p, &bytes).unwrap();
        assert!(c.get(&k).is_none());
        assert!(!p.exists());
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn concurrent_writers_publish_a_complete_entry() {
        let r = root("concurrent");
        let c = Arc::new(DiskCache::open(r.clone(), 1 << 20));
        let k = Arc::new(key(Path::new("/tmp/d.jpg")));
        let mut handles = Vec::new();
        for i in 0..4u32 {
            let c = c.clone();
            let k = k.clone();
            handles.push(std::thread::spawn(move || {
                for _ in 0..8 {
                    let px = [i, i + 1, i + 2, i + 3];
                    c.put(&k, 2, 2, &px, 0, 0, 4, 4, "");
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let (px, w, h, kind, _dur, _sw, _sh, codec) =
            c.get(&k).expect("a complete entry must survive");
        assert!(codec.is_empty());
        assert_eq!((w, h, kind), (2, 2, 0));
        assert_eq!(px.len(), 4);
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn legacy_shard_directory_is_adopted_after_marker_check() {
        let r = root("legacy");
        fs::create_dir_all(r.join("ab")).unwrap();
        fs::write(r.join("ab").join("0123456789abcdef-64x48.mst"), b"old").unwrap();
        let c = DiskCache::open(r.clone(), 1 << 20);
        assert!(c.trusted());
        assert!(fs::read(r.join(MARKER)).unwrap() == MARKER_TEXT);
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn different_frame_positions_do_not_alias() {
        let r = root("pct");
        let c = DiskCache::open(r.clone(), 1 << 20);
        let src = Path::new("/tmp/e.jpg");
        let a = Key::new(src, 10, 20, 64, 48, 15);
        let b = Key::new(src, 10, 20, 64, 48, 50);
        c.put(&a, 2, 2, &[1, 2, 3, 4], 1, 1000, 320, 180, "h264");
        c.put(&b, 2, 2, &[9, 9, 9, 9], 1, 1000, 320, 180, "h264");
        assert_ne!(c.path_for(&a), c.path_for(&b));
        let (pa, _, _, _, dur_a, sw, sh, ca) = c.get(&a).expect("pct 15 entry");
        let (pb, _, _, _, _, _, _, cb) = c.get(&b).expect("pct 50 entry");
        assert_eq!(pa, vec![1, 2, 3, 4]);
        assert_eq!(pb, vec![9, 9, 9, 9]);
        assert_eq!((dur_a, sw, sh), (1000, 320, 180));
        assert_eq!((ca.as_str(), cb.as_str()), ("h264", "h264"));
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn symlinked_cache_root_is_refused() {
        let target = root("linktarget");
        fs::create_dir_all(&target).unwrap();
        let link = root("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let c = DiskCache::open(link.clone(), 1 << 20);
        assert!(!c.trusted());
        let _ = fs::remove_file(&link);
        let _ = fs::remove_dir_all(&target);
    }

    #[test]
    fn codec_text_survives_round_trip() {
        let r = root("codec");
        let c = DiskCache::open(r.clone(), 1 << 20);
        let k = key(Path::new("/tmp/video.mp4"));
        c.put(&k, 2, 2, &[1, 2, 3, 4], 1, 4200, 1920, 1080, "avc1");
        let (_, _, _, kind, dur, sw, sh, codec) = c.get(&k).expect("entry");
        assert_eq!((kind, dur, sw, sh), (1, 4200, 1920, 1080));
        assert_eq!(codec, "avc1");
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn deleted_cache_directory_is_recreated_and_usable() {
        let r = root("deleted");
        let c = DiskCache::open(r.clone(), 1 << 20);
        let k = key(Path::new("/tmp/deleted.jpg"));
        c.put(&k, 2, 2, &[1, 2, 3, 4], 0, 0, 4, 4, "");
        assert!(c.get(&k).is_some());
        fs::remove_dir_all(&r).unwrap();
        // The old instance treats the loss as a miss, never as corruption of the
        // source. A new instance recreates the owned directory automatically.
        assert!(c.get(&k).is_none());
        let c2 = DiskCache::open(r.clone(), 1 << 20);
        assert!(c2.trusted());
        c2.put(&k, 2, 2, &[5, 6, 7, 8], 0, 0, 4, 4, "");
        assert_eq!(c2.get(&k).expect("recreated entry").0, vec![5, 6, 7, 8]);
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn unwritable_shard_is_a_non_fatal_write_failure() {
        // root bypasses mode bits, so the fixture cannot make the shard
        // unwritable in a root container (the Fedora CI job).
        if millscale_sys::fs::geteuid() == 0 {
            eprintln!("skipping unwritable-shard test as root");
            return;
        }
        let r = root("readonly");
        let c = DiskCache::open(r.clone(), 1 << 20);
        let k = key(Path::new("/tmp/ro.jpg"));
        let p = c.path_for(&k);
        let dir = p.parent().unwrap().to_path_buf();
        fs::create_dir_all(&dir).unwrap();
        let old = fs::metadata(&dir).unwrap().permissions();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        c.put(&k, 2, 2, &[1, 2, 3, 4], 0, 0, 4, 4, "");
        assert!(c.get(&k).is_none());
        assert_eq!(c.stats().writes, 0);
        fs::set_permissions(&dir, old).unwrap();
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn stale_decoder_version_is_discarded_not_served() {
        let r = root("version");
        let c = DiskCache::open(r.clone(), 1 << 20);
        let k = key(Path::new("/tmp/oldversion.jpg"));
        c.put(&k, 2, 2, &[1, 2, 3, 4], 0, 0, 4, 4, "");
        let p = c.path_for(&k);
        let mut bytes = fs::read(&p).unwrap();
        bytes[4..6].copy_from_slice(&(VERSION - 1).to_le_bytes());
        fs::write(&p, bytes).unwrap();
        assert!(c.get(&k).is_none(), "old decoder output must not be served");
        assert!(!p.exists(), "stale entry must be removed by self-healing");
        assert!(c.stats().corrupt >= 1);
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn source_identity_mismatch_is_stale() {
        let r = root("identity");
        let c = DiskCache::open(r.clone(), 1 << 20);
        let k = key(Path::new("/tmp/identity.jpg")).with_identity(7, 99);
        c.put(&k, 2, 2, &[1, 2, 3, 4], 0, 0, 4, 4, "");
        assert!(c.get(&k).is_some());
        let changed = key(Path::new("/tmp/identity.jpg")).with_identity(7, 100);
        assert!(c.get(&changed).is_none(), "inode change must miss");
        assert!(c.stats().stale >= 1);
        let _ = fs::remove_dir_all(&r);
    }
    #[test]
    fn open_async_serves_hits_immediately_and_enforces_budget_in_background() {
        use std::time::{Duration, SystemTime};
        let r = root("async");
        let big = 4 << 20;
        let c = DiskCache::open(r.clone(), big);
        let keys: Vec<Key> = (0..4)
            .map(|i| key(Path::new(&format!("/tmp/async-{i}.jpg"))))
            .collect();
        let px = vec![0xffab_cdefu32; 64 * 64];
        for k in &keys {
            c.put(k, 64, 64, &px, 0, 0, 64, 64, "");
        }
        let shard = c.path_for(&keys[0]).parent().unwrap().to_path_buf();
        drop(c);
        let stale = shard.join("stale.tmp");
        fs::write(&stale, b"partial").unwrap();
        let old = SystemTime::now() - Duration::from_secs(7200);
        fs::File::options()
            .write(true)
            .open(&stale)
            .unwrap()
            .set_modified(old)
            .unwrap();

        let small = 24 << 10; // fits one 64×64 entry, not four
        let cache = DiskCache::open_async(r.clone(), small);
        assert!(cache.trusted());
        // The index is empty until the sweep finishes, but the file is served
        // immediately because reads validate the on-disk entry directly.
        assert!(
            cache.get(&keys[0]).is_some(),
            "a warm entry must be served before the sweep completes"
        );
        cache.wait_for_sweep();
        assert!(
            cache.stats().bytes <= small,
            "the background sweep must enforce the byte budget"
        );
        assert!(!stale.exists(), "stale .tmp files are removed by the sweep");
        let _ = fs::remove_dir_all(&r);
    }
}
