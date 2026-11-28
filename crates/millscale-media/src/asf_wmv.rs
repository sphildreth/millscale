//! ASF/WMV keyframe extraction with bounded random access.
//!
//! Two paths, both bounded and both measured:
//!
//! * **Simple Index** — the ASF header's Simple Index maps presentation time to
//!   the packet containing each keyframe. We seek directly to that packet,
//!   reassemble one picture and validate its timestamp. No prior timeline is
//!   decoded.
//! * **Unindexed** — estimate the packet from the share of the duration, back
//!   off a bounded window, then scan forward for the next independent picture.
//!   Never an unbounded sequential walk.
//!
//! Both paths decode only keyframes (independently decodable I pictures). A
//! P-frame chain is not decoded just to produce a still thumbnail. Every read is
//! capped by packet count and bytes; a missing keyframe returns an explicit
//! budget error instead of spinning.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::time::Instant;

use wmv_decoder::asf::{AsfFile, AsfPayload, VideoStreamInfo};
use wmv_decoder::{Wmv2Decoder, Wmv3Decoder, Wvc1Decoder};

use crate::metrics::Phases;
use crate::{DecodedYuv, MediaError, Result};

/// Legacy sequential ceiling, retained for comparison tests only.
pub const MAX_SEQUENTIAL_FRAMES: u32 = 2_000;
/// Hard ceiling on ASF packets read for one random-access extraction.
pub const MAX_PACKETS: u32 = 4096;
/// Hard ceiling on keyframe decodes while hunting for the target.
pub const MAX_KEYFRAMES: u32 = 192;
/// Back-off window for unindexed estimates, in packets.
const UNINDEXED_BACKOFF: u32 = 48;
/// Byte ceiling for one bounded ASF scan (4K/high-bitrate files included).
const MAX_SCAN_BYTES: u64 = 96 << 20;

const GUID_HEADER: [u8; 16] = [
    0x30, 0x26, 0xb2, 0x75, 0x8e, 0x66, 0xcf, 0x11, 0xa6, 0xd9, 0x00, 0xaa, 0x00, 0x62, 0xce, 0x6c,
];
const GUID_SIMPLE_INDEX: [u8; 16] = [
    0x90, 0x08, 0x00, 0x33, 0xb1, 0xe5, 0xcf, 0x11, 0x89, 0xf4, 0x00, 0xa0, 0xc9, 0x03, 0x49, 0xcb,
];
const GUID_HEADER_EXTENSION: [u8; 16] = [
    0xb5, 0x03, 0xbf, 0x5f, 0x2e, 0xa9, 0xcf, 0x11, 0x8e, 0xe3, 0x00, 0xc0, 0x0c, 0x20, 0x53, 0x65,
];

#[derive(Clone, Debug, Default)]
struct SimpleIndex {
    /// Keyframe packet numbers, one per `interval_ms` of presentation time.
    packets: Vec<u32>,
    interval_ms: u32,
}

