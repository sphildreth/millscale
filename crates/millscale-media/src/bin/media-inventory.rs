//! Read-only inventory: `media-inventory <dir>...`
//! Prints one JSON object per file; never decodes.
use millscale_media::inventory;

fn main() {
    let mut n = 0usize;
    let mut ok = 0usize;
    let mut err = 0usize;
    for dir in std::env::args().skip(1) {
        let rd = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("{dir}: {e}");
                continue;
            }
        };
        let mut paths: Vec<_> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        paths.sort();
        for p in paths {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(
                ext.as_str(),
                "mp4" | "m4v" | "wmv" | "asf" | "mkv" | "avi" | "mov"
            ) {
                continue;
            }
            n += 1;
            match inventory::probe(&p) {
                Ok(i) => {
                    ok += 1;
                    println!(
                        "{{\"path\":{:?},\"container\":\"{}\",\"codec\":\"{}\",\"w\":{},\"h\":{},\"duration_ms\":{},\"streams\":{}}}",
                        p.display().to_string(),
                        i.container,
                        i.codec,
                        i.width,
                        i.height,
                        i.duration_ms,
                        i.video_streams
                    );
                }
                Err(e) => {
                    err += 1;
                    println!(
                        "{{\"path\":{:?},\"error\":\"{}\"}}",
                        p.display().to_string(),
                        e.to_string().replace('"', "'")
                    );
                }
            }
        }
    }
    eprintln!("scanned {n} files, {ok} ok, {err} failed");
}
