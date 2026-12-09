//! Objective containment evidence for the OS-isolated decoder worker.
//!
//! These tests launch the real `decoder-worker` binary, not a mock: a normal
//! decode, a hang, an abort, an address-space exhaustion and an Engine recovery
//! after a worker death in the middle of a viewport.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use millscale_content::worker::{Job, WorkerError, WorkerProcess};
use millscale_content::{Engine, Limits, Outcome, Quality, Request};

static SERIAL: Mutex<()> = Mutex::new(());

fn worker_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_decoder-worker"))
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates/millscale-media/fixtures/mp4_h264_320x180_4s.mp4")
}

fn job(path: &Path, tw: u32, th: u32) -> Job {
    let m = std::fs::metadata(path).expect("fixture metadata");
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Job {
        path: path.to_path_buf(),
        expected_size: m.len(),
        expected_mtime: mtime,
        expected_dev: 0,
        expected_ino: 0,
        tw,
        th,
        quality: Quality::Thumb,
        frame_pct: 15,
    }
}

fn child_gone(pid: u32) -> bool {
    !Path::new(&format!("/proc/{pid}")).exists()
}

fn wait_gone(pid: u32) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(3) {
        if child_gone(pid) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("worker {pid} still exists after kill");
}

#[test]
fn worker_decodes_real_mp4() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut w = WorkerProcess::spawn_binary(&worker_bin(), None, 256).expect("spawn worker");
    let out = w
        .decode(&job(&fixture(), 160, 90), Duration::from_secs(10))
        .expect("decode");
    assert_eq!(out.kind, 1);
    assert!(out.width > 0 && out.height > 0);
    assert_eq!(out.px.len(), (out.width * out.height) as usize);
    assert!(!out.codec.is_empty(), "codec label must survive IPC");
    assert!(out.duration_ms > 0, "duration must survive IPC");
}

#[test]
fn worker_refuses_changed_source() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut w = WorkerProcess::spawn_binary(&worker_bin(), None, 256).expect("spawn worker");
    let mut j = job(&fixture(), 160, 90);
    j.expected_size = j.expected_size.saturating_add(1);
    match w.decode(&j, Duration::from_secs(10)) {
        Err(WorkerError::Decode(e)) => assert!(e.contains("source changed"), "{e}"),
        other => panic!("expected explicit refusal, got {other:?}"),
    }
}

#[test]
fn symlink_source_is_refused_without_following() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("ms-worker-link-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let link = dir.join("link.mp4");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(fixture(), &link).expect("symlink");
    let mut w = WorkerProcess::spawn_binary(&worker_bin(), None, 128).expect("spawn");
    let j = job(&fixture(), 160, 90);
    let mut j = j;
    j.path = link.clone();
    match w.decode(&j, Duration::from_secs(5)) {
        Err(WorkerError::Decode(e)) => assert!(e.contains("io:"), "{e}"),
        other => panic!("expected O_NOFOLLOW refusal, got {other:?}"),
    }
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn hung_worker_is_killed_and_reaped() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut w = WorkerProcess::spawn_binary(&worker_bin(), Some("hang"), 128).expect("spawn");
    let pid = w.pid();
    let err = w
        .decode(&job(&fixture(), 160, 90), Duration::from_millis(300))
        .expect_err("hang must time out");
    assert!(matches!(err, WorkerError::Timeout(_)), "{err}");
    w.kill();
    wait_gone(pid);
}

#[test]
fn aborting_worker_is_a_crash_not_a_process_kill() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut w = WorkerProcess::spawn_binary(&worker_bin(), Some("abort"), 128).expect("spawn");
    let pid = w.pid();
    let err = w
        .decode(&job(&fixture(), 160, 90), Duration::from_secs(5))
        .expect_err("abort must be reported");
    assert!(matches!(err, WorkerError::Crashed(_)), "{err}");
    w.kill();
    wait_gone(pid);
}

