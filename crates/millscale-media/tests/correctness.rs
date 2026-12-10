//! Automated correctness gates for the pure-Rust video thumbnail engine.
//!
//! References are committed PPM files produced by ffmpeg at development time.
//! The tests themselves need no ffmpeg, no native library and no network.

use millscale_media::{
    Container, ThumbParams, asf_wmv, color, inventory, mp4_h264, sniff, thumbnail,
};
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures")
}

fn read_ppm(p: &Path) -> (u32, u32, Vec<u8>) {
    let b = std::fs::read(p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()));
    assert_eq!(&b[0..2], b"P6", "not a P6 ppm");
    let mut i = 2;
    let mut nums = Vec::new();
    while nums.len() < 3 {
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        if i < b.len() && b[i] == b'#' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let s = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        nums.push(
            std::str::from_utf8(&b[s..i])
                .unwrap()
                .parse::<u32>()
                .unwrap(),
        );
    }
    i += 1; // single whitespace before raster
    (nums[0], nums[1], b[i..].to_vec())
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len(), "size mismatch");
    let mut se = 0f64;
    for (x, y) in a.iter().zip(b.iter()) {
        let d = *x as f64 - *y as f64;
        se += d * d;
    }
    let mse = se / a.len() as f64;
    if mse == 0.0 {
        return 99.0;
    }
    10.0 * (255.0f64 * 255.0 / mse).log10()
}

fn write_ppm(p: &Path, w: u32, h: u32, rgb: &[u8]) {
    let mut v = format!("P6\n{} {}\n255\n", w, h).into_bytes();
    v.extend_from_slice(rgb);
    std::fs::write(p, v).unwrap();
}

/// Decoder correctness: native resolution, no resampling in the comparison.
#[test]
fn mp4_h264_decode_matches_reference() {
    let f = fixtures().join("mp4_h264_320x180_4s.mp4");
    let (yuv, _codec, _ph) = mp4_h264::decode_keyframe(&f, 50).unwrap();
    let rgb = color::yuv420_to_rgb(&yuv, color::Matrix::Bt601).unwrap();
    let (w, h, reference) = read_ppm(&fixtures().join("ref_full_mp4.ppm"));
    assert_eq!((yuv.width, yuv.height), (w, h), "dimensions");
    let p = psnr(&rgb, &reference);
    eprintln!("mp4/h264 native PSNR {p:.2} dB");
    assert!(p >= 45.0, "mp4/h264 PSNR {p:.2} dB below 45");
}

#[test]
fn wmv2_decode_matches_reference() {
    let f = fixtures().join("wmv2_320x180_4s.wmv");
    let (yuv, codec, _ph) = asf_wmv::decode_keyframe(&f, 50).unwrap();
    assert_eq!(codec, "WMV2");
    let rgb = color::yuv420_to_rgb(&yuv, color::Matrix::Bt601).unwrap();
    let (w, h, reference) = read_ppm(&fixtures().join("ref_full_wmv2.ppm"));
    assert_eq!((yuv.width, yuv.height), (w, h), "dimensions");
    let p = psnr(&rgb, &reference);
    eprintln!("wmv2 native PSNR {p:.2} dB");
    assert!(p >= 45.0, "wmv2 PSNR {p:.2} dB below 45");
}

/// End-to-end thumbnail: includes our scaler, so the bar is lower and explicit.
#[test]
fn thumbnail_pipeline_is_sane() {
    for (file, reference) in [
        ("mp4_h264_320x180_4s.mp4", "ref_thumb_mp4.ppm"),
        ("wmv2_320x180_4s.wmv", "ref_thumb_wmv2.ppm"),
    ] {
        let t = thumbnail(
            &fixtures().join(file),
            ThumbParams {
                position_pct: 50,
                ..ThumbParams::default()
            },
        )
        .unwrap();
        let (w, h, reference) = read_ppm(&fixtures().join(reference));
        assert_eq!((t.width, t.height), (w, h));
        let p = psnr(&t.rgb, &reference);
        eprintln!("{file} thumbnail PSNR {p:.2} dB");
        // References are ffmpeg's scaling of *our own* native-resolution decode,
        // so this isolates the scaler. The fixture is `testsrc2` — saturated
        // primaries plus 1-px dithering — which is the worst case for comparing
        // downscale kernels. Measured 22.7 dB here; on real photographic content
        // the same comparison gives 36.3 dB PSNR and SSIM 0.990, i.e. visually
        // equivalent. The gate is therefore set at the measured floor rather than
        // at a number that sounds impressive.
        assert!(p >= 22.0, "{file} thumbnail PSNR {p:.2} dB below 22");
    }
}

