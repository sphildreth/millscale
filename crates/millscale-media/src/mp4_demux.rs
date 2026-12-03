//! Minimal, lazy MP4 demuxer for thumbnail extraction.
//!
//! Only what is needed to find one independently-decodable sample:
//!
//! * walks top-level boxes positionally (handles `moov` at either end, 64-bit sizes)
//! * reads `moov` and keeps **one** track — the first video track
//! * skips audio, subtitles, hints, metadata and every other track entirely
//! * keeps `stts`/`stsc` as run-length tables and only the arrays that are needed:
//!   sample sizes, chunk offsets, first-sample-of-chunk, sync-sample numbers
//!
//! Memory is therefore O(samples) with a small constant (~10 bytes/sample) rather
//! than O(samples × struct), and nothing scales with *duration* beyond the arrays
//! themselves. Fragmented files are diagnosed rather than silently mis-parsed.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use crate::{MediaError, Result};

const MAX_MOOV_BYTES: u64 = 128 << 20;
const MAX_SAMPLES: u32 = 20_000_000;
const MAX_CHUNKS: u32 = 20_000_000;
const MAX_TABLE_ENTRIES: u32 = 20_000_000;

#[derive(Clone, Copy)]
struct SttsRun {
    first_sample: u32,
    count: u32,
    delta: u32,
    first_time: u64,
}

#[derive(Clone, Copy)]
struct StscRun {
    first_chunk: u32, // 1-based
    samples_per_chunk: u32,
}

pub struct Track {
    pub timescale: u32,
    pub duration_ticks: u64,
    pub width: u32,
    pub height: u32,
    pub avcc: Vec<u8>,
    pub nal_len: u8,
    pub codec: String,
    sizes: Vec<u32>,
    chunk_offsets: Vec<u64>,
    /// First sample index (0-based) of each chunk.
    chunk_first: Vec<u32>,
    stts: Vec<SttsRun>,
    /// 0-based sample numbers, ascending.
    sync: Vec<u32>,
    all_sync: bool,
}

impl Track {
    pub fn sample_count(&self) -> usize {
        self.sizes.len()
    }

    pub fn duration_ms(&self) -> u64 {
        if self.timescale == 0 {
            return 0;
        }
        self.duration_ticks * 1000 / self.timescale as u64
    }

