//! Bounded, path-safe archive extraction.
//!
//! The GUI owns progress, cancellation UI and undo; this crate owns the file
//! format parsing and the safety rules so they can be tested and fuzzed without
//! a window.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::{self, File, FileTimes, OpenOptions, Permissions};
use std::io::{Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

/// Extraction budgets. Defaults are the shipped limits; fuzz/tests can lower
/// them without touching the call sites.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_entries: u64,
    pub max_total: u64,
    pub max_entry: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_entries: 100_000,
            max_total: 64 << 30,
            max_entry: 8 << 30,
        }
    }
}

/// A progress callback receives `(done, total, current)`; `total == 0` means the
/// format does not know the entry count up front (TAR).
pub type Progress<'a> = dyn FnMut(u64, u64, &str) + 'a;

/// Normalise one archive entry to a relative path, rejecting absolute paths,
/// parent traversal and empty names. `.` components are dropped.
pub fn safe_relative_path(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn cancelled(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Relaxed)
}

/// Apply the ordinary mode bits and mtime an archive entry carries. setuid and
/// setgid are stripped in every case; non-file links have no portable mode and
/// are left alone by the caller.
fn apply_metadata(path: &Path, mode: Option<u32>, mtime: Option<i64>) -> Result<(), String> {
    if let Some(mode) = mode {
        fs::set_permissions(path, Permissions::from_mode(mode & 0o777))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    if let Some(mtime) = mtime {
        let when = SystemTime::UNIX_EPOCH + Duration::from_secs(mtime.max(0) as u64);
        let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        file.set_times(FileTimes::new().set_modified(when))
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// Resolve a symbolic-link target lexically against the entry's parent and
/// require the result to stay inside `dest`. Absolute targets are refused even
/// when they happen to point inside the tree: the archive cannot be trusted to
/// know the extraction root.
fn safe_symlink_target(dest: &Path, entry: &Path, target: &Path) -> Option<PathBuf> {
    if target.is_absolute() {
        return None;
    }
    let parent = entry.parent().unwrap_or(Path::new(""));
    let mut rel = PathBuf::new();
    for part in parent.components().chain(target.components()) {
        match part {
            Component::Normal(name) => rel.push(name),
            Component::CurDir => {}
            Component::ParentDir => {
                if !rel.pop() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    if rel.as_os_str().is_empty() {
        None
    } else {
        Some(dest.join(rel))
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 } as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn zip_mtime(dt: zip::DateTime) -> Option<i64> {
    let days = days_from_civil(dt.year() as i64, dt.month() as u32, dt.day() as u32);
    Some(days * 86_400 + dt.hour() as i64 * 3_600 + dt.minute() as i64 * 60 + dt.second() as i64)
}

/// Extract `archive` into an existing empty `dest` directory. The caller owns
/// temporary-directory creation and the final atomic rename.
pub fn extract(
    archive: &Path,
    dest: &Path,
    cancel: &AtomicBool,
    limits: Limits,
    progress: &mut Progress<'_>,
) -> Result<(u64, usize), String> {
    let name = archive_extension(archive);
    if name.ends_with(".zip") {
        extract_zip(archive, dest, cancel, limits, progress)
    } else if is_plain_bz2(&name) {
        extract_bz2(archive, dest, cancel, limits, progress)
    } else {
        let reader = open_tar_stream(archive)?;
        extract_tar(reader, dest, cancel, limits, progress)
    }
}

/// Open the decompressed TAR stream for a supported TAR-family archive.
///
/// Accepts `.tar`, `.tar.gz`/`.tgz`, `.tar.zst`/`.tzst` and
/// `.tar.bz2`/`.tbz2`/`.tbz`. ZIP and plain `.bz2` files are not TAR streams;
/// callers handle those separately. The returned reader deliberately does not
/// bound its output: extraction and listing must keep applying their own
/// entry, byte and cancellation limits.
pub fn open_tar_stream(archive: &Path) -> Result<Box<dyn Read>, String> {
    let name = archive_extension(archive);
    let file = File::open(archive).map_err(|e| e.to_string())?;
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        Ok(Box::new(flate2::read::GzDecoder::new(file)))
    } else if name.ends_with(".tar.zst") || name.ends_with(".tzst") {
        let dec =
            ruzstd::decoding::StreamingDecoder::new(file).map_err(|e| format!("tar.zst: {e}"))?;
        Ok(Box::new(dec))
    } else if is_tar_bz2(&name) {
        Ok(Box::new(bzip2::read::MultiBzDecoder::new(file)))
    } else if name.ends_with(".tar") {
        Ok(Box::new(file))
    } else {
        Err(format!("unsupported archive type: {}", archive.display()))
    }
}

/// Read one entry's bytes, bounded by `max_bytes`. Returns `(bytes, truncated)`.
///
/// The returned prefix is safe to display but must not be decoded as an image
/// when `truncated` is true. The archive is reopened for each call so a changed
/// file can be detected by the caller's identity check.
pub fn read_entry(archive: &Path, index: u64, max_bytes: u64) -> Result<(Vec<u8>, bool), String> {
    // A TAR has no random access: reaching entry N means streaming entries
    // 0..N. Bound that skipped decompression so one hostile archive cannot make
    // an interactive preview read forever.
    const MAX_SCAN_BYTES: u64 = 256 << 20;
    let ext = archive_extension(archive);
    if ext.ends_with(".zip") {
        let file = File::open(archive).map_err(|e| e.to_string())?;
        let mut z = zip::ZipArchive::new(file).map_err(|e| format!("zip: {e}"))?;
        let mut entry = z
            .by_index(index as usize)
            .map_err(|e| format!("zip: {e}"))?;
        if entry.is_dir() {
            return Err("archive entry is a directory".into());
        }
        if entry.is_symlink() {
            return Err("archive entry is a symlink".into());
        }
        let mut out = Vec::new();
        let n = std::io::copy(
            &mut (&mut entry).take(max_bytes.saturating_add(1)),
            &mut out,
        )
        .map_err(|e| e.to_string())?;
        let truncated = n > max_bytes;
        if truncated {
            out.truncate(max_bytes as usize);
        }
        Ok((out, truncated))
    } else {
        let mut found = None;
        with_tar_reader(archive, |reader| {
            let mut archive = tar::Archive::new(reader);
            let entries = archive.entries().map_err(|e| format!("tar: {e}"))?;
            let mut scanned = 0u64;
            for (i, entry) in entries.enumerate() {
                let mut entry = entry.map_err(|e| format!("tar: {e}"))?;
                if i as u64 != index {
                    let remaining = MAX_SCAN_BYTES.saturating_sub(scanned).saturating_add(1);
                    let n = std::io::copy(&mut (&mut entry).take(remaining), &mut std::io::sink())
                        .map_err(|e| format!("tar: {e}"))?;
                    scanned += n;
                    if scanned > MAX_SCAN_BYTES {
                        return Err(
                            "archive entry is too far into the file to preview safely".into()
                        );
                    }
                    continue;
                }
                let kind = entry.header().entry_type();
                if kind.is_dir() {
                    return Err("archive entry is a directory".into());
                }
                if !kind.is_file() {
                    return Err("archive entry is not a regular file".into());
                }
                let mut out = Vec::new();
                let n = std::io::copy(
                    &mut (&mut entry).take(max_bytes.saturating_add(1)),
                    &mut out,
                )
                .map_err(|e| e.to_string())?;
                let truncated = n > max_bytes;
                if truncated {
                    out.truncate(max_bytes as usize);
                }
                found = Some((out, truncated));
                return Ok(());
            }
            Err("archive entry index is out of range".into())
        })?;
        found.ok_or_else(|| "archive entry index is out of range".into())
    }
}

/// Extract only the selected entry indices into an existing empty `dest`.
/// The caller owns temporary-directory creation and the final atomic rename.
/// Unselected entries are streamed and skipped without buffering their bodies.
pub fn extract_selected(
    archive: &Path,
    dest: &Path,
    indices: &[u64],
    cancel: &AtomicBool,
    limits: Limits,
    progress: &mut Progress<'_>,
) -> Result<(u64, usize, Vec<PathBuf>), String> {
    if indices.is_empty() {
        return Err("no archive entries were selected".into());
    }
    let wanted: HashSet<u64> = indices.iter().copied().collect();
    let ext = archive_extension(archive);
    if ext.ends_with(".zip") {
        extract_selected_zip(archive, dest, &wanted, cancel, limits, progress)
    } else {
        with_tar_reader(archive, |reader| {
            extract_selected_tar(reader, dest, &wanted, cancel, limits, progress)
        })
    }
}

fn archive_extension(archive: &Path) -> String {
    archive
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn is_tar_bz2(name: &str) -> bool {
    name.ends_with(".tar.bz2") || name.ends_with(".tbz2") || name.ends_with(".tbz")
}

fn is_plain_bz2(name: &str) -> bool {
    name.ends_with(".bz2") && !is_tar_bz2(name)
}

fn with_tar_reader<T>(
    archive: &Path,
    f: impl FnOnce(Box<dyn Read>) -> Result<T, String>,
) -> Result<T, String> {
    f(open_tar_stream(archive)?)
}

fn extract_selected_zip(
    archive: &Path,
    dest: &Path,
    wanted: &HashSet<u64>,
    cancel: &AtomicBool,
    limits: Limits,
    progress: &mut Progress<'_>,
) -> Result<(u64, usize, Vec<PathBuf>), String> {
    let file = File::open(archive).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let entries = z.len();
    if entries as u64 > limits.max_entries {
        return Err("archive has too many entries".into());
    }
    let mut total = 0u64;
    let mut done = 0u64;
    let mut skipped = 0usize;
    let mut created = Vec::new();
    let total_wanted = wanted.len() as u64;
    for i in 0..entries {
        if cancelled(cancel) {
            return Err("cancelled".into());
        }
        let mut entry = z.by_index(i).map_err(|e| e.to_string())?;
        if !wanted.contains(&(i as u64)) {
            continue;
        }
        done += 1;
        let Some(rel) = entry.enclosed_name() else {
            return Err("archive entry escapes destination".into());
        };
        let Some(rel) = safe_relative_path(&rel) else {
            return Err("archive entry escapes destination".into());
        };
        let out = dest.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            created.push(rel.clone());
            progress(done, total_wanted, &rel.display().to_string());
            continue;
        }
        if entry.is_symlink() {
            skipped += 1;
            progress(
                done,
                total_wanted,
                &format!("skipped symlink {}", rel.display()),
            );
            continue;
        }
        if entry.size() > limits.max_entry || total + entry.size() > limits.max_total {
            return Err("archive exceeds extraction limits".into());
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out)
            .map_err(|e| e.to_string())?;
        let remaining =
            (limits.max_entry.min(limits.max_total.saturating_sub(total))).saturating_add(1);
        let n =
            std::io::copy(&mut (&mut entry).take(remaining), &mut f).map_err(|e| e.to_string())?;
        if n > limits.max_entry || total + n > limits.max_total {
            return Err("archive exceeds extraction limits".into());
        }
        total += n;
        created.push(rel.clone());
        progress(done, total_wanted, &rel.display().to_string());
    }
    if done as usize != wanted.len() {
        return Err("selected archive entries are no longer present".into());
    }
    Ok((total, skipped, created))
}

fn extract_selected_tar<R: Read>(
    reader: R,
    dest: &Path,
    wanted: &HashSet<u64>,
    cancel: &AtomicBool,
    limits: Limits,
    progress: &mut Progress<'_>,
) -> Result<(u64, usize, Vec<PathBuf>), String> {
    let mut archive = tar::Archive::new(reader);
    let mut total = 0u64;
    let mut done = 0u64;
    let mut skipped = 0usize;
    let mut created = Vec::new();
    let total_wanted = wanted.len() as u64;
    let mut count = 0u64;
    let entries = archive.entries().map_err(|e| e.to_string())?;
    for entry in entries {
        if cancelled(cancel) {
            return Err("cancelled".into());
        }
        count += 1;
        if count > limits.max_entries {
            return Err("archive has too many entries".into());
        }
        let mut entry = entry.map_err(|e| e.to_string())?;
        if !wanted.contains(&(count - 1)) {
            std::io::copy(&mut entry, &mut std::io::sink()).map_err(|e| e.to_string())?;
            continue;
        }
        done += 1;
        let rel = entry.path().map_err(|e| e.to_string())?;
        let Some(rel) = safe_relative_path(&rel) else {
            return Err("archive entry escapes destination".into());
        };
        let out = dest.join(&rel);
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            created.push(rel.clone());
            progress(done, total_wanted, &rel.display().to_string());
            continue;
        }
        if !kind.is_file() {
            skipped += 1;
            progress(done, total_wanted, &format!("skipped {}", rel.display()));
            continue;
        }
        let size = entry.header().size().unwrap_or(0);
        if size > limits.max_entry || total + size > limits.max_total {
            return Err("archive exceeds extraction limits".into());
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out)
            .map_err(|e| e.to_string())?;
        let n = std::io::copy(&mut (&mut entry).take(size.saturating_add(1)), &mut f)
            .map_err(|e| e.to_string())?;
        if n != size {
            return Err(format!(
                "archive entry {} size does not match its header",
                rel.display()
            ));
        }
        total += n;
        created.push(rel.clone());
        progress(done, total_wanted, &rel.display().to_string());
    }
    if done as usize != wanted.len() {
        return Err("selected archive entries are no longer present".into());
    }
    Ok((total, skipped, created))
}

/// Derive the decompressed output name for a plain `.bz2` file, preserving the
/// original filename bytes. The result is validated before use.
fn bz2_output_name(archive: &Path) -> Option<OsString> {
    let name = archive.file_name()?.as_bytes();
    let suffix = b".bz2";
    if name.len() <= suffix.len() {
        return None;
    }
    let (stem, ext) = name.split_at(name.len() - suffix.len());
    if !ext.eq_ignore_ascii_case(suffix) {
        return None;
    }
    Some(OsString::from_vec(stem.to_vec()))
}

/// Decompress one plain `.bz2` payload into the already-staged destination.
///
/// Unlike a TAR entry, the payload has no header-provided name or size, so the
/// output name comes from the selected file and the byte count is bounded while
/// the stream is read. Cancellation is checked between bounded reads.
fn extract_bz2(
    archive: &Path,
    dest: &Path,
    cancel: &AtomicBool,
    limits: Limits,
    progress: &mut Progress<'_>,
) -> Result<(u64, usize), String> {
    if cancelled(cancel) {
        return Err("cancelled".into());
    }
    let name = bz2_output_name(archive)
        .ok_or_else(|| format!("cannot derive an output name for {}", archive.display()))?;
    let rel = safe_relative_path(Path::new(&name))
        .ok_or_else(|| "compressed file name is not a safe output path".to_string())?;
    let out = dest.join(&rel);
    let file = File::open(archive).map_err(|e| e.to_string())?;
    let mut decoder = bzip2::read::MultiBzDecoder::new(file);
    let mut writer = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&out)
        .map_err(|e| e.to_string())?;
    let limit = limits.max_entry.min(limits.max_total);
    let mut buf = [0u8; 64 << 10];
    let mut total = 0u64;
    let mut next_report = 0u64;
    loop {
        if cancelled(cancel) {
            return Err("cancelled".into());
        }
        let n = decoder.read(&mut buf).map_err(|e| format!("bzip2: {e}"))?;
        if n == 0 {
            break;
        }
        total = total
            .checked_add(n as u64)
            .ok_or_else(|| "archive exceeds extraction limits".to_string())?;
        if total > limit {
            return Err("archive exceeds extraction limits".into());
        }
        writer.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        if total >= next_report {
            progress(total, 0, &rel.display().to_string());
            next_report = total.saturating_add(1 << 20);
        }
    }
    Ok((total, 0))
}

fn extract_zip(
    archive: &Path,
    dest: &Path,
    cancel: &AtomicBool,
    limits: Limits,
    progress: &mut Progress<'_>,
) -> Result<(u64, usize), String> {
    let file = File::open(archive).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let entries = z.len();
    let mut total = 0u64;
    let mut skipped = 0usize;
    let mut dirs: Vec<(PathBuf, Option<u32>, Option<i64>)> = Vec::new();
    for i in 0..entries {
        if cancelled(cancel) {
            return Err("cancelled".into());
        }
        let mut entry = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = entry.enclosed_name() else {
            return Err("archive entry escapes destination".into());
        };
        let Some(rel) = safe_relative_path(&rel) else {
            return Err("archive entry escapes destination".into());
        };
        let out = dest.join(&rel);
        let mode = entry.unix_mode().map(|m| m & 0o777);
        let mtime = entry.last_modified().and_then(zip_mtime);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            dirs.push((out, mode, mtime));
            continue;
        }
        if entry.is_symlink() {
            // ZIP stores a symlink's target as the entry body.
            if entry.size() > limits.max_entry {
                return Err("archive exceeds extraction limits".into());
            }
            let mut target = Vec::new();
            (&mut entry)
                .take(limits.max_entry.saturating_add(1))
                .read_to_end(&mut target)
                .map_err(|e| e.to_string())?;
            if target.len() as u64 > limits.max_entry {
                return Err("archive exceeds extraction limits".into());
            }
            let target_path = PathBuf::from(OsString::from_vec(target));
            let Some(_resolved) = safe_symlink_target(dest, &rel, &target_path) else {
                skipped += 1;
                progress(
                    i as u64,
                    entries as u64,
                    &format!("skipped escaping symlink {}", rel.display()),
                );
                continue;
            };
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::os::unix::fs::symlink(&target_path, &out).map_err(|e| e.to_string())?;
            progress(
                i as u64,
                entries as u64,
                &format!("linked {}", rel.display()),
            );
            continue;
        }
        if entry.size() > limits.max_entry || total + entry.size() > limits.max_total {
            return Err("archive exceeds extraction limits".into());
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out)
            .map_err(|e| e.to_string())?;
        let remaining =
            (limits.max_entry.min(limits.max_total.saturating_sub(total))).saturating_add(1);
        let n =
            std::io::copy(&mut (&mut entry).take(remaining), &mut f).map_err(|e| e.to_string())?;
        if n > limits.max_entry || total + n > limits.max_total {
            return Err("archive exceeds extraction limits".into());
        }
        apply_metadata(&out, mode, mtime)?;
        total += n;
        progress(i as u64, entries as u64, &rel.display().to_string());
    }
    for (dir, mode, mtime) in dirs.into_iter().rev() {
        apply_metadata(&dir, mode, mtime)?;
    }
    Ok((total, skipped))
}

fn extract_tar<R: Read>(
    reader: R,
    dest: &Path,
    cancel: &AtomicBool,
    limits: Limits,
    progress: &mut Progress<'_>,
) -> Result<(u64, usize), String> {
    let mut archive = tar::Archive::new(reader);
    let mut total = 0u64;
    let mut skipped = 0usize;
    let mut count = 0u64;
    let mut dirs: Vec<(PathBuf, Option<u32>, Option<i64>)> = Vec::new();
    let entries = archive.entries().map_err(|e| e.to_string())?;
    for entry in entries {
        if cancelled(cancel) {
            return Err("cancelled".into());
        }
        count += 1;
        if count > limits.max_entries {
            return Err("archive has too many entries".into());
        }
        let mut entry = entry.map_err(|e| e.to_string())?;
        let rel = entry.path().map_err(|e| e.to_string())?;
        let Some(rel) = safe_relative_path(&rel) else {
            return Err("archive entry escapes destination".into());
        };
        let out = dest.join(&rel);
        let kind = entry.header().entry_type();
        let mode = entry.header().mode().ok().map(|m| m & 0o777);
        let mtime = entry.header().mtime().ok().map(|m| m as i64);
        if kind.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            dirs.push((out, mode, mtime));
            continue;
        }
        if kind.is_symlink() {
            let target = entry.link_name().ok().flatten();
            let Some(target) = target else {
                skipped += 1;
                continue;
            };
            if safe_symlink_target(dest, &rel, &target).is_none() {
                skipped += 1;
                progress(
                    count,
                    0,
                    &format!("skipped escaping symlink {}", rel.display()),
                );
                continue;
            }
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::os::unix::fs::symlink(&target, &out).map_err(|e| e.to_string())?;
            progress(count, 0, &format!("linked {}", rel.display()));
            continue;
        }
        if kind.is_hard_link() {
            let target = entry.link_name().ok().flatten();
            let Some(target) = target.and_then(|t| safe_relative_path(&t)) else {
                skipped += 1;
                progress(count, 0, &format!("skipped hardlink {}", rel.display()));
                continue;
            };
            let existing = dest.join(target);
            if !existing.is_file() {
                skipped += 1;
                progress(count, 0, &format!("skipped hardlink {}", rel.display()));
                continue;
            }
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::hard_link(&existing, &out).map_err(|e| e.to_string())?;
            progress(count, 0, &format!("linked {}", rel.display()));
            continue;
        }
        if !kind.is_file() {
            skipped += 1;
            progress(
                count,
                0,
                &format!("skipped non-file entry {}", rel.display()),
            );
            continue;
        }
        let size = entry.header().size().unwrap_or(0);
        if size > limits.max_entry || total + size > limits.max_total {
            return Err("archive exceeds extraction limits".into());
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&out)
            .map_err(|e| e.to_string())?;
        let n = std::io::copy(&mut (&mut entry).take(size.saturating_add(1)), &mut f)
            .map_err(|e| e.to_string())?;
        if n != size {
            return Err(format!(
                "archive entry {} size does not match its header",
                rel.display()
            ));
        }
        apply_metadata(&out, mode, mtime)?;
        total += n;
        progress(count, 0, &rel.display().to_string());
    }
    for (dir, mode, mtime) in dirs.into_iter().rev() {
        apply_metadata(&dir, mode, mtime)?;
    }
    Ok((total, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_normalised_or_rejected() {
        assert_eq!(
            safe_relative_path(Path::new("a/./b")),
            Some(PathBuf::from("a/b"))
        );
        assert_eq!(safe_relative_path(Path::new("/etc/passwd")), None);
        assert_eq!(safe_relative_path(Path::new("../x")), None);
        assert_eq!(safe_relative_path(Path::new("a/../../x")), None);
        assert_eq!(safe_relative_path(Path::new("")), None);
    }

    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ms-archive-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        use std::io::Write;
        let f = File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, bytes) in entries {
            z.start_file(*name, opts).unwrap();
            z.write_all(bytes).unwrap();
        }
        z.finish().unwrap();
    }

    fn write_tar_gz(path: &Path, entries: &[(&str, &[u8])]) {
        let f = File::create(path).unwrap();
        let enc = flate2::write::GzEncoder::new(f, flate2::Compression::default());
        let mut b = tar::Builder::new(enc);
        for (name, bytes) in entries {
            let mut h = tar::Header::new_gnu();
            h.set_size(bytes.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            b.append_data(&mut h, *name, *bytes).unwrap();
        }
        b.into_inner().unwrap().finish().unwrap();
    }

    fn write_tar_bz2(path: &Path, entries: &[(&str, &[u8])]) {
        let f = File::create(path).unwrap();
        let enc = bzip2::write::BzEncoder::new(f, bzip2::Compression::default());
        let mut b = tar::Builder::new(enc);
        for (name, bytes) in entries {
            let mut h = tar::Header::new_gnu();
            h.set_size(bytes.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            b.append_data(&mut h, *name, *bytes).unwrap();
        }
        b.into_inner().unwrap().finish().unwrap();
    }

    fn write_bz2(path: &Path, bytes: &[u8]) {
        use std::io::Write;
        let f = File::create(path).unwrap();
        let mut enc = bzip2::write::BzEncoder::new(f, bzip2::Compression::default());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap();
    }

    #[test]
    fn tar_bz2_extracts_reads_and_selects_like_other_tar_archives() {
        let root = temp("tar-bz2");
        let archive = root.join("bundle.tar.bz2");
        write_tar_bz2(&archive, &[("dir/a.txt", b"hello"), ("b.txt", b"world")]);
        let out = root.join("out");
        fs::create_dir_all(&out).unwrap();
        let cancel = AtomicBool::new(false);
        let mut progress = |_: u64, _: u64, _: &str| {};
        let (bytes, skipped) =
            extract(&archive, &out, &cancel, Limits::default(), &mut progress).unwrap();
        assert_eq!(bytes, 10);
        assert_eq!(skipped, 0);
        assert_eq!(fs::read(out.join("dir/a.txt")).unwrap(), b"hello");
        assert_eq!(fs::read(out.join("b.txt")).unwrap(), b"world");

        assert_eq!(
            read_entry(&archive, 0, 1024).unwrap(),
            (b"hello".to_vec(), false)
        );
        let selected = root.join("selected");
        fs::create_dir_all(&selected).unwrap();
        let (_, _, created) = extract_selected(
            &archive,
            &selected,
            &[1],
            &cancel,
            Limits::default(),
            &mut progress,
        )
        .unwrap();
        assert_eq!(created, vec![PathBuf::from("b.txt")]);
        assert_eq!(fs::read(selected.join("b.txt")).unwrap(), b"world");
        assert!(!selected.join("dir/a.txt").exists());

        // Common tar.bz2 aliases share the same parser.
        let alias = root.join("bundle.tbz2");
        write_tar_bz2(&alias, &[("alias.txt", b"alias")]);
        let alias_out = root.join("alias-out");
        fs::create_dir_all(&alias_out).unwrap();
        extract(
            &alias,
            &alias_out,
            &cancel,
            Limits::default(),
            &mut progress,
        )
        .unwrap();
        assert_eq!(fs::read(alias_out.join("alias.txt")).unwrap(), b"alias");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plain_bz2_decompresses_to_its_stripped_name() {
        let root = temp("plain-bz2");
        let archive = root.join("notes.txt.bz2");
        write_bz2(&archive, b"decompressed");
        let out = root.join("out");
        fs::create_dir_all(&out).unwrap();
        let cancel = AtomicBool::new(false);
        let mut progress = |_: u64, _: u64, _: &str| {};
        let (bytes, skipped) =
            extract(&archive, &out, &cancel, Limits::default(), &mut progress).unwrap();
        assert_eq!(bytes, b"decompressed".len() as u64);
        assert_eq!(skipped, 0);
        assert_eq!(fs::read(out.join("notes.txt")).unwrap(), b"decompressed");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plain_bz2_preserves_a_non_utf8_output_name() {
        let root = temp("plain-bz2-nonutf8");
        let archive_name = OsString::from_vec(b"na\xffme.txt.bz2".to_vec());
        let archive = root.join(&archive_name);
        write_bz2(&archive, b"payload");
        let out = root.join("out");
        fs::create_dir_all(&out).unwrap();
        let cancel = AtomicBool::new(false);
        let mut progress = |_: u64, _: u64, _: &str| {};
        extract(&archive, &out, &cancel, Limits::default(), &mut progress).unwrap();
        let expected = OsString::from_vec(b"na\xffme.txt".to_vec());
        assert_eq!(fs::read(out.join(expected)).unwrap(), b"payload");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn plain_bz2_is_bounded_cancellable_and_rejects_an_unsafe_name() {
        let root = temp("plain-bz2-limits");
        let archive = root.join("data.bz2");
        write_bz2(&archive, b"0123456789");
        let out = root.join("out");
        fs::create_dir_all(&out).unwrap();
        let cancel = AtomicBool::new(false);
        let mut progress = |_: u64, _: u64, _: &str| {};
        let limits = Limits {
            max_entries: 10,
            max_total: 4,
            max_entry: 4,
        };
        let err = extract(&archive, &out, &cancel, limits, &mut progress).unwrap_err();
        assert!(err.contains("limits"), "unexpected error: {err}");

        let cancel_out = root.join("cancel-out");
        fs::create_dir_all(&cancel_out).unwrap();
        let cancelled = AtomicBool::new(true);
        let err = extract(
            &archive,
            &cancel_out,
            &cancelled,
            Limits::default(),
            &mut progress,
        )
        .unwrap_err();
        assert_eq!(err, "cancelled");
        assert_eq!(fs::read_dir(&cancel_out).unwrap().count(), 0);

        let unsafe_archive = root.join("..bz2");
        write_bz2(&unsafe_archive, b"escape");
        let safe_out = root.join("safe-out");
        fs::create_dir_all(&safe_out).unwrap();
        let err = extract(
            &unsafe_archive,
            &safe_out,
            &cancel,
            Limits::default(),
            &mut progress,
        )
        .unwrap_err();
        assert!(err.contains("not a safe output path"), "unexpected: {err}");
        assert_eq!(fs::read_dir(&safe_out).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn read_entry_is_bounded_and_reports_truncation() {
        let root = temp("read-entry");
        let zip = root.join("a.zip");
        write_zip(&zip, &[("one.txt", b"one"), ("two.txt", b"0123456789")]);
        assert_eq!(read_entry(&zip, 0, 1024).unwrap(), (b"one".to_vec(), false));
        let (bytes, truncated) = read_entry(&zip, 1, 4).unwrap();
        assert_eq!(bytes, b"0123");
        assert!(truncated);
        assert!(read_entry(&zip, 1, 1024).is_ok());
        assert!(read_entry(&zip, 9, 1024).is_err());

        let tar = root.join("a.tar.gz");
        write_tar_gz(&tar, &[("one.txt", b"one"), ("two.txt", b"0123456789")]);
        assert_eq!(read_entry(&tar, 0, 1024).unwrap(), (b"one".to_vec(), false));
        assert_eq!(read_entry(&tar, 1, 4).unwrap(), (b"0123".to_vec(), true));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn extract_selected_writes_only_the_requested_entries() {
        let root = temp("selected");
        let zip = root.join("a.zip");
        write_zip(
            &zip,
            &[
                ("keep/one.txt", b"one"),
                ("skip/two.txt", b"two"),
                ("keep/three.txt", b"three"),
            ],
        );
        let out = root.join("out");
        fs::create_dir_all(&out).unwrap();
        let cancel = AtomicBool::new(false);
        let mut progress = |_: u64, _: u64, _: &str| {};
        let (bytes, skipped, created) = extract_selected(
            &zip,
            &out,
            &[0, 2],
            &cancel,
            Limits::default(),
            &mut progress,
        )
        .unwrap();
        assert_eq!(bytes, 8);
        assert_eq!(skipped, 0);
        assert_eq!(created.len(), 2);
        assert_eq!(fs::read(out.join("keep/one.txt")).unwrap(), b"one");
        assert_eq!(fs::read(out.join("keep/three.txt")).unwrap(), b"three");
        assert!(!out.join("skip/two.txt").exists());

        let tar = root.join("a.tar.gz");
        write_tar_gz(&tar, &[("one.txt", b"one"), ("two.txt", b"two")]);
        let out2 = root.join("out2");
        fs::create_dir_all(&out2).unwrap();
        let _ =
            extract_selected(&tar, &out2, &[1], &cancel, Limits::default(), &mut progress).unwrap();
        assert!(!out2.join("one.txt").exists());
        assert_eq!(fs::read(out2.join("two.txt")).unwrap(), b"two");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn extract_selected_refuses_an_empty_selection() {
        let root = temp("selected-empty");
        let zip = root.join("a.zip");
        write_zip(&zip, &[("one.txt", b"one")]);
        let out = root.join("out");
        fs::create_dir_all(&out).unwrap();
        let cancel = AtomicBool::new(false);
        let mut progress = |_: u64, _: u64, _: &str| {};
        assert!(
            extract_selected(&zip, &out, &[], &cancel, Limits::default(), &mut progress).is_err()
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn limits_are_exposed_and_conservative() {
        let l = Limits::default();
        assert!(l.max_entry < l.max_total);
        assert!(l.max_entries > 0);
    }
}