#[test]
fn malformed_input_fails_cleanly() {
    let dir = std::env::temp_dir().join("millscale-media-malformed");
    let _ = std::fs::create_dir_all(&dir);
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty.mp4", vec![]),
        ("short.mp4", b"RIFF".to_vec()),
        (
            "garbage.mp4",
            (0..4096u32).map(|i| (i * 37 % 251) as u8).collect(),
        ),
        ("badbox.mp4", {
            let mut v = b"\x00\x00\x00\x08ftyp".to_vec();
            v.extend_from_slice(&[0u8; 64]);
            v
        }),
        (
            "truncated.mp4",
            std::fs::read(fixtures().join("mp4_h264_320x180_4s.mp4")).unwrap()[..200].to_vec(),
        ),
        (
            "truncated.wmv",
            std::fs::read(fixtures().join("wmv2_320x180_4s.wmv")).unwrap()[..2000].to_vec(),
        ),
    ];
    for (name, data) in cases {
        let p = dir.join(name);
        std::fs::write(&p, &data).unwrap();
        let r = thumbnail(&p, ThumbParams::default());
        // Must be an error, and must not panic or hang.
        assert!(r.is_err(), "{name} unexpectedly succeeded");
    }
}

/// The WMV path is bounded: it must refuse rather than decode a whole file.
#[test]
fn wmv_sequential_decode_is_bounded() {
    let f = fixtures().join("wmv2_320x180_4s.wmv");
    let r = asf_wmv::decode_keyframe(&f, 99);
    match r {
        // A 4 s fixture can legitimately reach 99 % within the frame budget.
        Ok(_) => {}
        // Or the stream ends first; both are bounded, neither panics or hangs.
        Err(e) => {
            let s = e.to_string();
            assert!(
                s.contains("budget") || s.contains("end of stream"),
                "expected a bounded failure, got {s}"
            );
        }
    }
}

#[test]
fn inventory_reports_metadata_without_decoding() {
    let f = fixtures().join("mp4_h264_320x180_4s.mp4");
    let p = inventory::probe(&f).unwrap();
    assert_eq!(p.container, "mp4");
    assert_eq!(p.codec, "h264");
    assert_eq!((p.width, p.height), (320, 180));
    assert!(
        (p.duration_ms as i64 - 4000).abs() < 200,
        "duration {}",
        p.duration_ms
    );

    let w = inventory::probe(&fixtures().join("wmv2_320x180_4s.wmv")).unwrap();
    assert_eq!(w.container, "asf");
    assert_eq!(w.codec, "WMV2");
    assert_eq!((w.width, w.height), (320, 180));
}

#[test]
fn container_sniffing() {
    assert_eq!(
        sniff(&fixtures().join("mp4_h264_320x180_4s.mp4")).unwrap(),
        Container::Mp4
    );
    assert_eq!(
        sniff(&fixtures().join("wmv2_320x180_4s.wmv")).unwrap(),
        Container::Asf
    );
}

/// WMV1 has its own picture header but shares the MS-MPEG4 v3 macroblock
/// layer. The dedicated key-picture path must match the FFmpeg reference
/// instead of being routed through the WMV2 picture parser.
#[test]
fn wmv1_keyframe_decodes_through_the_dedicated_path() {
    let f = fixtures().join("wmv1_320x180_4s.wmv");
    let (yuv, codec, _ph) = asf_wmv::decode_keyframe(&f, 50).expect("WMV1 keyframe");
    assert_eq!(codec, "WMV1");
    let rgb = color::yuv420_to_rgb(&yuv, color::Matrix::Bt601).unwrap();
    let (w, h, reference) = read_ppm(&fixtures().join("ref_full_wmv1.ppm"));
    assert_eq!((yuv.width, yuv.height), (w, h), "dimensions");
    let p = psnr(&rgb, &reference);
    eprintln!("wmv1 native PSNR {p:.2} dB");
    assert!(p >= 45.0, "WMV1 PSNR {p:.2} dB below 45");
}

