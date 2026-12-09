//! Container-generic video keyframe extraction on the OxideAV demux/decoder
//! stack.
//!
//! The hand-written MP4/H.264 and ASF paths stay for their measured hot paths.
//! This module covers the other priority containers and codecs with one bounded
//! pipeline: open, find the video track, seek to the requested position, decode
//! an independently decodable picture, copy its YUV 4:2:0 planes, and stop.
//!
//! Limits: at most 16 packets and 32 MiB of payload are read after the seek;
//! one flush; frame geometry and plane strides are validated before copying.
//! Unsupported pixel layouts (10-bit, 4:2:2, 4:4:4) are refused explicitly
//! rather than converted incorrectly.

use std::sync::OnceLock;
use std::time::Instant;

use oxideav_core::{ColorRange, Frame, MatrixCoefficients, MediaType, PixelFormat, RuntimeContext};

use crate::metrics::Phases;
use crate::{DecodedYuv, MediaError, Result};

const MAX_PACKETS: usize = 16;
const MAX_BYTES: usize = 32 << 20;

fn context() -> &'static RuntimeContext {
    static CTX: OnceLock<RuntimeContext> = OnceLock::new();
    CTX.get_or_init(|| {
        let mut ctx = RuntimeContext::new();
        oxideav_mkv::register(&mut ctx);
        oxideav_mpegts::register(&mut ctx);
        oxideav_avi::register(&mut ctx);
        oxideav_mp4::register(&mut ctx);
        oxideav_h264::register(&mut ctx);
        oxideav_h265::register(&mut ctx);
        oxideav_mpeg4video::register(&mut ctx);
        ctx
    })
}

fn container_name(c: crate::Container) -> Option<&'static str> {
    match c {
        crate::Container::Matroska => Some("matroska"),
        crate::Container::Avi => Some("avi"),
        crate::Container::Mp4 => Some("mp4"),
        crate::Container::MpegTs => Some("mpegts"),
        _ => None,
    }
}

fn codec_label(id: &str) -> String {
    let lower = id.to_ascii_lowercase();
    if lower.contains("h264") || lower == "avc1" {
        "H.264".into()
    } else if lower.contains("h265") || lower.contains("hevc") || lower == "hvc1" {
        "HEVC".into()
    } else if lower.contains("mpeg4") {
        "MPEG-4".into()
    } else {
        id.to_string()
    }
}

fn matrix_of(sig: Option<&oxideav_core::ColorSignal>, height: u32) -> crate::color::Matrix {
    match sig.map(|s| s.matrix) {
        Some(MatrixCoefficients(1)) => crate::color::Matrix::Bt709,
        Some(MatrixCoefficients(5 | 6)) => crate::color::Matrix::Bt601,
        _ if height >= 720 => crate::color::Matrix::Bt709,
        _ => crate::color::Matrix::Bt601,
    }
}

fn range_of(sig: Option<&oxideav_core::ColorSignal>) -> crate::color::Range {
    match sig.map(|s| s.range) {
        Some(ColorRange::Full) => crate::color::Range::Full,
        _ => crate::color::Range::Limited,
    }
}

fn copy_plane(plane: &oxideav_core::VideoPlane, width: u32, height: u32) -> Option<Vec<u8>> {
    let stride = plane.stride;
    let need = stride.checked_mul(height as usize)?;
    if stride < width as usize || plane.data.len() < need {
        return None;
    }
    let mut out = Vec::with_capacity(width as usize * height as usize);
    for row in 0..height as usize {
        let start = row * stride;
        out.extend_from_slice(&plane.data[start..start + width as usize]);
    }
    Some(out)
}

/// Header-only inventory probe for the OxideAV-backed containers. Shares the
/// same registration and bounds as the decode path; never decodes a frame.
pub fn probe(
    path: &std::path::Path,
    container: crate::Container,
) -> Result<(String, String, u32, u32, u64, usize)> {
    let name = container_name(container)
        .ok_or_else(|| MediaError::Unsupported(format!("container {container:?}")))?;
    let ctx = context();
    let file = std::fs::File::open(path).map_err(|e| MediaError::Io(e.to_string()))?;
    let demux = ctx
        .containers
        .open_demuxer(name, Box::new(file), &ctx.codecs)
        .map_err(|e| MediaError::Malformed(format!("{name}: {e}")))?;
    let mut video = 0usize;
    let mut found = None;
    for s in demux.streams() {
        if s.params.media_type == MediaType::Video {
            video += 1;
            if found.is_none() {
                found = Some(&s.params);
            }
        }
    }
    let params =
        found.ok_or_else(|| MediaError::Unsupported(format!("{name}: no video stream")))?;
    let duration_us = demux.duration_micros().unwrap_or(0);
    Ok((
        name.to_string(),
        codec_label(params.codec_id.as_str()),
        params.width.unwrap_or(0),
        params.height.unwrap_or(0),
        duration_us.max(0) as u64 / 1000,
        video,
    ))
}

