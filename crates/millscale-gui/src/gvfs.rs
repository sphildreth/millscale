//! Bounded GVFS connect/disconnect for remote locations (MS-29).
//!
//! Millscale does not implement SMB/SFTP/WebDAV itself. It asks the desktop's
//! GVFS layer (`gio mount`) to create or remove a mount, so credentials are
//! handled by the session's secret service/keyring and GVFS authentication
//! agent. Millscale never receives, stores, prints or writes a password.
//!
//! All work runs on the auxiliary worker; the UI thread only submits a
//! [`Op`] and receives one result. The child is bounded by output caps and a
//! deadline. GVFS mount paths are derived from the URI so a successful mount
//! can be opened immediately.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Hard cap on captured stdout/stderr.
pub const MAX_OUTPUT: usize = 8 * 1024;
/// Deadline for one GVFS operation. A credential prompt may take a moment.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(25);
/// Longest accepted location string.
pub const MAX_TARGET: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Mount,
    Unmount,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub uri: String,
    /// Local GVFS mount path when it could be derived and exists.
    pub path: Option<PathBuf>,
    pub detail: String,
}

/// Validate and normalise a remote location. Only the schemes GVFS/desktop
/// backends provide are accepted. A URI that embeds a password is rejected
/// without echoing it, so no secret can reach a log or status line.
pub fn validate_target(target: &str) -> Result<String, String> {
    let target = target.trim();
    if target.is_empty() {
        return Err("Enter a server location, for example smb://server/share".into());
    }
    if target.len() > MAX_TARGET {
        return Err("The server location is too long".into());
    }
    if target.chars().any(|c| c.is_control() || c == ' ') {
        return Err("The server location contains a space or control character".into());
    }
    let Some((scheme, rest)) = target.split_once("://") else {
        return Err("Use a remote location such as smb://server/share, sftp://host/, dav://host/ or ftp://host/".into());
    };
    let scheme_ok = matches!(scheme, "smb" | "sftp" | "dav" | "davs" | "ftp");
    if !scheme_ok {
        return Err(format!(
            "Unsupported remote scheme “{scheme}”; use smb, sftp, dav, davs or ftp"
        ));
    }
    if rest.is_empty() || rest.starts_with('/') {
        return Err("The location needs a host, for example smb://server/share".into());
    }
    let authority = rest.split('/').next().unwrap_or(rest);
    if authority.is_empty() {
        return Err("The location needs a host".into());
    }
    if let Some((userinfo, _host)) = authority.rsplit_once('@')
        && userinfo.contains(':')
    {
        return Err(
            "Passwords in the location are not accepted; GVFS will ask through the desktop keyring"
                .into(),
        );
    }
    Ok(format!("{scheme}://{rest}"))
}

/// Validate any remote location a desktop launch may pass. GVFS-backed file
/// managers use the same bounded rules for server locations; `mtp://` and
/// `gphoto2://` are device locations and may use a device path instead of a
/// host. Credentials are never accepted and the raw target is never echoed.
pub fn validate_remote(target: &str) -> Result<String, String> {
    let target = target.trim();
    if target.is_empty() {
        return Err("Enter a server location, for example smb://server/share".into());
    }
    if target.len() > MAX_TARGET {
        return Err("The server location is too long".into());
    }
    if target.chars().any(|c| c.is_control() || c == ' ') {
        return Err("The server location contains a space or control character".into());
    }
    let Some((scheme, rest)) = target.split_once("://") else {
        return Err(
            "Use a remote location such as smb://server/share, sftp://host/, mtp://[usb:...]/"
                .into(),
        );
    };
    match scheme {
        "smb" | "sftp" | "dav" | "davs" | "ftp" => validate_target(target),
        "mtp" | "gphoto2" => {
            if rest.is_empty() || rest.starts_with('/') {
                return Err("The device location needs a GVFS device path".into());
            }
            let authority = rest.split('/').next().unwrap_or(rest);
            if let Some((userinfo, _host)) = authority.rsplit_once('@')
                && userinfo.contains(':')
            {
                return Err(
                    "Passwords in the location are not accepted; GVFS will ask through the desktop keyring"
                        .into(),
                );
            }
            Ok(format!("{scheme}://{rest}"))
        }
        _ => Err(format!(
            "Unsupported remote location scheme “{scheme}”; use smb, sftp, dav, davs, ftp, mtp or gphoto2"
        )),
    }
}

