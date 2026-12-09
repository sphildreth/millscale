//! PDF first-page rasterisation with the pure-Rust `hayro` renderer.
//!
//! PDFs are not images. This module parses the document with `hayro-syntax`
//! and renders only the first page at a scale that fits the requested box.
//! The source is capped, the page is bounded, and the output is converted to
//! the same straight-alpha ARGB shape as the image path. No Poppler, MuPDF,
//! Ghostscript or external thumbnailer is used at runtime.

use std::io::Read;
use std::path::Path;

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};

use crate::decode::{DecodeError, DecodePath, Decoded};

pub const MAX_PDF_BYTES: u64 = 64 << 20;
pub const MAX_PDF_PIXELS: u64 = 64_000_000;
/// PDF user units are 1/72 inch; do not rasterise above this scale even for a
/// tiny page, keeping a malicious MediaBox from producing a huge pixmap.
const MAX_SCALE: f32 = 8.0;

fn read(path: &Path) -> Result<Vec<u8>, DecodeError> {
    let file = std::fs::File::open(path)?;
    let mut data = Vec::new();
    file.take(MAX_PDF_BYTES)
        .read_to_end(&mut data)
        .map_err(DecodeError::Io)?;
    Ok(data)
}

fn page_size(data: &[u8]) -> Result<(f32, f32, Pdf), DecodeError> {
    let pdf = Pdf::new(data.to_vec()).map_err(|e| DecodeError::Decode(format!("pdf: {e}")))?;
    let pages = pdf.pages();
    let page = pages
        .first()
        .ok_or_else(|| DecodeError::Decode("pdf: no pages".into()))?;
    let (w, h) = page.render_dimensions();
    if !(w.is_finite() && h.is_finite()) || w <= 0.0 || h <= 0.0 {
        return Err(DecodeError::Decode("pdf: invalid page size".into()));
    }
    Ok((w, h, pdf))
}

pub fn probe(path: &Path) -> Option<(u32, u32)> {
    let data = read(path).ok()?;
    let (w, h, _) = page_size(&data).ok()?;
    let w = w.round() as u32;
    let h = h.round() as u32;
    (w > 0 && h > 0).then_some((w, h))
}

pub fn decode(path: &Path, tw: u32, th: u32) -> Result<Decoded, DecodeError> {
    let data = read(path)?;
    let (pw, ph, pdf) = page_size(&data)?;
    let pages = pdf.pages();
    let page = pages
        .first()
        .ok_or_else(|| DecodeError::Decode("pdf: no pages".into()))?;
    let scale = (tw as f32 / pw).min(th as f32 / ph).clamp(0.01, MAX_SCALE);
    let fw = ((pw * scale).round() as u32).max(1);
    let fh = ((ph * scale).round() as u32).max(1);
    if (fw as u64) * (fh as u64) > MAX_PDF_PIXELS {
        return Err(DecodeError::Decode(
            "pdf: page exceeds the pixel limit".into(),
        ));
    }
    let cache = RenderCache::new();
    let pixmap = render(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    let (w, h) = (pixmap.width() as u32, pixmap.height() as u32);
    if w == 0 || h == 0 {
        return Err(DecodeError::Decode("pdf: empty render".into()));
    }
    let mut px = Vec::with_capacity((w as usize) * (h as usize));
    for c in pixmap.data_as_u8_slice().as_chunks::<4>().0 {
        // vello stores premultiplied RGBA; convert to straight alpha.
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
        w,
        h,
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
            .join("crates/millscale-content/fixtures/pdf_two_squares.pdf")
    }

    #[test]
    fn probes_and_renders_the_first_pdf_page() {
        assert_eq!(probe(&fixture()), Some((200, 100)));
        let d = decode(&fixture(), 100, 50).expect("pdf decode");
        assert_eq!((d.w, d.h), (100, 50));
        assert_eq!(d.px.len(), 100 * 50);
        let left = d.px[25 * 100 + 25];
        let right = d.px[25 * 100 + 75];
        assert!(
            (left >> 16) & 0xFF > 200 && left & 0xFF < 60,
            "left red {left:#010x}"
        );
        assert!(
            (right >> 8) & 0xFF > 200 && (right >> 16) & 0xFF < 60,
            "right green {right:#010x}"
        );
    }

    #[test]
    fn malformed_pdf_is_an_error() {
        let dir = std::env::temp_dir().join(format!(
            "ms-pdf-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("bad.pdf");
        std::fs::write(&bad, b"not a pdf").unwrap();
        assert!(probe(&bad).is_none());
        assert!(decode(&bad, 16, 16).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