fn read_u32(d: &[u8], off: usize) -> Option<u32> {
    d.get(off..off + 4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

fn read_u16(d: &[u8], off: usize) -> Option<u16> {
    d.get(off..off + 2)
        .map(|b| u16::from_le_bytes(b.try_into().unwrap()))
}

fn read_u64(d: &[u8], off: usize) -> Option<u64> {
    d.get(off..off + 8)
        .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
}

/// Parse the Simple Index object by walking top-level ASF objects with seeks.
///
/// The index can live after the data section at the end of a large file, so a
/// head-only scan is not sufficient. Object counts, sizes and entry counts are
/// validated against the file length; no data section is read.
fn parse_simple_index(path: &std::path::Path) -> Option<SimpleIndex> {
    const MAX_OBJECTS: usize = 256;
    const MAX_INDEX_BYTES: usize = 8 << 20;
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut off = 0u64;
    for _ in 0..MAX_OBJECTS {
        if off + 24 > len {
            return None;
        }
        f.seek(SeekFrom::Start(off)).ok()?;
        let mut hdr = [0u8; 24];
        f.read_exact(&mut hdr).ok()?;
        let guid: [u8; 16] = hdr[..16].try_into().ok()?;
        let size = u64::from_le_bytes(hdr[16..24].try_into().ok()?);
        if size < 24 || off.checked_add(size)? > len {
            return None;
        }
        if guid == GUID_SIMPLE_INDEX {
            let take = (size as usize).min(MAX_INDEX_BYTES);
            let mut obj = vec![0u8; take];
            f.seek(SeekFrom::Start(off)).ok()?;
            f.read_exact(&mut obj).ok()?;
            return parse_index_object(&obj);
        }
        if guid == GUID_HEADER {
            // Nested objects inside the Header Object (and Header Extension).
            let take = (size as usize).min(1 << 20);
            let mut hdr_obj = vec![0u8; take];
            f.seek(SeekFrom::Start(off)).ok()?;
            f.read_exact(&mut hdr_obj).ok()?;
            if let Some(i) = find_simple_index(&hdr_obj, 30, hdr_obj.len(), 0) {
                return Some(i);
            }
        }
        if size == 0 {
            return None;
        }
        off = off.checked_add(size)?;
    }
    None
}

/// Find a Simple Index nested inside a Header or Header Extension object.
fn find_simple_index(d: &[u8], start: usize, end: usize, depth: u8) -> Option<SimpleIndex> {
    if depth > 3 {
        return None;
    }
    let mut off = start;
    let mut objects = 0usize;
    while off + 24 <= end && objects < 512 {
        objects += 1;
        let guid: [u8; 16] = d.get(off..off + 16)?.try_into().ok()?;
        let size = read_u64(d, off + 16)? as usize;
        if size < 24 || off.saturating_add(size) > end {
            break;
        }
        if guid == GUID_SIMPLE_INDEX {
            return parse_index_object(&d[off..off + size]);
        }
        if guid == GUID_HEADER_EXTENSION && size > 46 {
            let data_size = read_u32(d, off + 24)? as usize;
            let nested_end = (off + 22 + data_size).min(off + size).min(end);
            if let Some(i) = find_simple_index(d, off + 46, nested_end, depth + 1) {
                return Some(i);
            }
        }
        off += size;
    }
    None
}

fn parse_index_object(obj: &[u8]) -> Option<SimpleIndex> {
    let interval_100ns = read_u64(obj, 40)?;
    let max_packet_count = read_u16(obj, 48)?;
    let count = read_u32(obj, 52)? as usize;
    if max_packet_count > 64 {
        return None;
    }
    let interval_ms = (interval_100ns / 10_000).max(1) as u32;
    let avail = obj.len().checked_sub(56)?;
    if count == 0 || count > 1_000_000 || count.saturating_mul(6) > avail {
        return None;
    }
    let mut packets = Vec::with_capacity(count);
    for i in 0..count {
        packets.push(read_u32(obj, 56 + i * 6)?);
    }
    // Reject an index whose packets are not monotonically non-decreasing: it is
    // malformed and continuing to use it would only produce a wrong picture.
    if packets.windows(2).any(|w| w[1] < w[0]) {
        return None;
    }
    let _ = max_packet_count;
    Some(SimpleIndex {
        packets,
        interval_ms,
    })
}

enum Decoder {
    Wmv12(Box<Wmv2Decoder>),
    Wmv3(Box<Wmv3Decoder>),
    Wvc1(Box<Wvc1Decoder>),
}

impl Decoder {
    fn new(info: &VideoStreamInfo) -> Result<Self> {
        let fourcc = String::from_utf8_lossy(&info.codec_four_cc)
            .trim_end_matches('\0')
            .to_uppercase();
        let d = match fourcc.as_str() {
            "WMV3" => Decoder::Wmv3(Box::new(
                Wmv3Decoder::new(info.width, info.height, &info.extra_data)
                    .map_err(|e| MediaError::Decode(e.to_string()))?,
            )),
            "WVC1" => Decoder::Wvc1(Box::new(
                Wvc1Decoder::new(info.width, info.height, &info.extra_data)
                    .map_err(|e| MediaError::Decode(e.to_string()))?,
            )),
            // WMV1 is an H.263-style codec with its own VLC tables. Running it
            // through the WMV2 decoder produces plausible-looking but corrupt
            // pictures, so it is refused explicitly rather than published.
            "WMV1" => {
                return Err(MediaError::Unsupported(
                    "WMV1 requires a dedicated decoder and is not supported".into(),
                ));
            }
            "WMV2" | "" => Decoder::Wmv12(Box::new(Wmv2Decoder::new(
                info.width,
                info.height,
                &info.extra_data,
            ))),
            other => {
                return Err(MediaError::Unsupported(format!(
                    "WMV codec {other} is not implemented"
                )));
            }
        };
        Ok(d)
    }

    fn decode(
        &mut self,
        data: &[u8],
        key: bool,
        pts: u32,
    ) -> Result<Option<wmv_decoder::YuvFrame>> {
        let r = match self {
            Decoder::Wmv12(d) => d.decode_frame_owned(data, key),
            Decoder::Wmv3(d) => d.decode_frame_owned(data, key, pts),
            Decoder::Wvc1(d) => d.decode_frame_owned(data, key, pts),
        };
        r.map_err(|e| MediaError::Decode(e.to_string()))
    }
}

/// Minimal media-object reassembly, equivalent to the decoder crate's private
/// assembler: fragments are keyed by media object and only a contiguous object
/// is released.
#[derive(Default)]
struct Assembler {
    in_flight: HashMap<(u8, u32), Assembly>,
}

struct Assembly {
    total: usize,
    pts: u32,
    key: bool,
    covered: usize,
    data: Vec<u8>,
    have: Vec<bool>,
}

impl Assembler {
    fn push(&mut self, p: AsfPayload) -> Option<(u32, bool, Vec<u8>)> {
        if p.data.is_empty() {
            return None;
        }
        if p.obj_offset == 0 && (p.obj_size == 0 || p.obj_size as usize == p.data.len()) {
            return Some((p.pts_ms, p.is_key_frame, p.data));
        }
        if p.obj_size == 0 {
            return Some((p.pts_ms, p.is_key_frame, p.data));
        }
        let total = p.obj_size as usize;
        // A hostile container must not cause an unbounded allocation or an
        // unbounded number of partial objects.
        const MAX_MEDIA_OBJECT: usize = 32 << 20;
        if total == 0 || total > MAX_MEDIA_OBJECT {
            return None;
        }
        if self.in_flight.len() > 8 && !self.in_flight.contains_key(&(p.stream_number, p.object_id))
        {
            self.in_flight.clear();
        }
        let key = (p.stream_number, p.object_id);
        let e = self.in_flight.entry(key).or_insert_with(|| Assembly {
            total,
            pts: p.pts_ms,
            key: p.is_key_frame,
            covered: 0,
            data: vec![0u8; total],
            have: vec![false; total],
        });
        if e.total != total || e.data.len() != total {
            self.in_flight.remove(&key);
            return None;
        }
        e.key |= p.is_key_frame;
        let off = p.obj_offset as usize;
        if off >= total {
            return None;
        }
        let n = p.data.len().min(total - off);
        for (i, b) in p.data[..n].iter().enumerate() {
            if !e.have[off + i] {
                e.have[off + i] = true;
                e.data[off + i] = *b;
                e.covered += 1;
            }
        }
        if e.covered >= total {
            let a = self.in_flight.remove(&key)?;
            Some((a.pts, a.key, a.data))
        } else {
            None
        }
    }
}

/// Extract one independently decodable picture at `pct` of the presentation.
pub fn decode_keyframe(path: &std::path::Path, pct: u32) -> Result<(DecodedYuv, String, Phases)> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        decode_keyframe_inner(path, pct)
    })) {
        Ok(r) => r,
        Err(_) => Err(MediaError::Decode(
            "contained decoder panic on malformed ASF input".into(),
        )),
    }
}

