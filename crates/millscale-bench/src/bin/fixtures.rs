//! Fixture generator for the MillScale PoC benchmarks.
//!
//! Creates four directory fixtures (1k, 10k, 100k, 1M entries) and a collection of
//! high-resolution JPEGs. Idempotent: re-running fills in what is missing.
//!
//! The photo fixture is built from a small set of *masters* which are copied to
//! the final names. Encoding 8000 distinct 10-megapixel JPEGs would take about an
//! hour of CPU and 16 GB of disk; the copies are byte-identical, so decode cost
//! and per-inode page-cache behaviour are the same, and on btrfs the copies are
//! reflinks and cost ~60 MB of real space. Masters are photographic (multi-octave
//! noise plus tonal gradients), not flat colour, so JPEG entropy is realistic.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn main() {
    let mut root = PathBuf::from("/var/tmp/millscale-fixtures");
    let mut dirs: Vec<usize> = vec![1_000, 10_000, 100_000, 1_000_000];
    let mut photos = 8_000usize;
    let mut masters = 24usize;
    let mut source_dir: Option<PathBuf> = None;
    let mut skip_big = false;

    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        match k.as_str() {
            "--root" => root = PathBuf::from(it.next().unwrap_or_default()),
            "--dirs" => {
                dirs = it
                    .next()
                    .unwrap_or_default()
                    .split(',')
                    .filter_map(|s| s.trim().parse().ok())
                    .collect()
            }
            "--photos" => photos = it.next().and_then(|v| v.parse().ok()).unwrap_or(photos),
            "--masters" => masters = it.next().and_then(|v| v.parse().ok()).unwrap_or(masters),
            "--source" => source_dir = it.next().map(PathBuf::from),
            "--skip-1m" => skip_big = true,
            "-h" | "--help" => {
                println!(
                    "millscale-fixtures [--root DIR] [--dirs 1000,10000,100000,1000000]\n\
                     \x20                  [--photos 8000] [--masters 24] [--source DIR] [--skip-1m]\n\
                     \n\
                     --source  use real JPEGs from this directory as photographic masters\n\
                     --skip-1m skip the one-million-entry fixture"
                );
                std::process::exit(0);
            }
            _ => {}
        }
    }
    if skip_big {
        dirs.retain(|n| *n <= 100_000);
    }

    println!("fixtures under {}", root.display());
    std::fs::create_dir_all(&root).expect("create fixture root");

    for n in &dirs {
        let dir = root.join(format!("d{n}"));
        make_entries(&dir, *n);
    }

    if photos > 0 {
        make_photos(&root.join("photos"), photos, masters, source_dir.as_deref());
    }

    println!("\ndone.");
}

// ---------------------------------------------------------------- dirs

fn make_entries(dir: &Path, n: usize) {
    std::fs::create_dir_all(dir).expect("mkdir fixture");
    let existing = count_entries(dir);
    if existing >= n {
        println!("  {:<28} {n:>9} entries  (already present)", short(dir));
        return;
    }
    let t0 = Instant::now();
    let mut made = 0usize;
    for i in existing..n {
        let p = dir.join(format!("f{i:07}.dat"));
        if File::create(&p).is_ok() {
            made += 1;
        }
        if made % 100_000 == 0 {
            print!("\r  {:<28} {:>9} / {n}", short(dir), existing + made);
            use std::io::Write;
            let _ = std::io::stdout().flush();
        }
    }
    // A few subdirectories so the tree walker has something to walk.
    let subs = 64.min(n / 100).max(1);
    for s in 0..subs {
        let sd = dir.join(format!("sub_{s:03}"));
        let _ = std::fs::create_dir_all(&sd);
        for f in 0..8 {
            let _ = File::create(sd.join(format!("f{f}.dat")));
        }
    }
    println!(
        "\r  {:<28} {n:>9} entries  (+{made} in {:.1}s, {:.1} µs/file)",
        short(dir),
        t0.elapsed().as_secs_f64(),
        t0.elapsed().as_secs_f64() * 1e6 / made.max(1) as f64
    );
}

fn count_entries(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .map(|r| r.flatten().count())
        .unwrap_or(0)
}

