//! Copy engines, ordered by how much work they avoid.
//!
//! Tier 0 `FICLONE` shares extents: on btrfs and XFS this makes a copy of a
//! 100 GB file a metadata operation. Tier 1 `copy_file_range` lets the kernel
//! decide (and on btrfs it may reflink too). Tier 2 walks holes so a sparse file
//! does not turn into a dense one. Tier 3 is a buffered fallback.
//!
//! Rules, learned the expensive way by every file manager that got this wrong:
//! never `fsync` per file, never re-`stat` for progress, never parallelise inside
//! one file, and always `fallocate` first so the progress bar is honest.

use crate::consts::*;
use crate::fs;
use crate::stat::Statx;
use crate::{Errno, SysResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Extents shared; no data moved.
    Reflink,
    /// Kernel-side copy loop.
    KernelCopy,
    /// Hole-aware kernel copy.
    SparseCopy,
}

#[derive(Clone, Copy, Debug)]
pub struct Report {
    pub bytes: u64,
    pub method: Method,
}

const CHUNK: usize = 1 << 20; // 1 MiB per `copy_file_range` call

/// Tier 0: share extents. Requires same filesystem, and an fs that supports it.
#[inline(always)]
pub fn try_reflink(src: i32, dst: i32) -> SysResult<()> {
    fs::ficlone(dst, src)
}

/// Tier 1/2: copy bytes with the kernel's own copy loop.
pub fn copy_range(src: i32, dst: i32) -> SysResult<u64> {
    let mut total = 0u64;
    loop {
        let n = fs::copy_file_range(src, dst, CHUNK, None, None)?;
        if n == 0 {
            return Ok(total);
        }
        total += n as u64;
    }
}

/// Tier 2: copy only the data extents, leaving holes as holes.
///
/// Without this, copying a 100 GB sparse VM image writes 100 GB of zeroes, which
/// is both slow and a lie about the file's size.
pub fn copy_sparse(src: i32, dst: i32) -> SysResult<u64> {
    let size = fs::lseek(src, 0, SEEK_END)?;
    fs::lseek(src, 0, SEEK_SET)?;

    let mut total = 0u64;
    let mut pos = 0i64;

    while pos < size {
        let data = match fs::lseek(src, pos, SEEK_DATA) {
            Ok(d) => d,
            // ENXIO: no data at or after `pos`; the rest of the file is a hole.
            Err(e) if e.0 == Errno::ENXIO => break,
            Err(e) => return Err(e),
        };
        let hole = fs::lseek(src, data, SEEK_HOLE)?;

        let mut off = data;
        while off < hole {
            let want = ((hole - off) as usize).min(CHUNK);
            let n = fs::copy_file_range(src, dst, want, Some(off), Some(off))?;
            if n == 0 {
                break;
            }
            off += n as i64;
            total += n as u64;
        }

        pos = if hole > data { hole } else { data + 1 };
    }

    fs::ftruncate(dst, size)?;
    Ok(total)
}

/// Preallocate the destination so progress is accurate from the first byte and
/// the allocator does not have to guess.
#[inline(always)]
pub fn preallocate(dst: i32, len: i64) -> SysResult<()> {
    match fs::fallocate(dst, FALLOC_FL_KEEP_SIZE, 0, len) {
        Ok(()) => Ok(()),
        // Not every filesystem implements fallocate; that is not an error.
        Err(e) if fs::is_unsupported(e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// True when a move between these two files is an O(1) `renameat2` rather than a
/// copy. Compare `st_dev`, once per operation — never per file.
#[inline(always)]
pub fn same_device(a: &Statx, b: &Statx) -> bool {
    a.dev() == b.dev()
}

/// Full ladder: reflink, then hole-aware kernel copy, then plain kernel copy.
///
/// `src` and `dst` must be open; `dst` must be empty and writable.
pub fn copy(src: i32, dst: i32) -> SysResult<Report> {
    if try_reflink(src, dst).is_ok() {
        return Ok(Report {
            bytes: 0,
            method: Method::Reflink,
        });
    }

    let size = fs::lseek(src, 0, SEEK_END)?;
    fs::lseek(src, 0, SEEK_SET)?;
    preallocate(dst, size)?;

    match copy_sparse(src, dst) {
        Ok(bytes) => Ok(Report {
            bytes,
            method: Method::SparseCopy,
        }),
        Err(e) if fs::is_unsupported(e) => {
            fs::lseek(src, 0, SEEK_SET)?;
            fs::lseek(dst, 0, SEEK_SET)?;
            let bytes = copy_range(src, dst)?;
            Ok(Report {
                bytes,
                method: Method::KernelCopy,
            })
        }
        Err(e) => Err(e),
    }
}
