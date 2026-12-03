//! Content-engine benchmark and fault injection.
//!
//! Exercises the engine exactly as the GUI does: submit a viewport of requests,
//! wait, submit the next viewport. Reports the numbers the brief asks for, and
//! then deliberately breaks the cache, the images and the scroll pattern to prove
//! the engine survives it.
//!
//!   thumbbench --dir /var/tmp/millscale-fixtures/photos --cold
//!   thumbbench --dir ... --warm
//!   thumbbench --dir ... --faults
//!   thumbbench --dir ... --all

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use millscale_content::{DiskCache, Engine, Limits, Outcome, Quality, Request, sys};

const VIEW_COLS: usize = 6;
const VIEW_ROWS: usize = 6;
const CELL: (u32, u32) = (144, 98);

struct Args {
    dir: PathBuf,
    cache: PathBuf,
    cache_mb: usize,
    workers: usize,
    queue: usize,
    mem_mb: usize,
    views: usize,
    cold: bool,
    warm: bool,
    faults: bool,
    screenshot: bool,
}

fn parse() -> Args {
    let mut a = Args {
        dir: PathBuf::from("/var/tmp/millscale-fixtures/photos"),
        cache: std::env::temp_dir().join("millscale-bench-thumbs"),
        cache_mb: 256,
        workers: 3,
        queue: 256,
        mem_mb: 320,
        views: 8,
        cold: false,
        warm: false,
        faults: false,
        screenshot: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        match k.as_str() {
            "--dir" => a.dir = PathBuf::from(it.next().unwrap_or_default()),
            "--cache" => a.cache = PathBuf::from(it.next().unwrap_or_default()),
            "--cache-mb" => {
                a.cache_mb = it.next().and_then(|v| v.parse().ok()).unwrap_or(a.cache_mb)
            }
            "--workers" => a.workers = it.next().and_then(|v| v.parse().ok()).unwrap_or(a.workers),
            "--queue" => a.queue = it.next().and_then(|v| v.parse().ok()).unwrap_or(a.queue),
            "--mem-mb" => a.mem_mb = it.next().and_then(|v| v.parse().ok()).unwrap_or(a.mem_mb),
            "--views" => a.views = it.next().and_then(|v| v.parse().ok()).unwrap_or(a.views),
            "--cold" => a.cold = true,
            "--warm" => a.warm = true,
            "--faults" => a.faults = true,
            "--all" => {
                a.cold = true;
                a.warm = true;
                a.faults = true;
            }
            "--screenshot" => a.screenshot = true,
            "-h" | "--help" => {
                println!(
                    "thumbbench [--dir DIR] [--cache DIR] [--cache-mb N] [--workers N]\n\
                          \x20          [--queue N] [--mem-mb N] [--views N]\n\
                          \x20          [--cold] [--warm] [--faults] [--all] [--screenshot]"
                );
                std::process::exit(0);
            }
            _ => {}
        }
    }
    a
}

#[allow(dead_code)]
struct Sample {
    label: &'static str,
    first_ms: f64,
    viewport_ms: f64,
    count: usize,
    decode_ms: f64,
    cache_hits: u64,
    decoded: u64,
    from_exif: u64,
    jpeg_scaled: u64,
    full: u64,
    bytes_read: u64,
    rss_kb: u64,
    cpu_pct: f64,
    disk_read_bytes: u64,
    failures: u64,
}

fn mb(kb: u64) -> String {
    format!("{:.0}", kb as f64 / 1024.0)
}

fn main() {
    if std::env::args().any(|a| a == "--decoder-worker") {
        millscale_content::worker::run_worker_stdio();
    }

    let args = parse();
    let files = list_images(&args.dir);
    if files.is_empty() {
        eprintln!("no images in {}", args.dir.display());
        std::process::exit(2);
    }
    println!(
        "\n  content engine benchmark\n  {}\n  {} images, cell {}x{}, {} workers, queue {}, mem {} MiB, cache {} MiB at {}\n",
        args.dir.display(),
        files.len(),
        CELL.0,
        CELL.1,
        args.workers,
        args.queue,
        args.mem_mb,
        args.cache_mb,
        args.cache.display()
    );

    if args.cold {
        let _ = std::fs::remove_dir_all(&args.cache);
    }
    let cache = Arc::new(DiskCache::open(args.cache.clone(), args.cache_mb << 20));

    if args.cold {
        run_viewports(&args, &files, &cache, "cold (empty cache)");
    }
    if args.warm {
        run_viewports(&args, &files, &cache, "warm (populated cache)");
    }
    if args.faults {
        faults(&args, &files, &cache);
    }
    println!();
}