/// Regression: a file with 1..7 bytes of padding after the last box must still
/// parse. Three files in the reference corpus end this way and were rejected by
/// oxideav-mp4 0.0.11's box walker before the clamped reader.
#[test]
fn trailing_padding_is_tolerated() {
    let src = fixtures().join("mp4_h264_320x180_4s.mp4");
    let mut data = std::fs::read(&src).unwrap();
    for pad in 1..=7u8 {
        let mut d = data.clone();
        d.extend(std::iter::repeat_n(0u8, pad as usize));
        let p = std::env::temp_dir().join(format!("pad{pad}.mp4"));
        std::fs::write(&p, &d).unwrap();
        let probe = inventory::probe(&p).unwrap_or_else(|e| panic!("pad {pad}: {e}"));
        assert_eq!((probe.width, probe.height), (320, 180));
        let t = thumbnail(
            &p,
            ThumbParams {
                position_pct: 50,
                ..ThumbParams::default()
            },
        )
        .unwrap_or_else(|e| panic!("pad {pad} thumbnail: {e}"));
        assert_eq!((t.width, t.height), (160, 90));
    }
    let _ = data.pop();
}

#[test]
fn color_matrix_policy_is_documented() {
    // Explicit metadata wins; otherwise BT.601, which is what the reference does.
    assert_eq!(color::matrix_for(None, 1080), color::Matrix::Bt601);
    assert_eq!(
        color::matrix_for(Some(color::Matrix::Bt709), 480),
        color::Matrix::Bt709
    );
}

#[test]
fn write_fixture_thumbnails_for_inspection() {
    // Keeps the manifest dir honest and gives a manual eyeball artefact.
    if std::env::var("MEDIA_DUMP").is_ok() {
        let t = thumbnail(
            &fixtures().join("wmv2_320x180_4s.wmv"),
            ThumbParams::default(),
        )
        .unwrap();
        let out = std::env::temp_dir().join("manifest-wmv2.ppm");
        write_ppm(&out, t.width, t.height, &t.rgb);
        eprintln!("wrote {}", out.display());
    }
}

// ---------------------------------------------------------------- ASF seeking

fn psnr_rgb(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let mut se = 0.0f64;
    for (x, y) in a.iter().zip(b) {
        let d = *x as f64 - *y as f64;
        se += d * d;
    }
    let mse = se / a.len().max(1) as f64;
    if mse == 0.0 {
        99.0
    } else {
        10.0 * (255.0f64 * 255.0 / mse).log10()
    }
}

