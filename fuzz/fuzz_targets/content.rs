#![no_main]
use libfuzzer_sys::fuzz_target;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

fuzz_target!(|data: &[u8]| {
    // Contained third-party decoder panics must not abort the harness; only
    // uncaught panics, OOM, UB or hangs should count as fuzz failures.
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| std::panic::set_hook(Box::new(|_| {})));
    let dir = std::env::temp_dir().join(format!("ms-fuzz-content-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join(format!("{}", SEQ.fetch_add(1, Ordering::Relaxed)));
    if std::fs::write(&p, data).is_ok() {
        if let Ok(probe) = millscale_content::probe::probe_path(&p) {
            let _ = millscale_content::decode::decode(
                &p,
                &probe,
                128,
                96,
                millscale_content::Quality::Thumb,
            );
        }
        let _ = millscale_content::video::is_video(&p);
    }
    let _ = std::fs::remove_file(&p);
});
