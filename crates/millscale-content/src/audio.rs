//! Embedded audio cover art and basic tag metadata (MS-30).
//!
//! Audio files are not decoded; the thumbnail is the embedded cover image from
//! the file's tag. `lofty` parses the tag formats without an external library.
//! The cover is bounded and treated as untrusted image input through the same
//! pixel/size limits as a regular image.

use std::path::Path;

use lofty::prelude::{Accessor, AudioFile, TaggedFileExt};

use crate::decode::{DecodeError, DecodePath, Decoded};

/// Hard cap on the embedded cover bytes.
pub const MAX_COVER_BYTES: usize = 8 * 1024 * 1024;
/// Hard cap on the decoded cover pixels.
pub const MAX_COVER_PIXELS: u64 = 64_000_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioInfo {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: u64,
    pub cover_width: u32,
    pub cover_height: u32,
    pub cover_bytes: usize,
    pub cover_mime: Option<String>,
}

pub fn probe(path: &Path) -> Result<AudioInfo, String> {
    let file = lofty::read_from_path(path).map_err(|e| format!("audio tag: {e}"))?;
    let tag = file.primary_tag();
    let info = AudioInfo {
        title: tag.and_then(|t| t.title()).map(|s| s.to_string()),
        artist: tag.and_then(|t| t.artist()).map(|s| s.to_string()),
        album: tag.and_then(|t| t.album()).map(|s| s.to_string()),
        duration_ms: file.properties().duration().as_millis() as u64,
        ..AudioInfo::default()
    };
    let Some((data, mime)) = cover(&file) else {
        return Ok(info);
    };
    let (w, h) = image_dimensions(data, &mime)?;
    Ok(AudioInfo {
        cover_width: w,
        cover_height: h,
        cover_bytes: data.len(),
        cover_mime: Some(mime),
        ..info
    })
}

fn cover(file: &lofty::file::TaggedFile) -> Option<(&[u8], String)> {
    let tag = file.primary_tag()?;
    let picture = tag.pictures().first()?;
    if picture.data().len() > MAX_COVER_BYTES {
        return None;
    }
    let mime = picture
        .mime_type()
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| "image/jpeg".into());
    Some((picture.data(), mime))
}

fn image_format(mime: &str) -> Option<image::ImageFormat> {
    match mime.to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => Some(image::ImageFormat::Jpeg),
        "image/png" => Some(image::ImageFormat::Png),
        "image/gif" => Some(image::ImageFormat::Gif),
        "image/bmp" => Some(image::ImageFormat::Bmp),
        "image/tiff" => Some(image::ImageFormat::Tiff),
        "image/webp" => Some(image::ImageFormat::WebP),
        _ => None,
    }
}

fn load_cover(data: &[u8], mime: &str) -> Result<image::RgbaImage, String> {
    let fmt = image_format(mime)
        .or_else(|| image::guess_format(data).ok())
        .ok_or_else(|| "audio: unsupported cover image format".to_string())?;
    let img =
        image::load_from_memory_with_format(data, fmt).map_err(|e| format!("audio cover: {e}"))?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 || (w as u64) * (h as u64) > MAX_COVER_PIXELS {
        return Err("audio cover: dimensions exceed the image limit".into());
    }
    Ok(img.to_rgba8())
}

fn image_dimensions(data: &[u8], mime: &str) -> Result<(u32, u32), String> {
    let fmt = image_format(mime)
        .or_else(|| image::guess_format(data).ok())
        .ok_or_else(|| "audio: unsupported cover image format".to_string())?;
    let reader = image::ImageReader::with_format(std::io::Cursor::new(data), fmt);
    reader
        .into_dimensions()
        .map_err(|e| format!("audio cover header: {e}"))
}

pub fn decode(path: &Path, tw: u32, th: u32) -> Result<Decoded, DecodeError> {
    let file =
        lofty::read_from_path(path).map_err(|e| DecodeError::Decode(format!("audio tag: {e}")))?;
    let Some((data, mime)) = cover(&file) else {
        return Err(DecodeError::Decode("audio: no embedded cover art".into()));
    };
    let img = load_cover(data, &mime).map_err(DecodeError::Decode)?;
    let (sw, sh) = (img.width(), img.height());
    let (fw, fh) = crate::decode::fit_in(sw, sh, tw, th);
    let resized = if (fw, fh) == (sw, sh) {
        img
    } else {
        image::imageops::resize(&img, fw, fh, image::imageops::FilterType::Triangle)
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

/// Audio extensions the cover path attempts.
pub const EXTENSIONS: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "m4a", "aac", "wav", "wv", "ape", "mpc", "aiff", "aif",
];

pub fn is_audio_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("crates/millscale-content/fixtures/audio_cover.mp3")
    }

    #[test]
    fn probes_embedded_cover_and_metadata() {
        let info = probe(&fixture()).expect("audio probe");
        assert_eq!((info.cover_width, info.cover_height), (64, 64));
        assert!(info.cover_bytes > 0);
        assert!(info.duration_ms > 0);
    }

    #[test]
    fn decodes_cover_to_a_bounded_argb_thumbnail() {
        let d = decode(&fixture(), 32, 32).expect("audio cover decode");
        assert_eq!((d.w, d.h), (32, 32));
        assert_eq!(d.px.len(), 32 * 32);
        assert!(d.px.iter().any(|p| p & 0x00FF_0000 != 0), "red cover");
    }
}
