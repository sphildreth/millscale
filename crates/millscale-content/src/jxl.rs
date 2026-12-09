//! JPEG XL still-image decoding with the pure-Rust `jxl-oxide` decoder.
//!
//! One keyframe is decoded into sRGB RGBA, bounded by the same source-pixel
//! limit as the raster path, then resized to the requested thumbnail box. No
//! external library or codec helper is used.

use std::path::Path;

use jxl_oxide::{EnumColourEncoding, JxlImage, RenderingIntent};

use crate::decode::{DecodeError, DecodePath, Decoded};

pub const MAX_JXL_PIXELS: u64 = 64_000_000;

fn image(path: &Path) -> Result<JxlImage, DecodeError> {
    let file = std::fs::File::open(path)?;
    JxlImage::builder()
        .read(file)
        .map_err(|e| DecodeError::Decode(format!("jxl: {e}")))
}

pub fn probe(path: &Path) -> Option<(u32, u32)> {
    let image = image(path).ok()?;
    let header = image.image_header();
    let w = header.size.width;
    let h = header.size.height;
    (w > 0 && h > 0 && (w as u64) * (h as u64) <= MAX_JXL_PIXELS).then_some((w, h))
}

pub fn decode(path: &Path, tw: u32, th: u32) -> Result<Decoded, DecodeError> {
    let mut image = image(path)?;
    image.request_color_encoding(EnumColourEncoding::srgb(RenderingIntent::Relative));
    let render = image
        .render_frame(0)
        .map_err(|e| DecodeError::Decode(format!("jxl: {e}")))?;
    let fb = render.image_all_channels();
    let (sw, sh, channels) = (fb.width() as u32, fb.height() as u32, fb.channels());
    if sw == 0 || sh == 0 || (sw as u64) * (sh as u64) > MAX_JXL_PIXELS {
        return Err(DecodeError::Decode(
            "jxl: dimensions exceed the image limit".into(),
        ));
    }
    let mut rgba = Vec::with_capacity((sw as usize) * (sh as usize) * 4);
    let buf = fb.buf();
    for i in 0..(sw as usize) * (sh as usize) {
        let base = i * channels;
        let r = buf[base].clamp(0.0, 1.0);
        let g = buf[base + 1].clamp(0.0, 1.0);
        let b = buf[base + 2].clamp(0.0, 1.0);
        let a = if channels >= 4 {
            buf[base + 3].clamp(0.0, 1.0)
        } else {
            1.0
        };
        rgba.extend_from_slice(&[
            (r * 255.0).round() as u8,
            (g * 255.0).round() as u8,
            (b * 255.0).round() as u8,
            (a * 255.0).round() as u8,
        ]);
    }
    let img = image::RgbaImage::from_raw(sw, sh, rgba)
        .ok_or_else(|| DecodeError::Decode("jxl: bad image buffer".into()))?;
    let (fw, fh) = crate::decode::fit_in(sw, sh, tw, th);
    let resized = if (fw, fh) == (sw, sh) {
        img
    } else {
        image::imageops::resize(&img, fw, fh, image::imageops::FilterType::CatmullRom)
    };
    let mut px = Vec::with_capacity((fw as usize) * (fh as usize));
    for c in resized.as_chunks::<4>().0 {
        let a = c[3] as u32;
        px.push((a << 24) | ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32);
    }
    Ok(Decoded {
        w: fw,
        h: fh,
        px,
        path: DecodePath::Full,
        src_bytes: 0,
        orientation: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/millscale-content/fixtures/jxl_320x180.jxl")
    }

    #[test]
    fn probes_and_decodes_jxl_to_argb() {
        assert_eq!(probe(&fixture()), Some((320, 180)));
        let d = decode(&fixture(), 64, 36).expect("jxl decode");
        assert_eq!((d.w, d.h), (64, 36));
        assert_eq!(d.px.len(), 64 * 36);
        assert!(
            d.px.iter().any(|p| p & 0x00FF_FFFF != 0),
            "non-black pixels"
        );
    }

    #[test]
    fn malformed_jxl_is_an_error() {
        let dir = std::env::temp_dir().join(format!(
            "ms-jxl-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("bad.jxl");
        std::fs::write(&bad, b"not a jxl").unwrap();
        assert!(probe(&bad).is_none());
        assert!(decode(&bad, 16, 16).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
