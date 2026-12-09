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

use std::sync::atomic::{AtomicBool, Ordering};

use crate::consts::*;
use crate::dirent::{self, NameTable};
use crate::fs;

#[derive(Default, Clone, Copy, Debug)]
pub struct WalkStats {
    pub files: u64,
    pub dirs: u64,
    pub errors: u64,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct WalkSize {
    /// Sum of `st_size` for regular files and symlink text, without following
    /// links. Directory inode sizes are not included.
    pub bytes: u64,
    pub stats: WalkStats,
    pub cancelled: bool,
}

const MAX_DEPTH: usize = 128;

pub fn walk_tree(rootfd: i32) -> WalkStats {
    let mut result = WalkSize::default();
    let mut buf = vec![0u8; 512 * 1024];
    let mut tables: Vec<NameTable> = Vec::with_capacity(MAX_DEPTH.min(16));
    let cancel = AtomicBool::new(false);
    walk_rec(
        rootfd,
        0,
        &mut buf,
        &mut tables,
        &mut result,
        false,
        &cancel,
    );
    result.stats
}

/// Recursive logical size for an on-demand folder-size request. Symlinks are
/// counted by their own `st_size` and never followed; unreadable subtrees are
/// counted in `stats.errors` and the result is still returned.
pub fn walk_size(rootfd: i32, cancel: &AtomicBool) -> WalkSize {
    let mut result = WalkSize::default();
    let mut buf = vec![0u8; 512 * 1024];
    let mut tables: Vec<NameTable> = Vec::with_capacity(MAX_DEPTH.min(16));
    walk_rec(rootfd, 0, &mut buf, &mut tables, &mut result, true, cancel);
    result
}

fn walk_rec(
    dirfd: i32,
    depth: usize,
    buf: &mut [u8],
    tables: &mut Vec<NameTable>,
    result: &mut WalkSize,
    measure: bool,
    cancel: &AtomicBool,
) {
    if depth >= MAX_DEPTH {
        result.stats.errors += 1;
        return;
    }
    if cancel.load(Ordering::Relaxed) {
        result.cancelled = true;
        return;
    }

    while tables.len() <= depth {
        tables.push(NameTable::with_capacity(256));
    }

    if dirent::scan(dirfd, buf, &mut tables[depth]).is_err() {
        result.stats.errors += 1;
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
            result.stats.errors += 1;
            continue;
        }
        namebuf[name_len] = 0;

        if is_dir {
            result.stats.dirs += 1;
            match open_child(dirfd, namebuf.as_ptr(), is_lnk) {
                Ok(child) => {
                    walk_rec(child, depth + 1, buf, tables, result, measure, cancel);
                    let _ = fs::close(child);
                }
                Err(_) => result.stats.errors += 1,
            }
        } else if is_reg || is_lnk {
            result.stats.files += 1;
            if measure {
                let mut stx = crate::Statx::zeroed();
                let r = unsafe {
                    crate::raw::syscall5(
                        SYS_statx,
                        dirfd as usize,
                        namebuf.as_ptr() as usize,
                        (AT_SYMLINK_NOFOLLOW | AT_STATX_DONT_SYNC) as usize,
                        STATX_BASIC_STATS as usize,
                        &mut stx as *mut crate::Statx as usize,
                    )
                };
                if r >= 0 {
                    result.bytes = result.bytes.saturating_add(stx.stx_size);
                } else {
                    result.stats.errors += 1;
                }
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    #[test]
    fn walk_size_counts_files_and_link_text_without_following() {
        let root = std::env::temp_dir().join(format!("ms-walk-size-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("a.bin"), b"12345").unwrap();
        std::fs::write(root.join("sub/b.bin"), b"1234567").unwrap();
        std::os::unix::fs::symlink("a.bin", root.join("link")).unwrap();

        let c = CString::new(root.as_os_str().as_bytes()).unwrap();
        let fd = unsafe {
            fs::openat(
                AT_FDCWD,
                c.as_ptr() as *const u8,
                O_RDONLY | O_DIRECTORY | O_CLOEXEC,
                0,
            )
        }
        .unwrap();
        let size = walk_size(fd, &AtomicBool::new(false));
        let _ = fs::close(fd);
        assert_eq!(size.bytes, 5 + 7 + "a.bin".len() as u64);
        assert_eq!(size.stats.files, 3);
        assert_eq!(size.stats.dirs, 1);
        assert_eq!(size.stats.errors, 0);
        assert!(!size.cancelled);
        let _ = std::fs::remove_dir_all(&root);
    }
}
