//! Crash marker for an in-flight file operation (MS-34).
//!
//! The undo journal is intentionally in-memory. A durable absolute journal for
//! every filesystem change would be a much larger, privileged write-ahead log;
//! this marker provides the safety property the UI needs: after a kill or
//! restart Millscale never silently presents the previous operation as
//! successful. The operation worker writes the marker before the first change
//! and removes it after the plan reaches a terminal result. A stale marker at
//! startup is reported and removed.
//!
//! The marker contains only the operation kind, source count, pid and start
//! time; it contains no file names or contents.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

const MAX_MARKER: u64 = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    pub pid: u32,
    pub started: u64,
    pub kind: String,
    pub items: usize,
}

/// `$XDG_STATE_HOME/millscale/in-flight-operation.json`, or the user state
/// fallback under `~/.local/state`.
pub fn path() -> Option<PathBuf> {
    if let Some(state) = std::env::var_os("XDG_STATE_HOME") {
        return Some(PathBuf::from(state).join("millscale/in-flight-operation.json"));
    }
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".local/state/millscale/in-flight-operation.json"))
}

/// Mark an operation as in flight. Best effort: a marker write failure must
/// never prevent the user's operation, but it is logged once by the caller.
pub fn mark(kind: &str, items: usize) -> Result<(), String> {
    let Some(path) = path() else {
        return Err("no state directory".into());
    };
    mark_at(&path, kind, items)
}

pub fn clear() {
    if let Some(path) = path() {
        clear_at(&path);
    }
}

/// Return and remove a marker whose process is gone. A live pid (for example a
/// second Millscale instance) is left untouched.
pub fn take_stale() -> Option<Marker> {
    let path = path()?;
    take_stale_at(&path)
}

pub fn mark_at(path: &Path, kind: &str, items: usize) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let body = json!({
        "pid": std::process::id(),
        "started": started,
        "kind": kind,
        "items": items,
    })
    .to_string();
    let tmp = path.with_extension("json.tmp");
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(&tmp)
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    file.write_all(body.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn clear_at(path: &Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("json.tmp"));
}

pub fn take_stale_at(path: &Path) -> Option<Marker> {
    let file = std::fs::File::open(path).ok()?;
    let mut text = String::new();
    if file.take(MAX_MARKER).read_to_string(&mut text).is_err() {
        clear_at(path);
        return None;
    }
    let marker = parse(&text);
    if let Some(marker) = &marker
        && Path::new("/proc").join(marker.pid.to_string()).exists()
    {
        // The owning process is still alive (for example a second instance);
        // leave its marker for that process to clear.
        return None;
    }
    clear_at(path);
    marker
}

fn parse(text: &str) -> Option<Marker> {
    let value: Value = serde_json::from_str(text).ok()?;
    Some(Marker {
        pid: value.get("pid")?.as_u64()?.try_into().ok()?,
        started: value.get("started")?.as_u64()?,
        kind: value.get("kind")?.as_str()?.to_string(),
        items: value.get("items")?.as_u64()?.try_into().ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ms-opjournal-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn marker_round_trips_and_a_dead_pid_is_stale_and_removed() {
        let dir = temp_dir("dead");
        let path = dir.join("state/millscale/in-flight.json");
        mark_at(&path, "copy", 3).unwrap();
        // Rewrite the pid to one that cannot be running.
        let mut value: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        value["pid"] = json!(4_000_000u32);
        std::fs::write(&path, value.to_string()).unwrap();
        let marker = take_stale_at(&path).expect("stale marker");
        assert_eq!(marker.kind, "copy");
        assert_eq!(marker.items, 3);
        assert!(!path.exists(), "stale marker must be removed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_or_malformed_markers_are_not_claimed() {
        let dir = temp_dir("live");
        let path = dir.join("in-flight.json");
        mark_at(&path, "move", 1).unwrap();
        assert!(take_stale_at(&path).is_none(), "current pid is alive");
        assert!(path.exists(), "a live marker is preserved for its worker");
        std::fs::write(&path, "not json").unwrap();
        assert!(take_stale_at(&path).is_none());
        assert!(!path.exists(), "malformed marker is cleared");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_removes_the_marker_and_temp_file() {
        let dir = temp_dir("clear");
        let path = dir.join("in-flight.json");
        mark_at(&path, "trash", 2).unwrap();
        clear_at(&path);
        assert!(!path.exists());
        assert!(!path.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
