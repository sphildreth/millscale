//! OS-isolated decoder workers.
//!
//! Every decode runs in a child process owned by Millscale. The child applies
//! kernel-enforced limits before reading media (`RLIMIT_AS`, `RLIMIT_CPU`,
//! `RLIMIT_FSIZE`, `RLIMIT_NOFILE`, `RLIMIT_CORE`) and asks the kernel to kill it
//! if the application dies. The parent speaks a bounded, length-prefixed protocol
//! over pipes, enforces a wall-clock deadline, kills and replaces a hung or
//! crashed worker, and never trusts a response length.
//!
//! This is deliberately not an in-process `catch_unwind`: a panic is contained,
//! but a decoder that aborts, exhausts memory or loops forever takes the worker
//! down, not the file manager.

use std::io::{self, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::cache::Key;
use crate::decode::{self, DecodePath, Quality};
use crate::probe;
use crate::video;

const REQ_MAGIC: u32 = 0x4d53_5751; // "MSWQ"
const RESP_MAGIC: u32 = 0x4d53_5752; // "MSWR"
const PROTOCOL_VERSION: u16 = 1;
const REQ_HEADER: usize = 64;
const RESP_HEADER: usize = 60;
const MAX_PATH: usize = 4096;
const MAX_CODEC: usize = 64;
const MAX_ERROR: usize = 1024;
/// Hard ceiling on one response payload. A 4K preview at 1:1 is ~33 MiB; 64 MiB
/// leaves headroom without allowing a corrupt length to allocate arbitrarily.
const MAX_PAYLOAD: usize = 64 << 20;
const MAX_PIXELS: u64 = 64_000_000;
const WORKER_AS_MB: u64 = 512;
const WORKER_CPU_SOFT: u64 = 30;
const WORKER_CPU_HARD: u64 = 35;

#[derive(Clone, Debug)]
pub struct Job {
    pub path: PathBuf,
    pub expected_size: u64,
    pub expected_mtime: i64,
    pub expected_dev: u64,
    pub expected_ino: u64,
    pub tw: u32,
    pub th: u32,
    pub quality: Quality,
    pub frame_pct: u8,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub width: u32,
    pub height: u32,
    pub src_width: u32,
    pub src_height: u32,
    pub kind: u8,
    pub duration_ms: u32,
    pub codec: String,
    pub decode_path: DecodePath,
    pub bytes_read: u64,
    pub decode_us: u64,
    /// `0x00RRGGBB`, exactly `width * height` entries.
    pub px: Vec<u32>,
}

#[derive(Debug)]
pub enum WorkerError {
    Spawn(String),
    Io(String),
    Timeout(Duration),
    Crashed(String),
    Protocol(String),
    /// The worker decoded and refused the file (unsupported, malformed, …).
    Decode(String),
}

impl std::fmt::Display for WorkerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WorkerError::Spawn(s) => write!(f, "decoder worker unavailable: {s}"),
            WorkerError::Io(s) => write!(f, "decoder worker pipe: {s}"),
            WorkerError::Timeout(d) => {
                write!(f, "decoder worker timed out after {:.1}s", d.as_secs_f64())
            }
            WorkerError::Crashed(s) => write!(f, "decoder worker terminated: {s}"),
            WorkerError::Protocol(s) => write!(f, "decoder worker protocol: {s}"),
            WorkerError::Decode(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for WorkerError {}

struct Response {
    id: u64,
    status: u8,
    kind: u8,
    width: u32,
    height: u32,
    src_width: u32,
    src_height: u32,
    duration_ms: u32,
    decode_path: u8,
    codec: String,
    error: String,
    payload: Vec<u8>,
    bytes_read: u64,
    decode_us: u64,
}

fn le_u16(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([d[o], d[o + 1]])
}
fn le_u32(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}
fn le_u64(d: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(d[o..o + 8].try_into().unwrap())
}

/// Resolve the worker executable without assuming it is installed on PATH.
fn worker_command() -> Command {
    if let Some(p) = std::env::var_os("MILLSCALE_DECODER_BIN") {
        return Command::new(p);
    }
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            let sibling = dir.join("decoder-worker");
            // Prefer the sibling (smaller address space) only when it is not
            // older than the application binary. A stale worker must never
            // speak an older IPC/cache version.
            let fresh = match (sibling.metadata(), cur.metadata()) {
                (Ok(s), Ok(c)) => match (s.modified(), c.modified()) {
                    (Ok(sm), Ok(cm)) => sm >= cm,
                    _ => false,
                },
                _ => false,
            };
            if fresh {
                return Command::new(sibling);
            }
        }
        let mut c = Command::new(cur);
        c.arg("--decoder-worker");
        return c;
    }
    Command::new("decoder-worker")
}

