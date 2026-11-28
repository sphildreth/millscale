//! The decoder ladder.
//!
//! Ordered by how much work each step avoids:
//!
//!   1. **Embedded EXIF thumbnail** — decode a 160×120 JPEG instead of a 12-megapixel
//!      one. This is the difference between ~0.1 ms and ~40 ms.
//!   2. **JPEG reduced-resolution decode** — `jpeg-decoder` can run the IDCT at 1/2,
//!      1/4 or 1/8 scale, so a 12 MP JPEG costs 1/64th of the pixels and memory.
//!   3. **Full decode** with a hard allocation limit, then a SIMD resize.
//!
//! Every path is bounded: dimensions are checked before pixels are allocated, and
//! malformed input returns an error rather than panicking or exhausting memory.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use fast_image_resize::PixelType;
use fast_image_resize::images::Image;
use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};

use crate::probe::{self, Format, Probe};

/// Refuse to decode anything larger than this, in pixels. 64 MP is above every
/// consumer camera and about 192 MiB as RGB8 — large enough to be useful, small
/// enough that a hostile file cannot take the process down.
pub const MAX_SOURCE_PIXELS: u64 = 64_000_000;
/// Hard ceiling on a single decoded allocation.
pub const MAX_DECODE_BYTES: u64 = 320 << 20;
/// Do not bother with an embedded thumbnail smaller than this fraction of the
/// requested size; upscaling a tiny thumb looks worse than decoding properly.
const EXIF_THUMB_MIN_RATIO: f32 = 0.70;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DecodePath {
    /// Served from the persistent cache without touching the source.
    Cache,
    ExifThumb,
    JpegScaled,
    Full,
}

impl DecodePath {
    pub fn label(self) -> &'static str {
        match self {
            DecodePath::Cache => "cache",
            DecodePath::ExifThumb => "exif",
            DecodePath::JpegScaled => "jpeg-scaled",
            DecodePath::Full => "full",
        }
    }
}

pub struct Decoded {
    pub w: u32,
    pub h: u32,
    /// `0x00RRGGBB`, already oriented and resized.
    pub px: Vec<u32>,
    pub path: DecodePath,
    /// Bytes actually read from the file (head + payload).
    pub src_bytes: u64,
    pub orientation: u8,
}

#[derive(Debug)]
pub enum DecodeError {
    Io(std::io::Error),
    Unsupported,
    TooLarge(u64),
    Decode(String),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::Io(e) => write!(f, "io: {e}"),
            DecodeError::Unsupported => write!(f, "unsupported format"),
            DecodeError::TooLarge(px) => write!(f, "too large: {px} px"),
            DecodeError::Decode(s) => write!(f, "decode: {s}"),
        }
    }
}

impl From<std::io::Error> for DecodeError {
    fn from(e: std::io::Error) -> Self {
        DecodeError::Io(e)
    }
}

/// Fast filter for grid thumbnails, better filter for previews.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quality {
    Thumb,
    Preview,
}

impl Quality {
    fn alg(self) -> ResizeAlg {
        match self {
            Quality::Thumb => ResizeAlg::Convolution(FilterType::Bilinear),
            Quality::Preview => ResizeAlg::Convolution(FilterType::CatmullRom),
        }
    }
}

/// Decode `path` into an oriented, resized `tw`×`th` (fit inside) ARGB buffer.
pub fn decode(
    path: &Path,
    p: &Probe,
    tw: u32,
    th: u32,
    q: Quality,
) -> Result<Decoded, DecodeError> {
    if !p.format.is_supported() {
        return Err(DecodeError::Unsupported);
    }
    let px = (p.width as u64) * (p.height as u64);
    if px == 0 || px > MAX_SOURCE_PIXELS {
        return Err(DecodeError::TooLarge(px));
    }
    let (ow, oh) = p.oriented_dims();
    let (fit_w, fit_h) = fit_in(ow, oh, tw, th);

    let (src, sw, sh, used, bytes) = if let Some(tr) = p.exif_thumb {
        match exif_thumb(path, &tr, fit_w, fit_h) {
            Some(v) => v,
            None => full_or_scaled(path, p, fit_w, fit_h)?,
        }
    } else {
        full_or_scaled(path, p, fit_w, fit_h)?
    };

    let small = resize(&src, sw, sh, fit_w, fit_h, q)?;
    let (px, w, h) = orient(small, fit_w, fit_h, p.orientation);

    Ok(Decoded {
        w,
        h,
        px,
        path: used,
        src_bytes: bytes,
        orientation: p.orientation,
    })
}

