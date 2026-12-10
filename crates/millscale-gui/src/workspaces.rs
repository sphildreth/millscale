//! Named workspace records.
//!
//! A workspace is a named copy of the session record: layout, divider ratios,
//! panes, tabs, history and per-tab view state. Records live in a separate
//! versioned file so saving a named workspace never interferes with the
//! automatic session restore. All writes are atomic and bounded.

use std::path::{Path, PathBuf};

use crate::config::{Session, atomic_write, config_dir, escape_text, unescape_text};

const MAX_WORKSPACES: usize = 32;
const MAX_FILE_BYTES: u64 = 4 << 20;
const MAX_NAME_CHARS: usize = 64;

#[derive(Clone, Debug)]
pub struct NamedWorkspace {
    pub name: String,
    pub session: Session,
}

#[derive(Clone, Debug, Default)]
pub struct WorkspaceStore {
    pub items: Vec<NamedWorkspace>,
}

impl WorkspaceStore {
    pub fn load() -> Self {
        Self::load_from(&workspace_path()).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        if text.len() as u64 > MAX_FILE_BYTES {
            return None;
        }
        Some(Self::parse(&text))
    }

    pub fn parse(text: &str) -> Self {
        let mut out = WorkspaceStore::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, rest)) = line.split_once(' ') else {
                continue;
            };
            match key {
                "version" => {
                    if rest.trim().parse::<u32>().ok().is_none_or(|v| v > 1) {
                        return WorkspaceStore::default();
                    }
                }
                "workspace" => {
                    let Some((name, body)) = rest.split_once(' ') else {
                        continue;
                    };
                    let Some(name) = unescape_text(name) else {
                        continue;
                    };
                    let Some(body) = unescape_text(body) else {
                        continue;
                    };
                    let Some(session) = Session::parse(&body) else {
                        continue;
                    };
                    if out.items.len() < MAX_WORKSPACES {
                        out.items.push(NamedWorkspace { name, session });
                    }
                }
                _ => {}
            }
        }
        out
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&workspace_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let mut s = String::new();
        s.push_str("version 1\n");
        for w in self.items.iter().take(MAX_WORKSPACES) {
            let body = w.session.to_text();
            s.push_str(&format!(
                "workspace {} {}\n",
                escape_text(&w.name),
                escape_text(&body)
            ));
        }
        atomic_write(path, s.as_bytes())
    }

    pub fn get(&self, name: &str) -> Option<&NamedWorkspace> {
        self.items.iter().find(|w| w.name == name)
    }

    /// Insert or replace by name. Returns false for an invalid name.
    pub fn put(&mut self, name: &str, session: Session) -> bool {
        let Some(name) = normalize_name(name) else {
            return false;
        };
        if let Some(w) = self.items.iter_mut().find(|w| w.name == name) {
            w.session = session;
            return true;
        }
        if self.items.len() >= MAX_WORKSPACES {
            return false;
        }
        self.items.push(NamedWorkspace { name, session });
        true
    }

    pub fn remove(&mut self, name: &str) -> bool {
        if let Some(i) = self.items.iter().position(|w| w.name == name) {
            self.items.remove(i);
            true
        } else {
            false
        }
    }

    pub fn rename(&mut self, from: &str, to: &str) -> bool {
        let Some(to) = normalize_name(to) else {
            return false;
        };
        if from == to {
            return self.items.iter().any(|w| w.name == from);
        }
        if self.items.iter().any(|w| w.name == to) {
            return false;
        }
        let Some(w) = self.items.iter_mut().find(|w| w.name == from) else {
            return false;
        };
        w.name = to;
        true
    }

    pub fn names(&self) -> Vec<&str> {
        self.items.iter().map(|w| w.name.as_str()).collect()
    }
}

pub fn normalize_name(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return None;
    }
    if name.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(name.to_string())
}

pub fn workspace_path() -> PathBuf {
    config_dir().join("workspaces")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{LayoutPreset, SessionPane, SessionTab};

    fn session(path: &str) -> Session {
        Session {
            preset: LayoutPreset::DualH,
            ratios: vec![0.5],
            active: 0,
            target: 1,
            panes: vec![SessionPane {
                tabs: vec![SessionTab {
                    path: PathBuf::from(path),
                    history: vec![PathBuf::from(path)],
                    hist_pos: 0,
                    sort: 2,
                    desc: true,
                    mode: 1,
                    filter: String::new(),
                    group_by: 0,
                    preview_pane: false,
                    scroll: 7,
                    thumb: 4,
                    thumb_box: Some((240, 180)),
                    folders_first: false,
                    name_w: 400,
                    col_w: [100, 120, 140],
                }],
                active_tab: 0,
            }],
        }
    }

    #[test]
    fn named_workspaces_round_trip_and_do_not_touch_the_session() {
        let dir = std::env::temp_dir().join(format!("ms-ws-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("workspaces");
        let mut store = WorkspaceStore::default();
        assert!(store.put("Media editing", session("/tmp/media")));
        assert!(store.put("Second", session("/tmp/second")));
        store.save_to(&path).unwrap();
        let got = WorkspaceStore::load_from(&path).expect("parse");
        assert_eq!(got.names(), vec!["Media editing", "Second"]);
        let tab = &got.get("Media editing").unwrap().session.panes[0].tabs[0];
        assert_eq!(tab.thumb_box, Some((240, 180)));
        assert!(!tab.folders_first);
        assert_eq!(tab.filter, "");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_delete_and_name_validation_are_bounded() {
        let mut store = WorkspaceStore::default();
        assert!(store.put("One", session("/a")));
        assert!(store.put("Two", session("/b")));
        assert!(!store.put("   ", session("/c")));
        assert!(!store.rename("One", "Two"));
        assert!(store.rename("One", "Renamed one"));
        assert_eq!(store.names(), vec!["Renamed one", "Two"]);
        assert!(store.remove("Two"));
        assert!(!store.remove("nope"));
        assert!(store.names().contains(&"Renamed one"));
    }

    #[test]
    fn corrupt_and_newer_files_fall_back_safely() {
        assert!(
            WorkspaceStore::parse("version 9\nworkspace bad")
                .items
                .is_empty()
        );
        let got = WorkspaceStore::parse("version 1\nworkspace broken\nworkspace %zz %20\n");
        assert!(got.items.is_empty());
    }
}