pub struct WorkerProcess {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<Result<Response, String>>,
    reader: Option<JoinHandle<()>>,
    next_id: u64,
}

impl WorkerProcess {
    pub fn spawn() -> Result<Self, WorkerError> {
        Self::spawn_with(&[])
    }

    /// Spawn with extra environment variables (used by fault-injection tests).
    pub fn spawn_with(envs: &[(&str, &str)]) -> Result<Self, WorkerError> {
        Self::spawn_inner(None, envs, WORKER_AS_MB)
    }

    /// Spawn with the engine's containment configuration.
    pub fn spawn_configured(
        exe: Option<&std::path::Path>,
        fault: Option<&str>,
        as_mb: u64,
    ) -> Result<Self, WorkerError> {
        match fault {
            Some(f) => Self::spawn_inner(exe, &[("MILLSCALE_WORKER_FAULT", f)], as_mb),
            None => Self::spawn_inner(exe, &[], as_mb),
        }
    }

    /// Spawn a specific worker executable. Used by integration tests so they do
    /// not depend on the test harness being able to re-exec itself.
    pub fn spawn_binary(
        exe: &std::path::Path,
        fault: Option<&str>,
        as_mb: u64,
    ) -> Result<Self, WorkerError> {
        match fault {
            Some(f) => Self::spawn_inner(Some(exe), &[("MILLSCALE_WORKER_FAULT", f)], as_mb),
            None => Self::spawn_inner(Some(exe), &[], as_mb),
        }
    }