/// `(x, y)` to place a `w`×`h` image centred in a `tw`×`th` box.
pub fn fit_in(w: u32, h: u32, tw: u32, th: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (1, 1);
    }
    let sx = tw as f64 / w as f64;
    let sy = th as f64 / h as f64;
    // Preview and gallery images are never upscaled beyond their native size.
    let s = sx.min(sy).min(1.0);
    let nw = ((w as f64 * s).round() as u32).max(1).min(tw.max(1));
    let nh = ((h as f64 * s).round() as u32).max(1).min(th.max(1));
    (nw, nh)
}

fn exif_thumb(
    path: &Path,
    tr: &probe::ThumbRef,
    tw: u32,
    th: u32,
) -> Option<(Vec<u8>, u32, u32, DecodePath, u64)> {
    // Cheap sanity check before any read: the thumbnail must plausibly be big
    // enough. Its dimensions are only known after decoding, so this is a heuristic
    // on the encoded size (a 160×120 JPEG is almost always > 1 KiB).
    if tr.len < 1024 {
        return None;
    }
    let mut f = File::open(path).ok()?;
    let bytes = probe::read_exif_thumb(&mut f, tr).ok()?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    let (fit_w, fit_h) = fit_in(w, h, tw, th);
    // Only accept it if it is at least as good as what we would render anyway.
    if (fit_w as f32) < (tw as f32 * EXIF_THUMB_MIN_RATIO) || fit_h == 0 {
        return None;
    }
    let rgb = img.to_rgb8();
    Some((
        rgb.into_raw(),
        w,
        h,
        DecodePath::ExifThumb,
        bytes.len() as u64,
    ))
}

fn full_or_scaled(
    path: &Path,
    p: &Probe,
    tw: u32,
    th: u32,
) -> Result<(Vec<u8>, u32, u32, DecodePath, u64), DecodeError> {
    if p.format == Format::Jpeg
        && let Some(v) = jpeg_scaled(path, tw, th)
    {
        return Ok(v);
    }
    full_decode(path, p)
}

/// Reduced-resolution JPEG decode. `jpeg-decoder` picks the IDCT scale whose
/// output is still at least as large as the request, so a 4000×3000 file costs
/// 500×375 of work for a 144-pixel thumbnail.
fn jpeg_scaled(path: &Path, tw: u32, th: u32) -> Option<(Vec<u8>, u32, u32, DecodePath, u64)> {
    let f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut d = jpeg_decoder::Decoder::new(BufReader::with_capacity(64 * 1024, f));
    d.scale(
        tw.min(u16::MAX as u32) as u16,
        th.min(u16::MAX as u32) as u16,
    )
    .ok()?;
    let pixels = d.decode().ok()?;
    let info = d.info()?;
    let (w, h) = (info.width as u32, info.height as u32);
    if (w as u64) * (h as u64) > MAX_SOURCE_PIXELS {
        return None;
    }
    let rgb = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => pixels,
        jpeg_decoder::PixelFormat::L8 => {
            let mut v = Vec::with_capacity(pixels.len() * 3);
            for p in pixels {
                v.extend_from_slice(&[p, p, p]);
            }
            v
        }
        _ => return None, // CMYK / 16-bit: fall back to the general decoder
    };
    Some((rgb, w, h, DecodePath::JpegScaled, len))
}