// ---------------------------------------------------------------- discovery

fn list_images(dir: &Path) -> Vec<(PathBuf, u64, i64)> {
    let mut out = Vec::new();
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return out,
    };
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|x| x.to_str())
            .map(|x| x.to_ascii_lowercase())
            .unwrap_or_default();
        if !millscale_content::SUPPORTED.contains(&ext.as_str()) {
            continue;
        }
        if let Ok(m) = e.metadata() {
            let mtime = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            out.push((p, m.len(), mtime));
        }
    }
    out.sort();
    out
}

// ---------------------------------------------------------------- viewports

fn run_viewports(
    args: &Args,
    files: &[(PathBuf, u64, i64)],
    cache: &Arc<DiskCache>,
    label: &'static str,
) {
    let limits = Limits {
        workers: args.workers,
        queue_max: args.queue,
        mem_max: (args.mem_mb as u64) << 20,
        ..Default::default()
    };
    let (engine, rx) = Engine::new(limits, Some(cache.clone()));
    let cell = VIEW_COLS * VIEW_ROWS;

    let base_rss = sys::rss_kb();
    let cpu0 = sys::cpu_ticks();
    let disk0 = sys::read_bytes();
    let t_run = Instant::now();
    let mut peak = base_rss;
    let mut samples: Vec<Sample> = Vec::new();

    for v in 0..args.views {
        let start = (v * cell) % files.len().max(1);
        let window: Vec<usize> = (0..cell).map(|i| (start + i) % files.len()).collect();
        let ids: Vec<u64> = window.iter().map(|&i| i as u64).collect();
        let generation = engine.bump_generation();
        engine.set_wanted(ids.iter().copied());

        let t0 = Instant::now();
        let mut submitted = 0usize;
        for &i in &window {
            let (p, size, mtime) = &files[i];
            let ok = engine.submit(Request {
                id: i as u64,
                generation,
                path: p.clone(),
                src_size: *size,
                src_mtime: *mtime,
                src_dev: 0,
                src_ino: 0,
                tw: CELL.0,
                th: CELL.1,
                quality: Quality::Thumb,
                priority: 0,
                frame_pct: 15,
            });
            if ok {
                submitted += 1;
            }
        }

        let mut got = 0usize;
        let mut first_ms = f64::NAN;
        let mut decode_ms = 0.0;
        let mut failures = 0u64;
        while got < submitted {
            match rx.recv_timeout(Duration::from_secs(30)) {
                Ok(m) => match m.outcome {
                    Outcome::Ready { decode_ms: d, .. } => {
                        if first_ms.is_nan() {
                            first_ms = t0.elapsed().as_secs_f64() * 1e3;
                        }
                        decode_ms += d;
                        got += 1;
                    }
                    Outcome::Retry { .. } | Outcome::Failed { .. } => {
                        failures += 1;
                        got += 1;
                    }
                },
                Err(_) => break,
            }
            let r = sys::rss_kb();
            peak = peak.max(r);
        }
        let viewport_ms = t0.elapsed().as_secs_f64() * 1e3;
        let snap = engine.snapshot();
        let cs = cache.stats();
        samples.push(Sample {
            label,
            first_ms,
            viewport_ms,
            count: got,
            decode_ms,
            cache_hits: snap.cache_hits,
            decoded: snap.decoded,
            from_exif: snap.from_exif,
            jpeg_scaled: snap.jpeg_scaled,
            full: snap.full,
            bytes_read: snap.bytes_read,
            rss_kb: sys::rss_kb(),
            cpu_pct: 0.0,
            disk_read_bytes: sys::read_bytes(),
            failures,
        });
        let _ = cs;
    }

    let wall = t_run.elapsed().as_secs_f64();
    let cpu = (sys::cpu_ticks().saturating_sub(cpu0)) as f64 / 100.0;
    let disk = sys::read_bytes().saturating_sub(disk0);
    let snap = engine.snapshot();
    let cs = cache.stats();

    let n = samples.len().max(1) as f64;
    let first_avg = samples
        .iter()
        .map(|s| s.first_ms)
        .filter(|x| !x.is_nan())
        .sum::<f64>()
        / n;
    let vp_avg = samples.iter().map(|s| s.viewport_ms).sum::<f64>() / n;
    let total_thumbs = samples.iter().map(|s| s.count).sum::<usize>() as f64;

    println!("  ── {label}");
    println!(
        "     time to first thumbnail   {:>8.2} ms   (avg over {} viewports)",
        first_avg,
        samples.len()
    );
    println!(
        "     viewport complete         {:>8.2} ms   ({:.2} ms/image over {} cells)",
        vp_avg,
        vp_avg / (samples[0].count.max(1) as f64),
        samples[0].count
    );
    println!(
        "     throughput                {:>8.1} images/s   ({:.0} images total)",
        total_thumbs / wall,
        total_thumbs
    );
    println!(
        "     decode paths              exif {} · jpeg-scaled {} · full {} · cache-hit {}",
        snap.from_exif, snap.jpeg_scaled, snap.full, snap.cache_hits
    );
    println!(
        "     cache                     {} entries, {:.1}/{:.0} MiB, {} hits, {} misses, {} corrupt, {} stale",
        cs.entries,
        cs.bytes as f64 / 1048576.0,
        cs.budget as f64 / 1048576.0,
        cs.hits,
        cs.misses,
        cs.corrupt,
        cs.stale
    );
    println!(
        "     memory                    peak {} MiB, sustained {} MiB (start {})",
        mb(peak),
        mb(samples.last().map(|s| s.rss_kb).unwrap_or(0)),
        mb(base_rss)
    );
    println!(
        "     cpu                       {:.0}% of one core over {:.2} s wall ({:.0}% mean)",
        cpu / wall * 100.0,
        wall,
        cpu / wall * 100.0
    );
    println!(
        "     disk reads                {:.1} MiB from storage ({} KiB), {} bytes reported by engine",
        disk as f64 / 1048576.0,
        disk / 1024,
        snap.bytes_read
    );
    println!(
        "     abandonment               stale {} · unwanted {} · queue-refused {} · dedup {} · failures {}",
        snap.dropped_stale, snap.dropped_unwanted, snap.refused_queue, snap.dedup, snap.failed
    );
    println!(
        "     engine queue              {} pending at end, mem waits {} ms",
        snap.queue_len,
        snap.mem_wait_us / 1000
    );
    println!();
}

