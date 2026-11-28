//! Dump the native-resolution YUV planes of one representative frame.
//! Development oracle helper only; never used by the application runtime.
//! `media-yuv <file> <pct> <out.yuv>`

use millscale_media::thumbnail;
use std::path::Path;

fn main() {
    let mut a = std::env::args().skip(1);
    let path = a.next().unwrap_or_else(|| {
        eprintln!("usage: media-yuv <file> <pct> <out.yuv>");
        std::process::exit(2);
    });
    let pct: u32 = a.next().and_then(|s| s.parse().ok()).unwrap_or(50);
    let out = a.next().unwrap_or_else(|| "frame.yuv".into());
    let p = Path::new(&path);
    // Full-size request: the engine still scales to fit, so ask for source size.
    let probe = millscale_media::inventory::probe(p).expect("probe");
    let t = thumbnail(
        p,
        millscale_media::ThumbParams {
            width: probe.width,
            height: probe.height,
            position_pct: pct,
        },
    )
    .expect("thumbnail");
    // The public thumbnail API returns RGB; decode the planes directly for the
    // oracle by asking for a large fit would lose chroma. Use the private path
    // through the keyframe decoder instead.
    let (yuv, codec, ph) = millscale_media::asf_wmv::decode_keyframe(p, pct).expect("decode");
    let mut buf = Vec::with_capacity(yuv.y.len() + yuv.cb.len() + yuv.cr.len());
    buf.extend_from_slice(&yuv.y);
    buf.extend_from_slice(&yuv.cb);
    buf.extend_from_slice(&yuv.cr);
    std::fs::write(&out, &buf).expect("write");
    eprintln!(
        "{codec} {}x{} pts {} ms packets {} indexed {} -> {out}",
        yuv.width, yuv.height, yuv.pts_ms, ph.packets_read, ph.indexed
    );
    let _ = t;
}
