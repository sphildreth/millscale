//! Repeatable extraction benchmark over many files.
//! `media-bench [--pct N] [--w W] [--h H] [--csv PATH] <file>...`
use millscale_media::{metrics, thumbnail, ThumbParams};
use std::path::Path;

fn main() {
    let mut pct = 15u32;
    let mut w = 160u32;
    let mut h = 90u32;
    let mut csv: Option<String> = None;
    let mut cold = false;
    let mut files: Vec<String> = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--pct" => pct = it.next().and_then(|v| v.parse().ok()).unwrap_or(pct),
            "--w" => w = it.next().and_then(|v| v.parse().ok()).unwrap_or(w),
            "--h" => h = it.next().and_then(|v| v.parse().ok()).unwrap_or(h),
            "--csv" => csv = it.next(),
            "--cold" => cold = true,
            _ => files.push(a),
        }
    }
    let mut rows = Vec::new();
    let mut total = Vec::new();
    let mut ok = 0;
    let mut fail = 0;
    let cpu0 = metrics::cpu_ticks();
    let t_all = std::time::Instant::now();
    let mut peak_rss = 0;
    for f in &files {
        if cold {
            millscale_media::metrics::evict_file(Path::new(f));
        }
        let r = thumbnail(
            Path::new(f),
            ThumbParams {
                width: w,
                height: h,
                position_pct: pct,
            },
        );
        peak_rss = peak_rss.max(metrics::rss_kb());
        match r {
            Ok(t) => {
                ok += 1;
                total.push(t.path.total_ms);
                rows.push(format!(
                    "{:?},{:?},{},{},{},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{}",
                    f,
                    t.codec,
                    t.src_width,
                    t.src_height,
                    t.pts_ms,
                    t.path.open_ms,
                    t.path.seek_ms,
                    t.path.decode_ms,
                    t.path.convert_ms,
                    t.path.total_ms,
                    t.path.read_bytes as f64 / 1024.0,
                    t.path.frames_decoded
                ));
            }
            Err(e) => {
                fail += 1;
                rows.push(format!("{:?},ERROR,{},{},{},{e}", f, "", "", ""));
            }
        }
    }
    let wall = t_all.elapsed().as_secs_f64();
    let cpu = (metrics::cpu_ticks().saturating_sub(cpu0)) as f64 / 100.0;
    if let Some(p) = &csv {
        let mut s = String::from(
            "file,codec,src_w,src_h,pts_ms,open,seek,decode,convert,total,read_kib,frames\n",
        );
        s.push_str(&rows.join("\n"));
        s.push('\n');
        let _ = std::fs::write(p, s);
    }
    let mut v = total.clone();
    println!("\n  files {}   ok {}   fail {}", files.len(), ok, fail);
    if !v.is_empty() {
        println!(
            "  total ms   p50 {:.1}   p95 {:.1}   p99 {:.1}   max {:.1}",
            metrics::percentile(&mut v, 0.50),
            metrics::percentile(&mut v, 0.95),
            metrics::percentile(&mut v, 0.99),
            v.last().copied().unwrap_or(f64::NAN)
        );
    }
    println!(
        "  wall {:.2} s   cpu {:.1} %   peak rss {} MiB   [{w}x{h} @ {pct}%]",
        wall,
        cpu / wall * 100.0,
        peak_rss / 1024
    );
}
