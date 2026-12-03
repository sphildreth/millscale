//! Video thumbnails, delegated to the pure-Rust `millscale-media` engine.
//!
//! This module is the only place the content engine knows about video. It keeps
//! the image path untouched and gives `engine.rs` a single call that returns the
//! same shape (ARGB pixels + source dimensions) plus the duration for the overlay.

use std::path::Path;

pub type Px = u32;

pub struct VideoThumb {
    pub width: u32,
    pub height: u32,
    pub src_width: u32,
    pub src_height: u32,
    pub duration_ms: u32,
    pub pts_ms: u32,
    pub codec: String,
    pub px: Vec<Px>,
}

/// True when the file is a video container this build can attempt.
pub fn is_video(path: &Path) -> Option<millscale_media::Container> {
    match millscale_media::sniff(path) {
        Ok(millscale_media::Container::Unknown) | Err(_) => None,
        Ok(c) => Some(c),
    }
}

pub fn duration_hint(path: &Path) -> Option<u32> {
    millscale_media::inventory::probe(path)
        .ok()
        .map(|p| p.duration_ms as u32)
}

/// Decode one representative frame and return it as ARGB pixels.
pub fn decode(path: &Path, tw: u32, th: u32, pct: u32) -> Result<VideoThumb, String> {
    let p = millscale_media::ThumbParams {
        width: tw.max(16),
        height: th.max(16),
        position_pct: pct,
    };
    let t = millscale_media::thumbnail(path, p).map_err(|e| e.to_string())?;
    let mut px = Vec::with_capacity(t.rgb.len() / 3);
    for c in t.rgb.as_chunks::<3>().0 {
        px.push(0xFF00_0000 | ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32);
    }
    Ok(VideoThumb {
        width: t.width,
        height: t.height,
        src_width: t.src_width,
        src_height: t.src_height,
        duration_ms: t.duration_ms,
        pts_ms: t.pts_ms as u32,
        codec: t.codec,
        px,
    })
}
