//! MillScale native video thumbnail engine (pure Rust, no C, no external processes).
//!
//! Scope is deliberately narrow: find one independently-decodable picture near a
//! requested position, decode it, scale the *YUV planes* to thumbnail size, and
//! convert to RGB once. No playback, no audio, no transcoding.

pub mod asf_wmv;
pub mod color;
pub mod generic;
pub mod inventory;
pub mod metrics;
pub mod mp4_demux;
pub mod mp4_h264;
pub mod resize;
mod vp8;
mod vp9;

use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub struct ThumbParams {
    pub width: u32,
    pub height: u32,
    /// Where in the file to sample, in percent of duration.
    pub position_pct: u32,
}

impl Default for ThumbParams {
    fn default() -> Self {
        Self {
            width: 160,
            height: 90,
            position_pct: 15,
        }
    }
}

/// Decoded planes at native resolution. 8-bit 4:2:0 only for now.
pub struct DecodedYuv {
    pub width: u32,
    /// Colour matrix chosen for this stream (VUI metadata when present).
    pub matrix: color::Matrix,
    pub range: color::Range,
    pub height: u32,
    pub y: Vec<u8>,
    pub cb: Vec<u8>,
    pub cr: Vec<u8>,
    pub pts_ms: u64,
    /// Container duration in milliseconds (0 when unknown).
    pub duration_ms: u32,
    pub keyframe: bool,
}

pub struct Thumb {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    pub src_width: u32,
    pub src_height: u32,
    pub pts_ms: u64,
    /// Container duration in milliseconds (0 when unknown).
    pub duration_ms: u32,
    pub codec: String,
    pub path: metrics::Phases,
}

#[derive(Debug)]
pub enum MediaError {
    Unsupported(String),
    Malformed(String),
    Io(String),
    Decode(String),
    Budget(String),
}

impl std::fmt::Display for MediaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MediaError::Unsupported(s) => write!(f, "unsupported: {s}"),
            MediaError::Malformed(s) => write!(f, "malformed: {s}"),
            MediaError::Io(s) => write!(f, "io: {s}"),
            MediaError::Decode(s) => write!(f, "decode: {s}"),
            MediaError::Budget(s) => write!(f, "budget: {s}"),
        }
    }
}

impl std::error::Error for MediaError {}

pub type Result<T> = std::result::Result<T, MediaError>;

/// `CodecId`'s Debug form is `CodecId("h264")`; extract the inner name.
pub fn codec_name(id: &impl std::fmt::Debug) -> String {
    let d = format!("{id:?}");
    let inner = d
        .trim_start_matches("CodecId(")
        .trim_end_matches(')')
        .trim_matches('"');
    if inner.is_empty() {
        d
    } else {
        inner.to_string()
    }
}

/// Sniff the container from the first bytes of the file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Container {
    Mp4,
    Asf,
    Matroska,
    Avi,
    MpegTs,
    Unknown,
}

pub fn sniff(path: &Path) -> Result<Container> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| MediaError::Io(e.to_string()))?;
    let mut head = [0u8; 377];
    let n = f
        .read(&mut head)
        .map_err(|e| MediaError::Io(e.to_string()))?;
    if n < 12 {
        return Err(MediaError::Malformed("file too short".into()));
    }
    if n >= 377 && head[0] == 0x47 && head[188] == 0x47 && head[376] == 0x47 {
        return Ok(Container::MpegTs);
    }
    Ok(if &head[4..8] == b"ftyp" {
        Container::Mp4
    } else if &head[0..4] == b"\x30\x26\xB2\x75" {
        Container::Asf
    } else if &head[0..4] == b"\x1A\x45\xDF\xA3" {
        Container::Matroska
    } else if &head[0..4] == b"RIFF" && &head[8..12] == b"AVI " {
        Container::Avi
    } else {
        Container::Unknown
    })
}

/// Extract a thumbnail from any supported file.
pub fn thumbnail(path: &Path, p: ThumbParams) -> Result<Thumb> {
    let t0 = std::time::Instant::now();
    let container = sniff(path)?;
    if container == Container::Avi
        && let Some(t) = generic::try_mjpeg_thumbnail(path, p)?
    {
        return Ok(t);
    }
    let mut t = metrics::Phases::default();
    let (yuv, codec, mut phases) = match container {
        // The hand-written MP4/H.264 path is faster; HEVC and every other
        // supported container go through the generic OxideAV pipeline.
        Container::Mp4 => match mp4_demux::Mp4File::open_h264_only(path) {
            Ok(Some((mp4, open_ms))) => {
                mp4_h264::decode_keyframe_from_mp4(mp4, open_ms, p.position_pct)?
            }
            // The open file's first video track is not H.264: let the generic
            // OxideAV pipeline handle HEVC and every other codec.
            Ok(None) => generic::decode_keyframe(path, container, p.position_pct)?,
            // Preserve the fragmented-MP4 diagnosis rather than silently
            // treating it as "unsupported by the fast path".
            Err(e @ MediaError::Unsupported(_)) => return Err(e),
            Err(_) => generic::decode_keyframe(path, container, p.position_pct)?,
        },
        Container::Asf => asf_wmv::decode_keyframe(path, p.position_pct)?,
        Container::Matroska => {
            if vp9::is_vp9(path)? {
                vp9::decode(path, p.position_pct)?
            } else if vp8::is_vp8(path)? {
                vp8::decode(path, p.position_pct)?
            } else {
                generic::decode_keyframe(path, container, p.position_pct)?
            }
        }
        Container::Avi | Container::MpegTs => {
            generic::decode_keyframe(path, container, p.position_pct)?
        }
        other => return Err(MediaError::Unsupported(format!("container {other:?}"))),
    };
    phases.total_ms = t0.elapsed().as_secs_f64() * 1e3;
    let _ = &mut t;
    // Never hand a partially reconstructed surface to the colour converter or
    // the cache. Plane lengths are exact for 4:2:0; a decoder that returns a
    // short/long frame is a failure, not a thumbnail.
    let need_y = yuv.width as usize * yuv.height as usize;
    let need_c = need_y.div_ceil(4);
    if yuv.width == 0
        || yuv.height == 0
        || yuv.y.len() != need_y
        || yuv.cb.len() != need_c
        || yuv.cr.len() != need_c
    {
        return Err(MediaError::Decode(format!(
            "decoder returned an incomplete frame ({}x{}, planes {}/{}/{})",
            yuv.width,
            yuv.height,
            yuv.y.len(),
            yuv.cb.len(),
            yuv.cr.len()
        )));
    }
    let (tw, th) = resize::fit(yuv.width, yuv.height, p.width, p.height);
    // Scale the planes first, convert once at thumbnail size.
    let t2 = std::time::Instant::now();
    let rgb = color::yuv420_to_rgb_scaled(&yuv, tw, th, yuv.matrix, yuv.range)?;
    let convert_ms = t2.elapsed().as_secs_f64() * 1e3;
    Ok(Thumb {
        width: tw,
        height: th,
        rgb,
        src_width: yuv.width,
        src_height: yuv.height,
        pts_ms: yuv.pts_ms,
        duration_ms: yuv.duration_ms,
        codec,
        path: metrics::Phases {
            convert_ms,
            total_ms: t0.elapsed().as_secs_f64() * 1e3,
            ..phases
        },
    })
}