    fn spawn_inner(
        exe: Option<&std::path::Path>,
        envs: &[(&str, &str)],
        as_mb: u64,
    ) -> Result<Self, WorkerError> {
        let mut cmd = match exe {
            Some(p) => Command::new(p),
            None => worker_command(),
        };
        cmd.arg("--decoder-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env("MILLSCALE_WORKER_AS_MB", as_mb.clamp(32, 4096).to_string());
        for (k, v) in envs {
            cmd.env(k, v);
        }
        let mut child = cmd.spawn().map_err(|e| WorkerError::Spawn(e.to_string()))?;
        let stdin = child.stdin.take();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| WorkerError::Spawn("worker stdout missing".into()))?;
        let (tx, rx) = mpsc::channel();
        let reader = std::thread::Builder::new()
            .name("ms-decoder-read".into())
            .spawn(move || read_loop(stdout, tx))
            .map_err(|e| WorkerError::Spawn(e.to_string()))?;
        Ok(Self {
            child,
            stdin,
            rx,
            reader: Some(reader),
            next_id: 1,
        })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn decode(&mut self, job: &Job, deadline: Duration) -> Result<Outcome, WorkerError> {
        let id = self.next_id;
        self.next_id += 1;
        let mut req = Vec::with_capacity(REQ_HEADER + job.path.as_os_str().len());
        req.extend_from_slice(&REQ_MAGIC.to_le_bytes());
        req.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());
        req.push(1); // decode
        req.push(match job.quality {
            Quality::Thumb => 0,
            Quality::Preview => 1,
        });
        req.extend_from_slice(&id.to_le_bytes());
        req.extend_from_slice(&job.tw.to_le_bytes());
        req.extend_from_slice(&job.th.to_le_bytes());
        req.push(job.frame_pct);
        req.extend_from_slice(&[0, 0, 0]);
        req.extend_from_slice(&job.expected_size.to_le_bytes());
        req.extend_from_slice(&job.expected_mtime.to_le_bytes());
        req.extend_from_slice(&job.expected_dev.to_le_bytes());
        req.extend_from_slice(&job.expected_ino.to_le_bytes());
        let path = job.path.as_os_str().as_bytes();
        if path.is_empty() || path.len() > MAX_PATH || path.contains(&0) {
            return Err(WorkerError::Protocol("invalid path".into()));
        }
        req.extend_from_slice(&(path.len() as u32).to_le_bytes());
        req.extend_from_slice(path);
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| WorkerError::Crashed("stdin closed".into()))?;
        if let Err(e) = stdin.write_all(&req).and_then(|_| stdin.flush()) {
            return Err(WorkerError::Io(e.to_string()));
        }
        let started = Instant::now();
        let resp = match self.rx.recv_timeout(deadline) {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                return Err(WorkerError::Crashed(e));
            }
            Err(RecvTimeoutError::Timeout) => {
                return Err(WorkerError::Timeout(started.elapsed()));
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err(WorkerError::Crashed(
                    "worker closed its output without a result".into(),
                ));
            }
        };
        if resp.id != id {
            return Err(WorkerError::Protocol(format!(
                "response id {} does not match request {id}",
                resp.id
            )));
        }
        if resp.status != 0 {
            return Err(WorkerError::Decode(resp.error));
        }
        let expect = resp.width as usize * resp.height as usize * 4;
        if resp.width == 0
            || resp.height == 0
            || resp.width as u64 * resp.height as u64 > MAX_PIXELS
            || expect != resp.payload.len()
        {
            return Err(WorkerError::Protocol(
                "invalid pixel payload geometry".into(),
            ));
        }
        let mut px = Vec::with_capacity(resp.width as usize * resp.height as usize);
        for c in resp.payload.as_chunks::<4>().0 {
            px.push(u32::from_le_bytes(*c));
        }
        Ok(Outcome {
            width: resp.width,
            height: resp.height,
            src_width: resp.src_width,
            src_height: resp.src_height,
            kind: resp.kind,
            duration_ms: resp.duration_ms,
            codec: resp.codec,
            decode_path: match resp.decode_path {
                1 => DecodePath::ExifThumb,
                2 => DecodePath::JpegScaled,
                3 => DecodePath::Full,
                _ => DecodePath::Full,
            },
            bytes_read: resp.bytes_read,
            decode_us: resp.decode_us,
            px,
        })
    }

    /// Kill and reap the child. Called on timeout, protocol errors and Drop.
    pub fn kill(&mut self) {
        self.stdin = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(t) = self.reader.take() {
            let _ = t.join();
        }
        // Drain so a late frame cannot be mistaken for the next request.
        while self.rx.try_recv().is_ok() {}
    }
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

fn read_loop(stdout: ChildStdout, tx: mpsc::Sender<Result<Response, String>>) {
    let mut r = BufReader::new(stdout);
    loop {
        let mut hdr = [0u8; RESP_HEADER];
        if r.read_exact(&mut hdr).is_err() {
            let _ = tx.send(Err("worker closed its output".into()));
            return;
        }
        if le_u32(&hdr, 0) != RESP_MAGIC || le_u16(&hdr, 4) != PROTOCOL_VERSION {
            let _ = tx.send(Err("bad worker response magic".into()));
            return;
        }
        let status = hdr[6];
        let kind = hdr[7];
        let id = le_u64(&hdr, 8);
        let width = le_u32(&hdr, 16);
        let height = le_u32(&hdr, 20);
        let src_width = le_u32(&hdr, 24);
        let src_height = le_u32(&hdr, 28);
        let duration_ms = le_u32(&hdr, 32);
        let decode_path = hdr[36];
        let codec_len = hdr[37] as usize;
        let err_len = le_u16(&hdr, 38) as usize;
        let payload_len = le_u32(&hdr, 40) as usize;
        let bytes_read = le_u64(&hdr, 44);
        let decode_us = le_u64(&hdr, 52);
        if codec_len > MAX_CODEC
            || err_len > MAX_ERROR
            || payload_len > MAX_PAYLOAD
            || (status != 0 && payload_len != 0)
        {
            let _ = tx.send(Err("worker response exceeded bounds".into()));
            return;
        }
        let mut tail = vec![0u8; codec_len + err_len + payload_len];
        if r.read_exact(&mut tail).is_err() {
            let _ = tx.send(Err("truncated worker response".into()));
            return;
        }
        let codec = String::from_utf8_lossy(&tail[..codec_len]).into_owned();
        let error = String::from_utf8_lossy(&tail[codec_len..codec_len + err_len]).into_owned();
        let payload = tail[codec_len + err_len..].to_vec();
        if tx
            .send(Ok(Response {
                id,
                status,
                kind,
                width,
                height,
                src_width,
                src_height,
                duration_ms,
                decode_path,
                codec,
                error,
                payload,
                bytes_read,
                decode_us,
            }))
            .is_err()
        {
            return;
        }
    }
}

