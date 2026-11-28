//! Evict the page cache for a directory tree without privileges.
//!
//! `echo 3 > /proc/sys/vm/drop_caches` needs root. `POSIX_FADV_DONTNEED` on every
//! file achieves the same thing for file *data* from userspace, which is what the
//! cold-cache benchmark needs. Dentry/inode cache stays warm — that is stated
//! honestly in the report rather than glossed over.

use std::path::Path;

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: evict <dir>");
        std::process::exit(2);
    });
    let t0 = std::time::Instant::now();
    let (files, bytes) = evict(Path::new(&dir));
    println!(
        "evicted {} files ({} MiB) in {:.2}s",
        files,
        bytes / (1024 * 1024),
        t0.elapsed().as_secs_f64()
    );
}

fn evict(root: &Path) -> (u64, u64) {
    use millscale_io::{consts::*, fs};
    let mut files = 0u64;
    let mut bytes = 0u64;

    let mut c = root.as_os_str().as_encoded_bytes().to_vec();
    c.push(0);
    let dirfd =
        match unsafe { fs::openat(AT_FDCWD, c.as_ptr(), O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0) } {
            Ok(fd) => fd,
            Err(e) => {
                eprintln!("open {}: {e}", root.display());
                return (0, 0);
            }
        };

    let mut buf = vec![0u8; 512 * 1024];
    let mut table = millscale_io::NameTable::with_capacity(1024);
    if millscale_io::dirent::scan(dirfd, &mut buf, &mut table).is_err() {
        return (0, 0);
    }

    for e in &table.ents {
        if e.is_dir() {
            let name = std::str::from_utf8(e.name(&table)).unwrap_or("");
            if name == "." || name == ".." {
                continue;
            }
            let sub = root.join(name);
            let (f, b) = evict(&sub);
            files += f;
            bytes += b;
        } else if e.is_reg() {
            let mut nc = e.name(&table).to_vec();
            nc.push(0);
            if let Ok(fd) = unsafe { fs::openat(dirfd, nc.as_ptr(), O_RDONLY | O_CLOEXEC, 0) } {
                if let Ok(st) = fs::fstatx(fd, 0, STATX_BASIC_STATS) {
                    let _ = fs::fadvise(fd, 0, st.stx_size as i64, POSIX_FADV_DONTNEED);
                    bytes += st.stx_size;
                }
                let _ = fs::close(fd);
                files += 1;
            }
        }
    }
    let _ = fs::close(dirfd);
    (files, bytes)
}
