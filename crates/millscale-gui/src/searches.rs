//! Saved search criteria.
//!
//! This is a small, bounded record store beside the config, not a result cache:
//! it holds only the query fields. The file is versioned and atomically
//! replaced, and values are percent-escaped so a name may contain tabs or
//! newlines.

use std::path::PathBuf;

use crate::app::SearchMode;

const VERSION: u32 = 1;
const MAX_BYTES: u64 = 1 << 20;
const MAX_RECORDS: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedSearch {
    pub name: String,
    pub mode: u8,
    pub simple: String,
    pub simple_contents: bool,
    pub name_query: String,
    pub content: String,
    pub types: String,
    pub min_kib: String,
    pub max_kib: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub match_path: bool,
    pub include_dirs: bool,
    pub include_hidden: bool,
    pub recursive: bool,
    pub same_filesystem: bool,
}

impl SavedSearch {
    pub fn mode(&self) -> SearchMode {
        if self.mode == 1 {
            SearchMode::Advanced
        } else {
            SearchMode::Simple
        }
    }

    pub fn set_mode(&mut self, mode: SearchMode) {
        self.mode = if mode == SearchMode::Advanced { 1 } else { 0 };
    }

    fn encode(&self) -> String {
        let fields = [
            escape(&self.name),
            self.mode.to_string(),
            escape(&self.simple),
            flag(self.simple_contents),
            escape(&self.name_query),
            escape(&self.content),
            escape(&self.types),
            escape(&self.min_kib),
            escape(&self.max_kib),
            flag(self.case_sensitive),
            flag(self.whole_word),
            flag(self.match_path),
            flag(self.include_dirs),
            flag(self.include_hidden),
            flag(self.recursive),
            flag(self.same_filesystem),
        ];
        fields.join("\t")
    }

    fn decode(line: &str) -> Option<Self> {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() != 16 {
            return None;
        }
        Some(Self {
            name: unescape(fields[0]),
            mode: fields[1].parse().ok()?,
            simple: unescape(fields[2]),
            simple_contents: parse_flag(fields[3]),
            name_query: unescape(fields[4]),
            content: unescape(fields[5]),
            types: unescape(fields[6]),
            min_kib: unescape(fields[7]),
            max_kib: unescape(fields[8]),
            case_sensitive: parse_flag(fields[9]),
            whole_word: parse_flag(fields[10]),
            match_path: parse_flag(fields[11]),
            include_dirs: parse_flag(fields[12]),
            include_hidden: parse_flag(fields[13]),
            recursive: parse_flag(fields[14]),
            same_filesystem: parse_flag(fields[15]),
        })
    }
}

fn flag(value: bool) -> String {
    if value { "1".into() } else { "0".into() }
}

fn parse_flag(value: &str) -> bool {
    value == "1"
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'%' | b'\t' | b'\n' | b'\r' => out.push_str(&format!("%{byte:02X}")),
            _ => out.push(*byte as char),
        }
    }
    out
}

fn unescape(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&value[i + 1..i + 3], 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn store_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("millscale").join("searches"))
}

pub fn load() -> Vec<SavedSearch> {
    let Some(path) = store_path() else {
        return Vec::new();
    };
    let Ok(meta) = std::fs::metadata(&path) else {
        return Vec::new();
    };
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Vec::new();
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with('#') || line.starts_with("version") || line.trim().is_empty() {
            continue;
        }
        if let Some(record) = SavedSearch::decode(line) {
            out.push(record);
            if out.len() >= MAX_RECORDS {
                break;
            }
        }
    }
    out
}

pub fn save(records: &[SavedSearch]) -> std::io::Result<()> {
    let Some(path) = store_path() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut text = format!("version = {VERSION}\n");
    for record in records.iter().take(MAX_RECORDS) {
        text.push_str(&record.encode());
        text.push('\n');
    }
    let temp = path.with_extension(format!("tmp.{}", std::process::id()));
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, &path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip_tabs_newlines_and_percent() {
        let record = SavedSearch {
            name: "A%t\tb\nc".into(),
            simple: "ne edle".into(),
            name_query: "*.rs".into(),
            recursive: true,
            include_dirs: true,
            ..SavedSearch::default()
        };
        let line = record.encode();
        assert_eq!(SavedSearch::decode(&line), Some(record));
    }

    #[test]
    fn malformed_lines_are_ignored() {
        assert!(SavedSearch::decode("one\ttwo").is_none());
        assert!(SavedSearch::decode("").is_none());
    }
}