// ---------------------------------------------------------------- child side

/// Install kernel limits, then serve requests until the parent closes stdin.
/// Called from every binary that can be launched with `--decoder-worker`.
pub fn run_worker_stdio() -> ! {
    let as_mb = std::env::var("MILLSCALE_WORKER_AS_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(WORKER_AS_MB)
        .clamp(32, 4096);
    let parent = millscale_sys::process::getppid();
    let _ = millscale_sys::process::set_parent_death_signal(millscale_sys::process::SIGKILL);
    if millscale_sys::process::getppid() != parent {
        std::process::exit(2);
    }
    let _ = millscale_sys::process::limit_address_space(as_mb << 20);
    let _ = millscale_sys::process::limit_cpu(WORKER_CPU_SOFT, WORKER_CPU_HARD);
    let _ = millscale_sys::process::forbid_file_writes();
    let _ = millscale_sys::process::limit_core_dumps();
    let _ = millscale_sys::process::limit_open_files(32);

    let stdin = io::stdin();
    let mut input = BufReader::new(stdin.lock());
    let mut out = io::stdout().lock();
    loop {
        let mut hdr = [0u8; REQ_HEADER];
        if input.read_exact(&mut hdr).is_err() {
            std::process::exit(0);
        }
        if le_u32(&hdr, 0) != REQ_MAGIC || le_u16(&hdr, 4) != PROTOCOL_VERSION {
            std::process::exit(3);
        }
        let kind = hdr[6];
        let quality = hdr[7];
        let id = le_u64(&hdr, 8);
        let tw = le_u32(&hdr, 16).clamp(1, 8192);
        let th = le_u32(&hdr, 20).clamp(1, 8192);
        let frame_pct = hdr[24];
        let expected_size = le_u64(&hdr, 28);
        let expected_mtime = le_u64(&hdr, 36) as i64;
        let expected_dev = le_u64(&hdr, 44);
        let expected_ino = le_u64(&hdr, 52);
        let path_len = le_u32(&hdr, 60) as usize;
        if path_len == 0 || path_len > MAX_PATH {
            std::process::exit(4);
        }
        let mut path = vec![0u8; path_len];
        if input.read_exact(&mut path).is_err() {
            std::process::exit(5);
        }
        if kind == 2 {
            let _ = write_response(&mut out, id, 2, &Ok(empty_outcome()), "pong");
            continue;
        }
        let fault = std::env::var("MILLSCALE_WORKER_FAULT").unwrap_or_default();
        let path_txt = String::from_utf8_lossy(&path);
        let path_match = fault
            .split_once("-if:")
            .map(|(_, needle)| path_txt.contains(needle))
            .unwrap_or(true);
        let fault_kind = fault
            .split_once("-if:")
            .map(|(k, _)| k)
            .unwrap_or(fault.as_str());
        let result = match (fault_kind, path_match) {
            ("hang", true) => loop {
                std::thread::sleep(Duration::from_secs(3600));
            },
            ("abort", true) => std::process::abort(),
            ("oom", true) => {
                let mut v: Vec<u8> = Vec::new();
                loop {
                    // Touch each page so the kernel actually charges it. The
                    // RLIMIT_AS bound turns this into a process abort.
                    let chunk = vec![0x5au8; 32 << 20];
                    v.extend_from_slice(&chunk);
                }
            }
            _ => {
                let req = Job {
                    path: PathBuf::from(std::ffi::OsStr::from_bytes(&path)),
                    expected_size,
                    expected_mtime,
                    expected_dev,
                    expected_ino,
                    tw,
                    th,
                    quality: if quality == 1 {
                        Quality::Preview
                    } else {
                        Quality::Thumb
                    },
                    frame_pct,
                };
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode_job(&req)))
                    .unwrap_or_else(|_| Err("contained decoder panic on malformed media".into()))
            }
        };
        let msg = match result {
            Ok(o) => {
                let _ = write_response(&mut out, id, 0, &Ok(o), "");
                continue;
            }
            Err(e) => e,
        };
        let _ = write_response(&mut out, id, 1, &Err(msg), "");
    }
}

