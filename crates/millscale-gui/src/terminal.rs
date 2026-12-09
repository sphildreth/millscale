//! Terminal launch without a shell.
//!
//! The working directory is process state (`Command::current_dir`), never a
//! command-line fragment. Millscale does not evaluate shell syntax, and the
//! fallback list simply starts the desktop terminal with its normal login
//! shell. A user override is a single absolute executable path.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Detection order for desktops that do not provide `xdg-terminal-exec`.
const CANDIDATES: &[&str] = &[
    "xdg-terminal-exec",
    "x-terminal-emulator",
    "gnome-terminal",
    "konsole",
    "xfce4-terminal",
    "kitty",
    "alacritty",
    "foot",
    "xterm",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub dir: PathBuf,
}

/// Find an executable on PATH. Callers run this on a worker, never during
/// layout or hit-testing.
pub fn find_terminal(override_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = override_path {
        return p.is_absolute().then(|| p.to_path_buf());
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for name in CANDIDATES {
            let candidate = dir.join(name);
            if is_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Resolve a configured program name without a shell. An absolute path is
/// used as written; a bare name is searched on `PATH`. Names containing a
/// slash but not absolute are rejected rather than resolved against the
/// process's current directory.
pub fn find_executable(name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    if path.is_absolute() {
        return is_executable(path).then(|| path.to_path_buf());
    }
    if name.is_empty() || name.contains('/') {
        return None;
    }
    let search = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&search) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

/// Spawn the terminal with the directory as its working directory. The child
/// inherits the user's environment and starts the system-configured shell.
pub fn spawn_in(dir: &Path, override_path: Option<&Path>) -> Result<Launch, String> {
    if !dir.is_absolute() {
        return Err(format!("not an absolute directory: {}", dir.display()));
    }
    if !dir.is_dir() {
        return Err(format!("not a directory: {}", dir.display()));
    }
    let program = find_terminal(override_path).ok_or_else(|| {
        if override_path.is_some() {
            "the configured terminal is not an absolute executable".to_string()
        } else {
            "no terminal emulator found. Install xdg-terminal-exec or set one in Settings"
                .to_string()
        }
    })?;
    let mut cmd = Command::new(&program);
    cmd.current_dir(dir);
    // A terminal is an interactive desktop application. Do not leak the
    // launcher's stdio handles into it, and never build a shell string.
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::null());
    match cmd.spawn() {
        Ok(_) => Ok(Launch {
            program,
            dir: dir.to_path_buf(),
        }),
        Err(e) => Err(format!("cannot start {}: {e}", program.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn launches_configured_terminal_with_safe_working_directory() {
        let dir = std::env::temp_dir().join(format!(
            "ms-term-{} with space $() ; quote'",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("fake-terminal");
        let log = dir.join("fake-terminal.cwd");
        // Sentinel written last: `pwd > file` can be observed as an existing but
        // still-empty file, and the fake terminal is a real child we cannot
        // wait on because `spawn_in` returns its handle. The old 1 s budget with
        // an unconditional `read_to_string(...).unwrap()` failed as a confusing
        // "No such file or directory" whenever the scheduler was busy.
        std::fs::write(&fake, b"#!/bin/sh\npwd > \"$0.cwd\"\n: > \"$0.done\"\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let launch = spawn_in(&dir, Some(&fake)).unwrap();
        assert_eq!(launch.program, fake);
        let done = dir.join("fake-terminal.done");
        let mut launched = false;
        for _ in 0..3_000 {
            if done.exists() {
                launched = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            launched,
            "the fake terminal never completed within 30 s of spawning it; the test host was \
             too loaded to judge terminal hand-off"
        );
        assert_eq!(
            std::fs::read_to_string(&log).unwrap().trim(),
            dir.display().to_string(),
            "the terminal must start in the requested directory"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_relative_override_and_missing_directory() {
        let dir = std::env::temp_dir();
        assert!(spawn_in(&dir, Some(Path::new("fake-terminal"))).is_err());
        assert!(spawn_in(Path::new("/definitely/not/a/dir"), None).is_err());
    }
}
