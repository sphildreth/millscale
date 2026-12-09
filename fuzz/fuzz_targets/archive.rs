#![no_main]
use libfuzzer_sys::fuzz_target;
use std::sync::atomic::AtomicBool;

fuzz_target!(|data: &[u8]| {
    // Keep extraction budgets tiny so a fuzz hit cannot exhaust the disk.
    let limits = millscale_archive::Limits {
        max_entries: 1_000,
        max_total: 4 << 20,
        max_entry: 1 << 20,
    };
    let base = std::env::temp_dir().join(format!("ms-fuzz-archive-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&base);
    for ext in ["zip", "tar", "tar.gz", "tar.zst", "tar.bz2", "bz2"] {
        let archive = base.join(format!("input.{ext}"));
        if std::fs::write(&archive, data).is_err() {
            continue;
        }
        let dest = base.join(format!("out-{ext}"));
        let _ = std::fs::remove_dir_all(&dest);
        if std::fs::create_dir(&dest).is_err() {
            continue;
        }
        let cancel = AtomicBool::new(false);
        let mut progress = |_: u64, _: u64, _: &str| {};
        let _ = millscale_archive::extract(&archive, &dest, &cancel, limits, &mut progress);
        for index in 0..4 {
            let _ = millscale_archive::read_entry(&archive, index, 1 << 20);
        }
        let selected = base.join(format!("selected-{ext}"));
        let _ = std::fs::remove_dir_all(&selected);
        if std::fs::create_dir(&selected).is_ok() {
            let _ = millscale_archive::extract_selected(
                &archive,
                &selected,
                &[0, 1, 2],
                &cancel,
                limits,
                &mut progress,
            );
            let _ = std::fs::remove_dir_all(&selected);
        }
        let _ = std::fs::remove_dir_all(&dest);
        let _ = std::fs::remove_file(&archive);
    }
    let _ = std::fs::remove_dir_all(&base);
});
