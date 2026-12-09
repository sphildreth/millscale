//! One parser for `/proc/self/mounts` and `fstab`-style lines.
//!
//! Mount paths are raw bytes. The kernel escapes spaces, tabs, newlines and
//! backslashes as three-digit octal sequences, so the file itself is ASCII but
//! the decoded path may not be. Returning `PathBuf` from raw bytes keeps a
//! non-UTF-8 mount usable by the sidebar, discovery and Trash containment
//! alike instead of silently replacing bytes with `char`s.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub device: String,
    pub path: PathBuf,
    pub fstype: String,
    pub options: String,
}

/// Parse the fields Millscale uses. Lines with fewer than four fields are
/// skipped; the caller filters by filesystem type.
pub fn parse(text: &str) -> Vec<Mount> {
    let mut out = Vec::new();
    for line in text.lines().take(4096) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split_whitespace();
        let (Some(device), Some(path), Some(fstype), Some(options)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        out.push(Mount {
            device: unescape(device),
            path: path_from_mount(path),
            fstype: fstype.to_string(),
            options: options.to_string(),
        });
    }
    out
}

/// Decode one escaped mount field to raw bytes.
pub fn unescape_bytes(field: &str) -> Vec<u8> {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let digit = |c: u8| (c as char).to_digit(8);
            if let (Some(a), Some(b), Some(c)) = (
                digit(bytes[i + 1]),
                digit(bytes[i + 2]),
                digit(bytes[i + 3]),
            ) {
                out.push((a * 64 + b * 8 + c) as u8);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// Lossy display form for fields that are labels (device names, comments).
pub fn unescape(field: &str) -> String {
    String::from_utf8_lossy(&unescape_bytes(field)).into_owned()
}

/// Decode a mount field into a path without losing non-UTF-8 bytes.
pub fn path_from_mount(field: &str) -> PathBuf {
    PathBuf::from(OsString::from_vec(unescape_bytes(field)))
}

/// The real uid from `/proc/self/status`, used for Trash roots and GVFS.
pub fn current_uid() -> Option<OsString> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("Uid:"))?;
    line.split_whitespace().nth(1).map(std::ffi::OsString::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_escaped_spaces_tabs_and_non_utf8_bytes() {
        let mounts = parse(
            "/dev/sda1 /mnt/a\\040b\\011c ext4 rw,relatime 0 0\n\
             //server/share /mnt/caf\\377 cifs rw 0 0\n\
             short line\n",
        );
        assert_eq!(mounts.len(), 2);
        assert_eq!(mounts[0].path, PathBuf::from("/mnt/a b\tc"));
        assert_eq!(mounts[0].fstype, "ext4");
        assert_eq!(mounts[0].options, "rw,relatime");
        assert_eq!(
            mounts[1].path.as_os_str().as_encoded_bytes(),
            b"/mnt/caf\xff"
        );
        assert_eq!(mounts[1].device, "//server/share");
    }

    #[test]
    fn leaves_a_lone_backslash_and_short_escape_alone() {
        assert_eq!(unescape_bytes("a\\04"), b"a\\04");
        assert_eq!(unescape_bytes("a\\"), b"a\\");
        assert_eq!(unescape("plain"), "plain");
    }
}