#[test]
fn worker_address_space_limit_is_kernel_enforced() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let w = WorkerProcess::spawn_binary(&worker_bin(), None, 64).expect("spawn");
    let pid = w.pid();
    // The child applies prlimit after exec; give it a bounded moment to do so.
    let mut line = String::new();
    let mut soft = 0u64;
    for _ in 0..100 {
        let limits = std::fs::read_to_string(format!("/proc/{pid}/limits")).expect("limits");
        line = limits
            .lines()
            .find(|l| l.starts_with("Max address space"))
            .expect("RLIMIT_AS line")
            .to_string();
        if let Some(v) = line
            .split_whitespace()
            .skip(3)
            .find_map(|s| s.parse::<u64>().ok())
        {
            soft = v;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(soft > 0, "RLIMIT_AS was not applied: {line}");
    assert!(
        soft <= 64 * 1024 * 1024,
        "RLIMIT_AS {soft} exceeds 64 MiB: {line}"
    );
    drop(w);
    wait_gone(pid);
}

#[test]
fn address_space_exhaustion_terminates_only_the_worker() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut w = WorkerProcess::spawn_binary(&worker_bin(), Some("oom"), 64).expect("spawn");
    let pid = w.pid();
    let err = w
        .decode(&job(&fixture(), 160, 90), Duration::from_secs(5))
        .expect_err("oom must be contained");
    assert!(
        matches!(err, WorkerError::Crashed(_) | WorkerError::Timeout(_)),
        "{err}"
    );
    w.kill();
    wait_gone(pid);
}

#[test]
fn drop_always_reaps_the_child() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let w = WorkerProcess::spawn_binary(&worker_bin(), Some("hang"), 128).expect("spawn");
    let pid = w.pid();
    drop(w);
    wait_gone(pid);
}

fn engine_limits(fault: &'static str, timeout_ms: u64) -> Limits {
    Limits {
        workers: 1,
        queue_max: 8,
        mem_max: 64 << 20,
        worker_timeout_ms: timeout_ms,
        worker_fault: Some(fault),
        worker_as_mb: 128,
        worker_bin: Some(worker_bin()),
        ..Default::default()
    }
}

fn request(id: u64, path: &Path, engine: &Engine) -> Request {
    let m = std::fs::metadata(path).expect("metadata");
    let mtime = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Request {
        id,
        generation: engine.generation(),
        path: path.to_path_buf(),
        src_size: m.len(),
        src_mtime: mtime,
        src_dev: 0,
        src_ino: 0,
        tw: 160,
        th: 90,
        quality: Quality::Thumb,
        priority: 0,
        frame_pct: 15,
    }
}

/// Submit until a result arrives, resubmitting after explicit Retry messages.
fn decode_until_ready(
    engine: &Engine,
    rx: &std::sync::mpsc::Receiver<millscale_content::Msg>,
    id: u64,
    path: &Path,
) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut reasons = Vec::new();
    while Instant::now() < deadline {
        engine.set_wanted([id]);
        assert!(
            engine.submit(request(id, path, engine)),
            "submission refused"
        );
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(m) => match m.outcome {
                Outcome::Ready { w, h, .. } => {
                    assert!(w > 0 && h > 0);
                    return reasons;
                }
                Outcome::Retry { reason, after, .. } => {
                    reasons.push(reason);
                    std::thread::sleep(after.min(Duration::from_millis(400)));
                }
                Outcome::Failed { reason } => {
                    panic!("decode unexpectedly became terminal: {reason}")
                }
            },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                reasons.push("no result before test timeout".into());
            }
            Err(e) => panic!("engine channel closed: {e}"),
        }
    }
    panic!("no successful decode; worker errors: {reasons:?}");
}

