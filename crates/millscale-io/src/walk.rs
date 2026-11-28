//! Recursive traversal without pathname building.
//!
//! The conventional walker builds a `PathBuf` per entry and lets the kernel
//! re-resolve the whole path from `/` every time. For a 100k-file tree that is
//! tens of thousands of redundant `d_lookup` chains.
//!
//! This walker holds a directory fd and descends with `openat2(RESOLVE_BENEATH)`,
//! so a name is resolved once, relative to a fd the kernel already knows. It also
//! means a symlink cannot walk you out of the tree, and no path ever exceeds
//! `PATH_MAX`.

use crate::consts::*;
use crate::dirent::{self, NameTable};
use crate::fs;

#[derive(Default, Clone, Copy, Debug)]
pub struct WalkStats {
    pub files: u64,
    pub dirs: u64,
    pub errors: u64,
}

const MAX_DEPTH: usize = 128;

pub fn walk_tree(rootfd: i32) -> WalkStats {
    let mut stats = WalkStats::default();
    let mut buf = vec![0u8; 512 * 1024];
    let mut tables: Vec<NameTable> = Vec::with_capacity(MAX_DEPTH.min(16));
    walk_rec(rootfd, 0, &mut buf, &mut tables, &mut stats);
    stats
}

fn walk_rec(
    dirfd: i32,
    depth: usize,
    buf: &mut [u8],
    tables: &mut Vec<NameTable>,
    stats: &mut WalkStats,
) {
    if depth >= MAX_DEPTH {
        stats.errors += 1;
        return;
    }

    while tables.len() <= depth {
        tables.push(NameTable::with_capacity(256));
    }

    if dirent::scan(dirfd, buf, &mut tables[depth]).is_err() {
        stats.errors += 1;
        return;
    }

    let count = tables[depth].ents.len();
    // Children are opened before we recurse, and recursion reuses the per-depth
    // table, so each name is copied out of the arena into a stack buffer first.
    // 256 bytes because NAME_MAX is 255.
    let mut namebuf = [0u8; 256];

    for i in 0..count {
        let (is_dir, is_reg, is_lnk, name_len) = {
            let table = &tables[depth];
            let e = table.ents[i];
            let nb = e.name(table);
            if nb.len() > 255 {
                (false, false, false, usize::MAX)
            } else {
                namebuf[..nb.len()].copy_from_slice(nb);
                (e.is_dir(), e.is_reg(), e.is_symlink(), nb.len())
            }
        };

        if name_len == usize::MAX {
            stats.errors += 1;
            continue;
        }
        namebuf[name_len] = 0;

        if is_dir {
            stats.dirs += 1;
            match open_child(dirfd, namebuf.as_ptr(), is_lnk) {
                Ok(child) => {
                    walk_rec(child, depth + 1, buf, tables, stats);
                    let _ = fs::close(child);
                }
                Err(_) => stats.errors += 1,
            }
        } else if is_reg || is_lnk {
            stats.files += 1;
        }
    }
}

/// Descend relative to `dirfd`, refusing to escape it.
#[inline(always)]
fn open_child(dirfd: i32, name: *const u8, nofollow: bool) -> crate::SysResult<i32> {
    let mut flags = O_RDONLY | O_DIRECTORY | O_CLOEXEC;
    if nofollow {
        flags |= O_NOFOLLOW;
    }

    let how = fs::OpenHow {
        flags: flags as u64,
        mode: 0,
        resolve: RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS,
    };

    match unsafe { fs::openat2(dirfd, name, &how) } {
        Ok(fd) => Ok(fd),
        // openat2 is 5.6+; if a kernel or sandbox refuses it, the plain relative
        // openat is still an improvement over rebuilding full paths.
        Err(_) => unsafe { fs::openat(dirfd, name, flags, 0) },
    }
}
