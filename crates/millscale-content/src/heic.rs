//! HEIC/HEIF still-image decoding with the pure-Rust `heifer` decoder.
//!
//! The probe parses the container for displayed dimensions; decode returns
//! sRGB RGBA8, bounded by the shared pixel limit, then resized to ARGB. No
//! libheif/x265/libde265 is used.

use std::io::Read;
use std::path::Path;

use crate::decode::{DecodeError, DecodePath, Decoded};

pub const MAX_HEIC_BYTES: u64 = 64 << 20;
pub const MAX_HEIC_PIXELS: u64 = 64_000_000;

fn read(path: &Path) -> Result<Vec<u8>, DecodeError> {
    let file = std::fs::File::open(path)?;
    let mut data = Vec::new();
    file.take(MAX_HEIC_BYTES)
        .read_to_end(&mut data)
        .map_err(DecodeError::Io)?;
    Ok(data)
}

fn options() -> heifer::Options {
    let mut options = heifer::Options::default();
    options.max_threads = 1;
    options.max_pixels = MAX_HEIC_PIXELS;
    options
}

pub fn probe(path: &Path) -> Option<(u32, u32)> {
    let data = read(path).ok()?;
    let info = heifer::read_info(&data).ok()?;
    let (w, h) = (info.width, info.height);
    (w > 0 && h > 0 && (w as u64) * (h as u64) <= MAX_HEIC_PIXELS).then_some((w, h))
}

pub fn decode(path: &Path, tw: u32, th: u32) -> Result<Decoded, DecodeError> {
    let data = read(path)?;
    let image = heifer::decode_srgb_rgba8(&data, &options())
        .map_err(|e| DecodeError::Decode(format!("heic: {e}")))?;
    let (sw, sh) = (image.width, image.height);
    if sw == 0 || sh == 0 || (sw as u64) * (sh as u64) > MAX_HEIC_PIXELS {
        return Err(DecodeError::Decode(
            "heic: dimensions exceed the image limit".into(),
        ));
    }
    let rgba = image::RgbaImage::from_raw(sw, sh, image.data)
        .ok_or_else(|| DecodeError::Decode("heic: bad image buffer".into()))?;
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
            .join("crates/millscale-content/fixtures/heic_64x64.heic")
    }

    #[test]
    fn probes_and_decodes_heic_to_argb() {
        assert_eq!(probe(&fixture()), Some((64, 64)));
        let d = decode(&fixture(), 32, 32).expect("heic decode");
        assert_eq!((d.w, d.h), (32, 32));
        assert_eq!(d.px.len(), 32 * 32);
        // Fixture quadrants: TL yellow, TR green, BL red, BR black. HEVC is
        // lossy, so assert channel dominance rather than exact bytes.
        let px = |x: usize, y: usize| d.px[y * 32 + x];
        let (tl, tr, bl, br) = (px(8, 8), px(24, 8), px(8, 24), px(24, 24));
        assert!(
            (tl >> 16) & 0xFF > 200 && (tl >> 8) & 0xFF > 200 && tl & 0xFF < 50,
            "TL {tl:#010x}"
        );
        assert!(
            (tr >> 8) & 0xFF > 200 && (tr >> 16) & 0xFF < 50,
            "TR {tr:#010x}"
        );
        assert!(
            (bl >> 16) & 0xFF > 200 && (bl >> 8) & 0xFF < 50,
            "BL {bl:#010x}"
        );
        assert!(br & 0x00FF_FFFF < 0x0020_2020, "BR {br:#010x}");
    }

    #[test]
    fn malformed_heic_is_an_error() {
        let dir = std::env::temp_dir().join(format!(
            "ms-heic-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("bad.heic");
        std::fs::write(&bad, b"not a heic").unwrap();
        assert!(probe(&bad).is_none());
        assert!(decode(&bad, 16, 16).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
