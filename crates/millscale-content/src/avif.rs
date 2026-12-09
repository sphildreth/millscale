//! AVIF still-image decoding with the pure-Rust `avif-rust` decoder.
//!
//! The container is parsed for intrinsic dimensions on the probe path; decode
//! returns RGBA8, which is bounded, resized and converted to the renderer's
//! straight-alpha ARGB. No libavif/dav1d/FFmpeg is used.

use std::io::Read;
use std::path::Path;

use crate::decode::{DecodeError, DecodePath, Decoded};

pub const MAX_AVIF_BYTES: u64 = 64 << 20;
pub const MAX_AVIF_PIXELS: u64 = 64_000_000;

fn read(path: &Path) -> Result<Vec<u8>, DecodeError> {
    let file = std::fs::File::open(path)?;
    let mut data = Vec::new();
    file.take(MAX_AVIF_BYTES)
        .read_to_end(&mut data)
        .map_err(DecodeError::Io)?;
    Ok(data)
}

pub fn probe(path: &Path) -> Option<(u32, u32)> {
    let data = read(path).ok()?;
    let info = avif_rust::container::parse_avif(&data).ok()?;
    let w = info.width?;
    let h = info.height?;
    (w > 0 && h > 0 && (w as u64) * (h as u64) <= MAX_AVIF_PIXELS).then_some((w, h))
}

pub fn decode(path: &Path, tw: u32, th: u32) -> Result<Decoded, DecodeError> {
    let data = read(path)?;
    let img = avif_rust::image_from_bytes(&data)
        .map_err(|e| DecodeError::Decode(format!("avif: {e}")))?;
    let (sw, sh) = (img.width as u32, img.height as u32);
    if sw == 0 || sh == 0 || (sw as u64) * (sh as u64) > MAX_AVIF_PIXELS {
        return Err(DecodeError::Decode(
            "avif: dimensions exceed the image limit".into(),
        ));
    }
    let rgba = image::RgbaImage::from_raw(sw, sh, img.rgba)
        .ok_or_else(|| DecodeError::Decode("avif: bad image buffer".into()))?;
    let (fw, fh) = crate::decode::fit_in(sw, sh, tw, th);
    let resized = if (fw, fh) == (sw, sh) {
        rgba
    } else {
        image::imageops::resize(&rgba, fw, fh, image::imageops::FilterType::CatmullRom)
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
        src_bytes: data.len() as u64,
        orientation: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/millscale-content/fixtures/avif_320x180.avif")
    }

    #[test]
    fn probes_and_decodes_avif_to_argb() {
        assert_eq!(probe(&fixture()), Some((320, 180)));
        let d = decode(&fixture(), 64, 36).expect("avif decode");
        assert_eq!((d.w, d.h), (64, 36));
        assert_eq!(d.px.len(), 64 * 36);
        assert!(
            d.px.iter().any(|p| p & 0x00FF_FFFF != 0),
            "non-black pixels"
        );
    }

    #[test]
    fn malformed_avif_is_an_error() {
        let dir = std::env::temp_dir().join(format!(
            "ms-avif-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("bad.avif");
        std::fs::write(&bad, b"not an avif").unwrap();
        assert!(probe(&bad).is_none());
        assert!(decode(&bad, 16, 16).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