/// GVFS root for the current user.
pub fn root() -> Option<PathBuf> {
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        let p = PathBuf::from(runtime).join("gvfs");
        if p.is_dir() {
            return Some(p);
        }
    }
    let uid = crate::mounts::current_uid()?;
    let p = PathBuf::from("/run/user").join(uid).join("gvfs");
    p.is_dir().then_some(p)
}

/// Best-effort local directory for a remote URI. GVFS uses scheme-specific
/// names; `None` means the mount succeeded but its path could not be derived.
pub fn path_for_uri(uri: &str) -> Option<PathBuf> {
    let root = root()?;
    let (scheme, rest) = uri.split_once("://")?;
    let authority = rest.split('/').next().unwrap_or(rest);
    let (user, host) = match authority.rsplit_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, authority),
    };
    if host.is_empty() {
        return None;
    }
    let share = rest.split('/').nth(1).filter(|s| !s.is_empty());
    let name = match scheme {
        "smb" => share.map(|s| format!("smb-share:server={host},share={s}"))?,
        "sftp" => match user {
            Some(user) => format!("sftp:host={host},user={user}"),
            None => format!("sftp:host={host}"),
        },
        "dav" => format!("dav:host={host}"),
        "davs" => format!("davs:host={host}"),
        "ftp" => format!("ftp:host={host}"),
        _ => return None,
    };
    Some(root.join(name))
}

/// Reverse a GVFS mount directory name into a remote URI for disconnect.
/// Only schemes this module creates are recognised; a manual mount path is not
/// guessed.
pub fn path_to_uri(path: &Path) -> Option<String> {
    let root = root()?;
    let rel = path.strip_prefix(&root).ok()?;
    let name = rel.components().next()?.as_os_str().to_str()?;
    let fields = |text: &str| {
        text.split(',')
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<std::collections::HashMap<_, _>>()
    };
    if let Some(rest) = name.strip_prefix("smb-share:") {
        let f = fields(rest);
        let host = f.get("server")?;
        let share = f.get("share")?;
        return Some(format!("smb://{host}/{share}"));
    }
    for (prefix, scheme) in [
        ("sftp:", "sftp"),
        ("dav:", "dav"),
        ("davs:", "davs"),
        ("ftp:", "ftp"),
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            let f = fields(rest);
            let host = f.get("host")?;
            let user = f.get("user");
            return Some(match user {
                Some(user) => format!("{scheme}://{user}@{host}/"),
                None => format!("{scheme}://{host}/"),
            });
        }
    }
    None
}

/// Run one GVFS operation. Blocking; call only on a worker.
pub fn run(op: Op, target: &str) -> Result<Outcome, String> {
    run_with("gio", op, target, DEFAULT_TIMEOUT)
}

/// Testable runner with an explicit program path.
pub fn run_with(program: &str, op: Op, target: &str, timeout: Duration) -> Result<Outcome, String> {
    let uri = validate_target(target)?;
    let mut cmd = Command::new(program);
    cmd.arg("mount");
    if op == Op::Unmount {
        cmd.arg("-u");
    }
    cmd.arg(&uri)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "GVFS tools are not installed (the “gio” command is missing)".to_string()
        } else {
            format!("Could not start the GVFS mount helper: {e}")
        }
    })?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                timed_out = true;
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => {
                let _ = child.kill();
                break None;
            }
        }
    };
    let _ = child.wait();
    let out = stdout.and_then(|h| h.join().ok()).unwrap_or_default();
    let err = stderr.and_then(|h| h.join().ok()).unwrap_or_default();
    let detail = String::from_utf8_lossy(&out).trim().to_string();
    if timed_out {
        return Err(format!(
            "Connecting to {uri} timed out; check the network and any credential prompt"
        ));
    }
    match status {
        Some(s) if s.success() => {
            let path = path_for_uri(&uri).filter(|p| p.is_dir());
            Ok(Outcome { uri, path, detail })
        }
        _ => {
            let message = String::from_utf8_lossy(&err).trim().to_string();
            Err(if message.is_empty() {
                format!("GVFS could not connect to {uri}")
            } else {
                // GVFS errors name the host/share but not a password; the URI
                // was validated to contain no password.
                format!("GVFS: {message}")
            })
        }
    }
}

fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> Option<std::thread::JoinHandle<Vec<u8>>> {
    pipe.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if buf.len() < MAX_OUTPUT {
                            let room = MAX_OUTPUT - buf.len();
                            buf.extend_from_slice(&chunk[..n.min(room)]);
                        }
                    }
                }
            }
            buf
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn rejects_passwords_and_unsupported_schemes_without_echoing_the_secret() {
        let err = validate_target("smb://user:hunter2@server/share").unwrap_err();
        assert!(!err.contains("hunter2"));
        assert!(err.contains("keyring"));
        assert!(validate_target("http://server/x").is_err());
        assert!(validate_target("smb://").is_err());
        assert!(validate_target("smb:///share").is_err());
        assert!(validate_target("smb://server/share").is_ok());
        assert_eq!(
            validate_target(" sftp://me@host/ ").unwrap(),
            "sftp://me@host/"
        );
    }

    #[test]
    fn derives_and_reverses_gvfs_paths() {
        let saved = std::env::var_os("XDG_RUNTIME_DIR");
        let root = std::env::temp_dir().join(format!(
            "ms-gvfs-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("gvfs")).unwrap();
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", &root) };
        let smb = path_for_uri("smb://server/share name").unwrap();
        assert_eq!(
            smb,
            root.join("gvfs/smb-share:server=server,share=share name")
        );
        assert_eq!(
            path_to_uri(&smb).as_deref(),
            Some("smb://server/share name")
        );
        let sftp = path_for_uri("sftp://me@host/").unwrap();
        assert_eq!(sftp, root.join("gvfs/sftp:host=host,user=me"));
        assert_eq!(path_to_uri(&sftp).as_deref(), Some("sftp://me@host/"));
        // Restore rather than leaking the test environment into other tests.
        unsafe {
            match saved {
                Some(v) => std::env::set_var("XDG_RUNTIME_DIR", v),
                None => std::env::remove_var("XDG_RUNTIME_DIR"),
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn remote_validation_accepts_device_locations_and_rejects_passwords() {
        assert_eq!(
            validate_remote("mtp://[usb:001,002]/").unwrap(),
            "mtp://[usb:001,002]/"
        );
        assert!(validate_remote("gphoto2://camera/").is_ok());
        let err = validate_remote("mtp://user:secret@device/").unwrap_err();
        assert!(!err.contains("secret"));
        assert!(validate_remote("http://server/x").is_err());
        assert!(validate_remote("smb://user:secret@server/share").is_err());
        assert!(validate_remote("smb://server/share").is_ok());
    }

    #[test]
    fn fake_gio_success_and_failure_are_bounded() {
        let dir = std::env::temp_dir().join(format!(
            "ms-gvfs-run-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("gio-ok");
        std::fs::write(
            &ok,
            "#!/bin/sh\nprintf '%s\\n' \"$*\" > \"$0.args\"\nexit 0\n",
        )
        .unwrap();
        let bad = dir.join("gio-bad");
        std::fs::write(&bad, "#!/bin/sh\necho 'no such server' >&2\nexit 1\n").unwrap();
        for p in [&ok, &bad] {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        run_with(
            ok.to_str().unwrap(),
            Op::Mount,
            "smb://server/share",
            Duration::from_secs(2),
        )
        .unwrap();
        let args = PathBuf::from(format!("{}.args", ok.display()));
        assert_eq!(
            std::fs::read_to_string(args).unwrap().trim(),
            "mount smb://server/share"
        );
        let err = run_with(
            bad.to_str().unwrap(),
            Op::Unmount,
            "sftp://host/",
            Duration::from_secs(2),
        )
        .unwrap_err();
        assert!(err.contains("no such server"), "{err}");
        let slow = dir.join("gio-slow");
        std::fs::write(&slow, "#!/bin/sh\nsleep 0.4\n").unwrap();
        std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755)).unwrap();
        let err = run_with(
            slow.to_str().unwrap(),
            Op::Mount,
            "dav://host/",
            Duration::from_millis(150),
        )
        .unwrap_err();
        assert!(err.contains("timed out"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
