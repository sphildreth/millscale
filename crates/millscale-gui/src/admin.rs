//! Privileged file operations through PolicyKit (MS-34).
//!
//! Millscale never implements its own setuid helper. For an explicit admin
//! action it runs a fixed system tool through `pkexec`, which asks the desktop
//! PolicyKit agent for authorization. Arguments are built as an argv vector
//! (never a shell), paths must be absolute and the mode/owner syntax is
//! validated before anything is spawned.
//!
//! This module currently covers mode and owner changes. Privileged rename/
//! delete and ACL/xattr editing are separate slices; nothing here silently
//! escalates a normal operation.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const MAX_OUTPUT: usize = 16 * 1024;
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// The move target must not exist yet; `mv -n` would silently do nothing.
    TargetAbsent(PathBuf),
    /// Only a non-directory may be removed by the admin delete path.
    NotADirectory(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Capture {
    /// Old ACL text from `getfacl -cp`.
    Acl,
    /// Old value of one `user.*` xattr, if present.
    Xattr(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub label: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub check: Option<Check>,
    pub capture: Option<Capture>,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub detail: String,
    /// Inverse action captured before the change, when a safe one exists.
    pub inverse: Option<crate::ops::Undo>,
}

impl Request {
    /// The executable PolicyKit will authorize. The real system tool, not a
    /// shell, so no quoting/interpolation is possible.
    pub fn pkexec(&self) -> Request {
        let mut args = Vec::with_capacity(self.args.len() + 1);
        args.push(self.program.display().to_string());
        args.extend(self.args.iter().cloned());
        Request {
            label: self.label.clone(),
            program: PathBuf::from("/usr/bin/pkexec"),
            args,
            check: None,
            capture: None,
        }
    }
}

/// Validate an absolute path for a privileged operation.
pub fn validate_path(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("Administrator operations require an absolute path".into());
    }
    if path.as_os_str().as_encoded_bytes().contains(&0) {
        return Err("The path contains a NUL byte".into());
    }
    Ok(())
}

/// `000`-`777` only. Setuid/setgid/sticky are deliberately not offered.
pub fn validate_mode(text: &str) -> Result<u32, String> {
    let text = text.trim();
    if text.len() != 3 || !text.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
        return Err("Enter a three-digit octal mode between 000 and 777".into());
    }
    u32::from_str_radix(text, 8).map_err(|_| "Invalid mode".into())
}

/// `user` or `user:group`; names/ids only, no spaces, no leading dash.
pub fn validate_owner(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.len() > 128 || text.starts_with('-') {
        return Err("Enter owner or owner:group".into());
    }
    if !text
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':' | b'@'))
    {
        return Err("Owner/group contains unsupported characters".into());
    }
    if text.matches(':').count() > 1 {
        return Err("Use owner:group with at most one colon".into());
    }
    Ok(text.to_string())
}

pub fn chmod(path: &Path, mode: &str) -> Result<Request, String> {
    validate_path(path)?;
    let mode = validate_mode(mode)?;
    Ok(Request {
        label: format!("Change mode of {}", path.display()),
        program: PathBuf::from("/usr/bin/chmod"),
        args: vec![
            format!("{mode:03o}"),
            "--".into(),
            path.display().to_string(),
        ],
        check: None,
        capture: None,
    })
}

pub fn chown(path: &Path, owner: &str) -> Result<Request, String> {
    validate_path(path)?;
    let owner = validate_owner(owner)?;
    Ok(Request {
        label: format!("Change owner of {}", path.display()),
        program: PathBuf::from("/usr/bin/chown"),
        args: vec![owner, "--".into(), path.display().to_string()],
        check: None,
        capture: None,
    })
}

fn validate_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err("Enter a file name without a slash, “.” or “..”".into());
    }
    if name.len() > 255 {
        return Err("The new name is too long".into());
    }
    Ok(name)
}

