//! File-operation fidelity (F-A10).
//!
//! A copy that reproduces bytes but not the file is a lossy copy. This module
//! reproduces what the kernel lets an unprivileged program reproduce, and says
//! plainly what it refused to reproduce.
//!
//! # What is preserved
//!
//! * ownership (uid/gid) — attempted always, succeeds only when privileged or
//!   when the caller already owns the destination;
//! * mode bits, including setgid on directories;
//! * access and modification times at full `statx` nanosecond precision;
//! * `user.*` extended attributes;
//! * POSIX ACLs (`system.posix_acl_access` and `system.posix_acl_default`);
//! * hard-link identity inside one copy plan (handled by the caller, which owns
//!   the link map);
//! * symbolic links, copied as links and never followed;
//! * sparse extents — the copy ladder is reflink first, then hole-aware
//!   `copy_file_range`, so holes stay holes.
//!
//! # Security-sensitive metadata policy
//!
//! Blind metadata copying is a privilege-escalation vector, so the policy is
//! explicit and testable:
//!
//! * `security.*` (SELinux labels, file capabilities) is **never** copied. The
//!   destination label must come from its own path and policy; copying a
//!   `security.capability` attribute onto a file the user controls would hand
//!   out capabilities. The reviewer sees the count of skipped attributes.
//! * `trusted.*` is **never** copied (root-only namespace, overloaded with
//!   filesystem semantics).
//! * unknown `system.*` attributes are **never** copied.
//! * setuid/setgid bits on regular files are stripped unless the process is
//!   privileged. A non-root copy of a setuid binary must not silently produce a
//!   new setuid binary owned by the copier. Setgid on a directory is preserved
//!   because it is the standard group-inheritance mechanism and is not a
//!   privilege boundary by itself.
//! * ownership is never *manufactured*: if `fchown` is denied the copy proceeds
//!   with the caller's ownership and the report records the deviation rather
//!   than aborting the operation.
//!
//! Failures that indicate a real problem (not "this filesystem has no xattrs")
//! are returned to the caller, which aborts the copy and preserves the source.

use std::ffi::CString;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::consts::*;
use crate::fs;
use crate::stat::Statx;
use crate::{Errno, SysResult, copy};

/// Kernel upper bound on a single xattr value on the filesystems Millscale
/// targets (64 KiB). Listing is bounded independently.
pub const MAX_XATTR_BYTES: usize = 64 * 1024;

/// How faithfully a copy should reproduce metadata.
#[derive(Clone, Copy, Debug)]
pub struct CopyPolicy {
    pub ownership: bool,
    pub mode: bool,
    pub xattrs: bool,
    pub acls: bool,
    pub timestamps: bool,
    /// True when the process may set arbitrary ownership and setuid bits.
    pub privileged: bool,
}

impl CopyPolicy {
    /// The production policy, derived from the effective uid.
    pub fn detect() -> Self {
        Self {
            ownership: true,
            mode: true,
            xattrs: true,
            acls: true,
            timestamps: true,
            privileged: fs::geteuid() == 0,
        }
    }

    /// A policy for tests that need byte-exact behaviour without privilege.
    pub fn unprivileged() -> Self {
        Self {
            privileged: false,
            ..Self::detect()
        }
    }
}

impl Default for CopyPolicy {
    fn default() -> Self {
        Self::detect()
    }
}

/// Identity of a multiply-linked regular file. Two sources with the same key
/// are the same inode and must become one inode at the destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LinkKey {
    pub dev_major: u32,
    pub dev_minor: u32,
    pub ino: u64,
}

/// Returns `Some` only for regular files with more than one link; a single-link
/// file needs no bookkeeping.
pub fn link_key(meta: &Statx) -> Option<LinkKey> {
    (meta.is_reg() && meta.stx_nlink > 1).then_some(LinkKey {
        dev_major: meta.stx_dev_major,
        dev_minor: meta.stx_dev_minor,
        ino: meta.stx_ino,
    })
}

/// What actually happened while reproducing metadata.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MetadataReport {
    pub ownership_preserved: bool,
    pub ownership_skipped: bool,
    pub mode_preserved: bool,
    pub timestamps_preserved: bool,
    pub xattrs_copied: usize,
    pub acls_copied: usize,
    /// `security.*`, `trusted.*` and unknown `system.*` attributes that the
    /// policy refused to copy.
    pub sensitive_xattrs_skipped: usize,
    /// The destination filesystem does not implement xattrs at all.
    pub xattrs_unsupported: bool,
}

fn path_cstr(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains a NUL byte"))
}

fn errno(e: Errno) -> io::Error {
    io::Error::from_raw_os_error(e.0)
}

fn xattr_unsupported(e: Errno) -> bool {
    matches!(e.0, Errno::EOPNOTSUPP | Errno::ENOSYS)
}

