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

/// Decoder output before resizing. RGB frames are opaque; RGBA frames keep
/// straight alpha (0x00 transparent .. 0xff opaque) so the canvas composites
/// them live over the active theme instead of a baked background.
enum RawPixels {
    Rgb(Vec<u8>),
    Rgba(Vec<u8>),
}

pub struct Decoded {
    pub w: u32,
    pub h: u32,
    /// `0xAARRGGBB`, already oriented and resized. Bits 24..32 are straight
    /// alpha (0xff for opaque RGB sources).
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
    if p.format == probe::Format::Svg {
        return crate::svg::decode(path, tw, th);
    }
    if p.format == probe::Format::Audio {
        return crate::audio::decode(path, tw, th);
    }
    if p.format == probe::Format::Jxl {
        return crate::jxl::decode(path, tw, th);
    }
    if p.format == probe::Format::Avif {
        return crate::avif::decode(path, tw, th);
    }
    if p.format == probe::Format::Heic {
        return crate::heic::decode(path, tw, th);
    }
    if p.format == probe::Format::Pdf {
        return crate::pdf::decode(path, tw, th);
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

    let small = resize(src, sw, sh, fit_w, fit_h, q)?;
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
) -> Option<(RawPixels, u32, u32, DecodePath, u64)> {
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
        RawPixels::Rgb(rgb.into_raw()),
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
) -> Result<(RawPixels, u32, u32, DecodePath, u64), DecodeError> {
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
fn jpeg_scaled(path: &Path, tw: u32, th: u32) -> Option<(RawPixels, u32, u32, DecodePath, u64)> {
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
    Some((RawPixels::Rgb(rgb), w, h, DecodePath::JpegScaled, len))
}

fn full_decode(
    path: &Path,
    p: &Probe,
) -> Result<(RawPixels, u32, u32, DecodePath, u64), DecodeError> {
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
    // Preserve the source's alpha channel. The canvas composites it over the
    // active theme surface; baking a colour here would leave dark rectangles
    // behind transparent PNG/WebP/GIF thumbnails on light themes.
    let _ = p;
    let raw = if img.color().has_alpha() {
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        (RawPixels::Rgba(rgba.into_raw()), w, h)
    } else {
        let rgb = img.to_rgb8();
        let (w, h) = rgb.dimensions();
        (RawPixels::Rgb(rgb.into_raw()), w, h)
    };
    Ok((raw.0, raw.1, raw.2, DecodePath::Full, len))
}

fn resize(
    src: RawPixels,
    sw: u32,
    sh: u32,
    tw: u32,
    th: u32,
    q: Quality,
) -> Result<Vec<u32>, DecodeError> {
    if sw == 0 || sh == 0 || tw == 0 || th == 0 {
        return Err(DecodeError::Decode("zero dimension".into()));
    }
    match src {
        RawPixels::Rgb(rgb) => {
            let need = (sw as usize) * (sh as usize) * 3;
            if rgb.len() < need {
                return Err(DecodeError::Decode("short pixel buffer".into()));
            }
            let rgb = &rgb[..need];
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
                px.push(0xFF00_0000 | ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32);
            }
            Ok(px)
        }
        RawPixels::Rgba(rgba) => {
            let need = (sw as usize) * (sh as usize) * 4;
            if rgba.len() < need {
                return Err(DecodeError::Decode("short pixel buffer".into()));
            }
            let buf: Vec<u8> = if sw == tw && sh == th {
                rgba
            } else {
                // Pre-multiply before resizing and un-premultiply afterwards so
                // transparent pixels cannot bleed their colour into neighbours.
                let mut s = Image::from_vec_u8(sw, sh, rgba, PixelType::U8x4)
                    .map_err(|e| DecodeError::Decode(format!("src image: {e}")))?;
                let mul_div = fast_image_resize::MulDiv::default();
                mul_div
                    .multiply_alpha_inplace(&mut s)
                    .map_err(|e| DecodeError::Decode(format!("premultiply: {e}")))?;
                let mut d = Image::new(tw, th, PixelType::U8x4);
                let opt = ResizeOptions {
                    algorithm: q.alg(),
                    ..Default::default()
                };
                Resizer::new()
                    .resize(&s, &mut d, Some(&opt))
                    .map_err(|e| DecodeError::Decode(format!("resize: {e}")))?;
                mul_div
                    .divide_alpha_inplace(&mut d)
                    .map_err(|e| DecodeError::Decode(format!("unpremultiply: {e}")))?;
                d.into_vec()
            };
            let mut px = Vec::with_capacity((tw as usize) * (th as usize));
            for c in buf.as_chunks::<4>().0 {
                px.push(
                    ((c[3] as u32) << 24)
                        | ((c[0] as u32) << 16)
                        | ((c[1] as u32) << 8)
                        | c[2] as u32,
                );
            }
            Ok(px)
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("ms-decode-{}-{n}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn transparent_rgba_keeps_straight_alpha_through_decode_and_cache() {
        let root = temp_dir("alpha");
        let path = root.join("alpha.png");
        let mut rgba = image::RgbaImage::new(16, 16);
        for y in 0..16 {
            for x in 0..16 {
                let px = if x < 8 {
                    image::Rgba([255u8, 0, 0, 255])
                } else {
                    image::Rgba([0, 0, 0, 0])
                };
                rgba.put_pixel(x, y, px);
            }
        }
        rgba.save_with_format(&path, image::ImageFormat::Png)
            .unwrap();

        let probe = probe::probe_path(&path).unwrap();
        let d = decode(&path, &probe, 8, 8, Quality::Thumb).unwrap();
        assert_eq!((d.w, d.h), (8, 8));
        let left = d.px[4 * 8 + 1];
        let right = d.px[4 * 8 + 6];
        assert_eq!(left >> 24, 0xff, "opaque red must stay opaque");
        assert_eq!(
            right >> 24,
            0x00,
            "transparent pixels must stay transparent"
        );

        // The same pixels must survive the persistent cache unchanged.
        let cache_dir = root.join("cache");
        let cache = crate::cache::DiskCache::open(cache_dir, 1 << 20);
        let meta = std::fs::metadata(&path).unwrap();
        let mtime = meta
            .modified()
            .ok()
            .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let key = crate::cache::Key::new(&path, meta.len(), mtime, 8, 8, 0);
        cache.put(&key, d.w, d.h, &d.px, 0, 0, probe.width, probe.height, "");
        let (px, w, h, ..) = cache.get(&key).expect("cache round trip");
        assert_eq!((w, h), (8, 8));
        assert_eq!(px[left_index()] >> 24, 0xff);
        assert_eq!(px[right_index()] >> 24, 0x00);
        drop(cache);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn left_index() -> usize {
        4 * 8 + 1
    }
    fn right_index() -> usize {
        4 * 8 + 6
    }
}