/// Rename one admin-owned entry in place. `mv --no-clobber` prevents an
/// accidental overwrite; the worker pre-checks the target as well.
pub fn rename(path: &Path, new_name: &str) -> Result<Request, String> {
    validate_path(path)?;
    let name = validate_name(new_name)?;
    let parent = path
        .parent()
        .ok_or_else(|| "The item has no parent directory".to_string())?;
    let target = parent.join(name);
    Ok(Request {
        label: format!("Rename {} to {name}", path.display()),
        program: PathBuf::from("/usr/bin/mv"),
        args: vec![
            "--no-clobber".into(),
            "--".into(),
            path.display().to_string(),
            target.display().to_string(),
        ],
        check: Some(Check::TargetAbsent(target)),
        capture: None,
    })
}

/// Permanently remove one non-directory as administrator. Directories are
/// refused: a recursive privileged delete is not offered by this path.
pub fn delete(path: &Path) -> Result<Request, String> {
    validate_path(path)?;
    Ok(Request {
        label: format!("Delete {} as administrator", path.display()),
        program: PathBuf::from("/usr/bin/rm"),
        args: vec!["-f".into(), "--".into(), path.display().to_string()],
        check: Some(Check::NotADirectory(path.to_path_buf())),
        capture: None,
    })
}

fn validate_acl(spec: &str) -> Result<&str, String> {
    if spec != spec.trim() {
        return Err("The ACL entry must not start or end with whitespace".into());
    }
    let spec = spec.trim();
    if spec.is_empty() || spec.len() > 512 {
        return Err("Enter an ACL entry such as u:alice:rw or g:users:rx".into());
    }
    if spec
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err("The ACL entry contains unsupported whitespace or control characters".into());
    }
    for entry in spec.split(',') {
        let mut parts = entry.split(':');
        let tag = parts.next().unwrap_or_default();
        if !matches!(tag, "u" | "g" | "o" | "m" | "d") {
            return Err("ACL entries must start with u:, g:, o:, m: or d:".into());
        }
        let rest: Vec<&str> = parts.collect();
        if rest.is_empty() {
            return Err("An ACL entry needs a name or permissions".into());
        }
    }
    Ok(spec)
}

fn validate_xattr(name: &str, value: &str) -> Result<(), String> {
    if name != name.trim() {
        return Err("The extended-attribute name must not contain surrounding whitespace".into());
    }
    let name = name.trim();
    if !name.starts_with("user.") {
        return Err("Only user.* extended attributes may be edited".into());
    }
    if name.len() > 240
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err("Invalid extended-attribute name".into());
    }
    if value.len() > 1024 || value.contains('\0') {
        return Err("The extended-attribute value is too long or contains NUL".into());
    }
    Ok(())
}

pub fn setfacl(path: &Path, spec: &str) -> Result<Request, String> {
    validate_path(path)?;
    let spec = validate_acl(spec)?;
    Ok(Request {
        label: format!("Edit ACL of {}", path.display()),
        program: PathBuf::from("/usr/bin/setfacl"),
        args: vec![
            "-m".into(),
            spec.into(),
            "--".into(),
            path.display().to_string(),
        ],
        check: None,
        capture: Some(Capture::Acl),
    })
}

pub fn setxattr(path: &Path, name: &str, value: &str) -> Result<Request, String> {
    validate_path(path)?;
    validate_xattr(name, value)?;
    Ok(Request {
        label: format!("Set extended attribute {name} on {}", path.display()),
        program: PathBuf::from("/usr/bin/setfattr"),
        args: vec![
            "-n".into(),
            name.into(),
            "-v".into(),
            value.into(),
            "--".into(),
            path.display().to_string(),
        ],
        check: None,
        capture: Some(Capture::Xattr(name.to_string())),
    })
}

pub fn remove_xattr(path: &Path, name: &str) -> Result<Request, String> {
    validate_path(path)?;
    validate_xattr(name, "")?;
    Ok(Request {
        label: format!("Remove extended attribute {name} from {}", path.display()),
        program: PathBuf::from("/usr/bin/setfattr"),
        args: vec![
            "-x".into(),
            name.into(),
            "--".into(),
            path.display().to_string(),
        ],
        check: None,
        capture: None,
    })
}