/// `statx` a path without following a final symbolic link.
pub fn stat_path(path: &Path) -> io::Result<Statx> {
    let c = path_cstr(path)?;
    let r = unsafe {
        fs::statx(
            AT_FDCWD,
            c.as_ptr() as *const u8,
            AT_SYMLINK_NOFOLLOW,
            STATX_BASIC_STATS,
        )
    };
    r.map_err(errno)
}

/// List the extended-attribute names of `path` (not following a final link).
/// The list is bounded and the kernel's `ERANGE` retry is bounded too.
pub fn list_xattrs(path: &Path) -> io::Result<Vec<Vec<u8>>> {
    let c = path_cstr(path)?;
    let mut cap = 4096usize;
    loop {
        let mut buf = vec![0u8; cap];
        match unsafe { fs::llistxattr(c.as_ptr() as *const u8, buf.as_mut_ptr(), buf.len()) } {
            Ok(n) => {
                buf.truncate(n);
                return Ok(buf
                    .split(|b| *b == 0)
                    .filter(|name| !name.is_empty())
                    .map(|name| name.to_vec())
                    .collect());
            }
            // The size grew between the probe and the read; retry with a bound.
            Err(e) if e.0 == Errno::ERANGE && cap < 1 << 20 => {
                cap *= 4;
            }
            Err(e) if xattr_unsupported(e) => return Ok(Vec::new()),
            Err(e) => return Err(errno(e)),
        }
    }
}

/// Read one xattr value, bounded by [`MAX_XATTR_BYTES`].
pub fn get_xattr(path: &Path, name: &[u8]) -> io::Result<Vec<u8>> {
    let c = path_cstr(path)?;
    let n = CString::new(name)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "xattr name contains NUL"))?;
    let mut cap = 256usize;
    loop {
        let mut value = vec![0u8; cap];
        match unsafe {
            fs::lgetxattr(
                c.as_ptr() as *const u8,
                n.as_ptr() as *const u8,
                value.as_mut_ptr(),
                value.len(),
            )
        } {
            Ok(got) => {
                value.truncate(got);
                return Ok(value);
            }
            Err(e) if e.0 == Errno::ERANGE && cap < MAX_XATTR_BYTES => {
                cap = (cap * 4).min(MAX_XATTR_BYTES);
            }
            Err(e) => return Err(errno(e)),
        }
    }
}

/// True when the policy permits copying this attribute.
pub fn xattr_allowed(name: &[u8], policy: &CopyPolicy) -> bool {
    if name.starts_with(XATTR_USER) {
        return policy.xattrs;
    }
    if policy.acls && (name == XATTR_SYSTEM_ACL_ACCESS || name == XATTR_SYSTEM_ACL_DEFAULT) {
        return true;
    }
    false
}

/// Set one extended attribute (used by metadata-preservation tests and by
/// future metadata editing; the copy engine writes attributes through
/// `copy_xattrs`).
pub fn set_xattr(path: &Path, name: &[u8], value: &[u8]) -> io::Result<()> {
    let c = path_cstr(path)?;
    let n = CString::new(name)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "xattr name contains NUL"))?;
    match unsafe {
        fs::lsetxattr(
            c.as_ptr() as *const u8,
            n.as_ptr() as *const u8,
            value.as_ptr(),
            value.len(),
            0,
        )
    } {
        Ok(()) => Ok(()),
        Err(e) => Err(errno(e)),
    }
}

/// Copy the attributes the policy permits from `src` to `dst`.
pub fn copy_xattrs(
    src: &Path,
    dst: &Path,
    policy: &CopyPolicy,
    report: &mut MetadataReport,
) -> io::Result<()> {
    if !policy.xattrs && !policy.acls {
        return Ok(());
    }
    let names = list_xattrs(src)?;
    if names.is_empty() && !policy.xattrs {
        return Ok(());
    }
    let d = path_cstr(dst)?;
    for name in names {
        if !xattr_allowed(&name, policy) {
            report.sensitive_xattrs_skipped += 1;
            continue;
        }
        let value = match get_xattr(src, &name) {
            Ok(v) => v,
            // Attribute vanished between list and read: not fatal.
            Err(e) if e.raw_os_error() == Some(Errno::ENOATTR) => continue,
            Err(e) => return Err(e),
        };
        let n = CString::new(name.clone())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "xattr name contains NUL"))?;
        match unsafe {
            fs::lsetxattr(
                d.as_ptr() as *const u8,
                n.as_ptr() as *const u8,
                value.as_ptr(),
                value.len(),
                0,
            )
        } {
            Ok(()) => {
                if name.starts_with(XATTR_SYSTEM_ACL_ACCESS)
                    || name.starts_with(XATTR_SYSTEM_ACL_DEFAULT)
                {
                    report.acls_copied += 1;
                } else {
                    report.xattrs_copied += 1;
                }
            }
            Err(e) if xattr_unsupported(e) => {
                report.xattrs_unsupported = true;
                return Ok(());
            }
            // A filesystem may refuse a specific attribute (for example an ACL
            // it cannot represent); record and continue with the rest.
            Err(e) if matches!(e.0, Errno::EPERM | Errno::EINVAL | Errno::E2BIG) => continue,
            Err(e) => return Err(errno(e)),
        }
    }
    Ok(())
}

