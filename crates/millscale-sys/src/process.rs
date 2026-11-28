//! Process resource limits and parent-death signalling.
//!
//! The decoder worker uses these before it touches untrusted media. Limits are
//! enforced by the kernel (`prlimit64`), not by a cooperative in-process check,
//! so an allocation failure or a runaway decoder cannot exceed them. This module
//! is intentionally tiny: only the operations the worker needs are exposed.

use crate::{SysResult, check, raw};

pub const SYS_GETPID: usize = 39;
pub const SYS_GETPPID: usize = 110;
pub const SYS_KILL: usize = 62;
pub const SYS_PRCTL: usize = 157;
pub const SYS_PRLIMIT64: usize = 302;

pub const SIGKILL: i32 = 9;
pub const PR_SET_PDEATHSIG: i32 = 1;

pub const RLIMIT_CPU: i32 = 0;
pub const RLIMIT_FSIZE: i32 = 1;
pub const RLIMIT_CORE: i32 = 4;
pub const RLIMIT_NOFILE: i32 = 7;
pub const RLIMIT_AS: i32 = 9;

#[repr(C)]
struct Rlimit {
    cur: u64,
    max: u64,
}

pub fn getpid() -> i32 {
    unsafe { raw::syscall0(SYS_GETPID) as i32 }
}

pub fn getppid() -> i32 {
    unsafe { raw::syscall0(SYS_GETPPID) as i32 }
}

pub fn kill(pid: i32, sig: i32) -> SysResult<()> {
    check(unsafe { raw::syscall2(SYS_KILL, pid as usize, sig as usize) })?;
    Ok(())
}

/// Ask the kernel to send `sig` when the parent thread dies. The child checks
/// its parent id immediately afterwards to close the tiny race between fork and
/// `prctl` when the parent has already exited.
pub fn set_parent_death_signal(sig: i32) -> SysResult<()> {
    check(unsafe { raw::syscall5(SYS_PRCTL, PR_SET_PDEATHSIG as usize, sig as usize, 0, 0, 0) })?;
    Ok(())
}

fn set_limit(resource: i32, cur: u64, max: u64) -> SysResult<()> {
    let lim = Rlimit { cur, max };
    check(unsafe {
        raw::syscall4(
            SYS_PRLIMIT64,
            0,
            resource as usize,
            &lim as *const Rlimit as usize,
            0,
        )
    })?;
    Ok(())
}

pub fn limit_address_space(bytes: u64) -> SysResult<()> {
    set_limit(RLIMIT_AS, bytes, bytes)
}

pub fn limit_cpu(soft_secs: u64, hard_secs: u64) -> SysResult<()> {
    set_limit(RLIMIT_CPU, soft_secs, hard_secs.max(soft_secs))
}

/// Workers never write files. A zero file-size limit is a second line of
/// defence against a compromised decoder turning a read-only request into a
/// write. (It does not apply to pipes or already-open descriptors.)
pub fn forbid_file_writes() -> SysResult<()> {
    set_limit(RLIMIT_FSIZE, 0, 0)
}

pub fn limit_core_dumps() -> SysResult<()> {
    set_limit(RLIMIT_CORE, 0, 0)
}

pub fn limit_open_files(n: u64) -> SysResult<()> {
    set_limit(RLIMIT_NOFILE, n, n)
}