pub fn decode_keyframe(
    path: &std::path::Path,
    container: crate::Container,
    pct: u32,
) -> Result<(DecodedYuv, String, Phases)> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        decode_inner(path, container, pct)
    })) {
        Ok(r) => r,
        Err(_) => Err(MediaError::Decode(
            "contained decoder panic on malformed media".into(),
        )),
    }
}

fn decode_inner(
    path: &std::path::Path,
    container: crate::Container,
    pct: u32,
) -> Result<(DecodedYuv, String, Phases)> {
    let name = container_name(container)
        .ok_or_else(|| MediaError::Unsupported(format!("container {container:?}")))?;
    let ctx = context();
    let mut ph = Phases::default();
    let t0 = Instant::now();
    let file = std::fs::File::open(path).map_err(|e| MediaError::Io(e.to_string()))?;
    let mut demux = ctx
        .containers
        .open_demuxer(name, Box::new(file), &ctx.codecs)
        .map_err(|e| MediaError::Malformed(format!("{name}: {e}")))?;
    ph.open_ms = t0.elapsed().as_secs_f64() * 1e3;

    let (idx, params) = demux
        .streams()
        .iter()
        .find(|s| s.params.media_type == MediaType::Video)
        .map(|s| (s.index, s.params.clone()))
        .ok_or_else(|| MediaError::Unsupported(format!("{name}: no video stream")))?;
    if params.width.unwrap_or(0) == 0
        || params.height.unwrap_or(0) == 0
        || params.width.unwrap_or(0) as u64 * params.height.unwrap_or(0) as u64 > 64_000_000
    {
        return Err(MediaError::Unsupported(
            "video dimensions out of bounds".into(),
        ));
    }
    let codec = codec_label(params.codec_id.as_str());
    let duration_us = demux.duration_micros().unwrap_or(0);
    if duration_us <= 0 {
        return Err(MediaError::Malformed(format!("{name}: no usable duration")));
    }
    let target_us = duration_us as i128 * pct.min(99) as i128 / 100;
    let tb = demux
        .streams()
        .iter()
        .find(|s| s.index == idx)
        .map(|s| s.time_base)
        .ok_or_else(|| MediaError::Malformed("stream disappeared".into()))?;
    // Stream time base: units per second = den/num.
    let target_units =
        (target_us * tb.den() as i128 / (tb.num().max(1) as i128 * 1_000_000)).max(0) as i64;
    let t1 = Instant::now();
    let seeked = demux.seek_to(idx, target_units).unwrap_or(target_units);
    ph.seek_ms = t1.elapsed().as_secs_f64() * 1e3;

    let mut dec = ctx
        .codecs
        .first_decoder(&params)
        .map_err(|e| MediaError::Unsupported(format!("{codec}: {e}")))?;
    let t2 = Instant::now();
    let mut bytes = 0usize;
    let mut sent = 0usize;
    let mut frame: Option<Frame> = None;
    for _ in 0..MAX_PACKETS {
        let p = match demux.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if p.stream_index != idx {
            continue;
        }
        bytes = bytes.saturating_add(p.data.len());
        if bytes > MAX_BYTES {
            return Err(MediaError::Budget(format!(
                "{codec}: packet budget exceeded after seek"
            )));
        }
        if sent == 0 && !p.flags.keyframe {
            // A seek that lands on a dependent frame cannot be decoded alone.
            continue;
        }
        ph.payload_bytes = ph.payload_bytes.saturating_add(p.data.len() as u64);
        if dec.send_packet(&p).is_err() {
            break;
        }
        sent += 1;
        if sent >= 4 {
            break;
        }
    }
    if sent == 0 {
        return Err(MediaError::Budget(format!(
            "{codec}: no keyframe near target {target_us} µs (seek {seeked})"
        )));
    }
    let _ = dec.flush();
    for _ in 0..8 {
        match dec.receive_frame() {
            Ok(f @ Frame::Video(_)) => {
                frame = Some(f);
                break;
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    ph.packet_ms = t2.elapsed().as_secs_f64() * 1e3;
    let Some(Frame::Video(v)) = frame else {
        return Err(MediaError::Budget(format!(
            "{codec}: decoder produced no picture"
        )));
    };
    let w = params.width.unwrap_or(0);
    let h = params.height.unwrap_or(0);
    let planes = v.image_planes();
    let format = params.pixel_format;
    let chroma = match format {
        Some(PixelFormat::Yuv420P | PixelFormat::YuvJ420P) | None if planes.len() == 3 => {
            (h.div_ceil(2), w.div_ceil(2))
        }
        Some(other) => {
            return Err(MediaError::Unsupported(format!(
                "{codec}: pixel format {other:?} is not 8-bit 4:2:0"
            )));
        }
        None => {
            return Err(MediaError::Unsupported(format!(
                "{codec}: unknown pixel format"
            )));
        }
    };
    let y = copy_plane(&planes[0], w, h)
        .ok_or_else(|| MediaError::Decode("luma plane is truncated".into()))?;
    let cb = copy_plane(&planes[1], chroma.1, chroma.0)
        .ok_or_else(|| MediaError::Decode("Cb plane is truncated".into()))?;
    let cr = copy_plane(&planes[2], chroma.1, chroma.0)
        .ok_or_else(|| MediaError::Decode("Cr plane is truncated".into()))?;
    let sig = v.color_signal();
    let sig = sig.as_ref().or(Some(&params.color_signal));
    let pts_ms = v
        .pts
        .map(|p| (p as i128 * 1_000_000 / (tb.den().max(1) as i128) * tb.num() as i128) / 1000)
        .unwrap_or(target_units as i128) as u64;
    let yuv = DecodedYuv {
        width: w,
        height: h,
        matrix: matrix_of(sig, h),
        range: range_of(sig),
        y,
        cb,
        cr,
        pts_ms,
        duration_ms: (duration_us / 1000).clamp(0, u32::MAX as i64) as u32,
        keyframe: true,
    };
    ph.decode_ms = ph.packet_ms;
    Ok((yuv, codec, ph))
}

// ---------------------------------------------------------------- MJPEG

/// AVI/MJPEG is not handled by a registered OxideAV decoder. Each packet is a
/// complete JPEG, so it is decoded directly and resized in RGB. Returns `None`
/// for AVI files whose video track is not MJPEG.
/// Expand an 8-bit grayscale JPEG frame to RGB24.
fn expand_l8_to_rgb(pixels: Vec<u8>) -> Vec<u8> {
    let mut v = Vec::with_capacity(pixels.len() * 3);
    for p in pixels {
        v.extend_from_slice(&[p, p, p]);
    }
    v
}

pub fn try_mjpeg_thumbnail(
    path: &std::path::Path,
    p: crate::ThumbParams,
) -> Result<Option<crate::Thumb>> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mjpeg_inner(path, p))) {
        Ok(r) => r,
        Err(_) => Err(MediaError::Decode(
            "contained decoder panic on malformed MJPEG".into(),
        )),
    }
}