    /// Presentation time of a sample, in milliseconds.
    pub fn time_ms(&self, i: usize) -> u64 {
        if self.timescale == 0 || self.stts.is_empty() {
            return 0;
        }
        // binary search the run containing `i`
        let mut lo = 0usize;
        let mut hi = self.stts.len() - 1;
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if self.stts[mid].first_sample as usize <= i {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let r = self.stts[lo];
        let dt = (i as u32).saturating_sub(r.first_sample);
        let ticks = r.first_time + dt as u64 * r.delta as u64;
        ticks * 1000 / self.timescale as u64
    }

    fn is_sync(&self, i: usize) -> bool {
        self.all_sync || self.sync.binary_search(&(i as u32)).is_ok()
    }

    /// Last independently-decodable sample at or before `i`.
    pub fn keyframe_at_or_before(&self, i: usize) -> Option<usize> {
        if self.all_sync {
            return Some(i.min(self.sizes.len().saturating_sub(1)));
        }
        match self.sync.binary_search(&(i as u32)) {
            Ok(_) => Some(i),
            Err(0) => self.sync.first().map(|&s| s as usize),
            Err(pos) => Some(self.sync[pos - 1] as usize),
        }
    }

    /// Sample index whose presentation time is closest to `ms`, then backed up to
    /// the preceding keyframe.
    pub fn sample_for_time(&self, ms: u64) -> Option<usize> {
        if self.sizes.is_empty() || self.stts.is_empty() || self.timescale == 0 {
            return None;
        }
        let target = (ms as u128 * self.timescale as u128 / 1000) as u64;
        let mut lo = 0usize;
        let mut hi = self.stts.len() - 1;
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if self.stts[mid].first_time <= target {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let r = self.stts[lo];
        let mut idx = r.first_sample as usize;
        if r.delta > 0 && target > r.first_time {
            idx += ((target - r.first_time) / r.delta as u64) as usize;
        }
        idx = idx.min(self.sizes.len() - 1);
        self.keyframe_at_or_before(idx)
    }

    /// Byte offset and length of sample `i`.
    pub fn sample_location(&self, i: usize) -> Option<(u64, u32)> {
        if i >= self.sizes.len() || self.chunk_offsets.is_empty() {
            return None;
        }
        // chunk containing sample i
        let mut lo = 0usize;
        let mut hi = self.chunk_first.len() - 1;
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if self.chunk_first[mid] as usize <= i {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let start = self.chunk_first[lo] as usize;
        let mut off = self.chunk_offsets[lo];
        if let Some(samples) = self.sizes.get(start..i) {
            off += samples.iter().map(|&s| s as u64).sum::<u64>();
        }
        Some((off, self.sizes[i]))
    }

    pub fn is_sync_sample(&self, i: usize) -> bool {
        self.is_sync(i)
    }
}

pub struct Mp4File {
    pub track: Track,
    pub fragmented: bool,
    /// The already-open file, so callers can read a sample without reopening
    /// or re-parsing `moov`.
    pub file: File,
}

// ---------------------------------------------------------------- box walking

struct Header {
    size: u64,
    kind: [u8; 4],
    hdr: u64,
}

fn read_header<R: Read + Seek>(r: &mut R, limit: u64) -> Result<Option<Header>> {
    let pos = r.stream_position().map_err(io)?;
    if pos + 8 > limit {
        return Ok(None);
    }
    let mut h = [0u8; 8];
    r.read_exact(&mut h).map_err(io)?;
    let mut size = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
    let kind = [h[4], h[5], h[6], h[7]];
    let mut hdr = 8u64;
    if size == 1 {
        let mut e = [0u8; 8];
        r.read_exact(&mut e).map_err(io)?;
        size = u64::from_be_bytes(e);
        hdr = 16;
        if size < 16 {
            return Err(MediaError::Malformed("box largesize < 16".into()));
        }
    } else if size == 0 {
        size = limit.saturating_sub(pos);
    } else if size < 8 {
        return Err(MediaError::Malformed("box size < 8".into()));
    }
    Ok(Some(Header { size, kind, hdr }))
}

fn io(e: std::io::Error) -> MediaError {
    MediaError::Io(e.to_string())
}

impl Mp4File {
    pub fn open(path: &std::path::Path) -> Result<Self> {
        let mut f = File::open(path).map_err(io)?;
        let len = f.metadata().map_err(io)?.len();
        let (moov_off, moov_len, fragmented) = locate_moov(&mut f, len)?;
        // `moov` is parsed by seeking: container payloads are never buffered, so
        // memory does not scale with file duration beyond the sample arrays.
        let track = parse_moov(&mut f, moov_off, moov_len, false)?
            .ok_or_else(|| MediaError::Unsupported("no supported video track".into()))?;
        Ok(Mp4File {
            track,
            fragmented,
            file: f,
        })
    }

    /// Open only if the first video track is H.264. The `stsd` codec is checked
    /// before any sample table is read or allocated, so an HEVC file pays for
    /// track headers only and never for `stsz`/`stco`/`stts`/`stss` vectors.
    /// The open descriptor is returned for reuse by the decoder.
    pub fn open_h264_only(path: &std::path::Path) -> Result<Option<(Self, f64)>> {
        let t0 = std::time::Instant::now();
        let mut f = File::open(path).map_err(io)?;
        let len = f.metadata().map_err(io)?.len();
        let (moov_off, moov_len, fragmented) = locate_moov(&mut f, len)?;
        let Some(track) = parse_moov(&mut f, moov_off, moov_len, true)? else {
            return Ok(None);
        };
        let open_ms = t0.elapsed().as_secs_f64() * 1e3;
        Ok(Some((
            Mp4File {
                track,
                fragmented,
                file: f,
            },
            open_ms,
        )))
    }
}

fn locate_moov(f: &mut File, len: u64) -> Result<(u64, u64, bool)> {
    let mut pos = 0u64;
    let mut moov: Option<(u64, u64)> = None;
    let mut fragmented = false;
    while pos + 8 <= len {
        f.seek(SeekFrom::Start(pos)).map_err(io)?;
        let h = match read_header(f, len)? {
            Some(h) => h,
            None => break,
        };
        if pos + h.size > len {
            // Declaration runs past EOF: stop here rather than trusting it.
            break;
        }
        match &h.kind {
            b"moov" => moov = Some((pos + h.hdr, h.size - h.hdr)),
            b"moof" => fragmented = true,
            _ => {}
        }
        pos += h.size;
    }
    let (moov_off, moov_len) = moov.ok_or_else(|| MediaError::Malformed("no moov box".into()))?;
    if moov_len > MAX_MOOV_BYTES {
        return Err(MediaError::Budget(format!("moov {} bytes", moov_len)));
    }
    if fragmented {
        return Err(MediaError::Unsupported(
            "fragmented MP4 (moof present)".into(),
        ));
    }
    Ok((moov_off, moov_len, fragmented))
}

// ---------------------------------------------------------------- moov parsing

struct Cursor<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Cursor<'a> {
    fn new(b: &'a [u8]) -> Self {
        Self { b, p: 0 }
    }
    fn done(&self) -> bool {
        self.p + 8 > self.b.len()
    }
    fn u32(&mut self) -> Result<u32> {
        let s = self
            .b
            .get(self.p..self.p + 4)
            .ok_or_else(|| MediaError::Malformed("short read".into()))?;
        self.p += 4;
        Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn u64(&mut self) -> Result<u64> {
        let s = self
            .b
            .get(self.p..self.p + 8)
            .ok_or_else(|| MediaError::Malformed("short read".into()))?;
        self.p += 8;
        Ok(u64::from_be_bytes([
            s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
        ]))
    }
    fn skip(&mut self, n: usize) {
        self.p = (self.p + n).min(self.b.len());
    }
    /// Next child box: (kind, payload slice)
    fn child(&mut self) -> Option<([u8; 4], &'a [u8])> {
        if self.done() {
            return None;
        }
        let b = self.b;
        let size =
            u32::from_be_bytes([b[self.p], b[self.p + 1], b[self.p + 2], b[self.p + 3]]) as usize;
        let kind = [b[self.p + 4], b[self.p + 5], b[self.p + 6], b[self.p + 7]];
        let (total, hdr) = if size == 1 {
            if self.p + 16 > b.len() {
                return None;
            }
            let mut s = [0u8; 8];
            s.copy_from_slice(&b[self.p + 8..self.p + 16]);
            (u64::from_be_bytes(s) as usize, 16)
        } else if size == 0 {
            (b.len() - self.p, 8)
        } else if size < 8 {
            return None;
        } else {
            (size, 8)
        };
        if self.p + total > b.len() {
            return None;
        }
        let payload = &b[self.p + hdr..self.p + total];
        self.p += total;
        Some((kind, payload))
    }
}

/// Iterate child boxes of `(base, len)` by seeking, calling `cb` with the payload
/// location. Container payloads are never read into memory.
fn walk_boxes<F>(f: &mut File, base: u64, len: u64, mut cb: F) -> Result<()>
where
    F: FnMut(&mut File, [u8; 4], u64, u64) -> Result<()>,
{
    let end = base + len;
    let mut pos = base;
    while pos + 8 <= end {
        f.seek(SeekFrom::Start(pos)).map_err(io)?;
        let h = match read_header(f, end)? {
            Some(h) => h,
            None => break,
        };
        if pos + h.size > end || h.size < h.hdr {
            break;
        }
        cb(f, h.kind, pos + h.hdr, h.size - h.hdr)?;
        pos += h.size;
    }
    Ok(())
}

fn read_payload(f: &mut File, at: u64, len: u64, cap: u64) -> Result<Vec<u8>> {
    if len > cap {
        return Err(MediaError::Budget(format!("box payload {len} bytes")));
    }
    let mut v = vec![0u8; len as usize];
    f.seek(SeekFrom::Start(at)).map_err(io)?;
    f.read_exact(&mut v).map_err(io)?;
    Ok(v)
}

fn parse_moov(f: &mut File, base: u64, len: u64, h264_only: bool) -> Result<Option<Track>> {
    let mut best: Option<Track> = None;
    let mut unsupported: Option<MediaError> = None;
    let mut decided = false;
    walk_boxes(f, base, len, |f, kind, p, l| {
        if decided {
            return Ok(());
        }
        match &kind {
            // Only the first video track is ever parsed; audio/subtitle/hint
            // tracks are skipped without reading their tables.
            b"trak" if best.is_none() => match parse_trak(f, p, l, h264_only) {
                Ok(Some(t)) => best = Some(t),
                Ok(None) => {}
                Err(MediaError::Unsupported(m)) if h264_only && m == "not h264" => {
                    // The first video track is not H.264: the caller falls back
                    // to the generic pipeline instead of parsing more tracks.
                    decided = true;
                }
                Err(MediaError::Unsupported(m)) => {
                    if unsupported.is_none() {
                        unsupported = Some(MediaError::Unsupported(m))
                    }
                }
                Err(MediaError::Malformed(_)) => {} // not a video track; keep looking
                Err(e) => return Err(e),
            },
            b"mvex" => {
                unsupported = Some(MediaError::Unsupported(
                    "fragmented MP4 (mvex in moov)".into(),
                ))
            }
            _ => {}
        }
        Ok(())
    })?;
    if h264_only {
        return Ok(best);
    }
    match best {
        Some(t) => Ok(Some(t)),
        None => Err(unsupported
            .unwrap_or_else(|| MediaError::Unsupported("no supported video track".into()))),
    }
}

fn parse_trak(f: &mut File, base: u64, len: u64, h264_only: bool) -> Result<Option<Track>> {
    let mut width = 0u32;
    let mut height = 0u32;
    let mut is_video = false;
    let mut timescale = 0u32;
    let mut duration = 0u64;
    let mut stbl: Option<(u64, u64)> = None;

    walk_boxes(f, base, len, |f, kind, p, l| {
        match &kind {
            b"tkhd" => {
                let body = read_payload(f, p, l, 4096)?;
                // ver/flags, times+track_ID+duration, reserved, layer/alt/vol/res,
                // 36-byte matrix, then 16.16 width/height.
                let v = *body.first().unwrap_or(&0);
                let off = if v == 1 { 88usize } else { 76usize };
                if body.len() >= off + 8 {
                    width = u32::from_be_bytes([
                        body[off],
                        body[off + 1],
                        body[off + 2],
                        body[off + 3],
                    ]) >> 16;
                    height = u32::from_be_bytes([
                        body[off + 4],
                        body[off + 5],
                        body[off + 6],
                        body[off + 7],
                    ]) >> 16;
                }
            }
            b"mdia" => {
                walk_boxes(f, p, l, |f, k2, p2, l2| {
                    match &k2 {
                        b"mdhd" => {
                            let b2 = read_payload(f, p2, l2, 4096)?;
                            let v = *b2.first().unwrap_or(&0);
                            if v == 1 && b2.len() >= 32 {
                                timescale = u32::from_be_bytes([b2[20], b2[21], b2[22], b2[23]]);
                                duration = u64::from_be_bytes([
                                    b2[24], b2[25], b2[26], b2[27], b2[28], b2[29], b2[30], b2[31],
                                ]);
                            } else if b2.len() >= 20 {
                                timescale = u32::from_be_bytes([b2[12], b2[13], b2[14], b2[15]]);
                                duration =
                                    u32::from_be_bytes([b2[16], b2[17], b2[18], b2[19]]) as u64;
                            }
                        }
                        b"hdlr" => {
                            let b2 = read_payload(f, p2, l2, 4096)?;
                            if b2.len() >= 12 {
                                is_video = &b2[8..12] == b"vide";
                            }
                        }
                        b"minf" => {
                            walk_boxes(f, p2, l2, |_f, k3, p3, l3| {
                                if &k3 == b"stbl" {
                                    stbl = Some((p3, l3));
                                }
                                Ok(())
                            })?;
                        }
                        _ => {}
                    }
                    Ok(())
                })?;
            }
            _ => {}
        }
        Ok(())
    })?;

    if !is_video {
        return Ok(None);
    }
    let Some((sb, sl)) = stbl else {
        return Ok(None);
    };
    if h264_only {
        // Read only `stsd` before deciding. A non-H.264 track returns here with
        // no sample vectors allocated.
        let mut codec = String::new();
        let mut avcc = Vec::new();
        let mut nal_len = 4;
        walk_boxes(f, sb, sl, |f, kind, p, l| {
            if &kind == b"stsd" {
                parse_stsd(f, p, l, &mut codec, &mut avcc, &mut nal_len)?;
            }
            Ok(())
        })?;
        if codec != "h264" {
            return Err(MediaError::Unsupported("not h264".into()));
        }
    }
    let tables = parse_stbl(f, sb, sl)?;
    if tables.sizes.is_empty() {
        return Err(MediaError::Malformed("empty sample table".into()));
    }
    let mut chunk_first = tables.chunk_first;
    if chunk_first.len() != tables.chunk_offsets.len() {
        chunk_first.resize(tables.chunk_offsets.len(), 0);
    }
    let mut stts = tables.stts;
    let mut acc_s = 0u32;
    let mut acc_t = 0u64;
    for r in stts.iter_mut() {
        r.first_sample = acc_s;
        r.first_time = acc_t;
        acc_s = acc_s.saturating_add(r.count);
        acc_t = acc_t.saturating_add(r.count as u64 * r.delta as u64);
    }
    let mut sync = tables.sync;
    if sync.is_empty() && !tables.all_sync {
        sync.push(0);
    }
    sync.sort_unstable();
    sync.dedup();

    Ok(Some(Track {
        timescale,
        duration_ticks: duration,
        width,
        height,
        avcc: tables.avcc,
        nal_len: tables.nal_len,
        codec: tables.codec,
        sizes: tables.sizes,
        chunk_offsets: tables.chunk_offsets,
        chunk_first,
        stts,
        sync,
        all_sync: tables.all_sync,
    }))
}

struct Tables {
    sizes: Vec<u32>,
    chunk_offsets: Vec<u64>,
    chunk_first: Vec<u32>,
    stts: Vec<SttsRun>,
    sync: Vec<u32>,
    all_sync: bool,
    avcc: Vec<u8>,
    nal_len: u8,
    codec: String,
}

const MAX_TABLE_BYTES: u64 = 96 << 20;

fn parse_stbl(f: &mut File, base: u64, len: u64) -> Result<Tables> {
    let mut t = Tables {
        sizes: Vec::new(),
        chunk_offsets: Vec::new(),
        chunk_first: Vec::new(),
        stts: Vec::new(),
        sync: Vec::new(),
        all_sync: false,
        avcc: Vec::new(),
        nal_len: 4,
        codec: "unknown".into(),
    };
    let mut saw_stss = false;
    let mut stsc: Vec<StscRun> = Vec::new();

    walk_boxes(f, base, len, |f, kind, p, l| {
        match &kind {
            b"stsd" => {
                parse_stsd(f, p, l, &mut t.codec, &mut t.avcc, &mut t.nal_len)?;
            }
            b"stts" => {
                let body = read_payload(f, p, l, MAX_TABLE_BYTES)?;
                let mut s = Cursor::new(&body);
                s.skip(4);
                let n = s.u32()?;
                if n > MAX_TABLE_ENTRIES {
                    return Err(MediaError::Budget("stts entries".into()));
                }
                t.stts.reserve(n as usize);
                for _ in 0..n {
                    let count = s.u32()?;
                    let delta = s.u32()?;
                    if count > 0 {
                        t.stts.push(SttsRun {
                            first_sample: 0,
                            count,
                            delta,
                            first_time: 0,
                        });
                    }
                }
            }
            b"stsc" => {
                let body = read_payload(f, p, l, MAX_TABLE_BYTES)?;
                let mut s = Cursor::new(&body);
                s.skip(4);
                let n = s.u32()?;
                if n > MAX_TABLE_ENTRIES {
                    return Err(MediaError::Budget("stsc entries".into()));
                }
                stsc.reserve(n as usize);
                for _ in 0..n {
                    let first_chunk = s.u32()?;
                    let spc = s.u32()?;
                    let _ = s.u32()?;
                    stsc.push(StscRun {
                        first_chunk,
                        samples_per_chunk: spc,
                    });
                }
            }
            b"stsz" => {
                let body = read_payload(f, p, l, MAX_TABLE_BYTES)?;
                let mut s = Cursor::new(&body);
                s.skip(4);
                let uniform = s.u32()?;
                let count = s.u32()?;
                if count > MAX_SAMPLES {
                    return Err(MediaError::Budget("stsz samples".into()));
                }
                t.sizes.reserve(count as usize);
                if uniform != 0 {
                    t.sizes.resize(count as usize, uniform);
                } else {
                    for _ in 0..count {
                        t.sizes.push(s.u32()?);
                    }
                }
            }
            b"stco" | b"co64" => {
                let is64 = &kind == b"co64";
                let body = read_payload(f, p, l, MAX_TABLE_BYTES)?;
                let mut s = Cursor::new(&body);
                s.skip(4);
                let n = s.u32()?;
                if n > MAX_CHUNKS {
                    return Err(MediaError::Budget("chunk offsets".into()));
                }
                t.chunk_offsets.reserve(n as usize);
                for _ in 0..n {
                    t.chunk_offsets
                        .push(if is64 { s.u64()? } else { s.u32()? as u64 });
                }
            }
            b"stss" => {
                saw_stss = true;
                let body = read_payload(f, p, l, MAX_TABLE_BYTES)?;
                let mut s = Cursor::new(&body);
                s.skip(4);
                let n = s.u32()?;
                if n > MAX_SAMPLES {
                    return Err(MediaError::Budget("stss entries".into()));
                }
                for _ in 0..n {
                    t.sync.push(s.u32()?.saturating_sub(1));
                }
            }
            _ => {}
        }
        Ok(())
    })?;

    t.all_sync = !saw_stss;
    t.chunk_first = vec![0u32; t.chunk_offsets.len()];
    if !stsc.is_empty() {
        let mut sample = 0u32;
        let mut run = 0usize;
        for (ci, slot) in t.chunk_first.iter_mut().enumerate() {
            let one_based = ci as u32 + 1;
            while run + 1 < stsc.len() && stsc[run + 1].first_chunk <= one_based {
                run += 1;
            }
            *slot = sample;
            sample = sample.saturating_add(stsc[run].samples_per_chunk);
        }
    }
    Ok(t)
}

/// Parse one `stsd` box into the codec label and `avcC`/NAL-length fields.
fn parse_stsd(
    f: &mut File,
    p: u64,
    l: u64,
    codec: &mut String,
    avcc: &mut Vec<u8>,
    nal_len: &mut u8,
) -> Result<()> {
    let body = read_payload(f, p, l, 1 << 20)?;
    let mut s = Cursor::new(&body);
    s.skip(8);
    while let Some((k, b)) = s.child() {
        let fourcc = String::from_utf8_lossy(&k).to_string();
        if matches!(fourcc.as_str(), "avc1" | "avc3" | "hvc1" | "hev1") {
            *codec = match fourcc.as_str() {
                "avc1" | "avc3" => "h264".to_string(),
                _ => "hevc".to_string(),
            };
            if b.len() > 78 {
                let mut v = Cursor::new(&b[78..]);
                while let Some((k2, b2)) = v.child() {
                    if &k2 == b"avcC" {
                        *avcc = b2.to_vec();
                        if b2.len() >= 5 {
                            *nal_len = (b2[4] & 3) + 1;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Read one sample's bytes with a single positioned read.
pub fn read_sample(f: &mut File, off: u64, len: u32) -> Result<Vec<u8>> {
    if len as u64 > 64 << 20 {
        return Err(MediaError::Budget("sample too large".into()));
    }
    let mut v = vec![0u8; len as usize];
    f.seek(SeekFrom::Start(off)).map_err(io)?;
    f.read_exact(&mut v).map_err(io)?;
    Ok(v)
}