fn empty_outcome() -> Outcome {
    Outcome {
        width: 1,
        height: 1,
        src_width: 0,
        src_height: 0,
        kind: 0,
        duration_ms: 0,
        codec: String::new(),
        decode_path: DecodePath::Cache,
        bytes_read: 0,
        decode_us: 0,
        px: vec![0],
    }
}

fn decode_job(job: &Job) -> Result<Outcome, String> {
    // O_NOFOLLOW closes the symlink-swap race: the worker opens the directory
    // entry it was asked for, not whatever a link might point at later. The GUI
    // never requests thumbnails for symlinks, so this only rejects a source that
    // changed underneath a queued request.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(0o400000) // O_NOFOLLOW
        .open(&job.path)
        .map_err(|e| format!("io: {e}"))?;
    let meta = file.metadata().map_err(|e| format!("io: {e}"))?;
    if !meta.is_file() {
        return Err("not a regular file".into());
    }
    // Decode through the stable descriptor rather than the pathname, so a
    // concurrent rename/replace cannot redirect the read after validation.
    let stable = PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()));
    // Source identity is validated again inside the worker. A path that was
    // replaced between the parent's stat and this open is refused rather than
    // published under the old cache identity.
    if meta.len() != job.expected_size {
        return Err("source changed size while queued".into());
    }
    if job.expected_ino != 0 && (meta.ino() != job.expected_ino || meta.dev() != job.expected_dev) {
        return Err("source identity changed while queued".into());
    }
    if let Ok(m) = meta.modified()
        && let Ok(d) = m.duration_since(std::time::UNIX_EPOCH)
    {
        let mtime = d.as_secs() as i64;
        if job.expected_mtime != 0 && (mtime - job.expected_mtime).abs() > 1 {
            return Err("source changed while queued".into());
        }
    }
    let t0 = Instant::now();
    if video::is_video(&stable).is_some() {
        let v = video::decode(&stable, job.tw, job.th, job.frame_pct.clamp(1, 99) as u32)?;
        let dur = if v.duration_ms > 0 {
            v.duration_ms
        } else {
            video::duration_hint(&stable).unwrap_or(0)
        };
        return Ok(Outcome {
            width: v.width,
            height: v.height,
            src_width: v.src_width,
            src_height: v.src_height,
            kind: 1,
            duration_ms: dur,
            codec: v.codec,
            decode_path: DecodePath::Full,
            bytes_read: meta.len(),
            decode_us: t0.elapsed().as_micros() as u64,
            px: v.px,
        });
    }
    let p = probe::probe_path(&stable).map_err(|e| format!("probe: {e}"))?;
    if !p.format.is_supported() {
        return Err("unsupported format".into());
    }
    if (p.width as u64) * (p.height as u64) > MAX_PIXELS {
        return Err("image too large".into());
    }
    let d = decode::decode(&stable, &p, job.tw, job.th, job.quality).map_err(|e| e.to_string())?;
    Ok(Outcome {
        width: d.w,
        height: d.h,
        src_width: p.width,
        src_height: p.height,
        kind: 0,
        duration_ms: 0,
        codec: String::new(),
        decode_path: d.path,
        bytes_read: d.src_bytes,
        decode_us: t0.elapsed().as_micros() as u64,
        px: d.px,
    })
}

