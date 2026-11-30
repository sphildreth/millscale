//! Bounded, path-safe archive extraction.
//!
//! The GUI owns progress, cancellation UI and undo; this crate owns the file
//! format parsing and the safety rules so they can be tested and fuzzed without
//! a window.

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

    #[test]
    fn limits_are_exposed_and_conservative() {
        let l = Limits::default();
        assert!(l.max_entry < l.max_total);
        assert!(l.max_entries > 0);
    }
}
