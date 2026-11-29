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
    /// Userspace buffered copy (cross-filesystem or exotic filesystem).
    Buffered,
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

/// Tier 3: a userspace copy that still preserves sparseness.
///
/// `copy_file_range` returns `EXDEV` across some filesystem pairs (for example
/// tmpfs -> btrfs on Linux 7.3) even though both ends support it locally, so a
/// cross-filesystem move needs a fallback that does not densify files. The
/// destination is written in 4 KiB blocks and whole zero blocks are skipped, so
/// holes stay holes and `st_blocks` stays honest. The file is truncated to its
/// logical size at the end.
pub fn copy_buffered(src: i32, dst: i32, size: i64) -> SysResult<u64> {
    const BLOCK: usize = 4096;
    let mut buf = vec![0u8; CHUNK];
    let mut total = 0u64;
    let mut off = 0i64;
    while off < size {
        let want = ((size - off) as usize).min(CHUNK);
        let n = fs::pread(src, &mut buf[..want], off)?;
        if n == 0 {
            break;
        }
        let chunk = &buf[..n];
        for (k, block) in chunk.chunks(BLOCK).enumerate() {
            if block.iter().all(|b| *b == 0) {
                continue;
            }
            let at = off + (k * BLOCK) as i64;
            let mut written = 0usize;
            while written < block.len() {
                let w = fs::pwrite(dst, &block[written..], at + written as i64)?;
                if w == 0 {
                    return Err(Errno(Errno::EIO));
                }
                written += w;
            }
            total += block.len() as u64;
        }
        off += n as i64;
    }
    fs::ftruncate(dst, size)?;
    Ok(total)
}

/// Reset an empty destination after a failed copy tier so the next tier starts
/// from a clean slate. The engine only ever passes its own unique temp file.
fn reset_dst(dst: i32) -> SysResult<()> {
    fs::ftruncate(dst, 0)?;
    fs::lseek(dst, 0, SEEK_SET)?;
    Ok(())
}

/// Full ladder: reflink, then hole-aware kernel copy, then plain kernel copy,
/// then a buffered sparse-aware copy for cross-filesystem moves.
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

    // Preallocation makes progress honest on dense files, but it would turn the
    // holes of a sparse source into allocated (if unwritten) extents. Only
    // preallocate when the source is already fully allocated.
    let dense = size <= 0
        || match fs::fstatx(src, 0, STATX_BASIC_STATS) {
            Ok(s) => s.stx_blocks.saturating_mul(512) >= size as u64,
            Err(_) => true,
        };
    if dense {
        preallocate(dst, size)?;
    }

    match copy_sparse(src, dst) {
        Ok(bytes) => Ok(Report {
            bytes,
            method: Method::SparseCopy,
        }),
        // `EXDEV` here means the kernel will not move bytes between these two
        // filesystems; it is a "try the next tier" signal, not a failure.
        Err(e) if fs::is_unsupported(e) || e.0 == Errno::EXDEV => {
            reset_dst(dst)?;
            fs::lseek(src, 0, SEEK_SET)?;
            match copy_range(src, dst) {
                Ok(bytes) => Ok(Report {
                    bytes,
                    method: Method::KernelCopy,
                }),
                Err(e2) if fs::is_unsupported(e2) || e2.0 == Errno::EXDEV => {
                    reset_dst(dst)?;
                    let bytes = copy_buffered(src, dst, size)?;
                    Ok(Report {
                        bytes,
                        method: Method::Buffered,
                    })
                }
                Err(e2) => Err(e2),
            }
        }
        Err(e) => Err(e),
    }
}
