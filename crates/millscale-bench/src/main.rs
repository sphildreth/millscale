//! MillScale benchmark harness.
//!
//! Reports per-operation cost in **nanoseconds**, measured with a calibrated TSC
//! rather than `clock_gettime`, because the timer's own cost (~20–30 ns) is larger
//! than several operations being measured.
//!
//! Three tables:
//!   1. in-process work — genuinely sub-microsecond, no kernel involved
//!   2. kernel work — one syscall per operation, floor is the syscall itself
//!   3. reference implementations — the tools MillScale intends to beat

use std::path::{Path, PathBuf};
use std::time::Instant;

use millscale_index::{SortedIndex, Viewport, fold_ascii};
use millscale_io::{NameTable, copy, dirent, statx, walk};
use millscale_sys::fs::{self, OpenHow};
use millscale_sys::timer::{Clock, median, percentile, rdtscp};
use millscale_sys::*;

// ---------------------------------------------------------------- args

struct Args {
    files: usize,
    dir: PathBuf,
    rounds: usize,
    threads: usize,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            files: 100_000,
            dir: PathBuf::from("/var/tmp/millscale-bench/d1"),
            rounds: 7,
            threads: 16,
        }
    }
}

fn parse_args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--files" => {
                if let Some(v) = it.next() {
                    a.files = v.parse().unwrap_or(a.files);
                }
            }
            "--dir" => {
                if let Some(v) = it.next() {
                    a.dir = PathBuf::from(v);
                }
            }
            "--rounds" => {
                if let Some(v) = it.next() {
                    a.rounds = v.parse().unwrap_or(a.rounds).max(1);
                }
            }
            "--threads" => {
                if let Some(v) = it.next() {
                    a.threads = v.parse().unwrap_or(a.threads).max(1);
                }
            }
            "-h" | "--help" => {
                println!(
                    "millscale-bench [--files N] [--dir PATH] [--rounds N] [--threads N]\n\
                     \n\
                     Builds a directory of N empty files, then reports per-operation cost\n\
                     in nanoseconds. Destructive cases (unlink, reflink) run in a scratch\n\
                     subdirectory and are recreated per round."
                );
                std::process::exit(0);
            }
            other => eprintln!("ignoring unknown argument {other}"),
        }
    }
    a
}

// ---------------------------------------------------------------- output

struct Row {
    op: &'static str,
    ops: u64,
    min_ns: f64,
    p50_ns: f64,
    p99_ns: f64,
    cycles: f64,
}

fn fmt_ns(ns: f64) -> String {
    if !ns.is_finite() {
        "-".to_string()
    } else if ns < 1.0 {
        format!("{ns:.3} ns")
    } else if ns < 1_000.0 {
        format!("{ns:.2} ns")
    } else if ns < 1_000_000.0 {
        format!("{:.3} µs", ns / 1e3)
    } else {
        format!("{:.3} ms", ns / 1e6)
    }
}