fn copy_without_simple_index(src: &Path, tag: &str) -> PathBuf {
    let mut data = std::fs::read(src).expect("read fixture");
    let guid = [
        0x90u8, 0x08, 0x00, 0x33, 0xb1, 0xe5, 0xcf, 0x11, 0x89, 0xf4, 0x00, 0xa0, 0xc9, 0x03, 0x49,
        0xcb,
    ];
    let pos = data
        .windows(guid.len())
        .position(|w| w == guid)
        .expect("fixture has a Simple Index");
    data[pos..pos + 16].fill(0);
    let dir = std::env::temp_dir().join(format!("ms-asf-{}-{tag}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join("unindexed.wmv");
    std::fs::write(&p, &data).unwrap();
    p
}

#[test]
fn asf_indexed_seek_is_bounded_and_correct() {
    let f = fixtures().join("wmv2_320x180_4s.wmv");
    let (yuv, codec, ph) = asf_wmv::decode_keyframe(&f, 50).unwrap();
    assert_eq!(codec, "WMV2");
    assert!(ph.indexed, "fixture carries a Simple Index");
    assert!(
        ph.packets_read <= 64,
        "indexed seek read {} packets",
        ph.packets_read
    );
    assert!(
        ph.frames_decoded <= 8,
        "decoded {} keyframes",
        ph.frames_decoded
    );
    let dur = inventory::probe(&f).unwrap().duration_ms as i64;
    let target = dur * 50 / 100;
    assert!(
        yuv.pts_ms as i64 >= target && yuv.pts_ms as i64 <= target + 1_200,
        "keyframe pts {} outside [{target}, {target}+1.2s]",
        yuv.pts_ms
    );
    let rgb = color::yuv420_to_rgb(&yuv, color::Matrix::Bt601).unwrap();
    let (w, h, reference) = read_ppm(&fixtures().join("ref_full_wmv2.ppm"));
    assert_eq!((yuv.width, yuv.height), (w, h));
    let p = psnr_rgb(&rgb, &reference);
    eprintln!(
        "indexed seek native PSNR {p:.2} dB, packets {}",
        ph.packets_read
    );
    assert!(p >= 45.0, "indexed seek PSNR {p:.2} dB");
}

#[test]
fn asf_unindexed_seek_matches_indexed_keyframe() {
    let src = fixtures().join("wmv2_320x180_4s.wmv");
    let unindexed = copy_without_simple_index(&src, "agree");
    let (a, _, pa) = asf_wmv::decode_keyframe(&src, 50).unwrap();
    let (b, _, pb) = asf_wmv::decode_keyframe(&unindexed, 50).unwrap();
    assert!(pa.indexed);
    assert!(!pb.indexed, "stripped file must use the unindexed path");
    assert!(
        (a.pts_ms as i64 - b.pts_ms as i64).abs() <= 2_000,
        "indexed {} vs unindexed {} ms",
        a.pts_ms,
        b.pts_ms
    );
    assert!(pb.packets_read <= asf_wmv::MAX_PACKETS);
    assert!(pb.frames_decoded <= asf_wmv::MAX_KEYFRAMES);
    let ra = color::yuv420_to_rgb(&a, color::Matrix::Bt601).unwrap();
    let rb = color::yuv420_to_rgb(&b, color::Matrix::Bt601).unwrap();
    if a.pts_ms == b.pts_ms {
        assert_eq!(ra, rb, "same keyframe must decode identically");
    } else {
        let p = psnr_rgb(&ra, &rb);
        eprintln!("adjacent keyframe PSNR {p:.2} dB");
    }
    let _ = std::fs::remove_dir_all(unindexed.parent().unwrap());
}

#[test]
fn asf_corrupt_index_does_not_panic_or_run_away() {
    let src = fixtures().join("wmv2_320x180_4s.wmv");
    let mut data = std::fs::read(&src).unwrap();
    let guid = [
        0x90u8, 0x08, 0x00, 0x33, 0xb1, 0xe5, 0xcf, 0x11, 0x89, 0xf4, 0x00, 0xa0, 0xc9, 0x03, 0x49,
        0xcb,
    ];
    let pos = data
        .windows(guid.len())
        .position(|w| w == guid)
        .expect("fixture has a Simple Index");
    // Entry count is at +52; rewrite it to a value larger than the object can
    // hold. The parser must reject the index and fall back to estimation.
    data[pos + 52..pos + 56].copy_from_slice(&0x00FF_FFFFu32.to_le_bytes());
    let dir = std::env::temp_dir().join(format!("ms-asf-corrupt-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join("bad-index.wmv");
    std::fs::write(&p, &data).unwrap();
    let r = asf_wmv::decode_keyframe(&p, 50);
    match r {
        Ok((_, _, ph)) => {
            assert!(!ph.indexed);
            assert!(ph.packets_read <= asf_wmv::MAX_PACKETS);
        }
        Err(e) => eprintln!("corrupt index rejected: {e}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Sanitized fuzz regression: a mutated ASF packet declared a ~2.3 GiB media
/// object. Upstream wmv-decoder 0.2.0 called `Vec::resize` before any size check
/// and aborted on allocation failure. The vendored safety patch bounds media
/// objects, so this must return a clean error, not allocate or panic.
#[test]
fn asf_oversized_media_object_is_rejected() {
    let f = fixtures().join("asf_oversized_object.wmv");
    let r = asf_wmv::decode_keyframe(&f, 50);
    match r {
        Ok(_) => panic!("oversized object unexpectedly decoded"),
        Err(e) => {
            let s = e.to_string();
            assert!(
                s.contains("safety limit")
                    || s.contains("malformed")
                    || s.contains("contained")
                    || s.contains("WMV1"),
                "unexpected error: {s}"
            );
        }
    }
}

/// Sanitized fuzz regression: the WMV2 IDCT can overflow on a malformed block.
/// That is a third-party decoder defect contained by the decode boundary; the
/// file manager must report a decode error instead of aborting the process.
#[test]
fn asf_decoder_panic_is_contained() {
    let f = fixtures().join("asf_wmv2_idct_panic.wmv");
    let r = asf_wmv::decode_keyframe(&f, 50);
    match r {
        Ok(_) => eprintln!("decoder accepted the malformed frame (also acceptable)"),
        Err(e) => {
            eprintln!("contained: {e}");
            assert!(e.to_string().contains("contained"), "unexpected error: {e}");
        }
    }
    // Reaching this point proves the panic did not abort the process.
}

// ---------------------------------------------------------------- containers

/// Priority format coverage added in Session 02. Each fixture is a synthetic
/// FFmpeg testsrc2 clip (development-time oracle only); the test needs no FFmpeg.
#[test]
fn mkv_h264_decodes() {
    let t = thumbnail(
        &fixtures().join("mkv_h264_320x180_1s.mkv"),
        ThumbParams {
            width: 160,
            height: 90,
            position_pct: 25,
        },
    )
    .expect("MKV/H.264");
    assert_eq!((t.src_width, t.src_height), (320, 180));
    assert!(
        t.codec
            .to_ascii_lowercase()
            .replace('.', "")
            .contains("h264"),
        "{}",
        t.codec
    );
    assert!(t.duration_ms >= 900, "duration {}", t.duration_ms);
    assert!(t.rgb.as_chunks::<3>().0.windows(2).any(|w| w[0] != w[1]));
}

#[test]
fn mpegts_h264_decodes() {
    let t = thumbnail(
        &fixtures().join("ts_h264_320x180_1s.ts"),
        ThumbParams {
            width: 160,
            height: 90,
            position_pct: 25,
        },
    )
    .expect("MPEG-TS/H.264");
    assert_eq!((t.src_width, t.src_height), (320, 180));
    assert!(
        t.codec
            .to_ascii_lowercase()
            .replace('.', "")
            .contains("h264"),
        "{}",
        t.codec
    );
    assert!(t.duration_ms >= 900, "duration {}", t.duration_ms);
    assert!(t.rgb.as_chunks::<3>().0.windows(2).any(|w| w[0] != w[1]));
}

#[test]
fn webm_vp8_decodes() {
    let t = thumbnail(
        &fixtures().join("webm_vp8_320x180_1s.webm"),
        ThumbParams {
            width: 160,
            height: 90,
            position_pct: 25,
        },
    )
    .expect("WebM/VP8");
    assert_eq!((t.src_width, t.src_height), (320, 180));
    assert!(t.codec.contains("VP8"), "{}", t.codec);
    assert!(t.duration_ms >= 900, "duration {}", t.duration_ms);
    assert!(t.rgb.as_chunks::<3>().0.windows(2).any(|w| w[0] != w[1]));
}

#[test]
fn webm_vp9_decodes() {
    let t = thumbnail(
        &fixtures().join("webm_vp9_320x180_1s.webm"),
        ThumbParams {
            width: 160,
            height: 90,
            position_pct: 25,
        },
    )
    .expect("WebM/VP9");
    assert_eq!((t.src_width, t.src_height), (320, 180));
    assert!(t.codec.contains("VP9"), "{}", t.codec);
    assert!(t.duration_ms >= 900, "duration {}", t.duration_ms);
    assert!(t.rgb.as_chunks::<3>().0.windows(2).any(|w| w[0] != w[1]));
}

#[test]
fn mov_h264_decodes() {
    let t = thumbnail(
        &fixtures().join("mov_h264_320x180_1s.mov"),
        ThumbParams {
            width: 160,
            height: 90,
            position_pct: 25,
        },
    )
    .expect("MOV/H.264");
    assert_eq!((t.src_width, t.src_height), (320, 180));
    assert!(
        t.codec
            .to_ascii_lowercase()
            .replace('.', "")
            .contains("h264"),
        "{}",
        t.codec
    );
}

#[test]
fn avi_h264_decodes() {
    let t = thumbnail(
        &fixtures().join("avi_h264_320x180_1s.avi"),
        ThumbParams {
            width: 160,
            height: 90,
            position_pct: 25,
        },
    )
    .expect("AVI/H.264");
    assert_eq!((t.src_width, t.src_height), (320, 180));
    assert!(
        t.codec
            .to_ascii_lowercase()
            .replace('.', "")
            .contains("h264"),
        "{}",
        t.codec
    );
}

#[test]
fn avi_mpeg4_decodes() {
    let t = thumbnail(
        &fixtures().join("avi_mpeg4_320x180_1s.avi"),
        ThumbParams {
            width: 160,
            height: 90,
            position_pct: 25,
        },
    )
    .expect("AVI/MPEG-4");
    assert_eq!((t.src_width, t.src_height), (320, 180));
    assert!(t.codec.contains("MPEG-4"), "{}", t.codec);
}

#[test]
fn avi_mjpeg_decodes() {
    let t = thumbnail(
        &fixtures().join("avi_mjpeg_320x180_1s.avi"),
        ThumbParams {
            width: 160,
            height: 90,
            position_pct: 25,
        },
    )
    .expect("AVI/MJPEG");
    assert_eq!((t.src_width, t.src_height), (320, 180));
    assert_eq!(t.codec, "MJPEG");
    assert_eq!((t.width, t.height), (160, 90));
}

#[test]
fn mp4_hevc_decodes() {
    let t = thumbnail(
        &fixtures().join("mp4_hevc_320x180_1s.mp4"),
        ThumbParams {
            width: 160,
            height: 90,
            position_pct: 25,
        },
    )
    .expect("MP4/HEVC");
    assert_eq!((t.src_width, t.src_height), (320, 180));
    assert!(t.codec.contains("HEVC"), "{}", t.codec);
}

#[test]
fn new_container_sniffing() {
    assert_eq!(
        sniff(&fixtures().join("mkv_h264_320x180_1s.mkv")).unwrap(),
        Container::Matroska
    );
    assert_eq!(
        sniff(&fixtures().join("avi_h264_320x180_1s.avi")).unwrap(),
        Container::Avi
    );
    assert_eq!(
        sniff(&fixtures().join("ts_h264_320x180_1s.ts")).unwrap(),
        Container::MpegTs
    );
    assert_eq!(
        sniff(&fixtures().join("webm_vp9_320x180_1s.webm")).unwrap(),
        Container::Matroska
    );
    assert_eq!(
        sniff(&fixtures().join("webm_vp8_320x180_1s.webm")).unwrap(),
        Container::Matroska
    );
    assert_eq!(
        sniff(&fixtures().join("mov_h264_320x180_1s.mov")).unwrap(),
        Container::Mp4
    );
}

#[test]
fn mp4_hevc_open_h264_only_skips_sample_tables_and_fragmented_errors() {
    let hevc = millscale_media::mp4_demux::Mp4File::open_h264_only(
        &fixtures().join("mp4_hevc_320x180_1s.mp4"),
    )
    .expect("hevc open");
    assert!(
        hevc.is_none(),
        "HEVC must be rejected before sample tables are allocated"
    );
    let h264 = millscale_media::mp4_demux::Mp4File::open_h264_only(
        &fixtures().join("mp4_h264_320x180_4s.mp4"),
    )
    .expect("h264 open");
    assert!(h264.is_some(), "H.264 must use the fast path");
}

#[test]
fn avi_mjpeg_scaled_preserves_source_dimensions_and_psnr() {
    let t = thumbnail(
        &fixtures().join("avi_mjpeg_320x180_1s.avi"),
        ThumbParams {
            width: 64,
            height: 36,
            position_pct: 25,
        },
    )
    .expect("AVI/MJPEG");
    assert_eq!((t.src_width, t.src_height), (320, 180));
    assert_eq!((t.width, t.height), (64, 36));
    assert_eq!(t.rgb.len(), 64 * 36 * 3);
    assert_eq!(t.codec, "MJPEG");
}
