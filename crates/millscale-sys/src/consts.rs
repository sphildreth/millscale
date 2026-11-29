//! Kernel ABI constants, transcribed from `include/uapi/asm-generic`.
//!
//! Transcribed by hand rather than pulled from a bindings crate: these numbers
//! *are* the architecture, and if one of them is wrong the benchmark harness
//! fails loudly on the first syscall rather than subtly.

// Syscall names mirror the kernel ABI exactly; renaming them to satisfy a Rust
// style lint would make them unsearchable against the headers they came from.
#![allow(dead_code, non_upper_case_globals)]

// ---------------------------------------------------------------- syscalls
// x86_64 numbers, `arch/x86/entry/syscalls/syscall_64.tbl`.
pub const SYS_read: usize = 0;
pub const SYS_write: usize = 1;
pub const SYS_close: usize = 3;
pub const SYS_fstat: usize = 5;
pub const SYS_lseek: usize = 8;
pub const SYS_ioctl: usize = 16;
pub const SYS_pread64: usize = 17;
pub const SYS_pwrite64: usize = 18;
pub const SYS_fsync: usize = 74;
pub const SYS_ftruncate: usize = 77;
pub const SYS_gettid: usize = 186;
pub const SYS_getdents64: usize = 217;
pub const SYS_clock_gettime: usize = 228;
pub const SYS_openat: usize = 257;
pub const SYS_unlinkat: usize = 263;
pub const SYS_fallocate: usize = 285;
pub const SYS_renameat2: usize = 316;
pub const SYS_copy_file_range: usize = 326;
pub const SYS_statx: usize = 332;
pub const SYS_poll: usize = 7;
pub const SYS_pipe2: usize = 293;
pub const SYS_openat2: usize = 437;

// ---------------------------------------------------------------- open(2)
pub const AT_FDCWD: i32 = -100;
pub const AT_SYMLINK_NOFOLLOW: i32 = 0x100;
pub const AT_EMPTY_PATH: i32 = 0x1000;

pub const O_RDONLY: u32 = 0o0;
pub const O_WRONLY: u32 = 0o1;
pub const O_RDWR: u32 = 0o2;
pub const O_CREAT: u32 = 0o100;
pub const O_EXCL: u32 = 0o200;
pub const O_TRUNC: u32 = 0o1000;
pub const O_DIRECTORY: u32 = 0o200000;
pub const O_NOFOLLOW: u32 = 0o400000;
pub const O_CLOEXEC: u32 = 0o2000000;
pub const O_NOATIME: u32 = 0o1000000;
pub const O_PATH: u32 = 0o10000000;

// ---------------------------------------------------------------- statx(2)
pub const STATX_BASIC_STATS: u32 = 0x07ff;
pub const AT_STATX_DONT_SYNC: i32 = 0x4000;
pub const STATX_TYPE: u32 = 0x0001;
pub const STATX_MODE: u32 = 0x0002;
pub const STATX_SIZE: u32 = 0x0200;
pub const STATX_MTIME: u32 = 0x0040;

// ---------------------------------------------------------------- openat2(2)
pub const RESOLVE_NO_MAGICLINKS: u64 = 0x02;
pub const RESOLVE_BENEATH: u64 = 0x08;

// ---------------------------------------------------------------- renameat2
pub const RENAME_NOREPLACE: u32 = 1;
pub const RENAME_EXCHANGE: u32 = 2;

// ---------------------------------------------------------------- dirent
pub const DT_UNKNOWN: u8 = 0;
pub const DT_FIFO: u8 = 1;
pub const DT_CHR: u8 = 2;
pub const DT_DIR: u8 = 4;
pub const DT_BLK: u8 = 6;
pub const DT_REG: u8 = 8;
pub const DT_LNK: u8 = 10;
pub const DT_SOCK: u8 = 12;

/// `linux_dirent64`: u64 ino, i64 off, u16 reclen, u8 type, name[].
/// The name starts at byte 19.
pub const DIRENT_HDR: usize = 19;

// ---------------------------------------------------------------- ioctl
/// `_IOW(0x94, 9, int)` — btrfs/XFS reflink. Copies nothing; shares extents.
pub const FICLONE: usize = 0x4004_9409;

// ---------------------------------------------------------------- fallocate
pub const FALLOC_FL_KEEP_SIZE: u32 = 0x01;

// ---------------------------------------------------------------- lseek
pub const SEEK_SET: i32 = 0;
pub const SEEK_CUR: i32 = 1;
pub const SEEK_END: i32 = 2;
pub const SEEK_DATA: i32 = 3;
pub const SEEK_HOLE: i32 = 4;

// ---------------------------------------------------------------- fadvise
pub const POSIX_FADV_NORMAL: i32 = 0;
pub const POSIX_FADV_SEQUENTIAL: i32 = 2;
pub const POSIX_FADV_WILLNEED: i32 = 3;
pub const POSIX_FADV_DONTNEED: i32 = 4;

// ---------------------------------------------------------------- unlinkat
pub const AT_REMOVEDIR: i32 = 0x200;

// ---------------------------------------------------------------- clocks
pub const CLOCK_REALTIME: i32 = 0;
pub const CLOCK_MONOTONIC: i32 = 1;
pub const CLOCK_MONOTONIC_RAW: i32 = 4;

/// Rounds up to the nearest page, which `statx`/`getdents64` buffers want.
pub const fn page_align(n: usize) -> usize {
    (n + 4095) & !4095
}
pub const SYS_inotify_init1: usize = 294;
pub const SYS_inotify_add_watch: usize = 254;
pub const SYS_inotify_rm_watch: usize = 255;
