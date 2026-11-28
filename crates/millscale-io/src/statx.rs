//! Metadata, on demand.
//!
//! `statx` is called with `AT_STATX_DONT_SYNC`, which tells the kernel: do not
//! flush or revalidate cached attributes to answer this. On a local filesystem
//! that is free; on NFS and SMB it is the difference between a ~100 ns lookup
//! from the attribute cache and a network round trip, and it is exactly the
//! mistake file managers make when a share feels unresponsive.
//!
//! The parallel variant exists because `statx` is a kernel-entry-dominated
//! operation: past roughly a thousand entries in flight, more threads keep
//! paying, and the work moves to `io_uring`. That crossover is measured by the
//! harness, not assumed.

use crate::SysResult;
use crate::consts::*;
use crate::dirent::{Ent, NameTable};
use crate::fs;
use crate::stat::Statx;

/// Cost of one `statx` for one entry.
#[inline(always)]
pub fn stat_entry(dirfd: i32, e: &Ent, table: &NameTable) -> SysResult<Statx> {
    unsafe {
        fs::statx(
            dirfd,
            e.cptr(table),
            AT_SYMLINK_NOFOLLOW | AT_STATX_DONT_SYNC,
            STATX_BASIC_STATS,
        )
    }
}

/// Stat every entry in a table on the calling thread. Returns `(ok, errors)`.
pub fn stat_all(dirfd: i32, table: &NameTable) -> (usize, usize) {
    let mut ok = 0usize;
    let mut err = 0usize;
    for e in &table.ents {
        match stat_entry(dirfd, e, table) {
            Ok(_) => ok += 1,
            Err(_) => err += 1,
        }
    }
    (ok, err)
}

/// Stat every entry across `threads` OS threads, sharing the arena.
///
/// Threads are scoped, so no `Arc`, no `'static`, no allocation for the split:
/// each thread gets a slice of the entry array and the same directory fd.
pub fn stat_all_parallel(dirfd: i32, table: &NameTable, threads: usize) -> (usize, usize) {
    let threads = threads.max(1);
    let n = table.ents.len();
    if n == 0 {
        return (0, 0);
    }
    let chunk = n.div_ceil(threads);

    let results: Vec<(usize, usize)> = std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(threads);
        for slot in table.ents.chunks(chunk) {
            handles.push(s.spawn(move || {
                let mut ok = 0usize;
                let mut err = 0usize;
                for e in slot {
                    match stat_entry(dirfd, e, table) {
                        Ok(_) => ok += 1,
                        Err(_) => err += 1,
                    }
                }
                (ok, err)
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    results
        .into_iter()
        .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
}

/// Only stat the entries the filesystem failed to classify, which is the rule a
/// real file manager should follow: `d_type` first, `statx` as the exception.
pub fn stat_unknown_only(dirfd: i32, table: &NameTable) -> (usize, usize) {
    let mut ok = 0usize;
    let mut err = 0usize;
    for e in table.ents.iter().filter(|e| e.is_unknown()) {
        match stat_entry(dirfd, e, table) {
            Ok(_) => ok += 1,
            Err(_) => err += 1,
        }
    }
    (ok, err)
}
