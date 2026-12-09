//! Bounded uid/gid-to-name lookup for the Properties dialog.
//!
//! `/etc/passwd` and `/etc/group` are small local files, but they are still
//! read on a worker and parsed with a byte cap so a malformed or huge file
//! cannot stall the UI or allocate without bound. Unknown ids stay numeric.

use std::collections::HashMap;

const MAX_BYTES: u64 = 1 << 20;

pub struct Identity {
    users: HashMap<u32, String>,
    groups: HashMap<u32, String>,
}

impl Identity {
    pub fn user(&self, uid: u32) -> Option<&str> {
        self.users.get(&uid).map(String::as_str)
    }
    pub fn group(&self, gid: u32) -> Option<&str> {
        self.groups.get(&gid).map(String::as_str)
    }
}

pub fn load() -> Identity {
    let users = read_bounded("/etc/passwd")
        .map(|text| parse_passwd(&text))
        .unwrap_or_default();
    let groups = read_bounded("/etc/group")
        .map(|text| parse_group(&text))
        .unwrap_or_default();
    Identity { users, groups }
}

fn read_bounded(path: &str) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// `name:password:uid:gid:gecos:home:shell`
pub fn parse_passwd(text: &str) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        if line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split(':').collect();
        if fields.len() < 3 {
            continue;
        }
        let Ok(uid) = fields[2].parse::<u32>() else {
            continue;
        };
        if !fields[0].is_empty() {
            out.entry(uid).or_insert_with(|| fields[0].to_string());
        }
    }
    out
}

/// `name:password:gid:members`
pub fn parse_group(text: &str) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        if line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split(':').collect();
        if fields.len() < 3 {
            continue;
        }
        let Ok(gid) = fields[2].parse::<u32>() else {
            continue;
        };
        if !fields[0].is_empty() {
            out.entry(gid).or_insert_with(|| fields[0].to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwd_and_group_parsing_ignores_malformed_lines() {
        let users = parse_passwd(
            "root:x:0:0:root:/root:/bin/bash\n# comment\nbad line\nnobody:x:65534:65534:::\n",
        );
        assert_eq!(users.get(&0).map(String::as_str), Some("root"));
        assert_eq!(users.get(&65534).map(String::as_str), Some("nobody"));
        assert_eq!(users.len(), 2);

        let groups = parse_group("wheel:x:10:alice,bob\nbad\naudio:x:63:\n");
        assert_eq!(groups.get(&10).map(String::as_str), Some("wheel"));
        assert_eq!(groups.get(&63).map(String::as_str), Some("audio"));
        assert_eq!(groups.len(), 2);
    }
}
