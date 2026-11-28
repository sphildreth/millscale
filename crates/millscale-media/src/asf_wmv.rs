//! ASF / WMV keyframe extraction on `wmv-decoder`.
//!
//! The container reader is sequential today, so this path is bounded: it decodes
//! at most [`MAX_SEQUENTIAL_FRAMES`] frames and refuses rather than running away.
//! That bound is a stop-gap; the index-based seek replaces it.

use std::fs::File;
use std::time::Instant;

use wmv_decoder::AsfWmv2Decoder;

use crate::metrics::Phases;
use crate::{DecodedYuv, MediaError, Result};

/// Hard ceiling on frames decoded while walking to a target timestamp, so a
/// 1-hour file cannot turn a thumbnail into a minute of CPU.
pub const MAX_SEQUENTIAL_FRAMES: u32 = 2_000;

pub fn decode_keyframe(path: &std::path::Path, pct: u32) -> Result<(DecodedYuv, String, Phases)> {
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

    let t1 = Instant::now();
    let mut frames = 0u32;
    loop {
        if frames >= MAX_SEQUENTIAL_FRAMES {
            return Err(MediaError::Budget(format!(
                "no keyframe within {MAX_SEQUENTIAL_FRAMES} frames (target {target} ms of {dur} ms); \
                 ASF index-based seek not implemented yet"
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
                    let yuv = DecodedYuv {
                        width: fr.frame.width,
                        height: fr.frame.height,
                        matrix: crate::color::Matrix::Bt601,
                        range: crate::color::Range::Limited,
                        y: fr.frame.y,
                        cb: fr.frame.cb,
                        cr: fr.frame.cr,
                        pts_ms: fr.pts_ms as u64,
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