#[test]
fn engine_recovers_after_worker_abort() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("ms-worker-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let poison = dir.join("poison-abort.mp4");
    std::fs::copy(fixture(), &poison).expect("copy fixture");

    let (mut engine, rx) = Engine::new(engine_limits("abort-if:poison", 5000), None);
    engine.set_wanted([1]);
    assert!(engine.submit(request(1, &poison, &engine)));
    let first = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("first result");
    let crash_reason = match first.outcome {
        Outcome::Retry { reason, .. } => reason,
        Outcome::Ready { .. } => panic!("poison path must crash the worker"),
        Outcome::Failed { reason } => panic!("unexpected terminal failure: {reason}"),
    };
    assert!(
        crash_reason.contains("crash") || crash_reason.contains("replaced"),
        "expected a crash report: {crash_reason}"
    );
    std::thread::sleep(Duration::from_millis(350));
    let _ = decode_until_ready(&engine, &rx, 2, &fixture());
    let s = engine.snapshot();
    assert_eq!(s.worker_crashes, 1, "one worker crash must be recorded");
    assert!(s.worker_restarts >= 1, "a replacement worker must start");
    assert_eq!(s.decoded, 1);
    engine.shutdown();
    drop(engine);
    let _ = std::fs::remove_file(&poison);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn engine_recovers_after_worker_hang() {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("ms-worker-hang-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let poison = dir.join("poison-hang.mp4");
    std::fs::copy(fixture(), &poison).expect("copy fixture");

    let (mut engine, rx) = Engine::new(engine_limits("hang-if:poison", 350), None);
    engine.set_wanted([7]);
    assert!(engine.submit(request(7, &poison, &engine)));
    let first = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("first result");
    let timeout_reason = match first.outcome {
        Outcome::Retry { reason, .. } => reason,
        Outcome::Ready { .. } => panic!("poison path must hang the worker"),
        Outcome::Failed { reason } => panic!("unexpected terminal failure: {reason}"),
    };
    assert!(
        timeout_reason.contains("deadline"),
        "expected a deadline report: {timeout_reason}"
    );
    std::thread::sleep(Duration::from_millis(350));
    let _ = decode_until_ready(&engine, &rx, 8, &fixture());
    let s = engine.snapshot();
    assert_eq!(s.worker_timeouts, 1, "one timeout must be recorded");
    assert!(s.worker_restarts >= 1);
    assert_eq!(s.decoded, 1);
    engine.shutdown();
    drop(engine);
    let _ = std::fs::remove_file(&poison);
    let _ = std::fs::remove_dir(&dir);
}

// ---------------------------------------------------------------------------
// Scoped inotify watcher (MS-202 scoped change notifications)
// ---------------------------------------------------------------------------

#[test]
fn inotify_reports_create_and_close_events_with_names() {
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct E {
        wd: i32,
        mask: u32,
        name: Vec<u8>,
    }

    let fd = match millscale_sys::inotify::init1(
        millscale_sys::inotify::IN_NONBLOCK | millscale_sys::inotify::IN_CLOEXEC,
    ) {
        Ok(fd) => fd,
        Err(e) => panic!("inotify_init1 failed: {e}"),
    };
    let dir = std::env::temp_dir().join(format!("ms-inotify-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create fixture dir");
    let mut cpath = dir.as_os_str().to_os_string();
    cpath.push("\0");
    let cpath = cpath.as_encoded_bytes().to_vec();
    let wd = unsafe {
        millscale_sys::inotify::add_watch(fd, cpath.as_ptr(), millscale_sys::inotify::WATCH_MASK)
    }
    .expect("add watch");

    // The watch path must be visible.
    let file = dir.join("new.txt");
    std::fs::write(&file, b"watched").expect("write file");

    let mut events = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        let mut buf = vec![0u8; 4096];
        match millscale_sys::inotify::read(fd, &mut buf) {
            Ok(n) => {
                for ev in millscale_sys::inotify::parse(&buf[..n]) {
                    events.push(E {
                        wd: ev.wd,
                        mask: ev.mask,
                        name: ev.name.unwrap_or(&[]).to_vec(),
                    });
                }
            }
            Err(e) if e.raw() == millscale_sys::Errno::EAGAIN => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => panic!("inotify read: {e}"),
        }
        let saw_create = events
            .iter()
            .any(|e| e.name == b"new.txt" && e.mask & millscale_sys::inotify::IN_CREATE != 0);
        let saw_close = events
            .iter()
            .any(|e| e.mask & millscale_sys::inotify::IN_CLOSE_WRITE != 0);
        if saw_create && saw_close {
            break;
        }
    }
    assert!(
        events
            .iter()
            .any(|e| e.name == b"new.txt" && e.mask & millscale_sys::inotify::IN_CREATE != 0),
        "expected IN_CREATE new.txt, got {events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| e.mask & millscale_sys::inotify::IN_CLOSE_WRITE != 0),
        "expected IN_CLOSE_WRITE"
    );
    assert!(
        events.iter().all(|e| e.wd == wd),
        "all events must carry the watch descriptor, got {events:?}"
    );
    std::fs::remove_file(&file).ok();
    let _ = millscale_sys::inotify::rm_watch(fd, wd);
    let _ = millscale_sys::inotify::close(fd);
    let _ = std::fs::remove_dir_all(&dir);
}