fn write_response(
    out: &mut impl Write,
    id: u64,
    status: u8,
    result: &Result<Outcome, String>,
    pong: &str,
) -> io::Result<()> {
    let (kind, o, err) = match result {
        Ok(o) => (o.kind, Some(o), ""),
        Err(e) => (0, None, e.as_str()),
    };
    let err = if status == 2 { pong } else { err };
    let coding = o.map(|o| o.codec.as_str()).unwrap_or("");
    let codec = &coding[..coding.len().min(MAX_CODEC)];
    let err = &err[..err.len().min(MAX_ERROR)];
    let payload_len = o.map(|o| o.px.len() * 4).unwrap_or(0);
    if payload_len > MAX_PAYLOAD {
        return Err(io::Error::other("response payload too large"));
    }
    let mut hdr = [0u8; RESP_HEADER];
    hdr[0..4].copy_from_slice(&RESP_MAGIC.to_le_bytes());
    hdr[4..6].copy_from_slice(&PROTOCOL_VERSION.to_le_bytes());
    hdr[6] = status;
    hdr[7] = kind;
    hdr[8..16].copy_from_slice(&id.to_le_bytes());
    let (w, h, sw, sh, dur, dp, br, dus) = o
        .map(|o| {
            (
                o.width,
                o.height,
                o.src_width,
                o.src_height,
                o.duration_ms,
                match o.decode_path {
                    DecodePath::Cache => 0,
                    DecodePath::ExifThumb => 1,
                    DecodePath::JpegScaled => 2,
                    DecodePath::Full => 3,
                },
                o.bytes_read,
                o.decode_us,
            )
        })
        .unwrap_or((0, 0, 0, 0, 0, 0, 0, 0));
    hdr[16..20].copy_from_slice(&w.to_le_bytes());
    hdr[20..24].copy_from_slice(&h.to_le_bytes());
    hdr[24..28].copy_from_slice(&sw.to_le_bytes());
    hdr[28..32].copy_from_slice(&sh.to_le_bytes());
    hdr[32..36].copy_from_slice(&dur.to_le_bytes());
    hdr[36] = dp;
    hdr[37] = codec.len() as u8;
    hdr[38..40].copy_from_slice(&(err.len() as u16).to_le_bytes());
    hdr[40..44].copy_from_slice(&(payload_len as u32).to_le_bytes());
    hdr[44..52].copy_from_slice(&br.to_le_bytes());
    hdr[52..60].copy_from_slice(&dus.to_le_bytes());
    out.write_all(&hdr)?;
    out.write_all(codec.as_bytes())?;
    out.write_all(err.as_bytes())?;
    if let Some(o) = o {
        let mut buf = Vec::with_capacity(payload_len.min(1 << 20));
        for v in &o.px {
            buf.extend_from_slice(&v.to_le_bytes());
            if buf.len() >= 1 << 20 {
                out.write_all(&buf)?;
                buf.clear();
            }
        }
        out.write_all(&buf)?;
    }
    out.flush()
}

/// RSS of the application plus all decoder workers, from `/proc`. The GUI's own
/// telemetry reports only its address space; aggregate reporting must include the
/// children or containment would look cheaper than it is.
pub fn aggregate_rss_bytes() -> u64 {
    let mut pids = vec![std::process::id()];
    if let Ok(tasks) = std::fs::read_dir("/proc/self/task") {
        for t in tasks.flatten() {
            let p = t.path().join("children");
            if let Ok(s) = std::fs::read_to_string(p) {
                for tok in s.split_whitespace() {
                    if let Ok(pid) = tok.parse::<u32>() {
                        pids.push(pid);
                    }
                }
            }
        }
    }
    pids.sort_unstable();
    pids.dedup();
    let mut total = 0u64;
    for pid in pids {
        if let Ok(s) = std::fs::read_to_string(format!("/proc/{pid}/status")) {
            for line in s.lines() {
                if let Some(rest) = line.strip_prefix("VmRSS:")
                    && let Some(kb) = rest.split_whitespace().next()
                    && let Ok(kb) = kb.parse::<u64>()
                {
                    total = total.saturating_add(kb * 1024);
                }
            }
        }
    }
    total
}

/// Cache key must change when decoder behaviour changes, so stale decoder
/// output can never be served after an upgrade. The cache header version is the
/// single source of truth (bumped with the codec payload change).
pub fn cache_key(job: &Job) -> Key {
    Key::new(
        &job.path,
        job.expected_size,
        job.expected_mtime,
        job.tw,
        job.th,
        job.frame_pct,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_header_sizes_are_stable() {
        assert_eq!(REQ_HEADER, 64);
        assert_eq!(RESP_HEADER, 60);
    }

    #[test]
    fn aggregate_rss_includes_self() {
        assert!(aggregate_rss_bytes() > 0);
    }
}
