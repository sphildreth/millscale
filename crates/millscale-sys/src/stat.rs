//! `struct statx` — 256 bytes, laid out byte-for-byte against the kernel ABI.

#![allow(dead_code)]

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct StatxTimestamp {
    pub tv_sec: i64,
    pub tv_nsec: u32,
    pub __reserved: u32,
}

impl StatxTimestamp {
    pub fn nanos(&self) -> i128 {
        self.tv_sec as i128 * 1_000_000_000 + self.tv_nsec as i128
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Statx {
    pub stx_mask: u32,
    pub stx_blksize: u32,
    pub stx_attributes: u64,
    pub stx_nlink: u32,
    pub stx_uid: u32,
    pub stx_gid: u32,
    pub stx_mode: u16,
    pub __spare0: u16,
    pub stx_ino: u64,
    pub stx_size: u64,
    pub stx_blocks: u64,
    pub stx_attributes_mask: u64,
    pub stx_atime: StatxTimestamp,
    pub stx_btime: StatxTimestamp,
    pub stx_ctime: StatxTimestamp,
    pub stx_mtime: StatxTimestamp,
    pub stx_rdev_major: u32,
    pub stx_rdev_minor: u32,
    pub stx_dev_major: u32,
    pub stx_dev_minor: u32,
    pub stx_mnt_id: u64,
    pub stx_dio_mem_align: u32,
    pub stx_dio_offset_align: u32,
    pub __spare3: [u64; 12],
}

// Must match sizeof(struct statx) exactly, or the kernel writes past the end.
const _: () = assert!(core::mem::size_of::<Statx>() == 256);

impl Statx {
    pub fn zeroed() -> Self {
        unsafe { core::mem::zeroed() }
    }

    /// `S_IFMT`-masked file type.
    pub fn file_type(&self) -> u16 {
        self.stx_mode & 0o170000
    }
    pub fn is_dir(&self) -> bool {
        self.file_type() == 0o040000
    }
    pub fn is_reg(&self) -> bool {
        self.file_type() == 0o100000
    }
    pub fn is_symlink(&self) -> bool {
        self.file_type() == 0o120000
    }
    pub fn mtime_ns(&self) -> i128 {
        self.stx_mtime.nanos()
    }

    /// `(major, minor)` of the device holding the file. Used to decide whether
    /// a move can be a `renameat2` (same device, O(1)) or must be copy+unlink.
    pub fn dev(&self) -> (u32, u32) {
        (self.stx_dev_major, self.stx_dev_minor)
    }
}

/// Linux x86_64 `struct statfs` (the `statfs(2)` layout). Only the fields
/// Millscale reads are documented; the reserved words keep the ABI size.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Statfs {
    pub f_type: i64,
    pub f_bsize: i64,
    pub f_blocks: u64,
    pub f_bfree: u64,
    pub f_bavail: u64,
    pub f_files: u64,
    pub f_ffree: u64,
    pub f_fsid: [i32; 2],
    pub f_namelen: i64,
    pub f_frsize: i64,
    pub f_flags: i64,
    pub f_spare: [i64; 4],
}
