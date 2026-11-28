//! Phase timings and physical I/O counters.

#[derive(Default, Clone, Copy, Debug)]
pub struct Phases {
    pub open_ms: f64,
    pub seek_ms: f64,
    pub packet_ms: f64,
    pub decode_ms: f64,
    pub convert_ms: f64,
    pub total_ms: f64,
    /// Bytes physically fetched from storage during this operation.
    pub read_bytes: u64,
    /// Compressed payload bytes consumed (logical).
    pub payload_bytes: u64,
    pub frames_decoded: u32,
    /// ASF packets actually read during a random-access extraction.
    pub packets_read: u32,
    /// True when the ASF Simple Index supplied the seek point.
    pub indexed: bool,
}

/// Bytes actually read from the block device, from `/proc/self/io`.
pub fn physical_read_bytes() -> u64 {
    std::fs::read_to_string("/proc/self/io")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("read_bytes:"))
                .and_then(|l| l.split(':').nth(1))
                .and_then(|v| v.trim().parse().ok())
        })
        .unwrap_or(0)
}

pub fn cpu_ticks() -> u64 {
    let s = match std::fs::read_to_string("/proc/self/stat") {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let tail = match s.rfind(')') {
        Some(i) => &s[i + 1..],
        None => return 0,
    };
    let f: Vec<&str> = tail.split_whitespace().collect();
    let u = f.get(11).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
    let st = f.get(12).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0);
    u + st
}

pub fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|s| {
            s.split_whitespace()
                .nth(1)
                .and_then(|v| v.parse::<u64>().ok())
        })
        .unwrap_or(0)
        * 4
}

/// Drop a file's data from the page cache (`POSIX_FADV_DONTNEED`), so a cold
/// measurement does not depend on whatever ran before it. Needs no privileges.
pub fn evict_file(path: &std::path::Path) {
    use millscale_sys::{consts::*, fs};
    let mut c = path.as_os_str().as_encoded_bytes().to_vec();
    c.push(0);
    if let Ok(fd) = unsafe { fs::openat(AT_FDCWD, c.as_ptr(), O_RDONLY | O_CLOEXEC, 0) } {
        if let Ok(st) = fs::fstatx(fd, 0, STATX_BASIC_STATS) {
            let _ = fs::fadvise(fd, 0, st.stx_size as i64, POSIX_FADV_DONTNEED);
        }
        let _ = fs::close(fd);
    }
}

pub fn percentile(v: &mut [f64], q: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let i = (((v.len() - 1) as f64) * q).round() as usize;
    v[i.min(v.len() - 1)]
}
