//! Bounded reader for the freedesktop recent-files list (XBEL).
//!
//! GTK and most desktops append recently used files to
//! `$XDG_DATA_HOME/recently-used.xbel`. Millscale only reads the local
//! `file://` bookmarks and never writes, deletes or rewrites the list. The
//! reader is called on the auxiliary sidebar worker, never on the UI thread,
//! and caps both the input and the number of entries it returns.

use std::io::Read;
use std::path::PathBuf;

use crate::x11::uri_to_path;

/// Hard cap on the XBEL bytes read.
pub const MAX_BYTES: u64 = 1024 * 1024;
/// Maximum recent entries returned to the sidebar.
pub const MAX_ENTRIES: usize = 10;
/// Maximum Recent-tab entries. The XBEL input is still bounded by MAX_BYTES.
pub const TAB_ENTRIES: usize = 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    pub path: PathBuf,
    pub label: String,
}

/// Load the recent list from the XDG data location. A missing, unreadable or
/// malformed file yields an empty list; this is a convenience section, not a
/// source of truth.
pub fn load() -> Vec<Recent> {
    let Some(path) = xbel_path() else {
        return Vec::new();
    };
    load_from(&path)
}

/// Read the bounded XBEL list for the browseable Recent tab. Kept separate
/// from the sidebar's ten-entry convenience list.
pub fn load_tab() -> Vec<Recent> {
    let Some(path) = xbel_path() else {
        return Vec::new();
    };
    load_from_capped(&path, TAB_ENTRIES)
}

pub fn load_from(path: &std::path::Path) -> Vec<Recent> {
    load_from_capped(path, MAX_ENTRIES)
}

fn load_from_capped(path: &std::path::Path, cap: usize) -> Vec<Recent> {
    let Ok(file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let mut text = String::new();
    if file.take(MAX_BYTES).read_to_string(&mut text).is_err() {
        return Vec::new();
    }
    if cap == MAX_ENTRIES {
        parse(&text)
    } else {
        parse_capped(&text, cap)
    }
}

fn xbel_path() -> Option<PathBuf> {
    if let Some(data) = std::env::var_os("XDG_DATA_HOME") {
        let p = PathBuf::from(data).join("recently-used.xbel");
        if p.is_file() {
            return Some(p);
        }
    }
    let home = std::env::var_os("HOME")?;
    let p = PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("recently-used.xbel");
    p.is_file().then_some(p)
}

/// Parse `<bookmark href="file:///...">` elements. XBEL is XML, but the recent
/// list is machine-generated; a small, bounded attribute scan handles it
/// without adding an XML dependency and tolerates unknown elements.
pub fn parse(text: &str) -> Vec<Recent> {
    parse_capped(text, MAX_ENTRIES)
}

fn parse_capped(text: &str, cap: usize) -> Vec<Recent> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<bookmark") {
        rest = &rest[start + "<bookmark".len()..];
        let Some(end) = rest.find('>') else {
            break;
        };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        let Some(href) = attribute(tag, "href") else {
            continue;
        };
        let Some(path) = uri_to_path(&decode_entities(href)) else {
            continue;
        };
        let label = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| path.display().to_string());
        if out.iter().any(|r: &Recent| r.path == path) {
            continue;
        }
        out.push(Recent { path, label });
    }
    // XBEL appends the newest bookmark; show newest first, capped.
    out.reverse();
    out.truncate(cap);
    out
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn decode_entities(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let Some(end) = rest.find(';') else {
            out.push_str(rest);
            return out;
        };
        let entity = &rest[1..end];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                if let Ok(code) = u32::from_str_radix(&entity[2..], 16)
                    && let Some(ch) = char::from_u32(code)
                {
                    out.push(ch);
                }
            }
            _ if entity.starts_with('#') => {
                if let Ok(code) = entity[1..].parse::<u32>()
                    && let Some(ch) = char::from_u32(code)
                {
                    out.push(ch);
                }
            }
            _ => {
                out.push('&');
                out.push_str(entity);
                out.push(';');
            }
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    #[test]
    fn parses_local_file_bookmarks_newest_first_and_skips_remote() {
        let text = r#"<?xml version="1.0"?>
<xbel>
 <bookmark href="file:///tmp/one%20two.txt" added="2026-12-09T10:00:00Z"/>
 <bookmark href="sftp://host/remote.txt" added="2026-12-09T11:00:00Z"/>
 <bookmark href="file:///tmp/caf%C3%A9.txt" added="2026-12-09T12:00:00Z"/>
 <bookmark href="file:///tmp/a&amp;b.txt" added="2026-12-09T13:00:00Z"/>
</xbel>"#;
        let items = parse(text);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].path, PathBuf::from("/tmp/a&b.txt"));
        assert_eq!(items[1].path, PathBuf::from("/tmp/café.txt"));
        assert_eq!(items[2].path, PathBuf::from("/tmp/one two.txt"));
    }

    #[test]
    fn tab_reader_honours_its_explicit_cap_and_file_argument() {
        let root = std::env::temp_dir().join(format!(
            "ms-recents-tab-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("recently-used.xbel");
        let mut text = String::from("<xbel>");
        for i in 0..20 {
            text.push_str(&format!("<bookmark href=\"file:///tmp/r{i}\"/>"));
        }
        text.push_str("</xbel>");
        std::fs::write(&path, text).unwrap();
        let items = load_from_capped(&path, 12);
        assert_eq!(items.len(), 12);
        assert_eq!(items[0].path, PathBuf::from("/tmp/r19"));
        assert!(load_from_capped(&path, 0).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn caps_entries_and_deduplicates() {
        let mut text = String::from("<xbel>");
        for i in 0..30 {
            text.push_str(&format!("<bookmark href=\"file:///tmp/f{i}.txt\"/>"));
        }
        text.push_str("<bookmark href=\"file:///tmp/f0.txt\"/>");
        text.push_str("</xbel>");
        let items = parse(&text);
        assert_eq!(items.len(), MAX_ENTRIES);
        assert_eq!(items[0].path, PathBuf::from("/tmp/f29.txt"));
    }

    #[test]
    fn malformed_input_is_empty_or_partial_without_panicking() {
        assert!(parse("").is_empty());
        assert!(parse("<bookmark").is_empty());
        assert!(parse("<bookmark href=\"http://x/y\"/>").is_empty());
        assert_eq!(parse("<bookmark href=\"file:///tmp/%zz\"/>").len(), 0);
    }

    #[test]
    fn preserves_non_utf8_file_uris() {
        let bytes = b"/tmp/ms-rec-\xff.txt";
        let uri = crate::x11::path_to_uri(std::path::Path::new(&std::ffi::OsString::from_vec(
            bytes.to_vec(),
        )));
        let text = format!("<bookmark href=\"{uri}\"/>");
        let items = parse(&text);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].path.as_os_str().as_bytes(), bytes);
    }
}