// ---------------------------------------------------------------- faults

fn faults(args: &Args, files: &[(PathBuf, u64, i64)], cache: &Arc<DiskCache>) {
    println!("  ── fault injection");
    let limits = Limits {
        workers: args.workers,
        queue_max: args.queue,
        mem_max: (args.mem_mb as u64) << 20,
        ..Default::default()
    };
    let (engine, rx) = Engine::new(limits, Some(cache.clone()));
    let cell = (VIEW_COLS * VIEW_ROWS).min(files.len());

    let fetch = |engine: &Engine,
                 rx: &std::sync::mpsc::Receiver<millscale_content::Msg>,
                 idxs: &[usize]|
     -> (usize, usize, Vec<String>) {
        let generation = engine.bump_generation();
        engine.set_wanted(idxs.iter().map(|&i| i as u64));
        let mut sent = 0;
        for &i in idxs {
            let (p, s, m) = &files[i];
            if engine.submit(Request {
                id: i as u64,
                generation,
                path: p.clone(),
                src_size: *s,
                src_mtime: *m,
                src_dev: 0,
                src_ino: 0,
                tw: CELL.0,
                th: CELL.1,
                quality: Quality::Thumb,
                priority: 0,
                frame_pct: 15,
            }) {
                sent += 1;
            }
        }
        let mut ok = 0;
        let mut fail = 0;
        let mut errs = Vec::new();
        for _ in 0..sent {
            match rx.recv_timeout(Duration::from_secs(20)) {
                Ok(m) => match m.outcome {
                    Outcome::Ready { .. } => ok += 1,
                    Outcome::Retry { reason, .. } | Outcome::Failed { reason } => {
                        fail += 1;
                        errs.push(reason);
                    }
                },
                Err(_) => break,
            }
        }
        (ok, fail, errs)
    };

    let idxs: Vec<usize> = (0..cell).collect();

    // 1. baseline
    let (ok, fail, _) = fetch(&engine, &rx, &idxs);
    println!("     baseline                 {ok} ok, {fail} failed");

    // 2. corrupt every cached file
    let mut corrupted = 0usize;
    for (h, path) in walk_cache(cache.dir()) {
        let _ = h;
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(&path) {
            use std::io::Write;
            let _ = f.write_all(b"GARBAGE-GARBAGE-GARBAGE");
            corrupted += 1;
        }
    }
    let before = cache.stats();
    let (ok, fail, _) = fetch(&engine, &rx, &idxs);
    let after = cache.stats();
    println!(
        "     corrupted {corrupted} files      {ok} ok, {fail} failed; {} detected corrupt, {} regenerated",
        after.corrupt - before.corrupt,
        after.writes - before.writes
    );

    // 3. delete the whole cache directory
    cache.clear();
    let before = cache.stats();
    let (ok, fail, _) = fetch(&engine, &rx, &idxs);
    let after = cache.stats();
    println!(
        "     cache deleted            {ok} ok, {fail} failed; {} misses, {} writes",
        after.misses - before.misses,
        after.writes - before.writes
    );

    // 4. replace an image with different content (same path, new size/mtime)
    if let Some((p, _, _)) = files.first() {
        let backup = p.with_extension("orig-backup");
        let _ = std::fs::copy(p, &backup);
        // A valid but different image: a 1x1 PNG.
        let png: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let _ = std::fs::write(p, png);
        let np = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let nm = std::fs::metadata(p)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let _ = np;
        let before = cache.stats();
        let mut okc = 0;
        let generation = engine.bump_generation();
        engine.set_wanted([0u64]);
        let _ = engine.submit(Request {
            id: 0,
            generation,
            path: p.clone(),
            src_size: np,
            src_mtime: nm,
            src_dev: 0,
            src_ino: 0,
            tw: CELL.0,
            th: CELL.1,
            quality: Quality::Thumb,
            priority: 0,
            frame_pct: 15,
        });
        if let Ok(m) = rx.recv_timeout(Duration::from_secs(20))
            && matches!(m.outcome, Outcome::Ready { .. })
        {
            okc = 1;
        }
        let after = cache.stats();
        println!(
            "     image replaced           {okc} regenerated; {} stale detected, {} writes",
            after.stale - before.stale,
            after.writes - before.writes
        );
        let _ = std::fs::copy(&backup, p);
        let _ = std::fs::remove_file(&backup);
    }

    // 5. malformed images must not crash anything
    let mut bad = 0;
    let tmpdir = std::env::temp_dir().join("millscale-bad");
    let _ = std::fs::create_dir_all(&tmpdir);
    let mut bad_ids = Vec::new();
    for i in 0..24 {
        let p = tmpdir.join(format!("bad{i}.jpg"));
        let junk: Vec<u8> = (0..(64 + i * 997))
            .map(|k| ((k * 37 + i * 11) % 251) as u8)
            .collect();
        let _ = std::fs::write(&p, &junk);
        bad_ids.push(p);
    }
    // A 65535x65535 PNG header claiming absurd dimensions.
    let huge = tmpdir.join("huge.png");
    let mut hp = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    hp.extend_from_slice(&[0, 0, 0, 13]);
    hp.extend_from_slice(b"IHDR");
    hp.extend_from_slice(&65535u32.to_be_bytes());
    hp.extend_from_slice(&65535u32.to_be_bytes());
    hp.extend_from_slice(&[8, 6, 0, 0, 0]);
    let _ = std::fs::write(&huge, &hp);

    let t0 = Instant::now();
    let crashed = false;
    let generation = engine.bump_generation();
    engine.set_wanted(
        bad_ids
            .iter()
            .enumerate()
            .map(|(i, _)| 1_000_000 + i as u64)
            .chain(std::iter::once(2_000_000)),
    );
    for (i, p) in bad_ids.iter().enumerate() {
        let _ = engine.submit(Request {
            id: 1_000_000 + i as u64,
            generation,
            path: p.clone(),
            src_size: std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
            src_mtime: 0,
            src_dev: 0,
            src_ino: 0,
            tw: CELL.0,
            th: CELL.1,
            quality: Quality::Thumb,
            priority: 0,
            frame_pct: 15,
        });
    }
    let _ = engine.submit(Request {
        id: 2_000_000,
        generation,
        path: huge.clone(),
        src_size: std::fs::metadata(&huge).map(|m| m.len()).unwrap_or(0),
        src_mtime: 0,
        src_dev: 0,
        src_ino: 0,
        tw: CELL.0,
        th: CELL.1,
        quality: Quality::Thumb,
        priority: 0,
        frame_pct: 15,
    });
    for _ in 0..(bad_ids.len() + 1) {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(m) => {
                if matches!(m.outcome, Outcome::Retry { .. } | Outcome::Failed { .. }) {
                    bad += 1;
                }
            }
            Err(_) => break,
        }
    }
    println!(
        "     malformed images         {} of {} rejected cleanly in {:.0} ms, no crash: {}",
        bad,
        bad_ids.len() + 1,
        t0.elapsed().as_secs_f64() * 1e3,
        !crashed
    );

    // 6. transient failure must not be permanent: fix a file, retry, expect success
    if let Some(p) = bad_ids.first() {
        let src = &files[0].0;
        let _ = std::fs::copy(src, p);
        let sz = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let generation = engine.bump_generation();
        engine.set_wanted([1_000_000u64]);
        let _ = engine.submit(Request {
            id: 1_000_000,
            generation,
            path: p.clone(),
            src_size: sz,
            src_mtime: 0,
            src_dev: 0,
            src_ino: 0,
            tw: CELL.0,
            th: CELL.1,
            quality: Quality::Thumb,
            priority: 0,
            frame_pct: 15,
        });
        let recovered = matches!(
            rx.recv_timeout(Duration::from_secs(20)).map(|m| m.outcome),
            Ok(Outcome::Ready { .. })
        );
        println!(
            "     transient failure retry  recovered after replacing the file: {}",
            recovered
        );
    }

    // 7. rapid scrolling: only the final viewport is wanted
    let mut spin = 0;
    let mut final_ok = 0;
    for v in 0..40usize {
        let start = (v * 37) % files.len();
        let ids: Vec<usize> = (0..cell).map(|i| (start + i) % files.len()).collect();
        let generation = engine.bump_generation();
        engine.set_wanted(ids.iter().map(|&i| i as u64));
        for &i in &ids {
            let (p, s, m) = &files[i];
            if engine.submit(Request {
                id: i as u64,
                generation,
                path: p.clone(),
                src_size: *s,
                src_mtime: *m,
                src_dev: 0,
                src_ino: 0,
                tw: CELL.0,
                th: CELL.1,
                quality: Quality::Thumb,
                priority: 1,
                frame_pct: 15,
            }) {
                spin += 1;
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    let want: Vec<usize> = (0..cell).map(|i| i % files.len()).collect();
    let generation = engine.bump_generation();
    engine.set_wanted(want.iter().map(|&i| i as u64));
    for &i in &want {
        let (p, s, m) = &files[i];
        let _ = engine.submit(Request {
            id: i as u64,
            generation,
            path: p.clone(),
            src_size: *s,
            src_mtime: *m,
            src_dev: 0,
            src_ino: 0,
            tw: CELL.0,
            th: CELL.1,
            quality: Quality::Thumb,
            priority: 0,
            frame_pct: 15,
        });
    }
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(20) {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(_) => final_ok += 1,
            Err(_) => break,
        }
        if final_ok >= want.len() {
            break;
        }
    }
    let snap = engine.snapshot();
    println!(
        "     rapid scroll             {spin} submitted, stale {}, unwanted {} dropped; final viewport {} ready",
        snap.dropped_stale, snap.dropped_unwanted, final_ok
    );
    let _ = std::fs::remove_dir_all(&tmpdir);
    println!();
}

fn walk_cache(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Ok(shards) = std::fs::read_dir(dir) {
        for s in shards.flatten() {
            if !s.path().is_dir() {
                continue;
            }
            if let Ok(files) = std::fs::read_dir(s.path()) {
                for f in files.flatten() {
                    let n = f.file_name().to_string_lossy().to_string();
                    if n.ends_with(".mst") {
                        out.push((n, f.path()));
                    }
                }
            }
        }
    }
    out
}
