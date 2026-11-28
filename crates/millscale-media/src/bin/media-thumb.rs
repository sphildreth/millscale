//! Extract one thumbnail: `media-thumb <file> [out.ppm] [pct]`
use millscale_media::{ThumbParams, thumbnail};
use std::path::Path;

fn main() {
    let mut a = std::env::args().skip(1);
    let path = a.next().unwrap_or_else(|| {
        eprintln!("usage: media-thumb <file> [out.ppm] [pct]");
        std::process::exit(2)
    });
    let out = a.next().unwrap_or_else(|| "/tmp/media-thumb.ppm".into());
    let pct: u32 = a.next().and_then(|v| v.parse().ok()).unwrap_or(15);
    let full = std::env::var("MEDIA_FULL").is_ok();
    let p = ThumbParams {
        width: 160,
        height: 90,
        position_pct: pct,
    };
    let t0 = std::time::Instant::now();
    match thumbnail(Path::new(&path), p) {
        Ok(t) => {
            if full {
                // Native-resolution round trip, for decoder-correctness tests.
                let yuv = match millscale_media::sniff(Path::new(&path)) {
                    Ok(millscale_media::Container::Mp4) => {
                        millscale_media::mp4_h264::decode_keyframe(Path::new(&path), pct)
                            .map(|r| r.0)
                    }
                    Ok(millscale_media::Container::Asf) => {
                        millscale_media::asf_wmv::decode_keyframe(Path::new(&path), pct)
                            .map(|r| r.0)
                    }
                    _ => Err(millscale_media::MediaError::Unsupported("container".into())),
                };
                if let Ok(y) = yuv {
                    if let Ok(rgb) = millscale_media::color::yuv420_to_rgb(
                        &y,
                        millscale_media::color::Matrix::Bt601,
                    ) {
                        let mut v = format!("P6\n{} {}\n255\n", y.width, y.height).into_bytes();
                        v.extend_from_slice(&rgb);
                        let _ = std::fs::write(&out, v);
                        println!("{}  {}x{} full-res", path, y.width, y.height);
                        return;
                    }
                }
            }
            let mut v = format!("P6\n{} {}\n255\n", t.width, t.height).into_bytes();
            v.extend_from_slice(&t.rgb);
            let _ = std::fs::write(&out, v);
            println!(
                "{}  {}x{}  codec {}  pts {} ms  frame {}/{}",
                path, t.src_width, t.src_height, t.codec, t.pts_ms, t.width, t.height
            );
            println!(
                "  open {:>7.2}  seek {:>6.2}  packet {:>6.2}  decode {:>8.2} ({})  resize+conv {:>7.2}  total {:>8.2} ms  packets {:>5} indexed {}  read {:>7} KiB  payload {:>8} B",
                t.path.open_ms,
                t.path.seek_ms,
                t.path.packet_ms,
                t.path.decode_ms,
                t.path.frames_decoded,
                t.path.packets_read,
                t.path.indexed,
                t.path.convert_ms,
                t0.elapsed().as_secs_f64() * 1e3,
                t.path.read_bytes / 1024,
                t.path.payload_bytes
            );
            println!("  wrote {out}");
        }
        Err(e) => {
            eprintln!("FAIL {path}: {e}");
            std::process::exit(1);
        }
    }
}
