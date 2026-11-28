//! Read-only media inventory: container, codec, dimensions, duration.
//!
//! Parses headers only. Never decodes a frame, so it is safe to run over a whole
//! collection.

use std::path::Path;

use crate::{sniff, Container, MediaError, Result};

#[derive(Clone, Debug)]
pub struct Probe {
    pub container: String,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u64,
    pub video_streams: usize,
}

pub fn probe(path: &Path) -> Result<Probe> {
    match sniff(path)? {
        Container::Mp4 => mp4_probe(path),
        Container::Asf => asf_probe(path),
        c => Err(MediaError::Unsupported(format!("container {c:?}"))),
    }
}

fn mp4_probe(path: &Path) -> Result<Probe> {
    let m = crate::mp4_demux::Mp4File::open(path)?;
    let t = &m.track;
    Ok(Probe {
        container: "mp4".into(),
        codec: t.codec.clone(),
        width: t.width,
        height: t.height,
        duration_ms: t.duration_ms(),
        video_streams: 1,
    })
}

fn asf_probe(path: &Path) -> Result<Probe> {
    let f = std::fs::File::open(path).map_err(|e| MediaError::Io(e.to_string()))?;
    let dec = wmv_decoder::AsfWmv2Decoder::open(f)
        .map_err(|e| MediaError::Malformed(format!("asf: {e}")))?;
    let info = dec.video_stream_info();
    Ok(Probe {
        container: "asf".into(),
        codec: String::from_utf8_lossy(&info.codec_four_cc)
            .trim_end_matches('\0')
            .to_string(),
        width: info.width,
        height: info.height,
        duration_ms: dec.duration_ms().unwrap_or(0),
        video_streams: 1,
    })
}
