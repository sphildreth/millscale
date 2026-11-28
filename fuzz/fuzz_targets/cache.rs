#![no_main]
use libfuzzer_sys::fuzz_target;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

fuzz_target!(|data: &[u8]| {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("ms-fuzz-cache-{}-{n}", std::process::id()));
    let cache = millscale_content::DiskCache::open(dir.clone(), 1 << 20);
    // Store the fuzz bytes as an entry whose header must be validated before
    // any payload allocation or read.
    let src = std::path::Path::new("/fuzz/source.jpg");
    let key = millscale_content::Key::new(src, 10, 20, 64, 48, 15);
    let hash = format!("{:016x}", key.hash);
    let shard = dir.join(&hash[0..2]);
    let _ = std::fs::create_dir_all(&shard);
    let p = shard.join(format!("{hash}-64x48.mst"));
    if std::fs::write(&p, data).is_ok() {
        let _ = cache.get(&key);
    }
    let _ = std::fs::remove_dir_all(&dir);
});
