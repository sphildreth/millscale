//! Thin, dangerous, zero-cost wrappers over the syscalls MillScale cares about.
//!
//! Every function here is a direct translation of the kernel ABI. Paths are raw
//! NUL-terminated byte pointers because the scanner keeps names in one arena and
//! must never allocate a `PathBuf`.

#![allow(dead_code)]

use crate::consts::*;
use crate::stat::Statx;
use crate::{Errno, SysResult, check, raw};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Timespec {
    pub tv_sec: i64,
    pub tv_nsec: i64,
}

/// `open_how` for `openat2(2)`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OpenHow {
    pub flags: u64,
    pub mode: u64,
    pub resolve: u64,
}

// ------------------------------------------------------------------ open

/// # Safety
/// `path` must be NUL-terminated.
#[inline(always)]
pub unsafe fn openat(dirfd: i32, path: *const u8, flags: u32, mode: u32) -> SysResult<i32> {
    let r = unsafe {
        raw::syscall4(
            SYS_openat,
            dirfd as usize,
            path as usize,
            flags as usize,
            mode as usize,
        )
    };
    check(r).map(|v| v as i32)
}

/// Open a path beneath `dirfd`, refusing to escape it or follow magic links.
/// This is the safe-by-construction primitive the tree walker uses.
///
/// # Safety
/// `path` must be NUL-terminated.
#[inline(always)]
pub unsafe fn openat2(dirfd: i32, path: *const u8, how: &OpenHow) -> SysResult<i32> {
    let r = unsafe {
        raw::syscall4(
            SYS_openat2,
            dirfd as usize,
            path as usize,
            how as *const OpenHow as usize,
            core::mem::size_of::<OpenHow>(),
        )
    };
    check(r).map(|v| v as i32)
}

#[inline(always)]
pub fn close(fd: i32) -> SysResult<()> {
    let r = unsafe { raw::syscall1(SYS_close, fd as usize) };
    check(r).map(|_| ())
}

// ------------------------------------------------------------------ dirs

/// Fill `buf` with `linux_dirent64` records. Returns bytes written.
#[inline(always)]
pub fn getdents64(fd: i32, buf: &mut [u8]) -> SysResult<usize> {
    let r = unsafe {
        raw::syscall3(
            SYS_getdents64,
            fd as usize,
            buf.as_mut_ptr() as usize,
            buf.len(),
        )
    };
    check(r)
}

// ------------------------------------------------------------------ statx

/// # Safety
/// `path` must be NUL-terminated.
#[inline(always)]
pub unsafe fn statx(dirfd: i32, path: *const u8, flags: i32, mask: u32) -> SysResult<Statx> {
    let mut stx = Statx::zeroed();
    let r = unsafe {
        raw::syscall5(
            SYS_statx,
            dirfd as usize,
            path as usize,
            flags as usize,
            mask as usize,
            &mut stx as *mut Statx as usize,
        )
    };
    check(r).map(|_| stx)
}

/// Stat an open fd without touching a pathname (`AT_EMPTY_PATH`).
#[inline(always)]
pub fn fstatx(fd: i32, flags: i32, mask: u32) -> SysResult<Statx> {
    unsafe { statx(fd, c"".as_ptr().cast(), flags | AT_EMPTY_PATH, mask) }
}

// ------------------------------------------------------------------ mutate

/// # Safety
/// `path` must be NUL-terminated.
#[inline(always)]
pub unsafe fn unlinkat(dirfd: i32, path: *const u8, flags: i32) -> SysResult<()> {
    let r = unsafe { raw::syscall3(SYS_unlinkat, dirfd as usize, path as usize, flags as usize) };
    check(r).map(|_| ())
}

/// # Safety
/// Both paths must be NUL-terminated.
#[inline(always)]
pub unsafe fn renameat2(
    olddirfd: i32,
    oldpath: *const u8,
    newdirfd: i32,
    newpath: *const u8,
    flags: u32,
) -> SysResult<()> {
    let r = unsafe {
        raw::syscall5(
            SYS_renameat2,
            olddirfd as usize,
            oldpath as usize,
            newdirfd as usize,
            newpath as usize,
            flags as usize,
        )
    };
    check(r).map(|_| ())
}