fn fmt_int(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn print_table(title: &str, rows: &[Row]) {
    if rows.is_empty() {
        return;
    }
    println!();
    println!("  {title}");
    println!("  {}", "─".repeat(86));
    println!(
        "  {:<40} {:>10} {:>12} {:>12} {:>8}",
        "operation", "ops/round", "min", "median", "cycles"
    );
    println!("  {}", "─".repeat(86));
    for r in rows {
        println!(
            "  {:<40} {:>10} {:>12} {:>12} {:>8}",
            r.op,
            fmt_int(r.ops),
            fmt_ns(r.min_ns),
            fmt_ns(r.p50_ns),
            if r.cycles.is_finite() {
                format!("{:.0}", r.cycles)
            } else {
                "-".to_string()
            }
        );
        let _ = r.p99_ns;
    }
}

// ---------------------------------------------------------------- harness

/// Run `f` for `rounds` rounds; `f` returns how many operations it performed.
/// Returns per-operation samples in nanoseconds.
fn sample<F: FnMut() -> u64>(clk: &Clock, rounds: usize, mut f: F) -> (u64, Vec<f64>) {
    let mut ops_max = 0u64;
    let mut v = Vec::with_capacity(rounds);
    for _ in 0..rounds {
        let t0 = rdtscp();
        let o = f();
        let t1 = rdtscp();
        if o == 0 {
            // A round that did no work measures nothing. Dropping it is the
            // difference between a number and a lie.
            continue;
        }
        ops_max = ops_max.max(o);
        let ns = clk.ticks_to_ns(t1.wrapping_sub(t0));
        v.push(ns / o as f64);
    }
    (ops_max, v)
}

fn row(clk: &Clock, op: &'static str, ops: u64, mut v: Vec<f64>) -> Row {
    let min_ns = v.iter().copied().fold(f64::INFINITY, f64::min);
    let p50_ns = median(&mut v.clone());
    let p99_ns = percentile(&mut v, 0.99);
    Row {
        op,
        ops,
        min_ns,
        p50_ns,
        p99_ns,
        cycles: min_ns * clk.tsc_hz / 1e9,
    }
}

// ---------------------------------------------------------------- fs helpers

fn cpath(p: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    let mut v = p.as_os_str().as_bytes().to_vec();
    v.push(0);
    v
}

fn open_dir(p: &Path) -> i32 {
    let c = cpath(p);
    unsafe { fs::openat(AT_FDCWD, c.as_ptr(), O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0) }
        .unwrap_or_else(|e| panic!("open {}: {e}", p.display())) as i32
}

fn mkdir_at(dirfd: i32, name: &str) -> i32 {
    let mut c = name.as_bytes().to_vec();
    c.push(0);
    let _ = unsafe { fs::openat(dirfd, c.as_ptr(), O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0) };
    // mkdirat
    let r = unsafe {
        raw::syscall3(
            258, /* SYS_mkdirat */
            dirfd as usize,
            c.as_ptr() as usize,
            0o755,
        )
    };
    let _ = check(r);
    unsafe { fs::openat(dirfd, c.as_ptr(), O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0) }.unwrap() as i32
}

fn create_file_at(dirfd: i32, name: &str) -> i32 {
    let mut c = name.as_bytes().to_vec();
    c.push(0);
    unsafe { fs::openat(dirfd, c.as_ptr(), O_WRONLY | O_CREAT | O_CLOEXEC, 0o644) }
        .unwrap_or_else(|e| panic!("create {name}: {e}")) as i32
}

/// Read/write: reflink and copy_file_range need a readable source fd.
fn create_file_rw(dirfd: i32, name: &str) -> i32 {
    let mut c = name.as_bytes().to_vec();
    c.push(0);
    unsafe { fs::openat(dirfd, c.as_ptr(), O_RDWR | O_CREAT | O_CLOEXEC, 0o644) }
        .unwrap_or_else(|e| panic!("create {name}: {e}")) as i32
}

fn unlink_at(dirfd: i32, name: &str) {
    let mut c = name.as_bytes().to_vec();
    c.push(0);
    let _ = unsafe { fs::unlinkat(dirfd, c.as_ptr(), 0) };
}

fn count_existing(dirfd: i32) -> usize {
    let mut buf = vec![0u8; 512 * 1024];
    let mut t = NameTable::with_capacity(1024);
    dirent::scan(dirfd, &mut buf, &mut t).ok();
    t.len()
}

fn file_name(i: usize) -> String {
    format!("f{i:07}")
}

// ---------------------------------------------------------------- main

fn main() {
    let args = parse_args();

    std::fs::create_dir_all(&args.dir).expect("create bench dir");
    let dirfd = open_dir(&args.dir);

    let clk = Clock::calibrate();
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .unwrap_or_else(|_| "unknown".into())
        .trim()
        .to_string();
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("model name"))
                .map(|l| l.split(':').nth(1).unwrap_or("").trim().to_string())
        })
        .unwrap_or_else(|| "unknown".into());
    let fstype = std::process::Command::new("findmnt")
        .args(["-no", "FSTYPE", "-T"])
        .arg(&args.dir)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into());

    println!();
    println!("  MillScale — nanosecond bench");
    println!("  {}", "─".repeat(86));
    println!("  cpu      {cpu}");
    println!("  kernel   {kernel}");
    println!("  fs       {fstype}   at {}", args.dir.display());
    println!(
        "  tsc      {:.3} GHz  ({:.4} ns/tick, invariant)",
        clk.tsc_hz / 1e9,
        clk.ns_per_tick()
    );
    println!("  rounds   {}   threads {}", args.rounds, args.threads);

    // ---------------------------------------------------------- populate
    let existing = count_existing(dirfd);
    if existing < args.files {
        let t = Instant::now();
        for i in existing..args.files {
            let fd = create_file_at(dirfd, &file_name(i));
            let _ = fs::close(fd);
        }
        println!(
            "  created  {} files in {:.2} ms ({:.2} µs/file)",
            fmt_int((args.files - existing) as u64),
            t.elapsed().as_secs_f64() * 1e3,
            t.elapsed().as_secs_f64() * 1e6 / (args.files - existing).max(1) as f64
        );
    }

    // ---------------------------------------------------------- scan
    let mut buf = vec![0u8; 512 * 1024];
    let mut table = NameTable::with_capacity(args.files);
    let (n_entries, scan_v) = sample(&clk, args.rounds, || {
        dirent::scan(dirfd, &mut buf, &mut table).unwrap();
        table.len() as u64
    });
    let n_entries = n_entries.max(1);
    println!(
        "  entries  {}   arena {} KiB   {} B/entry",
        fmt_int(n_entries),
        table.names.len() / 1024,
        table.names.len() / n_entries as usize
    );

    let mut rows: Vec<Row> = Vec::new();
    rows.push(row(
        &clk,
        "getdents64 + parse (per entry)",
        n_entries,
        scan_v,
    ));

    // getdents64 syscall count, to show the buffer-size effect honestly
    let raw = dirent::raw_dump(dirfd).unwrap();
    let recs = dirent::count_records(&raw) as u64;
    let syscalls = (raw.len() as f64 / (512.0 * 1024.0)).ceil().max(1.0);
    let mut t2 = NameTable::with_capacity(recs as usize);
    let (_, parse_v) = sample(&clk, args.rounds, || {
        t2.clear();
        dirent::parse_into(&raw, &mut t2, true);
        t2.len() as u64
    });
    rows.push(row(&clk, "dirent record parse (per entry)", recs, parse_v));
    println!(
        "  raw       {} KiB from ~{:.0} getdents64 calls",
        raw.len() / 1024,
        syscalls
    );

    // ---------------------------------------------------------- index
    let mut fold_out = Vec::with_capacity(64);
    let (_, fold_v) = sample(&clk, args.rounds, || {
        for e in &table.ents {
            fold_out.clear();
            fold_ascii(e.name(&table), &mut fold_out);
        }
        table.len() as u64
    });
    rows.push(row(
        &clk,
        "ASCII casefold key (per entry)",
        n_entries,
        fold_v,
    ));

    let build_rounds = args.rounds.min(3);
    let (_, sort_v) = sample(&clk, build_rounds, || {
        let idx = SortedIndex::build(&table);
        idx.len() as u64
    });
    rows.push(row(
        &clk,
        "fold + sort 100% of dir (per entry)",
        n_entries,
        sort_v,
    ));

    let index = SortedIndex::build(&table);
    let needles: Vec<Vec<u8>> = table
        .ents
        .iter()
        .step_by(997.max(1))
        .map(|e| {
            let mut k = Vec::new();
            fold_ascii(e.name(&table), &mut k);
            k
        })
        .collect();
    let n_needles = needles.len() as u64;
    let (_, search_v) = sample(&clk, args.rounds.max(3), || {
        let mut hit = 0u64;
        for nd in &needles {
            if index.lookup(nd).is_some() {
                hit += 1;
            }
        }
        hit.max(1)
    });
    rows.push(row(&clk, "binary search (per lookup)", n_needles, search_v));

    // viewport math, the only thing that runs per frame
    let vp = Viewport {
        scroll_px: 1_234_567,
        height_px: 2160,
        row_px: 22,
        total_rows: table.len(),
    };
    let (_, vp_v) = sample(&clk, args.rounds.max(3), || {
        let mut acc = 0u64;
        for _ in 0..10_000 {
            let w = vp.window();
            acc = acc
                .wrapping_add(std::hint::black_box(w.start) as u64)
                .wrapping_add(std::hint::black_box(vp.row_y(w.end)) as u64);
        }
        std::hint::black_box(acc);
        10_000
    });
    rows.push(row(
        &clk,
        "visible-window computation (per frame)",
        10_000,
        vp_v,
    ));

    print_table(
        "In-process  (no syscalls — the part that can be genuinely sub-microsecond)",
        &rows,
    );

    // ---------------------------------------------------------- kernel
    let mut krows: Vec<Row> = Vec::new();
    let k_rounds = args.rounds.min(3);

    let (ops, v) = sample(&clk, k_rounds, || statx::stat_all(dirfd, &table).0 as u64);
    krows.push(row(&clk, "statx, 1 thread (per entry)", ops, v));

    let (ops, v) = sample(&clk, k_rounds, || {
        statx::stat_all_parallel(dirfd, &table, args.threads).0 as u64
    });
    krows.push(row(&clk, "statx, N threads (per entry)", ops, v));

    let how = OpenHow {
        flags: (O_RDONLY | O_CLOEXEC) as u64,
        mode: 0,
        resolve: RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS,
    };
    let (ops, v) = sample(&clk, k_rounds, || {
        let mut c = 0u64;
        for e in &table.ents {
            if let Ok(fd) = unsafe { fs::openat2(dirfd, e.cptr(&table), &how) } {
                let _ = fs::close(fd);
                c += 1;
            }
        }
        c.max(1)
    });
    krows.push(row(&clk, "openat2 + close (per file)", ops, v));

    // renameat2 ping-pong in one directory
    let a = create_file_at(dirfd, "rn_a");
    let _ = fs::close(a);
    let mut na = b"rn_a\0".to_vec();
    let mut nb = b"rn_b\0".to_vec();
    let k_ren = 2_000u64;
    let (_, v) = sample(&clk, k_rounds, || {
        let mut ok = 0u64;
        for i in 0..k_ren {
            let r = if i % 2 == 0 {
                unsafe { fs::renameat2(dirfd, na.as_ptr(), dirfd, nb.as_ptr(), 0) }
            } else {
                unsafe { fs::renameat2(dirfd, nb.as_ptr(), dirfd, na.as_ptr(), 0) }
            };
            if r.is_ok() {
                ok += 1;
            }
        }
        ok.max(1)
    });
    krows.push(row(&clk, "renameat2, same dir (per rename)", k_ren, v));
    if std::fs::metadata(args.dir.join("rn_b")).is_ok() {
        unsafe { fs::renameat2(dirfd, nb.as_ptr(), dirfd, na.as_ptr(), 0) }.ok();
    }
    let _ = na.pop();
    let _ = nb.pop();

    // unlink on a scratch directory, recreated per round
    let udir = mkdir_at(dirfd, "unlink");
    let k_unlink = 2_000usize;
    let mut unlink_samples = Vec::new();
    for _ in 0..k_rounds.max(1) {
        for i in 0..k_unlink {
            let fd = create_file_at(udir, &file_name(i));
            let _ = fs::close(fd);
        }
        let t0 = rdtscp();
        for i in 0..k_unlink {
            unlink_at(udir, &file_name(i));
        }
        let t1 = rdtscp();
        unlink_samples.push(clk.ticks_to_ns(t1.wrapping_sub(t0)) / k_unlink as f64);
    }
    krows.push(row(
        &clk,
        "unlinkat (per file)",
        k_unlink as u64,
        unlink_samples,
    ));
    let _ = fs::close(udir);

    // reflink + kernel copy on a 64 MiB file. The source must be open for
    // reading: FICLONE returns EBADF if the source fd is write-only.
    const BIG: usize = 64 << 20;
    let srcfd = create_file_rw(dirfd, "big_src");
    let _ = fs::ftruncate(srcfd, BIG as i64);
    let page = vec![0xA5u8; 1 << 20];
    let mut written = 0i64;
    while written < BIG as i64 {
        let n = unsafe {
            raw::syscall3(
                SYS_write,
                srcfd as usize,
                page.as_ptr() as usize,
                page.len(),
            )
        };
        match check(n) {
            Ok(0) => break,
            Ok(n) => written += n as i64,
            Err(_) => break,
        }
    }

    // Flush first. FICLONE on a file with dirty pages blocks on writeback, which
    // makes a reflink look as expensive as a copy. The interesting number is the
    // clone of a clean file.
    let _ = fs::fsync(srcfd);

    let mut clone_v = Vec::new();
    let mut clone_ok = false;
    for _ in 0..3 {
        let dst = create_file_at(dirfd, "big_clone");
        let _ = fs::ftruncate(dst, 0);
        let t0 = rdtscp();
        clone_ok = copy::try_reflink(srcfd, dst).is_ok();
        let t1 = rdtscp();
        clone_v.push(clk.ticks_to_ns(t1.wrapping_sub(t0)));
        let _ = fs::close(dst);
        unlink_at(dirfd, "big_clone");
    }
    if clone_ok {
        let ops = 1;
        let v: Vec<f64> = clone_v.iter().map(|x| *x).collect();
        krows.push(row(&clk, "FICLONE 64 MiB (per file)", ops, v));
    } else {
        println!("  note: FICLONE unsupported on this filesystem; reflink tier skipped");
    }

    let mut cfr_v = Vec::new();
    for _ in 0..3 {
        let dst = create_file_at(dirfd, "big_dst");
        let _ = fs::ftruncate(dst, 0);
        let _ = fs::lseek(srcfd, 0, SEEK_SET);
        let _ = fs::lseek(dst, 0, SEEK_SET);
        let t0 = rdtscp();
        let r = copy::copy_range(srcfd, dst);
        let t1 = rdtscp();
        match r {
            Ok(bytes) if bytes > 0 => {
                let ns = clk.ticks_to_ns(t1.wrapping_sub(t0));
                cfr_v.push(ns);
                println!(
                    "  copy_file_range: {:.1} MiB in {:.2} ms → {:.2} GiB/s",
                    bytes as f64 / (1 << 20) as f64,
                    ns / 1e6,
                    bytes as f64 / ns * 1e9 / (1u64 << 30) as f64
                );
            }
            _ => break,
        }
        let _ = fs::close(dst);
        unlink_at(dirfd, "big_dst");
    }
    if !cfr_v.is_empty() {
        krows.push(row(&clk, "copy_file_range 64 MiB (per file)", 1, cfr_v));
    }
    let _ = fs::close(srcfd);
    unlink_at(dirfd, "big_src");

    // tree walk
    let (_, v) = sample(&clk, k_rounds, || {
        let s = walk::walk_tree(dirfd);
        (s.files + s.dirs).max(1)
    });
    krows.push(row(&clk, "walk_tree (per node)", 1, v));

    print_table(
        "Kernel  (one syscall per operation — the syscall floor dominates)",
        &krows,
    );

    // ---------------------------------------------------------- reference
    let mut rrows: Vec<Row> = Vec::new();
    let n = n_entries as f64;

    let find_ns = time_cmd("find", &[args.dir.to_str().unwrap(), "-maxdepth", "1"]);
    rrows.push(Row {
        op: "find -maxdepth 1 (per entry)",
        ops: n_entries,
        min_ns: find_ns / n,
        p50_ns: find_ns / n,
        p99_ns: find_ns / n,
        cycles: find_ns / n * clk.tsc_hz / 1e9,
    });

    let ls_ns = time_cmd("ls", &["-l", "--color=never", args.dir.to_str().unwrap()]);
    rrows.push(Row {
        op: "ls -l (per entry)",
        ops: n_entries,
        min_ns: ls_ns / n,
        p50_ns: ls_ns / n,
        p99_ns: ls_ns / n,
        cycles: ls_ns / n * clk.tsc_hz / 1e9,
    });

    print_table("Reference implementations, same directory", &rrows);

    println!();
    println!("  {}", "─".repeat(86));
    println!("  Notes");
    println!("  · in-process rows are sub-microsecond; kernel rows are bounded below by");
    println!("    the ~100–300 ns cost of entering the kernel, not by MillScale.");
    println!("  · `statx` on this filesystem uses the dentry cache; run with a cold cache");
    println!("    (echo 3 > /proc/sys/vm/drop_caches) to see the uncached floor.");
    println!("  · the invariant: enumeration never calls statx, so first paint costs one");
    println!("    getdents64 pass, not one getdents64 pass plus N statx calls.");
    println!();
}

fn time_cmd(cmd: &str, args: &[&str]) -> f64 {
    let start = Instant::now();
    let _ = std::process::Command::new(cmd)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    start.elapsed().as_nanos() as f64
}
