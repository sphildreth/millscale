//! Scheduler contract tests: priority ordering (unit-tested in the library),
//! terminal failures for undecodable sources, and decode-path telemetry.
//!
//! These tests launch the real `decoder-worker` binary so the outcome crosses
//! the same IPC boundary as production. They never touch the operator's cache,
//! home or Trash: every fixture is a disposable temporary directory.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use millscale_content::{Engine, Limits, Outcome, Quality, Request};

static SEQ: AtomicU32 = AtomicU32::new(0);

fn worker_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_decoder-worker"))
}

fn temp_dir(name: &str) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let p = std::env::temp_dir().join(format!("ms-engine-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn engine() -> (Engine, std::sync::mpsc::Receiver<millscale_content::Msg>) {
    Engine::new(
        Limits {
            workers: 1,
            queue_max: 8,
            mem_max: 64 << 20,
            worker_timeout_ms: 10_000,
            worker_as_mb: 128,
            worker_bin: Some(worker_bin()),
            ..Default::default()
        },
        None,
    )
}

fn request(id: u64, path: &Path, tw: u32, th: u32, generation: u64) -> Request {
    let m = std::fs::metadata(path).expect("fixture metadata");
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Request {
        id,
        generation,
        path: path.to_path_buf(),
        src_size: m.len(),
        src_mtime: mtime,
        src_dev: 0,
        src_ino: 0,
        tw,
        th,
        quality: Quality::Thumb,
        priority: 0,
        frame_pct: 15,
    }
}

#[test]
fn unsupported_file_reports_terminal_failed_not_retry() {
    let dir = temp_dir("unsupported");
    let path = dir.join("sample.bin");
    std::fs::write(&path, b"this is not an image or video container at all").unwrap();
    let (mut engine, rx) = engine();
    let id = 1;
    engine.set_wanted([id]);
    assert!(engine.submit(request(id, &path, 64, 64, engine.generation())));
    let msg = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("worker result");
    match msg.outcome {
        Outcome::Failed { reason } => {
            assert!(
                reason.contains("unsupported") || reason.contains("probe"),
                "unexpected reason: {reason}"
            );
        }
        Outcome::Retry { reason, .. } => {
            panic!("unsupported input must not be retried forever: {reason}")
        }
        Outcome::Ready { .. } => panic!("unsupported input must not decode"),
    }
    engine.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn scaled_jpeg_increments_jpeg_scaled_counter() {
    let dir = temp_dir("jpeg");
    let path = dir.join("photo.jpg");
    let img = image::RgbImage::new(1024, 768);
    img.save_with_format(&path, image::ImageFormat::Jpeg)
        .unwrap();
    let (mut engine, rx) = engine();
    let id = 2;
    engine.set_wanted([id]);
    assert!(engine.submit(request(id, &path, 128, 96, engine.generation())));
    let msg = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("worker result");
    match msg.outcome {
        Outcome::Ready { path, .. } => {
            assert_eq!(
                path,
                millscale_content::DecodePath::JpegScaled,
                "a large JPEG thumbnail must use the reduced IDCT path"
            );
        }
        other => panic!(
            "expected a ready scaled JPEG, got {}",
            match other {
                Outcome::Retry { reason, .. } | Outcome::Failed { reason } => reason,
                Outcome::Ready { .. } => unreachable!(),
            }
        ),
    }
    let s = engine.snapshot();
    assert_eq!(s.jpeg_scaled, 1);
    assert_eq!(s.full, 0);
    assert_eq!(s.decoded, 1);
    engine.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