fn decode_keyframe_inner(path: &std::path::Path, pct: u32) -> Result<(DecodedYuv, String, Phases)> {
    let mut ph = Phases::default();
    let io0 = crate::metrics::physical_read_bytes();
    let t0 = Instant::now();

    let mut f = File::open(path).map_err(|e| MediaError::Io(e.to_string()))?;
    let mut asf = AsfFile::open(&mut f).map_err(|e| MediaError::Malformed(format!("asf: {e}")))?;
    ph.open_ms = t0.elapsed().as_secs_f64() * 1e3;
    let duration = asf.play_duration_ms.unwrap_or(0);
    if duration == 0 {
        return Err(MediaError::Malformed(
            "ASF file reports no play duration".into(),
        ));
    }
    let target = (duration as u128 * pct.min(99) as u128 / 100) as u32;
    let info = asf
        .video_streams
        .first()
        .cloned()
        .ok_or_else(|| MediaError::Unsupported("no video stream".into()))?;
    let fourcc = String::from_utf8_lossy(&info.codec_four_cc)
        .trim_end_matches('\0')
        .to_string();
    // Bound decoder geometry and packet size before constructing a decoder or
    // allocating an output surface. A malformed File Properties object must not
    // be able to request a huge allocation.
    if info.width == 0
        || info.height == 0
        || info.width > 16_384
        || info.height > 16_384
        || (info.width as u64) * (info.height as u64) > 64_000_000
    {
        return Err(MediaError::Unsupported(format!(
            "ASF video dimensions {}x{} are out of bounds",
            info.width, info.height
        )));
    }
    let packet_size = asf.packet_size as u64;
    if packet_size == 0 || packet_size > 16 << 20 || asf.packet_count == 0 {
        return Err(MediaError::Malformed(
            "ASF packet geometry is invalid".into(),
        ));
    }

    let index = parse_simple_index(path);
    // Choose a start packet. Indexed: the entry for the target time. Unindexed:
    // proportional estimate, backed off to catch a keyframe that starts before
    // the estimate.
    let (start_packet, indexed) = match &index {
        Some(idx) if !idx.packets.is_empty() => {
            let slot = (target / idx.interval_ms.max(1)) as usize;
            let slot = slot.min(idx.packets.len().saturating_sub(1));
            (idx.packets[slot] as u64, true)
        }
        _ => {
            let estimate = (target as u64).saturating_mul(asf.packet_count) / duration.max(1);
            (estimate.saturating_sub(UNINDEXED_BACKOFF as u64), false)
        }
    };
    let start_packet = start_packet.min(asf.packet_count.saturating_sub(1));
    let t_seek = Instant::now();
    f.seek(SeekFrom::Start(
        asf.data_offset + start_packet.saturating_mul(packet_size),
    ))
    .map_err(|e| MediaError::Io(e.to_string()))?;
    ph.seek_ms = t_seek.elapsed().as_secs_f64() * 1e3;

    let mut decoder = Decoder::new(&info)?;
    let mut assembler = Assembler::default();
    let max_packets = MAX_PACKETS
        .min(asf.packet_count.saturating_sub(start_packet) as u32)
        .max(1);
    let mut packets = 0u32;
    let mut keyframes = 0u32;
    let mut best: Option<(u32, wmv_decoder::YuvFrame)> = None;
    let t_packets = Instant::now();
    let mut payload_bytes = 0u64;
    let mut bytes_read = 0u64;

    // Scan forward from the chosen packet for the first independent picture at
    // or after the target. Non-key pictures are not decoded: the scan is a
    // container walk, not a timeline walk.
    while packets < max_packets {
        packets += 1;
        bytes_read = bytes_read.saturating_add(asf.packet_size as u64);
        if bytes_read > MAX_SCAN_BYTES {
            return Err(MediaError::Budget(format!(
                "ASF: {bytes_read} bytes scanned without reaching target {target} ms"
            )));
        }
        let payloads = match asf.read_packet(&mut f) {
            Ok(p) => p,
            Err(wmv_decoder::DecoderError::EndOfStream) => break,
            Err(e) => return Err(MediaError::Malformed(format!("asf: {e}"))),
        };
        let mut saw_video = false;
        for p in payloads {
            if p.stream_number != info.stream_number {
                continue;
            }
            saw_video = true;
            payload_bytes += p.data.len() as u64;
            let Some((pts, key, data)) = assembler.push(p) else {
                continue;
            };
            if !key {
                continue;
            }
            keyframes += 1;
            if keyframes > MAX_KEYFRAMES {
                return Err(MediaError::Budget(format!(
                    "ASF: no keyframe at/after {target} ms within {MAX_KEYFRAMES} keyframes"
                )));
            }
            match decoder.decode(&data, key, pts) {
                Ok(Some(frame)) => {
                    ph.frames_decoded += 1;
                    if pts >= target {
                        best = Some((pts, frame));
                        break;
                    }
                    // Keep the latest decoded keyframe as a fallback for a
                    // target beyond the final keyframe.
                    best = Some((pts, frame));
                }
                Ok(None) => {}
                Err(e) => {
                    // A damaged keyframe should not abort the whole extraction
                    // if a later one is usable.
                    let _ = e;
                }
            }
        }
        if best.is_some() && best.as_ref().map(|(p, _)| *p >= target).unwrap_or(false) {
            break;
        }
        if !saw_video {
            continue;
        }
    }
    ph.packet_ms = t_packets.elapsed().as_secs_f64() * 1e3;
    ph.payload_bytes = payload_bytes;
    ph.packets_read = packets;
    ph.indexed = indexed;

    let Some((pts, frame)) = best else {
        return Err(MediaError::Budget(format!(
            "ASF: no decodable keyframe near {target} ms (indexed: {indexed}, packets read: {packets})"
        )));
    };
    if pts + 5_000 < target {
        return Err(MediaError::Budget(format!(
            "ASF: nearest keyframe {pts} ms is far from target {target} ms"
        )));
    }
    let yuv = DecodedYuv {
        width: frame.width,
        height: frame.height,
        matrix: crate::color::Matrix::Bt601,
        range: crate::color::Range::Limited,
        y: frame.y,
        cb: frame.cb,
        cr: frame.cr,
        pts_ms: pts as u64,
        duration_ms: duration.min(u32::MAX as u64) as u32,
        keyframe: true,
    };
    ph.read_bytes = crate::metrics::physical_read_bytes().saturating_sub(io0);
    ph.decode_ms = ph.packet_ms;
    Ok((yuv, fourcc, ph))
}