/// Apply ownership, mode, extended attributes and timestamps to `dst` so it
/// matches `meta` (which was taken from the source with `lstat`).
///
/// The caller must invoke this *after* all children of a directory exist and
/// *after* the file's bytes are written, because chown clears setuid/setgid and
/// setting a timestamp then writing would immediately invalidate it.
pub fn apply_metadata(dst: &Path, meta: &Statx, policy: &CopyPolicy) -> io::Result<MetadataReport> {
    let mut report = MetadataReport::default();
    let c = path_cstr(dst)?;

    if policy.ownership {
        match unsafe {
            fs::fchownat(
                AT_FDCWD,
                c.as_ptr() as *const u8,
                meta.stx_uid,
                meta.stx_gid,
                AT_SYMLINK_NOFOLLOW,
            )
        } {
            Ok(()) => report.ownership_preserved = true,
            // "Where permitted": without CAP_CHOWN the destination keeps the
            // caller's ownership. EINVAL covers ids the filesystem cannot store.
            Err(e) if matches!(e.0, Errno::EPERM | Errno::EINVAL | Errno::EACCES) => {
                report.ownership_skipped = true;
            }
            Err(e) => return Err(errno(e)),
        }
    }

    // A symlink has no meaningful mode and no portable xattr namespace; its
    // link text and timestamps are the metadata that matter.
    if meta.is_symlink() {
        if policy.timestamps {
            report.timestamps_preserved = apply_times(&c, meta)?;
        }
        return Ok(report);
    }

    if policy.mode {
        let mut mode = (meta.stx_mode as u32) & 0o7777;
        if !policy.privileged && meta.is_reg() {
            // Never manufacture a setuid/setgid binary while unprivileged.
            mode &= !0o6000;
        }
        match unsafe { fs::fchmodat(AT_FDCWD, c.as_ptr() as *const u8, mode, 0) } {
            Ok(()) => report.mode_preserved = true,
            Err(e) if matches!(e.0, Errno::EPERM | Errno::EOPNOTSUPP) => {}
            Err(e) => return Err(errno(e)),
        }
    }

    if policy.timestamps {
        report.timestamps_preserved = apply_times(&c, meta)?;
    }
    Ok(report)
}

fn apply_times(c: &CString, meta: &Statx) -> io::Result<bool> {
    let times = [
        fs::Timespec {
            tv_sec: meta.stx_atime.tv_sec,
            tv_nsec: meta.stx_atime.tv_nsec as i64,
        },
        fs::Timespec {
            tv_sec: meta.stx_mtime.tv_sec,
            tv_nsec: meta.stx_mtime.tv_nsec as i64,
        },
    ];
    match unsafe {
        fs::utimensat(
            AT_FDCWD,
            c.as_ptr() as *const u8,
            &times,
            AT_SYMLINK_NOFOLLOW,
        )
    } {
        Ok(()) => Ok(true),
        Err(e) if matches!(e.0, Errno::EPERM | Errno::EOPNOTSUPP | Errno::EINVAL) => Ok(false),
        Err(e) => Err(errno(e)),
    }
}

/// Copy bytes with the sparse/reflink ladder. Returns the number of logical
/// bytes the destination now represents (a reflink moves no bytes but the
/// destination still has the source's size) and the method used.
pub fn copy_contents(src: &File, dst: &File, size: u64) -> io::Result<(u64, copy::Method)> {
    match copy::copy(src.as_raw_fd(), dst.as_raw_fd()) {
        Ok(r) => {
            let bytes = match r.method {
                copy::Method::Reflink => size,
                _ => r.bytes,
            };
            Ok((bytes, r.method))
        }
        Err(e) => Err(errno(e)),
    }
}

/// Create `new` as a hard link to `existing`.
pub fn link_existing(existing: &Path, new: &Path) -> io::Result<()> {
    let a = path_cstr(existing)?;
    let b = path_cstr(new)?;
    unsafe {
        fs::linkat(
            AT_FDCWD,
            a.as_ptr() as *const u8,
            AT_FDCWD,
            b.as_ptr() as *const u8,
            0,
        )
    }
    .map_err(errno)
}

/// Convenience used by tests and by callers that hold the source path.
pub fn apply_with_xattrs(
    src: &Path,
    dst: &Path,
    meta: &Statx,
    policy: &CopyPolicy,
) -> io::Result<MetadataReport> {
    let mut report = apply_metadata(dst, meta, policy)?;
    if policy.xattrs || policy.acls {
        copy_xattrs(src, dst, policy, &mut report)?;
    }
    Ok(report)
}

/// `SysResult` conversion for callers that speak errno.
pub fn sys<T>(r: SysResult<T>) -> io::Result<T> {
    r.map_err(errno)
}
