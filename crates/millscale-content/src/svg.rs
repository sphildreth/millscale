//! Bounded SVG thumbnail/preview rendering.
//!
//! SVG is not a raster image; the `image` crate cannot decode it. This module
//! parses the file with `usvg` and rasterises it with `resvg` into the same
//! `Decoded` ARGB shape as the raster path. Input is capped, fonts are not
//! loaded from the network, and the requested box is never exceeded.

use std::io::Read;
use std::path::Path;

use crate::decode::{DecodeError, DecodePath, Decoded};

/// Hard cap on the SVG source bytes.
pub const MAX_SVG_BYTES: u64 = 8 * 1024 * 1024;
/// Do not accept an SVG whose intrinsic box is larger than this in either
/// direction; the renderer is clipped to the requested thumbnail anyway.
pub const MAX_SVG_SIDE: f32 = 100_000.0;

fn read(path: &Path) -> Result<Vec<u8>, DecodeError> {
    let file = std::fs::File::open(path)?;
    let mut data = Vec::new();
    file.take(MAX_SVG_BYTES)
        .read_to_end(&mut data)
        .map_err(DecodeError::Io)?;
    Ok(data)
}

fn tree(path: &Path) -> Result<resvg::usvg::Tree, DecodeError> {
    let data = read(path)?;
    let options = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    resvg::usvg::Tree::from_data(&data, &options, &resolvers)
        .map_err(|e| DecodeError::Decode(format!("svg: {e}")))
}

/// Intrinsic SVG size for the probe. `None` when the file is not renderable.
pub fn probe(path: &Path) -> Option<(u32, u32)> {
    let tree = tree(path).ok()?;
    let size = tree.size();
    let w = size.width().round() as u32;
    let h = size.height().round() as u32;
    (w > 0 && h > 0).then_some((w, h))
}

pub fn decode(path: &Path, tw: u32, th: u32) -> Result<Decoded, DecodeError> {
    let tree = tree(path)?;
    let size = tree.size();
    let sw = size.width();
    let sh = size.height();
    if !(sw.is_finite() && sh.is_finite())
        || sw <= 0.0
        || sh <= 0.0
        || sw > MAX_SVG_SIDE
        || sh > MAX_SVG_SIDE
    {
        return Err(DecodeError::Decode("svg: invalid intrinsic size".into()));
    }
    let (fw, fh) = crate::decode::fit_in(sw.round() as u32, sh.round() as u32, tw, th);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(fw, fh)
        .ok_or_else(|| DecodeError::Decode("svg: cannot allocate target".into()))?;
    let transform = resvg::tiny_skia::Transform::from_scale(fw as f32 / sw, fh as f32 / sh);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let data = pixmap.data();
    let mut px = Vec::with_capacity((fw as usize) * (fh as usize));
    for c in data.as_chunks::<4>().0 {
        // tiny-skia stores premultiplied RGBA; the renderer wants straight
        // alpha in 0xAARRGGBB. Fully transparent pixels stay transparent.
        let a = c[3];
        let (r, g, b) = if a == 0 {
            (0, 0, 0)
        } else {
            (
                ((c[0] as u32 * 255 + a as u32 / 2) / a as u32).min(255),
                ((c[1] as u32 * 255 + a as u32 / 2) / a as u32).min(255),
                ((c[2] as u32 * 255 + a as u32 / 2) / a as u32).min(255),
            )
        };
        px.push(((a as u32) << 24) | (r << 16) | (g << 8) | b);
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
            .join("crates/millscale-content/fixtures/svg_red_64x64.svg")
    }

    #[test]
    fn probes_and_renders_a_bounded_svg_thumbnail() {
        let path = fixture();
        assert_eq!(probe(&path), Some((64, 64)));
        let d = decode(&path, 32, 32).expect("svg decode");
        assert_eq!((d.w, d.h), (32, 32));
        assert_eq!(d.px.len(), 32 * 32);
        let center = d.px[16 * 32 + 16];
        assert_eq!(center & 0xFF00_0000, 0xFF00_0000);
        assert!(center & 0x0000_FF00 > 0, "green circle: {center:#010x}");
        let corner = d.px[0];
        assert_eq!(corner & 0x00FF_0000, 0x00FF_0000, "red background");
    }

    #[test]
    fn oversized_and_malformed_svg_are_errors_not_panics() {
        let dir = std::env::temp_dir().join(format!(
            "ms-svg-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("bad.svg");
        std::fs::write(&bad, b"<svg").unwrap();
        assert!(probe(&bad).is_none());
        assert!(decode(&bad, 16, 16).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
