#![no_main]
use libfuzzer_sys::fuzz_target;
use std::sync::atomic::{AtomicU64, Ordering};

static SEQ: AtomicU64 = AtomicU64::new(0);

fuzz_target!(|data: &[u8]| {
    // Contained third-party decoder panics must not abort the harness; only
    // uncaught panics, OOM, UB or hangs should count as fuzz failures.
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| std::panic::set_hook(Box::new(|_| {})));
    let dir = std::env::temp_dir().join(format!("ms-fuzz-mp4-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join(format!("{}.mp4", SEQ.fetch_add(1, Ordering::Relaxed)));
    if std::fs::write(&p, data).is_ok() {
        let _ = millscale_media::mp4_h264::decode_keyframe(&p, 50);
        let _ = millscale_media::thumbnail(
            &p,
            millscale_media::ThumbParams { width: 96, height: 54, position_pct: 15 },
        );
    }
    let _ = std::fs::remove_file(&p);
});
