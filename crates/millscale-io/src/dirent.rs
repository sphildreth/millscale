//! `getdents64` enumeration.
//!
//! The whole trick of this file: a directory listing needs a name and a type,
//! and `getdents64` already returns both. Every file manager that feels slow is
//! slow because it calls `stat()` on entries it hasn't been asked to display yet.
//!
//! Names are stored NUL-terminated in one contiguous arena, so passing them
//! straight to `statx`/`openat` costs nothing. `Ent` is 12 bytes.

use crate::SysResult;
use crate::consts::*;
use crate::fs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ent {
    /// Byte offset into `NameTable::names`.
    pub off: u32,
    /// Name length, excluding the trailing NUL.
    pub len: u32,
    /// `d_type` as returned by the kernel (DT_REG, DT_DIR, DT_LNK, …).
    pub dtype: u8,
}

impl Ent {
    #[inline(always)]
    pub fn name<'a>(&self, table: &'a NameTable) -> &'a [u8] {
        &table.names[self.off as usize..self.off as usize + self.len as usize]
    }

    /// NUL-terminated pointer into the arena — directly usable as a syscall path.
    #[inline(always)]
    pub fn cptr(&self, table: &NameTable) -> *const u8 {
        unsafe { table.names.as_ptr().add(self.off as usize) }
    }

    #[inline(always)]
    pub fn is_dir(&self) -> bool {
        self.dtype == DT_DIR
    }
    #[inline(always)]
    pub fn is_reg(&self) -> bool {
        self.dtype == DT_REG
    }
    #[inline(always)]
    pub fn is_symlink(&self) -> bool {
        self.dtype == DT_LNK
    }
    /// True when the filesystem did not report a type (some FUSE, some NFS
    /// setups). Only these entries need a `statx` to be classified.
    #[inline(always)]
    pub fn is_unknown(&self) -> bool {
        self.dtype == DT_UNKNOWN
    }
}

#[derive(Default, Clone)]
pub struct NameTable {
    /// NUL-terminated names, packed.
    pub names: Vec<u8>,
    pub ents: Vec<Ent>,
}

impl NameTable {
    pub fn with_capacity(entries: usize) -> Self {
        Self {
            names: Vec::with_capacity(entries * 24),
            ents: Vec::with_capacity(entries),
        }
    }

    pub fn len(&self) -> usize {
        self.ents.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ents.is_empty()
    }

    pub fn clear(&mut self) {
        self.names.clear();
        self.ents.clear();
    }

    /// Bytes of memory used per directory entry, excluding the names themselves.
    pub fn overhead_per_entry(&self) -> usize {
        core::mem::size_of::<Ent>()
    }
}

/// Parse a `getdents64` buffer into `out`. Pure CPU: no syscalls, no allocation
/// beyond the arena growth. This is the function whose cost per entry shows up
/// in the sub-microsecond part of the benchmark table.
///
/// The buffer is walked by `d_reclen`, not by name length, because records are
/// padded to 8 bytes by the kernel.
pub fn parse_into(buf: &[u8], out: &mut NameTable, skip_dots: bool) {
    let mut off = 0usize;
    let n = buf.len();

    while off + DIRENT_HDR <= n {
        // linux_dirent64 { u64 d_ino; i64 d_off; u16 d_reclen; u8 d_type; char d_name[]; }
        // The record length lives at byte 16.
        let reclen = u16::from_ne_bytes([buf[off + 16], buf[off + 17]]) as usize;
        if reclen < DIRENT_HDR || off + reclen > n {
            break;
        }
        let dtype = buf[off + 18];
        let name = &buf[off + DIRENT_HDR..off + reclen];
        let name = match name.iter().position(|&b| b == 0) {
            Some(z) => &name[..z],
            None => name,
        };

        if !(skip_dots && (name == b"." || name == b"..")) && !name.is_empty() {
            let start = out.names.len();
            out.names.extend_from_slice(name);
            out.names.push(0);
            out.ents.push(Ent {
                off: start as u32,
                len: name.len() as u32,
                dtype,
            });
        }

        off += reclen;
    }
}

/// Enumerate a directory. Two syscalls per 512 KiB of records, zero `statx`.
///
/// `buf` is caller-owned so the UI can keep one buffer per pane and never
/// allocate during navigation.
pub fn scan(fd: i32, buf: &mut [u8], out: &mut NameTable) -> SysResult<()> {
    out.clear();
    // A directory fd's file position persists between reads, so a rescan must
    // rewind or it silently returns nothing. Errors are ignored deliberately:
    // a few filesystems do not implement lseek on directories.
    let _ = fs::lseek(fd, 0, SEEK_SET);
    loop {
        let n = fs::getdents64(fd, buf)?;
        if n == 0 {
            return Ok(());
        }
        parse_into(&mut buf[..n], out, true);
    }
}

/// Read a directory into one flat buffer of raw `linux_dirent64` records.
/// Used by the benchmark harness so it can feed a realistic buffer to
/// `parse_into` and measure the parser without syscall noise.
pub fn raw_dump(fd: i32) -> SysResult<Vec<u8>> {
    let mut buf = vec![0u8; 512 * 1024];
    let mut all = Vec::new();
    let _ = fs::lseek(fd, 0, SEEK_SET);
    loop {
        let n = fs::getdents64(fd, &mut buf)?;
        if n == 0 {
            return Ok(all);
        }
        all.extend_from_slice(&buf[..n]);
    }
}

/// Count how many records a raw dirent buffer holds. Matches `parse_into`'s
/// walking rules, so the two stay in step.
pub fn count_records(buf: &[u8]) -> usize {
    let mut off = 0usize;
    let mut count = 0usize;
    let n = buf.len();
    while off + DIRENT_HDR <= n {
        let reclen = u16::from_ne_bytes([buf[off + 16], buf[off + 17]]) as usize;
        if reclen < DIRENT_HDR || off + reclen > n {
            break;
        }
        let name = &buf[off + DIRENT_HDR..off + reclen];
        let name = match name.iter().position(|&b| b == 0) {
            Some(z) => &name[..z],
            None => name,
        };
        if name != b"." && name != b".." {
            count += 1;
        }
        off += reclen;
    }
    count
}