// ------------------------------------------------------------------ copy

/// Share extents instead of copying bytes. On btrfs/XFS this makes a "copy" of
/// a 100 GB file a metadata operation.
#[inline(always)]
pub fn ficlone(dst_fd: i32, src_fd: i32) -> SysResult<()> {
    let r = unsafe { raw::syscall3(SYS_ioctl, dst_fd as usize, FICLONE, src_fd as usize) };
    check(r).map(|_| ())
}

/// Kernel-side copy. Returns bytes moved; `0` at EOF.
#[inline(always)]
pub fn copy_file_range(
    src: i32,
    dst: i32,
    len: usize,
    src_off: Option<i64>,
    dst_off: Option<i64>,
) -> SysResult<usize> {
    let mut src_o = src_off.unwrap_or(0);
    let mut dst_o = dst_off.unwrap_or(0);
    let sp: *mut i64 = if src_off.is_some() {
        &mut src_o
    } else {
        core::ptr::null_mut()
    };
    let dp: *mut i64 = if dst_off.is_some() {
        &mut dst_o
    } else {
        core::ptr::null_mut()
    };
    let r = unsafe {
        raw::syscall6(
            SYS_copy_file_range,
            src as usize,
            sp as usize,
            dst as usize,
            dp as usize,
            len,
            0,
        )
    };
    check(r)
}

#[inline(always)]
pub fn fallocate(fd: i32, mode: u32, offset: i64, len: i64) -> SysResult<()> {
    let r = unsafe {
        raw::syscall4(
            SYS_fallocate,
            fd as usize,
            mode as usize,
            offset as usize,
            len as usize,
        )
    };
    check(r).map(|_| ())
}

#[inline(always)]
pub fn fsync(fd: i32) -> SysResult<()> {
    let r = unsafe { raw::syscall1(SYS_fsync, fd as usize) };
    check(r).map(|_| ())
}

#[inline(always)]
pub fn ftruncate(fd: i32, len: i64) -> SysResult<()> {
    let r = unsafe { raw::syscall2(SYS_ftruncate, fd as usize, len as usize) };
    check(r).map(|_| ())
}

#[inline(always)]
pub fn lseek(fd: i32, offset: i64, whence: i32) -> SysResult<i64> {
    let r = unsafe { raw::syscall3(SYS_lseek, fd as usize, offset as usize, whence as usize) };
    check(r).map(|v| v as i64)
}

/// `fadvise64(fd, offset, len, advice)`.
#[inline(always)]
pub fn fadvise(fd: i32, offset: i64, len: i64, advice: i32) -> SysResult<()> {
    let r = unsafe {
        raw::syscall4(
            221, // SYS_fadvise64
            fd as usize,
            offset as usize,
            len as usize,
            advice as usize,
        )
    };
    check(r).map(|_| ())
}

// ------------------------------------------------------------------ clocks

#[inline(always)]
pub fn clock_gettime_ns(clk: i32) -> u64 {
    let mut ts = Timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let r = unsafe {
        raw::syscall2(
            SYS_clock_gettime,
            clk as usize,
            &mut ts as *mut Timespec as usize,
        )
    };
    debug_assert!(check(r).is_ok());
    (ts.tv_sec as u64) * 1_000_000_000 + ts.tv_nsec as u64
}

/// Monotonic wall clock in nanoseconds. This is the calibration reference for
/// the cycle counter, not the timer used in hot loops.
#[inline(always)]
pub fn now_ns() -> u64 {
    clock_gettime_ns(CLOCK_MONOTONIC_RAW)
}

/// Suspend the thread for roughly `ns` nanoseconds.
pub fn sleep_ns(ns: u64) {
    let ts = Timespec {
        tv_sec: (ns / 1_000_000_000) as i64,
        tv_nsec: (ns % 1_000_000_000) as i64,
    };
    let r = unsafe {
        raw::syscall2(
            35, /* SYS_nanosleep */
            &ts as *const Timespec as usize,
            0,
        )
    };
    let _ = check(r);
}

/// Best-effort errno check for a booleano feature probe.
pub fn is_unsupported(e: Errno) -> bool {
    matches!(e.0, Errno::EOPNOTSUPP | Errno::EINVAL | Errno::ENOSYS)
}