fn short(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

// ---------------------------------------------------------------- photos

fn make_photos(dir: &Path, n: usize, master_count: usize, source: Option<&Path>) {
    std::fs::create_dir_all(dir).expect("mkdir photos");
    let mdir = dir.join(".masters");
    std::fs::create_dir_all(&mdir).expect("mkdir masters");

    let mut masters: Vec<PathBuf> = Vec::new();

    // Real photographs, if the caller pointed us at some.
    if let Some(src) = source {
        if let Ok(rd) = std::fs::read_dir(src) {
            let mut v: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    matches!(
                        p.extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.to_ascii_lowercase())
                            .as_deref(),
                        Some("jpg") | Some("jpeg")
                    )
                })
                .collect();
            v.sort();
            v.truncate(master_count / 2);
            for (i, p) in v.into_iter().enumerate() {
                let dst = mdir.join(format!("real_{i:03}.jpg"));
                if !dst.exists() {
                    let _ = std::fs::copy(&p, &dst);
                }
                masters.push(dst);
            }
        }
    }

    // Synthetic masters at a spread of realistic camera resolutions.
    let t0 = Instant::now();
    let mut made = 0usize;
    for i in masters.len()..master_count {
        let dst = mdir.join(format!("syn_{i:03}.jpg"));
        if !dst.exists() {
            let (w, h) = match i % 6 {
                0 => (2000, 1500),
                1 => (2400, 1800),
                2 => (3000, 2000),
                3 => (3200, 2400),
                4 => (1800, 1200),
                _ => (2600, 1950),
            };
            if encode_master(&dst, w, h, i as u64).is_ok() {
                made += 1;
            }
        }
        masters.push(dst);
    }
    if made > 0 {
        println!(
            "  {:<28} {made:>9} masters encoded in {:.1}s",
            "photos/.masters",
            t0.elapsed().as_secs_f64()
        );
    }
    if masters.is_empty() {
        eprintln!("no masters available");
        return;
    }

    // Camera-style EXIF: a 160x120 embedded thumbnail plus an orientation tag,
    // on every fourth image. This is what makes the engine's fast path
    // measurable, and it lets orientation handling be checked by eye.
    let mut variants: Vec<PathBuf> = Vec::with_capacity(masters.len());
    for (i, m) in masters.iter().enumerate() {
        let v = mdir.join(format!("var_{i:03}.jpg"));
        if !v.exists() {
            let _ = make_exif_variant(m, &v, 1 + (i % 8) as u16);
        }
        variants.push(v);
    }

    let existing = count_entries(dir).saturating_sub(1);
    if existing >= n {
        println!("  {:<28} {n:>9} photos  (already present)", short(dir));
        return;
    }
    let t0 = Instant::now();
    for i in existing..n {
        let mi = i % masters.len();
        let src = if i % 4 == 0 && variants[mi].exists() {
            &variants[mi]
        } else {
            &masters[mi]
        };
        let dst = dir.join(format!("p{i:05}.jpg"));
        let _ = std::fs::copy(src, &dst);
        if (i - existing) % 500 == 0 {
            print!("\r  {:<28} {:>9} / {n}", short(dir), i);
            use std::io::Write;
            let _ = std::io::stdout().flush();
        }
    }
    let el = t0.elapsed().as_secs_f64();
    println!(
        "\r  {:<28} {n:>9} photos  (+{} in {:.1}s, {:.2} ms/file)",
        short(dir),
        n - existing,
        el,
        el * 1000.0 / (n - existing).max(1) as f64
    );
}