fn mjpeg_inner(path: &std::path::Path, p: crate::ThumbParams) -> Result<Option<crate::Thumb>> {
    let ctx = context();
    let t0 = Instant::now();
    let file = std::fs::File::open(path).map_err(|e| MediaError::Io(e.to_string()))?;
    let mut demux = ctx
        .containers
        .open_demuxer("avi", Box::new(file), &ctx.codecs)
        .map_err(|e| MediaError::Malformed(format!("avi: {e}")))?;
    let (idx, params) = match demux
        .streams()
        .iter()
        .find(|s| s.params.media_type == MediaType::Video)
        .map(|s| (s.index, s.params.clone()))
    {
        Some(v) => v,
        None => return Ok(None),
    };
    if !params
        .codec_id
        .as_str()
        .to_ascii_lowercase()
        .contains("mjpg")
    {
        return Ok(None);
    }
    let duration_us = demux.duration_micros().unwrap_or(0);
    if duration_us <= 0 {
        return Err(MediaError::Malformed("avi: no usable duration".into()));
    }
    let tb = demux.streams()[idx as usize].time_base;
    let target_us = duration_us as i128 * p.position_pct.min(99) as i128 / 100;
    let target_units =
        (target_us * tb.den() as i128 / (tb.num().max(1) as i128 * 1_000_000)).max(0) as i64;
    let _ = demux.seek_to(idx, target_units);
    let mut bytes = 0usize;
    let mut data = None;
    for _ in 0..MAX_PACKETS {
        let pkt = match demux.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if pkt.stream_index != idx {
            continue;
        }
        bytes = bytes.saturating_add(pkt.data.len());
        if bytes > MAX_BYTES {
            return Err(MediaError::Budget("MJPEG packet budget exceeded".into()));
        }
        if pkt.flags.keyframe || data.is_none() {
            data = Some((pkt.data, pkt.pts));
            if pkt.flags.keyframe {
                break;
            }
        }
    }
    let Some((jpeg, pts)) = data else {
        return Err(MediaError::Budget("MJPEG: no frame near target".into()));
    };
    let mut dec = jpeg_decoder::Decoder::new(std::io::Cursor::new(&jpeg));
    // Read the true native dimensions first, then ask the decoder for a
    // reduced-resolution IDCT close to the thumbnail size instead of decoding
    // full 1080p/4K and downscaling afterwards.
    dec.read_info()
        .map_err(|e| MediaError::Decode(format!("MJPEG: {e}")))?;
    let info0 = dec
        .info()
        .ok_or_else(|| MediaError::Malformed("MJPEG: missing JPEG header".into()))?;
    let (src_w, src_h) = (info0.width as u32, info0.height as u32);
    if src_w == 0 || src_h == 0 || src_w as u64 * src_h as u64 > 64_000_000 {
        return Err(MediaError::Decode("MJPEG: invalid frame geometry".into()));
    }
    let (tw, th) = crate::resize::fit(src_w, src_h, p.width, p.height);
    let _ = dec.scale(
        tw.min(u16::MAX as u32) as u16,
        th.min(u16::MAX as u32) as u16,
    );
    let pixels = dec
        .decode()
        .map_err(|e| MediaError::Decode(format!("MJPEG: {e}")))?;
    let info = dec
        .info()
        .ok_or_else(|| MediaError::Malformed("MJPEG: missing JPEG header".into()))?;
    let (sw, sh) = (info.width as u32, info.height as u32);
    let rgb = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => pixels,
        jpeg_decoder::PixelFormat::L8 => expand_l8_to_rgb(pixels),
        other => {
            return Err(MediaError::Unsupported(format!(
                "MJPEG pixel format {other:?}"
            )));
        }
    };
    if sw == 0
        || sh == 0
        || sw as u64 * sh as u64 > 64_000_000
        || rgb.len() < (sw * sh * 3) as usize
    {
        return Err(MediaError::Decode("MJPEG: invalid frame geometry".into()));
    }
    let t2 = Instant::now();
    let out = if (sw, sh) == (tw, th) {
        rgb
    } else {
        let src = fast_image_resize::images::Image::from_vec_u8(
            sw,
            sh,
            rgb,
            fast_image_resize::PixelType::U8x3,
        )
        .map_err(|e| MediaError::Decode(format!("MJPEG resize source: {e}")))?;
        let mut dst =
            fast_image_resize::images::Image::new(tw, th, fast_image_resize::PixelType::U8x3);
        let mut resizer = fast_image_resize::Resizer::new();
        resizer
            .resize(
                &src,
                &mut dst,
                &fast_image_resize::ResizeOptions::new().resize_alg(
                    fast_image_resize::ResizeAlg::Convolution(
                        fast_image_resize::FilterType::Bilinear,
                    ),
                ),
            )
            .map_err(|e| MediaError::Decode(format!("MJPEG resize: {e}")))?;
        dst.into_vec()
    };
    let pts_ms = pts
        .map(|p| (p as i128 * 1_000_000 / tb.den().max(1) as i128 * tb.num() as i128) / 1000)
        .unwrap_or(0) as u64;
    Ok(Some(crate::Thumb {
        width: tw,
        height: th,
        rgb: out,
        src_width: src_w,
        src_height: src_h,
        pts_ms,
        duration_ms: (duration_us / 1000).clamp(0, u32::MAX as i64) as u32,
        codec: "MJPEG".into(),
        path: Phases {
            open_ms: 0.0,
            seek_ms: 0.0,
            packet_ms: 0.0,
            decode_ms: t2.elapsed().as_secs_f64() * 1e3,
            convert_ms: t2.elapsed().as_secs_f64() * 1e3,
            total_ms: t0.elapsed().as_secs_f64() * 1e3,
            ..Default::default()
        },
    }))
}
