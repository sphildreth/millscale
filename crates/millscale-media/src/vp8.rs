//! VP8-in-WebM keyframe decoding.
//!
//! WebM is Matroska; the OxideAV demuxer supplies VP8 packets and
//! `vp8-decoder` does the picture decode. Bounded like the VP9 path: at most 64
//! packets and 32 MiB are read from the start, thumbnails only.

use std::time::Instant;

use oxideav_core::MediaType;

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

fn is_codec(path: &std::path::Path, needle: &str) -> Result<bool> {
    let demux = open(path)?;
    Ok(demux.streams().iter().any(|s| {
        s.params.media_type == MediaType::Video
            && s.params
                .codec_id
                .as_str()
                .to_ascii_lowercase()
                .contains(needle)
    }))
}

pub fn is_vp8(path: &std::path::Path) -> Result<bool> {
    is_codec(path, "vp8")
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
                    .contains("vp8")
        })
        .map(|s| (s.index, s.params.clone()))
        .ok_or_else(|| MediaError::Unsupported("webm: no VP8 video stream".into()))?;
    let w = params.width.unwrap_or(0);
    let h = params.height.unwrap_or(0);
    if w == 0 || h == 0 || (w as u64) * (h as u64) > 64_000_000 {
        return Err(MediaError::Unsupported(
            "webm: video dimensions out of bounds".into(),
        ));
    }
    let duration_us = demux.duration_micros().unwrap_or(0).max(0);
    let mut dec = vp8_decoder::Decoder::new();
    let t = Instant::now();
    let mut bytes = 0usize;
    let mut best: Option<(u32, u32, Vec<u8>)> = None;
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
                "webm: VP8 packet budget exceeded".into(),
            ));
        }
        match dec.decode(&p.data) {
            Ok(Some(pic)) => best = Some((pic.width, pic.height, pic.to_i420())),
            Ok(None) => {}
            Err(vp8_decoder::DecodeError::NeedKeyframe) => continue,
            Err(e) => return Err(MediaError::Decode(format!("vp8: {e}"))),
        }
    }
    let Some((fw, fh, i420)) = best else {
        return Err(MediaError::Decode("vp8: no decoded frame".into()));
    };
    let y_len = fw as usize * fh as usize;
    let c_len = fw.div_ceil(2) as usize * fh.div_ceil(2) as usize;
    if i420.len() < y_len + 2 * c_len {
        return Err(MediaError::Decode("vp8: truncated I420 frame".into()));
    }
    let y = i420[..y_len].to_vec();
    let cb = i420[y_len..y_len + c_len].to_vec();
    let cr = i420[y_len + c_len..y_len + 2 * c_len].to_vec();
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
        "VP8".into(),
        ph,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/webm_vp8_320x180_1s.webm")
    }

    #[test]
    fn recognises_and_decodes_vp8() {
        assert!(is_vp8(&fixture()).unwrap());
        let (yuv, codec, _) = decode(&fixture(), 15).unwrap();
        assert_eq!((yuv.width, yuv.height), (320, 180));
        assert_eq!(codec, "VP8");
        assert!(yuv.y.iter().any(|&v| v != yuv.y[0]));
    }
}