fn full_decode(
    path: &Path,
    p: &Probe,
) -> Result<(Vec<u8>, u32, u32, DecodePath, u64), DecodeError> {
    let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    limits.max_image_width = Some(65_535);
    limits.max_image_height = Some(65_535);
    reader.limits(limits);

    let img = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reader.decode())) {
        Ok(Ok(i)) => i,
        Ok(Err(e)) => return Err(DecodeError::Decode(e.to_string())),
        Err(_) => return Err(DecodeError::Decode("decoder panicked".into())),
    };

    if (img.width() as u64) * (img.height() as u64) > MAX_SOURCE_PIXELS {
        return Err(DecodeError::TooLarge(
            img.width() as u64 * img.height() as u64,
        ));
    }
    // Alpha is composited over the card background in `resize`, so RGB8 is enough
    // and one third smaller.
    let _ = p;
    let rgb = img.to_rgba8();
    let (w, h) = rgb.dimensions();
    // Composite alpha over the thumbnail card colour so the canvas blit stays a
    // straight copy.
    let (br, bg, bb) = (0x14u32, 0x14u32, 0x17u32);
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for p in rgb.pixels() {
        let a = p[3] as u32;
        let ia = 255 - a;
        out.push((((p[0] as u32 * a + br * ia) / 255) & 0xff) as u8);
        out.push((((p[1] as u32 * a + bg * ia) / 255) & 0xff) as u8);
        out.push((((p[2] as u32 * a + bb * ia) / 255) & 0xff) as u8);
    }
    Ok((out, w, h, DecodePath::Full, len))
}

fn resize(
    src: &[u8],
    sw: u32,
    sh: u32,
    tw: u32,
    th: u32,
    q: Quality,
) -> Result<Vec<u32>, DecodeError> {
    if sw == 0 || sh == 0 || tw == 0 || th == 0 {
        return Err(DecodeError::Decode("zero dimension".into()));
    }
    let need = (sw as usize) * (sh as usize) * 3;
    if src.len() < need {
        return Err(DecodeError::Decode("short pixel buffer".into()));
    }
    let rgb = &src[..need];

    let buf: Vec<u8> = if sw == tw && sh == th {
        rgb.to_vec()
    } else {
        let s = Image::from_vec_u8(sw, sh, rgb.to_vec(), PixelType::U8x3)
            .map_err(|e| DecodeError::Decode(format!("src image: {e}")))?;
        let mut d = Image::new(tw, th, PixelType::U8x3);
        let opt = ResizeOptions {
            algorithm: q.alg(),
            ..Default::default()
        };
        Resizer::new()
            .resize(&s, &mut d, Some(&opt))
            .map_err(|e| DecodeError::Decode(format!("resize: {e}")))?;
        d.into_vec()
    };

    let mut px = Vec::with_capacity((tw as usize) * (th as usize));
    for c in buf.as_chunks::<3>().0 {
        px.push(((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32);
    }
    Ok(px)
}

/// Apply the EXIF orientation. Done after resizing, which is equivalent and much
/// cheaper — the transform commutes with the scale.
fn orient(px: Vec<u32>, w: u32, h: u32, o: u8) -> (Vec<u32>, u32, u32) {
    if o <= 1 || o > 8 {
        return (px, w, h);
    }
    let (sw, sh) = (w as usize, h as usize);
    let swap = matches!(o, 5..=8);
    let (dw, dh) = if swap { (sh, sw) } else { (sw, sh) };
    let mut out = vec![0u32; px.len()];
    for dy in 0..dh {
        for dx in 0..dw {
            let (sx, sy) = match o {
                2 => (sw - 1 - dx, dy),          // mirror horizontal
                3 => (sw - 1 - dx, sh - 1 - dy), // rotate 180
                4 => (dx, sh - 1 - dy),          // mirror vertical
                5 => (dy, dx),                   // transpose
                6 => (dy, sh - 1 - dx),          // rotate 90 CW
                7 => (sw - 1 - dy, sh - 1 - dx), // transverse
                8 => (sw - 1 - dy, dx),          // rotate 90 CCW
                _ => (dx, dy),
            };
            out[dy * dw + dx] = px[sy * sw + sx];
        }
    }
    (out, dw as u32, dh as u32)
}