/// Run one admin request through pkexec. Blocking; call only on a worker.
pub fn run(request: &Request) -> Result<Outcome, String> {
    match &request.check {
        Some(Check::TargetAbsent(target)) => {
            if std::fs::symlink_metadata(target).is_ok() {
                return Err(format!("{} already exists", target.display()));
            }
        }
        Some(Check::NotADirectory(path)) => match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => {
                return Err(
                    "Administrator delete refuses directories; remove files individually".into(),
                );
            }
            Ok(_) => {}
            Err(e) => return Err(format!("{}: {e}", path.display())),
        },
        None => {}
    }
    let captured = match &request.capture {
        Some(Capture::Acl) => capture_acl(Path::new(
            request.args.last().map(String::as_str).unwrap_or_default(),
        )),
        Some(Capture::Xattr(name)) => capture_xattr(
            Path::new(request.args.last().map(String::as_str).unwrap_or_default()),
            name,
        ),
        None => None,
    };
    let escalated = request.pkexec();
    let detail = run_argv(&escalated.program, &escalated.args, DEFAULT_TIMEOUT)?;
    let inverse = captured.and_then(|captured| match captured {
        Captured::Acl(acl) => Some(crate::ops::Undo::AdminAcl {
            path: PathBuf::from(request.args.last()?),
            acl,
        }),
        Captured::Xattr {
            name,
            value: Some(value),
        } => {
            let req = setxattr(Path::new(request.args.last()?), &name, &value).ok()?;
            let esc = req.pkexec();
            Some(crate::ops::Undo::AdminCommand {
                label: req.label,
                program: esc.program,
                args: esc.args,
            })
        }
        Captured::Xattr { name, value: None } => {
            let req = remove_xattr(Path::new(request.args.last()?), &name).ok()?;
            let esc = req.pkexec();
            Some(crate::ops::Undo::AdminCommand {
                label: req.label,
                program: esc.program,
                args: esc.args,
            })
        }
    });
    Ok(Outcome { detail, inverse })
}

enum Captured {
    Acl(String),
    Xattr { name: String, value: Option<String> },
}

fn capture_acl(path: &Path) -> Option<Captured> {
    let out = run_argv(
        Path::new("/usr/bin/getfacl"),
        &["-cp".into(), "--".into(), path.display().to_string()],
        Duration::from_secs(10),
    )
    .ok()?;
    (!out.is_empty()).then_some(Captured::Acl(out))
}

fn capture_xattr(path: &Path, name: &str) -> Option<Captured> {
    let out = run_argv(
        Path::new("/usr/bin/getfattr"),
        &[
            "--only-values".into(),
            "-n".into(),
            name.into(),
            "--".into(),
            path.display().to_string(),
        ],
        Duration::from_secs(10),
    );
    match out {
        Ok(value) => Some(Captured::Xattr {
            name: name.to_string(),
            value: Some(value),
        }),
        Err(_) => Some(Captured::Xattr {
            name: name.to_string(),
            value: None,
        }),
    }
}

/// Run a fixed argv with a deadline. Public for the undo journal; the caller
/// must already have built a safe program/argument vector.
pub fn run_argv(program: &Path, args: &[String], timeout: Duration) -> Result<String, String> {
    run_with(program, args, timeout)
}