/// Photographic-ish content: tonal gradient + three octaves of value noise +
/// a soft highlight. Enough structure that JPEG encoding produces a realistic
/// bitstream and decode cost.
fn encode_master(path: &Path, w: u32, h: u32, seed: u64) -> std::io::Result<()> {
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 3];
    let mut st = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut rnd = || {
        st ^= st << 13;
        st ^= st >> 7;
        st ^= st << 17;
        st
    };

    let (r0, g0, b0) = (
        (rnd() % 200 + 30) as f32,
        (rnd() % 200 + 30) as f32,
        (rnd() % 200 + 30) as f32,
    );
    let horizon = (h as f32) * (0.35 + (rnd() % 40) as f32 / 100.0);

    let grid = 16usize;
    let mut lattice = vec![0f32; (grid + 1) * (grid + 1)];
    for v in lattice.iter_mut() {
        *v = (rnd() % 1000) as f32 / 1000.0;
    }

    for y in 0..h {
        let fy = y as f32 / h as f32;
        for x in 0..w {
            let fx = x as f32 / w as f32;
            // gradient
            let mut r = r0 * (1.0 - fx) + 20.0 * fx;
            let mut g = g0 * (1.0 - fy) + 30.0 * fy;
            let mut b = b0 * (1.0 - fy * 0.5) + 90.0 * fy;
            // sky/ground split
            if (y as f32) > horizon {
                r *= 0.55;
                g *= 0.65;
                b *= 0.45;
            }
            // value noise
            let gx = fx * grid as f32;
            let gy = fy * grid as f32;
            let ix = (gx as usize).min(grid - 1);
            let iy = (gy as usize).min(grid - 1);
            let tx = gx - ix as f32;
            let ty = gy - iy as f32;
            let i = iy * (grid + 1) + ix;
            let a = lattice[i];
            let bb = lattice[i + 1];
            let c = lattice[i + grid + 1];
            let d = lattice[i + grid + 2];
            let top = a + (bb - a) * tx;
            let bot = c + (d - c) * tx;
            let n = (top + (bot - top) * ty - 0.5) * 60.0;
            r += n;
            g += n * 0.9;
            b += n * 0.7;

            let o = ((y as usize) * (w as usize) + x as usize) * 3;
            buf[o] = r.clamp(0.0, 255.0) as u8;
            buf[o + 1] = g.clamp(0.0, 255.0) as u8;
            buf[o + 2] = b.clamp(0.0, 255.0) as u8;
        }
    }

    let f = File::create(path)?;
    let mut wtr = BufWriter::with_capacity(1 << 20, f);
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut wtr, 85);
    enc.encode(&buf, w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?;
    Ok(())
}

// ---------------------------------------------------------------- exif injection

/// Wrap `src` in a JPEG with an APP1 EXIF block containing orientation `orient`
/// and a 160x120 embedded thumbnail of the source.
fn make_exif_variant(src: &Path, dst: &Path, orient: u16) -> std::io::Result<()> {
    let img = image::ImageReader::open(src)
        .map_err(io_err)?
        .with_guessed_format()
        .map_err(io_err)?
        .decode()
        .map_err(io_err)?;
    let thumb = img.thumbnail(160, 120).to_rgb8();
    let mut tjpeg = Vec::new();
    {
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut tjpeg, 70);
        enc.encode(
            &thumb,
            thumb.width(),
            thumb.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(io_err)?;
    }

    // TIFF block: IFD0 (orientation) → IFD1 (thumbnail pointer) → thumbnail bytes.
    let ifd0_off: u32 = 8;
    let ifd1_off: u32 = ifd0_off + 2 + 12 + 4; // 26
    let jpeg_off: u32 = ifd1_off + 2 + 2 * 12 + 4; // 56
    let mut tiff = Vec::with_capacity(jpeg_off as usize + tjpeg.len());
    tiff.extend_from_slice(b"II");
    tiff.extend_from_slice(&42u16.to_le_bytes());
    tiff.extend_from_slice(&ifd0_off.to_le_bytes());

    // IFD0
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation
    tiff.extend_from_slice(&3u16.to_le_bytes()); // SHORT
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&orient.to_le_bytes());
    tiff.extend_from_slice(&[0, 0]);
    tiff.extend_from_slice(&ifd1_off.to_le_bytes());

    // IFD1
    tiff.extend_from_slice(&2u16.to_le_bytes());
    tiff.extend_from_slice(&0x0201u16.to_le_bytes()); // JPEGInterchangeFormat
    tiff.extend_from_slice(&4u16.to_le_bytes()); // LONG
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&jpeg_off.to_le_bytes());
    tiff.extend_from_slice(&0x0202u16.to_le_bytes()); // ...Length
    tiff.extend_from_slice(&4u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&(tjpeg.len() as u32).to_le_bytes());
    tiff.extend_from_slice(&0u32.to_le_bytes()); // no next IFD

    assert_eq!(tiff.len(), jpeg_off as usize);
    tiff.extend_from_slice(&tjpeg);

    let app1_len = (2 + 6 + tiff.len()) as u16;
    let mut out = Vec::with_capacity(tiff.len() + 64);
    out.extend_from_slice(&[0xFF, 0xD8]); // SOI
    out.extend_from_slice(&[0xFF, 0xE1]); // APP1
    out.extend_from_slice(&app1_len.to_be_bytes());
    out.extend_from_slice(b"Exif\0\0");
    out.extend_from_slice(&tiff);

    // Append the source's own scan data, skipping its SOI.
    let base = std::fs::read(src)?;
    if base.len() > 2 {
        out.extend_from_slice(&base[2..]);
    }
    std::fs::write(dst, &out)
}

fn io_err(e: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::Other, e.to_string())
}
