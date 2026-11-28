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
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

const MAGIC: &[u8; 4] = b"MST1";
const VERSION: u16 = 3;
const HEADER: usize = 64;
const TMP_MAX_AGE_SECS: i64 = 3600;

#[derive(Clone, Debug)]
pub struct Key {
    pub path: PathBuf,
    pub hash: u64,
    pub src_size: u64,
    pub src_mtime: i64,
    pub tw: u32,
    pub th: u32,
}

impl Key {
    pub fn new(path: &Path, size: u64, mtime: i64, tw: u32, th: u32) -> Self {
        Self {
            hash: hash_path(path),
            path: path.to_path_buf(),
            src_size: size,
            src_mtime: mtime,
            tw,
            th,
        }
    }
}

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
}

struct Idx {
    map: HashMap<u64, Ent>,
    bytes: usize,
}

impl DiskCache {
    pub fn open(dir: PathBuf, budget: usize) -> Self {
        let _ = fs::create_dir_all(&dir);
        let cache = Self {
            dir,
            budget,
            idx: Mutex::new(Idx {
                map: HashMap::new(),
                bytes: 0,
            }),
            c: Counters::new(),
            tick: AtomicU64::new(1),
        };
        cache.sweep();
        cache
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
    pub fn sweep(&self) {
        let now = now_secs();
        let mut total = 0usize;
        let mut map: HashMap<u64, Ent> = HashMap::new();
        if let Ok(shards) = fs::read_dir(&self.dir) {
            for shard in shards.flatten() {
                let sp = shard.path();
                if !sp.is_dir() {
                    continue;
                }
                if let Ok(files) = fs::read_dir(&sp) {
                    for f in files.flatten() {
                        let p = f.path();
                        let name = f.file_name().to_string_lossy().to_string();
                        let meta = match f.metadata() {
                            Ok(m) => m,
                            Err(_) => continue,
                        };
                        if name.ends_with(".tmp") {
                            if mtime_secs(&meta) + TMP_MAX_AGE_SECS < now {
                                let _ = fs::remove_file(&p);
                            }
                            continue;
                        }
                        if !name.ends_with(".mst") {
                            continue;
                        }
                        let size = meta.len() as usize;
                        total += size;
                        if let Some(h) = name
                            .split('-')
                            .next()
                            .and_then(|s| u64::from_str_radix(s, 16).ok())
                        {
                            map.insert(
                                h,
                                Ent {
                                    bytes: size as u64,
                                    last: mtime_secs(&meta).max(0) as u64,
                                    path: p.clone(),
                                },
                            );
                        }
                    }
                }
            }
        }
        let mut idx = self.idx.lock().unwrap();
        idx.map = map;
        idx.bytes = total;
        drop(idx);
        self.enforce();
    }

    fn path_for(&self, key: &Key) -> PathBuf {
        let h = format!("{:016x}", key.hash);
        self.dir
            .join(&h[0..2])
            .join(format!("{h}-{}x{}.mst", key.tw, key.th))
    }

    /// Returns the pixels **and the dimensions they were stored with**, which may
    /// be smaller than `key.tw`/`key.th` because the image was aspect-fitted.
    /// Returns pixels, dimensions, kind (0 image / 1 video) and duration in ms.
    pub fn get(&self, key: &Key) -> Option<(Vec<u32>, u32, u32, u8, u32)> {
        let p = self.path_for(key);
        let mut f = match fs::File::open(&p) {
            Ok(f) => f,
            Err(_) => {
                Counters::bump(&self.c.misses, 1);
                return None;
            }
        };
        let mut buf = Vec::new();
        if f.read_to_end(&mut buf).is_err() || buf.len() < HEADER {
            self.discard(&p, &key.hash, false);
            Counters::bump(&self.c.misses, 1);
            return None;
        }
        Counters::bump(&self.c.bytes_read, buf.len() as u64);

        let hdr = &buf[..HEADER];
        if &hdr[0..4] != MAGIC {
            self.discard(&p, &key.hash, true);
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

        let bad_header = crc32(&hdr[..56]) != crc_header
            || ver != VERSION
            || pw == 0
            || ph == 0
            || (pw as usize) * (ph as usize) * 4 != payload_len
            || buf.len() != HEADER + payload_len;
        if bad_header {
            self.discard(&p, &key.hash, true);
            Counters::bump(&self.c.corrupt, 1);
            Counters::bump(&self.c.misses, 1);
            return None;
        }
        // Stale: same file path, different content or a different target.
        if path_hash != key.hash
            || src_size != key.src_size
            || src_mtime != key.src_mtime
            || tw != key.tw
            || th != key.th
        {
            self.discard(&p, &key.hash, false);
            Counters::bump(&self.c.stale, 1);
            Counters::bump(&self.c.misses, 1);
            return None;
        }
        let payload = &buf[HEADER..];
        if crc32(payload) != crc_payload {
            self.discard(&p, &key.hash, true);
            Counters::bump(&self.c.corrupt, 1);
            Counters::bump(&self.c.misses, 1);
            return None;
        }

        let mut px = Vec::with_capacity((pw * ph) as usize);
        for c in payload.chunks_exact(4) {
            px.push(u32::from_le_bytes([c[0], c[1], c[2], c[3]]));
        }

        let t = self.tick.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut idx) = self.idx.lock() {
            if let Some(e) = idx.map.get_mut(&key.hash) {
                e.last = t;
            }
        }
        Counters::bump(&self.c.hits, 1);
        Some((px, pw, ph, kind, duration_ms))
    }

    pub fn put(&self, key: &Key, pw: u32, ph: u32, px: &[u32], kind: u8, duration_ms: u32) {
        if px.is_empty() {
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
        // Every field covered by the header CRC must be written *before* it is
        // computed, or the entry validates as corrupt on read and self-heals away.
        hdr[6] = kind;
        hdr[60..64].copy_from_slice(&duration_ms.to_le_bytes());
        let hcrc = crc32(&hdr[..56]);
        hdr[56..60].copy_from_slice(&hcrc.to_le_bytes());

        let p = self.path_for(key);
        let dir = p.parent().unwrap();
        let _ = fs::create_dir_all(dir);
        let tmp = p.with_extension("tmp");
        let ok = (|| -> std::io::Result<()> {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(&hdr)?;
            f.write_all(&payload)?;
            f.sync_data()?;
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
                key.hash,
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

    fn discard(&self, p: &Path, hash: &u64, _corrupt: bool) {
        let _ = fs::remove_file(p);
        if let Ok(mut idx) = self.idx.lock() {
            if let Some(e) = idx.map.remove(hash) {
                idx.bytes -= e.bytes as usize;
            }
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
                    Some((h, bytes, path)) => {
                        idx.map.remove(&h);
                        idx.bytes -= bytes as usize;
                        victims.push(path);
                        Counters::bump(&self.c.evicted, 1);
                    }
                    None => break,
                }
            }
        }
        for v in victims {
            let _ = fs::remove_file(v);
        }
    }

    pub fn clear(&self) {
        if let Ok(shards) = fs::read_dir(&self.dir) {
            for s in shards.flatten() {
                let _ = fs::remove_dir_all(s.path());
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
