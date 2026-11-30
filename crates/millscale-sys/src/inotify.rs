//! inotify — the filesystem-notification syscall surface.
//!
//! Same discipline as the rest of the layer: hand-written kernel constants,
//! direct syscalls, no libc. The GUI watcher uses one inotify descriptor with
//! `IN_NONBLOCK` so reads never block and `poll` bounds the wait.

#![allow(dead_code)]

use crate::consts::*;
use crate::{Errno, SysResult, check, raw};

// ------------------------------------------------------------------ constants

pub const IN_NONBLOCK: u32 = 0x800;
pub const IN_CLOEXEC: u32 = 0x80000;

pub const IN_ATTRIB: u32 = 0x0000_0004;
pub const IN_CLOSE_WRITE: u32 = 0x0000_0008;
pub const IN_CREATE: u32 = 0x0000_0100;
pub const IN_DELETE: u32 = 0x0000_0200;
pub const IN_DELETE_SELF: u32 = 0x0000_0400;
pub const IN_MODIFY: u32 = 0x0000_0002;
pub const IN_MOVE_SELF: u32 = 0x0000_0800;
pub const IN_MOVED_FROM: u32 = 0x0000_0040;
pub const IN_MOVED_TO: u32 = 0x0000_0080;
pub const IN_IGNORED: u32 = 0x0000_8000;
pub const IN_Q_OVERFLOW: u32 = 0x0000_4000;

/// The watch mask the file manager needs: completed writes, creations,
/// deletions, renames and metadata changes. `IN_MODIFY` is deliberately
/// excluded — partial writes would make the browser rescan constantly.
pub const WATCH_MASK: u32 = IN_ATTRIB
    | IN_CLOSE_WRITE
    | IN_CREATE
    | IN_DELETE
    | IN_DELETE_SELF
    | IN_MOVE_SELF
    | IN_MOVED_FROM
    | IN_MOVED_TO;

pub const POLLIN: i16 = 0x0001;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PollFd {
    pub fd: i32,
    pub events: i16,
    pub revents: i16,
}

/// `struct inotify_event` and the following variable-length name. `len` bytes
/// of name follow the fixed part, NUL-terminated by the kernel.
pub struct Event<'a> {
    pub wd: i32,
    pub mask: u32,
    pub name: Option<&'a [u8]>,
}

// ------------------------------------------------------------------ syscalls

/// `inotify_init1(2)`. Returns a non-blocking, close-on-exec descriptor.
#[inline(always)]
pub fn init1(flags: u32) -> SysResult<i32> {
    let r = unsafe { raw::syscall1(SYS_inotify_init1, flags as usize) };
    check(r).map(|v| v as i32)
}

/// `inotify_add_watch(2)`.
///
/// # Safety
/// `path` must be NUL-terminated.
#[inline(always)]
pub unsafe fn add_watch(fd: i32, path: *const u8, mask: u32) -> SysResult<i32> {
    let r = unsafe {
        raw::syscall3(
            SYS_inotify_add_watch,
            fd as usize,
            path as usize,
            mask as usize,
        )
    };
    check(r).map(|v| v as i32)
}

/// `inotify_rm_watch(2)`.
#[inline(always)]
pub fn rm_watch(fd: i32, wd: i32) -> SysResult<()> {
    let r = unsafe { raw::syscall2(SYS_inotify_rm_watch, fd as usize, wd as usize) };
    check(r).map(|_| ())
}

/// `read(2)`. The caller owns a non-blocking fd, so a short read is `EAGAIN`,
/// not a hang.
#[inline(always)]
pub fn read(fd: i32, buf: &mut [u8]) -> SysResult<usize> {
    let r = unsafe { raw::syscall3(SYS_read, fd as usize, buf.as_mut_ptr() as usize, buf.len()) };
    check(r)
}

/// `poll(2)` with a bounded timeout.
#[inline(always)]
pub fn poll(fds: &mut [PollFd], timeout_ms: i32) -> SysResult<usize> {
    let r = unsafe {
        raw::syscall3(
            SYS_poll,
            fds.as_mut_ptr() as usize,
            fds.len(),
            timeout_ms as usize,
        )
    };
    check(r)
}

/// `close(2)` — reuse fs's.
#[inline(always)]
pub fn close(fd: i32) -> SysResult<()> {
    let r = unsafe { raw::syscall1(SYS_close, fd as usize) };
    check(r).map(|_| ())
}

/// Parse consecutive `inotify_event` records out of one read buffer.
pub fn parse(buf: &[u8]) -> Vec<Event<'_>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 16 <= buf.len() {
        let wd = i32::from_ne_bytes([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]);
        let mask = u32::from_ne_bytes([buf[i + 4], buf[i + 5], buf[i + 6], buf[i + 7]]);
        let len = u32::from_ne_bytes([buf[i + 12], buf[i + 13], buf[i + 14], buf[i + 15]]) as usize;
        let name = if len > 0 && i + 16 + len <= buf.len() {
            let raw = &buf[i + 16..i + 16 + len];
            // The kernel NUL-terminates; report the bytes without the NUL.
            let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
            Some(&raw[..end])
        } else {
            None
        };
        out.push(Event { wd, mask, name });
        let step = 16 + len;
        if step == 0 {
            break;
        }
        i += step;
    }
    out
}

// Silence the unused Errno import when callers map errors themselves.
#[allow(unused)]
fn _e(_: Errno) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_the_linux_abi() {
        assert_eq!(IN_IGNORED, 0x0000_8000);
        assert_eq!(IN_CLOSE_WRITE, 0x0000_0008);
        // IN_CLOSE_NOWRITE (0x10) must never be requested: opening a
        // directory for a scan would otherwise look like a change and cause a
        // second, visible sort of the freshly loaded listing.
        assert_eq!(WATCH_MASK & 0x0000_0010, 0);
        assert_eq!(WATCH_MASK & IN_IGNORED, 0);
    }
}
