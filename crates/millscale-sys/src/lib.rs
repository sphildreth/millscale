//! MillScale syscall layer.
//!
//! No `libc`, no `rustix`, no bindgen. On x86_64 every syscall is a single
//! `syscall` instruction issued from inline asm, and every constant is written
//! out by hand from the kernel ABI. That keeps the dependency graph empty and
//! makes the cost of each kernel entry visible instead of hidden behind four
//! layers of wrapper.

#![allow(dead_code)]

pub mod consts;
pub mod fs;
pub mod inotify;
pub mod process;
pub mod stat;
pub mod timer;

pub use consts::*;
pub use stat::{Statx, StatxTimestamp};

/// A raw errno, as returned by the kernel in `-4095..=-1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Errno(pub i32);

impl Errno {
    pub const EPERM: i32 = 1;
    pub const ENOENT: i32 = 2;
    pub const EAGAIN: i32 = 11;
    pub const EINTR: i32 = 4;
    pub const EIO: i32 = 5;
    pub const ENXIO: i32 = 6;
    pub const EBADF: i32 = 9;
    pub const EACCES: i32 = 13;
    pub const EEXIST: i32 = 17;
    pub const EXDEV: i32 = 18;
    pub const ENOTDIR: i32 = 20;
    pub const EISDIR: i32 = 21;
    pub const EINVAL: i32 = 22;
    pub const E2BIG: i32 = 7;
    pub const ERANGE: i32 = 34;
    pub const ENOSYS: i32 = 38;
    pub const ENOATTR: i32 = 61;
    pub const EOPNOTSUPP: i32 = 95;

    pub fn raw(&self) -> i32 {
        self.0
    }
}

impl core::fmt::Display for Errno {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "errno {}", self.0)
    }
}

pub type SysResult<T> = Result<T, Errno>;

/// Convert a raw kernel return value into a `Result`.
///
/// The kernel returns `-errno` in the range `-4095..=-1`; anything else is a
/// genuine value (byte count, fd, 0).
#[inline(always)]
pub fn check(r: isize) -> SysResult<usize> {
    if (-4095..0).contains(&r) {
        Err(Errno((-r) as i32))
    } else {
        Ok(r as usize)
    }
}

pub mod raw {
    use core::arch::asm;

    /// Issue syscall `n` with six arguments.
    ///
    /// # Safety
    /// The caller must pass arguments valid for the given syscall number.
    #[inline(always)]
    pub unsafe fn syscall6(
        n: usize,
        a1: usize,
        a2: usize,
        a3: usize,
        a4: usize,
        a5: usize,
        a6: usize,
    ) -> isize {
        let ret: isize;
        unsafe {
            asm!(
                "syscall",
                inlateout("rax") n as isize => ret,
                in("rdi") a1,
                in("rsi") a2,
                in("rdx") a3,
                in("r10") a4,
                in("r8")  a5,
                in("r9")  a6,
                // `syscall` clobbers rcx (saved rip) and r11 (saved rflags).
                lateout("rcx") _,
                lateout("r11") _,
                options(nostack),
            );
        }
        ret
    }

    /// Issue syscall `n` with five arguments.
    ///
    /// # Safety
    /// The caller must pass arguments valid for the given syscall number.
    #[inline(always)]
    pub unsafe fn syscall5(
        n: usize,
        a1: usize,
        a2: usize,
        a3: usize,
        a4: usize,
        a5: usize,
    ) -> isize {
        unsafe { syscall6(n, a1, a2, a3, a4, a5, 0) }
    }

    /// Issue syscall `n` with four arguments.
    ///
    /// # Safety
    /// The caller must pass arguments valid for the given syscall number.
    #[inline(always)]
    pub unsafe fn syscall4(n: usize, a1: usize, a2: usize, a3: usize, a4: usize) -> isize {
        unsafe { syscall6(n, a1, a2, a3, a4, 0, 0) }
    }

    /// Issue syscall `n` with three arguments.
    ///
    /// # Safety
    /// The caller must pass arguments valid for the given syscall number.
    #[inline(always)]
    pub unsafe fn syscall3(n: usize, a1: usize, a2: usize, a3: usize) -> isize {
        unsafe { syscall6(n, a1, a2, a3, 0, 0, 0) }
    }

    /// Issue syscall `n` with two arguments.
    ///
    /// # Safety
    /// The caller must pass arguments valid for the given syscall number.
    #[inline(always)]
    pub unsafe fn syscall2(n: usize, a1: usize, a2: usize) -> isize {
        unsafe { syscall6(n, a1, a2, 0, 0, 0, 0) }
    }

    /// Issue syscall `n` with one argument.
    ///
    /// # Safety
    /// The caller must pass arguments valid for the given syscall number.
    #[inline(always)]
    pub unsafe fn syscall1(n: usize, a1: usize) -> isize {
        unsafe { syscall6(n, a1, 0, 0, 0, 0, 0) }
    }

    /// Issue syscall `n` with no arguments.
    ///
    /// # Safety
    /// The caller must pass arguments valid for the given syscall number.
    #[inline(always)]
    pub unsafe fn syscall0(n: usize) -> isize {
        unsafe { syscall6(n, 0, 0, 0, 0, 0, 0) }
    }
}

pub use raw::*;
