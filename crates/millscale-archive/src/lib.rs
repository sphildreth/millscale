//! Bounded, path-safe archive extraction.
//!
//! The GUI owns progress, cancellation UI and undo; this crate owns the file
//! format parsing and the safety rules so they can be tested and fuzzed without
//! a window.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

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

/// Extract `archive` into an existing empty `dest` directory. The caller owns
/// temporary-directory creation and the final atomic rename.
pub fn extract(
    archive: &Path,
    dest: &Path,
    cancel: &AtomicBool,
    limits: Limits,
    progress: &mut Progress<'_>,
) -> Result<(u64, usize), String> {
    let ext = archive
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext.ends_with(".zip") {
        extract_zip(archive, dest, cancel, limits, progress)
    } else if ext.ends_with(".tar.gz") || ext.ends_with(".tgz") {
        let f = File::open(archive).map_err(|e| e.to_string())?;
        extract_tar(
            flate2::read::GzDecoder::new(f),
            dest,
            cancel,
            limits,
            progress,
        )
    } else if ext.ends_with(".tar.zst") || ext.ends_with(".tzst") {
        let f = File::open(archive).map_err(|e| e.to_string())?;
        let dec =
            ruzstd::decoding::StreamingDecoder::new(f).map_err(|e| format!("tar.zst: {e}"))?;
        extract_tar(dec, dest, cancel, limits, progress)
    } else if ext.ends_with(".tar") {
        let f = File::open(archive).map_err(|e| e.to_string())?;
        extract_tar(f, dest, cancel, limits, progress)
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

fn with_tar_reader<T>(
    archive: &Path,
    f: impl FnOnce(Box<dyn Read + '_>) -> Result<T, String>,
) -> Result<T, String> {
    let name = archive_extension(archive);
    let file = File::open(archive).map_err(|e| e.to_string())?;
    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        f(Box::new(flate2::read::GzDecoder::new(file)))
    } else if name.ends_with(".tar.zst") || name.ends_with(".tzst") {
        let dec =
            ruzstd::decoding::StreamingDecoder::new(file).map_err(|e| format!("tar.zst: {e}"))?;
        f(Box::new(dec))
    } else if name.ends_with(".tar") {
        f(Box::new(file))
    } else {
        Err(format!("unsupported archive type: {}", archive.display()))
    }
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
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if entry.is_symlink() {
            skipped += 1;
            progress(
                i as u64,
                entries as u64,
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
        progress(i as u64, entries as u64, &rel.display().to_string());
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
        if kind.is_dir() {
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if !kind.is_file() {
            skipped += 1;
            progress(
                count,
                0,
                &format!(
                    "skipped {} entry {}",
                    if kind.is_symlink() {
                        "symlink"
                    } else if kind.is_hard_link() {
                        "hardlink"
                    } else {
                        "non-file"
                    },
                    rel.display()
                ),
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
        total += n;
        progress(count, 0, &rel.display().to_string());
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