fn run_with(program: &Path, args: &[String], timeout: Duration) -> Result<String, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "PolicyKit (pkexec) is not installed".to_string()
            } else {
                format!("Could not start {}: {e}", program.display())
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
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => {
                let _ = child.kill();
                break None;
            }
        }
    };
    let _ = child.wait();
    let out = stdout.and_then(|h| h.join().ok()).unwrap_or_default();
    let err = stderr.and_then(|h| h.join().ok()).unwrap_or_default();
    if timed_out {
        return Err("The administrator operation timed out".into());
    }
    match status {
        Some(s) if s.success() => Ok(String::from_utf8_lossy(&out).trim().to_string()),
        _ => {
            let message = String::from_utf8_lossy(&err).trim().to_string();
            Err(if message.is_empty() {
                "The administrator operation failed".into()
            } else {
                message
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

    #[test]
    fn validation_rejects_non_octal_modes_and_bad_owners() {
        assert_eq!(validate_mode("755").unwrap(), 0o755);
        assert!(validate_mode("888").is_err());
        assert!(validate_mode("7").is_err());
        assert!(validate_mode("4755").is_err());
        assert_eq!(validate_owner("alice").unwrap(), "alice");
        assert_eq!(validate_owner("1000:1000").unwrap(), "1000:1000");
        assert!(validate_owner("-root").is_err());
        assert!(validate_owner("a b").is_err());
        assert!(validate_owner("a:b:c").is_err());
    }

    #[test]
    fn requests_use_fixed_system_tools_and_absolute_paths() {
        let req = chmod(Path::new("/tmp/x"), "640").unwrap();
        assert_eq!(req.program, PathBuf::from("/usr/bin/chmod"));
        assert_eq!(req.args, vec!["640", "--", "/tmp/x"]);
        assert!(req.check.is_none());
        let escalated = req.pkexec();
        assert_eq!(escalated.program, PathBuf::from("/usr/bin/pkexec"));
        assert_eq!(
            escalated.args,
            vec!["/usr/bin/chmod", "640", "--", "/tmp/x"]
        );
        let req = chown(Path::new("/tmp/x"), "alice:users").unwrap();
        assert_eq!(req.args, vec!["alice:users", "--", "/tmp/x"]);
        assert!(chmod(Path::new("relative"), "600").is_err());
        let req = rename(Path::new("/tmp/old"), "new name").unwrap();
        assert_eq!(req.args[0], "--no-clobber");
        assert!(matches!(req.check, Some(Check::TargetAbsent(_))));
        let req = delete(Path::new("/tmp/x")).unwrap();
        assert_eq!(req.args, vec!["-f", "--", "/tmp/x"]);
        assert!(matches!(req.check, Some(Check::NotADirectory(_))));
        assert!(rename(Path::new("/tmp/x"), "a/b").is_err());
    }

    #[test]
    fn acl_and_xattr_requests_validate_names_and_capture_state() {
        let req = setfacl(Path::new("/tmp/x"), "u:alice:rw").unwrap();
        assert_eq!(req.program, PathBuf::from("/usr/bin/setfacl"));
        assert_eq!(req.args, vec!["-m", "u:alice:rw", "--", "/tmp/x"]);
        assert!(matches!(req.capture, Some(Capture::Acl)));
        assert!(setfacl(Path::new("/tmp/x"), "bad").is_err());
        assert!(setfacl(Path::new("/tmp/x"), "u:alice:rw\n").is_err());

        let req = setxattr(Path::new("/tmp/x"), "user.comment", "hello").unwrap();
        assert_eq!(
            req.args,
            vec!["-n", "user.comment", "-v", "hello", "--", "/tmp/x"]
        );
        assert!(setxattr(Path::new("/tmp/x"), "security.selinux", "x").is_err());
        let req = remove_xattr(Path::new("/tmp/x"), "user.comment").unwrap();
        assert_eq!(req.args, vec!["-x", "user.comment", "--", "/tmp/x"]);

        let dir = std::env::temp_dir().join(format!(
            "ms-admin-capture-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("f");
        std::fs::write(&file, b"x").unwrap();
        if std::process::Command::new("getfacl")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("skipped: getfacl is not installed");
        } else {
            match capture_acl(&file) {
                Some(Captured::Acl(text)) => assert!(!text.is_empty()),
                _ => panic!("ACL capture should succeed on a readable file"),
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prechecks_refuse_an_existing_target_and_a_directory_delete() {
        let dir = std::env::temp_dir().join(format!(
            "ms-admin-check-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("one");
        std::fs::write(&file, b"x").unwrap();
        let target = dir.join("two");
        std::fs::write(&target, b"y").unwrap();
        let req = rename(&file, "two").unwrap();
        let err = run(&req).unwrap_err();
        assert!(err.contains("already exists"), "{err}");
        let req = delete(&dir).unwrap();
        let err = run(&req).unwrap_err();
        assert!(err.contains("refuses directories"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fake_pkexec_success_and_error_are_bounded() {
        run_with(
            Path::new("/bin/true"),
            &["ignored".into()],
            Duration::from_secs(2),
        )
        .unwrap();
        let err = run_with(
            Path::new("/bin/sh"),
            &["-c".into(), "echo 'Not authorized' >&2; exit 1".into()],
            Duration::from_secs(2),
        )
        .unwrap_err();
        assert!(err.contains("Not authorized"), "{err}");
    }
}
