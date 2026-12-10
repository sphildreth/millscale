//! VP9-in-WebM keyframe decoding.
//!
//! WebM is Matroska; the OxideAV demuxer supplies VP9 packets and `vp9dec` does
//! the picture decode. This path is deliberately bounded: packets are read from
//! the start, at most 64 are decoded, and at most 32 MiB of payload is read. It
//! is used for thumbnails only, not playback.

use std::time::Instant;

use oxideav_core::MediaType;
use vp9dec::PlaneData;

use crate::metrics::Phases;
use crate::{DecodedYuv, MediaError, Result};

const MAX_PACKETS: usize = 64;
const MAX_BYTES: usize = 32 << 20;

fn context() -> &'static oxideav_core::RuntimeContext {
    use std::sync::OnceLock;
    static CTX: OnceLock<oxideav_core::RuntimeContext> = OnceLock::new();
    CTX.get_or_init(|| {
        let mut ctx = oxideav_core::RuntimeContext::new();
        oxideav_mkv::register(&mut ctx);
        ctx
    })
}

fn open(path: &std::path::Path) -> Result<Box<dyn oxideav_core::Demuxer>> {
    let ctx = context();
    let file = std::fs::File::open(path).map_err(|e| MediaError::Io(e.to_string()))?;
    ctx.containers
        .open_demuxer("matroska", Box::new(file), &ctx.codecs)
        .map_err(|e| MediaError::Malformed(format!("webm: {e}")))
}

pub fn is_vp9(path: &std::path::Path) -> Result<bool> {
    let demux = open(path)?;
    Ok(demux.streams().iter().any(|s| {
        s.params.media_type == MediaType::Video
            && s.params
                .codec_id
                .as_str()
                .to_ascii_lowercase()
                .contains("vp9")
    }))
}

pub fn decode(path: &std::path::Path, _pct: u32) -> Result<(DecodedYuv, String, Phases)> {
    let mut demux = open(path)?;
    let (idx, params) = demux
        .streams()
        .iter()
        .find(|s| {
            s.params.media_type == MediaType::Video
                && s.params
                    .codec_id
                    .as_str()
                    .to_ascii_lowercase()
                    .contains("vp9")
        })
        .map(|s| (s.index, s.params.clone()))
        .ok_or_else(|| MediaError::Unsupported("webm: no VP9 video stream".into()))?;
    let w = params.width.unwrap_or(0);
    let h = params.height.unwrap_or(0);
    if w == 0 || h == 0 || (w as u64) * (h as u64) > 64_000_000 {
        return Err(MediaError::Unsupported(
            "webm: video dimensions out of bounds".into(),
        ));
    }
    let duration_us = demux.duration_micros().unwrap_or(0).max(0);
    let mut dec = vp9dec::Decoder::new();
    let t = Instant::now();
    let mut bytes = 0usize;
    let mut best = None;
    let mut packets = 0usize;
    while packets < MAX_PACKETS {
        let p = match demux.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if p.stream_index != idx {
            continue;
        }
        packets += 1;
        bytes = bytes.saturating_add(p.data.len());
        if bytes > MAX_BYTES {
            return Err(MediaError::Budget(
                "webm: VP9 packet budget exceeded".into(),
            ));
        }
        let frames = dec
            .decode_frame(&p.data)
            .map_err(|e| MediaError::Decode(format!("vp9: {e}")))?;
        for frame in frames {
            if frame.frame.is_some() {
                best = frame.frame;
            }
        }
    }
    let Some(frame) = best else {
        return Err(MediaError::Decode("vp9: no decoded frame".into()));
    };
    if frame.bit_depth != 8 || frame.subsampling_x != 1 || frame.subsampling_y != 1 {
        return Err(MediaError::Unsupported(
            "vp9: only 8-bit 4:2:0 is supported for thumbnails".into(),
        ));
    }
    let PlaneData::U8(y) = frame.y else {
        return Err(MediaError::Decode("vp9: unexpected luma format".into()));
    };
    let PlaneData::U8(cb) = frame.u else {
        return Err(MediaError::Decode("vp9: unexpected Cb format".into()));
    };
    let PlaneData::U8(cr) = frame.v else {
        return Err(MediaError::Decode("vp9: unexpected Cr format".into()));
    };
    let (fw, fh) = (frame.width, frame.height);
    if y.len() < (fw as usize) * (fh as usize)
        || cb.len() < fw.div_ceil(2) as usize * fh.div_ceil(2) as usize
        || cr.len() < fw.div_ceil(2) as usize * fh.div_ceil(2) as usize
    {
        return Err(MediaError::Decode("vp9: truncated planes".into()));
    }
    let mut ph = Phases::default();
    ph.decode_ms = t.elapsed().as_secs_f64() * 1e3;
    ph.packet_ms = ph.decode_ms;
    ph.payload_bytes = bytes as u64;
    Ok((
        DecodedYuv {
            width: fw,
            height: fh,
            matrix: crate::color::Matrix::Bt601,
            range: crate::color::Range::Limited,
            y,
            cb,
            cr,
            pts_ms: 0,
            duration_ms: (duration_us / 1000).clamp(0, u32::MAX as i64) as u32,
            keyframe: true,
        },
        "VP9".into(),
        ph,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/webm_vp9_320x180_1s.webm")
    }

    #[test]
    fn recognises_and_decodes_vp9() {
        assert!(is_vp9(&fixture()).unwrap());
        let (yuv, codec, _) = decode(&fixture(), 15).unwrap();
        assert_eq!((yuv.width, yuv.height), (320, 180));
        assert_eq!(codec, "VP9");
        assert!(yuv.duration_ms >= 900, "duration {}", yuv.duration_ms);
        assert!(yuv.y.iter().any(|&v| v != yuv.y[0]));
    }
}