/// Sequential, bounded extraction retained as the control path for tests and
/// for diagnosing a broken index. It decodes at most `MAX_SEQUENTIAL_FRAMES`.
pub fn decode_keyframe_sequential(
    path: &std::path::Path,
    pct: u32,
) -> Result<(DecodedYuv, String, Phases)> {
    use wmv_decoder::AsfWmv2Decoder;
    let mut ph = Phases::default();
    let io0 = crate::metrics::physical_read_bytes();
    let t0 = Instant::now();
    let f = File::open(path).map_err(|e| MediaError::Io(e.to_string()))?;
    let mut dec =
        AsfWmv2Decoder::open(f).map_err(|e| MediaError::Malformed(format!("asf: {e}")))?;
    ph.open_ms = t0.elapsed().as_secs_f64() * 1e3;
    let dur = dec.duration_ms().unwrap_or(0);
    let info = dec.video_stream_info();
    let fourcc = String::from_utf8_lossy(&info.codec_four_cc)
        .trim_end_matches('\0')
        .to_string();
    let target = (dur as u128 * pct.min(99) as u128 / 100) as u32;
    let mut frames = 0u32;
    let t1 = Instant::now();
    loop {
        if frames >= MAX_SEQUENTIAL_FRAMES {
            return Err(MediaError::Budget(format!(
                "no keyframe within {MAX_SEQUENTIAL_FRAMES} frames (target {target} ms of {dur} ms)"
            )));
        }
        match dec.next_frame() {
            Ok(Some(fr)) => {
                frames += 1;
                if fr.is_key_frame && fr.pts_ms >= target {
                    ph.frames_decoded = frames;
                    ph.decode_ms = t1.elapsed().as_secs_f64() * 1e3;
                    ph.payload_bytes =
                        (fr.frame.y.len() + fr.frame.cb.len() + fr.frame.cr.len()) as u64;
                    ph.read_bytes = crate::metrics::physical_read_bytes().saturating_sub(io0);
                    ph.packets_read = frames;
                    let yuv = DecodedYuv {
                        width: fr.frame.width,
                        height: fr.frame.height,
                        matrix: crate::color::Matrix::Bt601,
                        range: crate::color::Range::Limited,
                        y: fr.frame.y,
                        cb: fr.frame.cb,
                        cr: fr.frame.cr,
                        pts_ms: fr.pts_ms as u64,
                        duration_ms: dur.min(u32::MAX as u64) as u32,
                        keyframe: true,
                    };
                    return Ok((yuv, fourcc, ph));
                }
            }
            Ok(None) => return Err(MediaError::Malformed("end of stream before target".into())),
            Err(e) => return Err(MediaError::Decode(format!("{e}"))),
        }
    }
}
