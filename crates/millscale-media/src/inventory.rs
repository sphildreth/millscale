//! Read-only media inventory: container, codec, dimensions, duration.
//!
//! Parses headers only. Never decodes a frame, so it is safe to run over a whole
//! collection.

use std::path::Path;

use crate::{Container, MediaError, Result, sniff};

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
        c @ (Container::Matroska | Container::Avi) => {
            let (container, codec, width, height, duration_ms, video_streams) =
                crate::generic::probe(path, c)?;
            Ok(Probe {
                container,
                codec,
                width,
                height,
                duration_ms,
                video_streams,
            })
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures")
            .join(name)
    }

    #[test]
    fn probes_mp4_asf_avi_and_mkv_without_decoding() {
        let mp4 = probe(&fixture("mp4_h264_320x180_4s.mp4")).unwrap();
        assert_eq!(mp4.container, "mp4");
        assert_eq!((mp4.width, mp4.height), (320, 180));
        assert!(mp4.duration_ms >= 3000);

        let asf = probe(&fixture("wmv2_320x180_4s.wmv")).unwrap();
        assert_eq!(asf.container, "asf");
        assert_eq!((asf.width, asf.height), (320, 180));

        let avi = probe(&fixture("avi_mjpeg_320x180_1s.avi")).unwrap();
        assert_eq!(avi.container, "avi");
        assert_eq!((avi.width, avi.height), (320, 180));
        assert_eq!(avi.video_streams, 1);

        let mkv = probe(&fixture("mkv_h264_320x180_1s.mkv")).unwrap();
        assert_eq!(mkv.container, "matroska");
        assert_eq!((mkv.width, mkv.height), (320, 180));
    }

    #[test]
    fn wmv1_is_inventoried_but_remains_unsupported_for_decode() {
        let p = fixture("wmv1_320x180_4s.wmv");
        let i = probe(&p).unwrap();
        assert_eq!(i.codec, "WMV1");
        assert_eq!((i.width, i.height), (320, 180));
    }
}
