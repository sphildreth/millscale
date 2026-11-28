//! User configuration and session persistence.
//!
//! Deliberately dependency-free: a small, versioned `key = value` format with
//! validated ranges, atomic writes and a tolerant reader. Settings live in
//! `$XDG_CONFIG_HOME/millscale/config`; open tabs and layout in `session` beside
//! it. Nothing here writes to the browsed filesystem or to the thumbnail cache.

use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::commands::{self, Cmd};
use crate::keymap::{self, Builtin, Chord, Keymap, Profile};
use crate::theme::{Density, TextScale, ThumbSize};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StartLocation {
    Home,
    LastSession,
    CurrentDir,
}

impl StartLocation {
    pub fn label(self) -> &'static str {
        match self {
            StartLocation::Home => "Home",
            StartLocation::LastSession => "Last session",
            StartLocation::CurrentDir => "Current directory",
        }
    }
    fn key(self) -> &'static str {
        match self {
            StartLocation::Home => "home",
            StartLocation::LastSession => "last-session",
            StartLocation::CurrentDir => "current",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SidebarMode {
    Expanded,
    Rail,
    Hidden,
}

impl SidebarMode {
    pub fn label(self) -> &'static str {
        match self {
            SidebarMode::Expanded => "Expanded",
            SidebarMode::Rail => "Icon rail",
            SidebarMode::Hidden => "Hidden",
        }
    }
    fn key(self) -> &'static str {
        match self {
            SidebarMode::Expanded => "expanded",
            SidebarMode::Rail => "rail",
            SidebarMode::Hidden => "hidden",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayoutPreset {
    Single,
    DualH,
    DualV,
    Triple,
    Quad,
}

impl LayoutPreset {
    pub const ALL: [LayoutPreset; 5] = [
        LayoutPreset::Single,
        LayoutPreset::DualH,
        LayoutPreset::DualV,
        LayoutPreset::Triple,
        LayoutPreset::Quad,
    ];
    pub fn panes(self) -> usize {
        match self {
            LayoutPreset::Single => 1,
            LayoutPreset::DualH | LayoutPreset::DualV => 2,
            LayoutPreset::Triple => 3,
            LayoutPreset::Quad => 4,
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            LayoutPreset::Single => "Single",
            LayoutPreset::DualH => "Dual",
            LayoutPreset::DualV => "Stacked",
            LayoutPreset::Triple => "Triple",
            LayoutPreset::Quad => "Quad",
        }
    }
    fn key(self) -> &'static str {
        match self {
            LayoutPreset::Single => "single",
            LayoutPreset::DualH => "dual-h",
            LayoutPreset::DualV => "dual-v",
            LayoutPreset::Triple => "triple",
            LayoutPreset::Quad => "quad",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub start_location: StartLocation,
    pub restore_session: bool,
    pub show_hidden: bool,
    pub sidebar: SidebarMode,
    pub fkey_strip: bool,
    pub density: Density,
    pub text_scale: TextScale,
    pub thumb_size: ThumbSize,
    pub layout: LayoutPreset,
    pub images: bool,
    pub videos: bool,
    pub frame_pct: u8,
    pub prefetch_rows: u8,
    pub workers: u8,
    pub meta_workers: u8,
    pub cache_mb: u32,
    pub diagnostics: bool,
    pub bookmarks: Vec<PathBuf>,
    /// Active keyboard profile and user overrides. Built-in definitions are in
    /// `commands.rs`; only the active profile and explicit overrides persist.
    pub keyboard_profile: Profile,
    pub keyboard_base: Builtin,
    pub keyboard_overrides: std::collections::BTreeMap<Cmd, Vec<Chord>>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            start_location: StartLocation::LastSession,
            restore_session: true,
            show_hidden: false,
            sidebar: SidebarMode::Expanded,
            fkey_strip: true,
            density: Density::Normal,
            text_scale: TextScale::Normal,
            thumb_size: ThumbSize::Medium,
            layout: LayoutPreset::DualH,
            images: true,
            videos: true,
            frame_pct: 15,
            prefetch_rows: 3,
            workers: 3,
            meta_workers: 4,
            cache_mb: 256,
            diagnostics: false,
            bookmarks: Vec::new(),
            keyboard_profile: Profile::Millscale,
            keyboard_base: Builtin::Millscale,
            keyboard_overrides: std::collections::BTreeMap::new(),
        }
    }
}

impl Config {
    pub fn keymap(&self) -> Keymap {
        Keymap::new(
            self.keyboard_profile,
            self.keyboard_base,
            self.keyboard_overrides.clone(),
        )
    }

    pub fn set_keymap(&mut self, k: &Keymap) {
        self.keyboard_profile = k.profile;
        self.keyboard_base = k.custom_base;
        self.keyboard_overrides = k.overrides().clone();
    }
}

impl Config {
    /// Returns the config and human-readable warnings for anything ignored.
    pub fn load() -> (Self, Vec<String>) {
        let path = config_path();
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> (Self, Vec<String>) {
        let mut cfg = Config::default();
        let mut warnings = Vec::new();
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (cfg, warnings),
            Err(e) => {
                warnings.push(format!("cannot read {}: {e}", path.display()));
                return (cfg, warnings);
            }
        };
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                warnings.push(format!("line {}: ignored malformed entry", n + 1));
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            let bad = |warnings: &mut Vec<String>| {
                warnings.push(format!("line {}: invalid value for {k}", n + 1));
            };
            match k {
                "version" => match v.parse::<u32>() {
                    Ok(ver) if ver <= 2 => {}
                    Ok(ver) => warnings.push(format!(
                        "line {}: unsupported config version {ver}; known fields still apply",
                        n + 1
                    )),
                    Err(_) => warnings.push(format!("line {}: invalid version", n + 1)),
                },
                "start_location" => {
                    cfg.start_location = match v {
                        "home" => StartLocation::Home,
                        "last-session" => StartLocation::LastSession,
                        "current" => StartLocation::CurrentDir,
                        _ => {
                            bad(&mut warnings);
                            continue;
                        }
                    }
                }
                "restore_session" => cfg.restore_session = v == "true" || v == "1",
                "show_hidden" => cfg.show_hidden = v == "true" || v == "1",
                "sidebar" => {
                    cfg.sidebar = match v {
                        "expanded" => SidebarMode::Expanded,
                        "rail" => SidebarMode::Rail,
                        "hidden" => SidebarMode::Hidden,
                        _ => {
                            bad(&mut warnings);
                            continue;
                        }
                    }
                }
                "fkey_strip" => cfg.fkey_strip = v == "true" || v == "1",
                "density" => {
                    cfg.density = match v {
                        "compact" => Density::Compact,
                        "normal" => Density::Normal,
                        "comfortable" => Density::Comfortable,
                        _ => {
                            bad(&mut warnings);
                            continue;
                        }
                    }
                }
                "text_scale" => {
                    cfg.text_scale = match v {
                        "small" => TextScale::Small,
                        "normal" => TextScale::Normal,
                        "large" => TextScale::Large,
                        _ => {
                            bad(&mut warnings);
                            continue;
                        }
                    }
                }
                "thumbnail_size" => {
                    cfg.thumb_size = match v {
                        "small" => ThumbSize::Small,
                        "medium" => ThumbSize::Medium,
                        "large" => ThumbSize::Large,
                        "extra-large" | "xlarge" => ThumbSize::ExtraLarge,
                        _ => {
                            bad(&mut warnings);
                            continue;
                        }
                    }
                }
                "default_layout" => {
                    cfg.layout = match v {
                        "single" => LayoutPreset::Single,
                        "dual-h" => LayoutPreset::DualH,
                        "dual-v" => LayoutPreset::DualV,
                        "triple" => LayoutPreset::Triple,
                        "quad" => LayoutPreset::Quad,
                        _ => {
                            bad(&mut warnings);
                            continue;
                        }
                    }
                }
                "image_thumbnails" => cfg.images = v != "false" && v != "0",
                "video_thumbnails" => cfg.videos = v != "false" && v != "0",
                "frame_pct" => match v.parse::<u8>() {
                    Ok(n) => cfg.frame_pct = n.clamp(5, 90),
                    Err(_) => bad(&mut warnings),
                },
                "prefetch_rows" => match v.parse::<u8>() {
                    Ok(n) => cfg.prefetch_rows = n.clamp(0, 12),
                    Err(_) => bad(&mut warnings),
                },
                "workers" => match v.parse::<u8>() {
                    Ok(n) => cfg.workers = n.clamp(1, 8),
                    Err(_) => bad(&mut warnings),
                },
                "meta_workers" => match v.parse::<u8>() {
                    Ok(n) => cfg.meta_workers = n.clamp(1, 16),
                    Err(_) => bad(&mut warnings),
                },
                "cache_mb" => match v.parse::<u32>() {
                    Ok(n) => cfg.cache_mb = n.clamp(16, 4096),
                    Err(_) => bad(&mut warnings),
                },
                "diagnostics" => cfg.diagnostics = v == "true" || v == "1",
                "bookmark" => match unescape_path(v) {
                    Some(p) => cfg.bookmarks.push(p),
                    None => bad(&mut warnings),
                },
                "keyboard_profile" => match Profile::from_key(v) {
                    Some(p) => cfg.keyboard_profile = p,
                    None => {
                        warnings.push(format!("line {}: unknown keyboard profile {v}", n + 1));
                        continue;
                    }
                },
                "keyboard_base" => match Builtin::from_key(v) {
                    Some(b) => cfg.keyboard_base = b,
                    None => {
                        warnings.push(format!("line {}: unknown keyboard base {v}", n + 1));
                        continue;
                    }
                },
                _ if k.starts_with("keyboard_override.") => {
                    let id = &k["keyboard_override.".len()..];
                    let Some(cmd) = commands::by_key(id) else {
                        warnings.push(format!("line {}: unknown command {id}", n + 1));
                        continue;
                    };
                    let mut chords = Vec::new();
                    let mut ok = true;
                    if !v.is_empty() {
                        for part in v.split(',') {
                            match keymap::parse_chord(part.trim()) {
                                Some(c) => chords.push(c),
                                None => {
                                    bad(&mut warnings);
                                    ok = false;
                                    break;
                                }
                            }
                        }
                    }
                    if ok {
                        cfg.keyboard_overrides.insert(cmd.id, chords);
                    }
                }
                _ => warnings.push(format!("line {}: unknown key {k}", n + 1)),
            }
        }
        // Bound the bookmark list so a corrupt file cannot grow the UI without
        // limit; duplicates are dropped.
        let mut seen = std::collections::HashSet::new();
        cfg.bookmarks
            .retain(|b| seen.insert(b.clone()) && b.is_absolute());
        cfg.bookmarks.truncate(64);
        (cfg, warnings)
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&config_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let mut s = String::new();
        s.push_str("# Millscale configuration. Written by the application.\n");
        // Version 2 introduced persisted keyboard profiles. Version 1 files are
        // read normally: absent keyboard fields mean the Millscale defaults,
        // which is exactly the migration policy for uncustomised users.
        s.push_str("version = 2\n");
        s.push_str(&format!("start_location = {}\n", self.start_location.key()));
        s.push_str(&format!("restore_session = {}\n", self.restore_session));
        s.push_str(&format!("show_hidden = {}\n", self.show_hidden));
        s.push_str(&format!("sidebar = {}\n", self.sidebar.key()));
        s.push_str(&format!("fkey_strip = {}\n", self.fkey_strip));
        s.push_str(&format!(
            "density = {}\n",
            match self.density {
                Density::Compact => "compact",
                Density::Normal => "normal",
                Density::Comfortable => "comfortable",
            }
        ));
        s.push_str(&format!(
            "text_scale = {}\n",
            match self.text_scale {
                TextScale::Small => "small",
                TextScale::Normal => "normal",
                TextScale::Large => "large",
            }
        ));
        s.push_str(&format!(
            "thumbnail_size = {}\n",
            match self.thumb_size {
                ThumbSize::Small => "small",
                ThumbSize::Medium => "medium",
                ThumbSize::Large => "large",
                ThumbSize::ExtraLarge => "extra-large",
            }
        ));
        s.push_str(&format!("default_layout = {}\n", self.layout.key()));
        s.push_str(&format!("image_thumbnails = {}\n", self.images));
        s.push_str(&format!("video_thumbnails = {}\n", self.videos));
        s.push_str(&format!("frame_pct = {}\n", self.frame_pct));
        s.push_str(&format!("prefetch_rows = {}\n", self.prefetch_rows));
        s.push_str(&format!("workers = {}\n", self.workers));
        s.push_str(&format!("meta_workers = {}\n", self.meta_workers));
        s.push_str(&format!("cache_mb = {}\n", self.cache_mb));
        s.push_str(&format!("diagnostics = {}\n", self.diagnostics));
        for b in &self.bookmarks {
            s.push_str(&format!("bookmark = {}\n", escape_path(b)));
        }
        s.push_str(&format!(
            "keyboard_profile = {}\n",
            self.keyboard_profile.key()
        ));
        s.push_str(&format!("keyboard_base = {}\n", self.keyboard_base.key()));
        for (cmd, chords) in &self.keyboard_overrides {
            let value = chords
                .iter()
                .map(Chord::display)
                .collect::<Vec<_>>()
                .join(",");
            s.push_str(&format!(
                "keyboard_override.{} = {}\n",
                commands::command(*cmd).key,
                value
            ));
        }
        atomic_write(path, s.as_bytes())
    }
}

pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("millscale")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config")
}

pub fn session_path() -> PathBuf {
    config_dir().join("session")
}

/// Write `bytes` to `path` through a unique temporary file in the same
/// directory, then rename. A partial file is never observable under the final
/// name, and a failure leaves the previous configuration intact.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path
        .parent()
        .ok_or_else(|| format!("no parent for {}", path.display()))?;
    std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    // Settings and session records contain paths; keep them user-private.
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    let pid = std::process::id();
    let mut n = 0u32;
    let tmp = loop {
        let p = dir.join(format!(
            ".{}.{pid}.{n}.tmp",
            path.file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "millscale".into())
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&p)
        {
            Ok(mut f) => {
                let r = (|| -> std::io::Result<()> {
                    f.write_all(bytes)?;
                    f.sync_all()?;
                    Ok(())
                })();
                drop(f);
                if let Err(e) = r {
                    let _ = std::fs::remove_file(&p);
                    return Err(format!("write {}: {e}", p.display()));
                }
                break p;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                n += 1;
                if n > 100 {
                    return Err("could not allocate a temporary file".into());
                }
            }
            Err(e) => return Err(format!("create temp: {e}")),
        }
    };
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("rename {}: {e}", path.display())
    })
}

// --------------------------------------------------------------- escaping

/// Escape arbitrary path bytes for a line-oriented file. Bytes outside
/// printable ASCII (and `%`) become `%XX`, so a newline in a filename cannot
/// corrupt the record and non-UTF-8 names round-trip exactly.
pub fn escape_path(p: &Path) -> String {
    let mut s = String::new();
    for &b in p.as_os_str().as_bytes() {
        // Spaces are escaped too: session records are space-separated.
        if (0x21..0x7f).contains(&b) && b != b'%' {
            s.push(b as char);
        } else {
            s.push('%');
            s.push_str(&format!("{b:02X}"));
        }
    }
    s
}

pub fn unescape_path(s: &str) -> Option<PathBuf> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let h = (bytes[i + 1] as char).to_digit(16)?;
            let l = (bytes[i + 2] as char).to_digit(16)?;
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

// --------------------------------------------------------------- session

#[derive(Clone, Debug)]
pub struct SessionTab {
    pub path: PathBuf,
    pub history: Vec<PathBuf>,
    pub hist_pos: usize,
    pub sort: u8,
    pub desc: bool,
    pub mode: u8,
    pub filter: String,
    pub scroll: i64,
    /// Per-tab thumbnail size (0..=3; 1 = medium default).
    pub thumb: u8,
    /// Detailed-column widths; 0 means "automatic".
    pub name_w: i32,
    pub col_w: [i32; 3],
}

#[derive(Clone, Debug)]
pub struct SessionPane {
    pub tabs: Vec<SessionTab>,
    pub active_tab: usize,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub preset: LayoutPreset,
    pub ratios: Vec<f32>,
    pub active: usize,
    pub target: usize,
    pub panes: Vec<SessionPane>,
}

impl Session {
    pub fn load() -> Option<Self> {
        Self::load_from(&session_path())
    }

    pub fn load_from(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut preset = LayoutPreset::DualH;
        let mut ratios = Vec::new();
        let mut active = 0usize;
        let mut target = 1usize;
        let mut panes: Vec<SessionPane> = Vec::new();
        for line in text.lines() {
            let (k, v) = line.split_once(' ')?;
            match k {
                "layout" => {
                    preset = match v {
                        "single" => LayoutPreset::Single,
                        "dual-h" => LayoutPreset::DualH,
                        "dual-v" => LayoutPreset::DualV,
                        "triple" => LayoutPreset::Triple,
                        "quad" => LayoutPreset::Quad,
                        _ => return None,
                    }
                }
                "ratios" => {
                    ratios = v
                        .split(',')
                        .filter_map(|x| x.parse::<f32>().ok())
                        .map(|x| x.clamp(0.1, 0.9))
                        .collect();
                }
                "active" => active = v.parse().ok()?,
                "target" => target = v.parse().ok()?,
                "pane" => {
                    let active_tab: usize = v.parse().ok()?;
                    panes.push(SessionPane {
                        tabs: Vec::new(),
                        active_tab,
                    });
                }
                "tab" => {
                    // tab <sort> <desc> <mode> <scroll> <histpos> <filter> <path>
                    let mut it = v.splitn(7, ' ');
                    let sort: u8 = it.next()?.parse().ok()?;
                    let desc = it.next()? == "1";
                    let mode: u8 = it.next()?.parse().ok()?;
                    let scroll: i64 = it.next()?.parse().ok()?;
                    let hist_pos: usize = it.next()?.parse().ok()?;
                    let filter = unescape_path(it.next()?)?;
                    let path = unescape_path(it.next()?)?;
                    panes.last_mut()?.tabs.push(SessionTab {
                        path,
                        history: Vec::new(),
                        hist_pos,
                        sort: sort.min(3),
                        desc,
                        mode: mode.min(2),
                        filter: filter.to_string_lossy().to_string(),
                        scroll,
                        thumb: 1,
                        name_w: 0,
                        col_w: [0; 3],
                    });
                }
                "cols" => {
                    let mut it = v.split_whitespace();
                    let tab = panes.last_mut()?.tabs.last_mut()?;
                    tab.thumb = it.next()?.parse::<u8>().ok()?.min(3);
                    tab.name_w = it.next()?.parse::<i32>().ok()?.max(0);
                    for w in &mut tab.col_w {
                        *w = it.next()?.parse::<i32>().ok()?.max(0);
                    }
                }
                "hist" => {
                    let path = unescape_path(v)?;
                    panes.last_mut()?.tabs.last_mut()?.history.push(path);
                }
                _ => return None,
            }
        }
        if panes.is_empty() || panes.iter().any(|p| p.tabs.is_empty()) {
            return None;
        }
        for p in &mut panes {
            p.active_tab = p.active_tab.min(p.tabs.len() - 1);
        }
        Some(Session {
            preset,
            ratios,
            active,
            target,
            panes,
        })
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to(&session_path())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let mut s = String::new();
        s.push_str(&format!("layout {}\n", self.preset.key()));
        s.push_str(&format!(
            "ratios {}\n",
            self.ratios
                .iter()
                .map(|r| format!("{r:.4}"))
                .collect::<Vec<_>>()
                .join(",")
        ));
        s.push_str(&format!("active {}\n", self.active));
        s.push_str(&format!("target {}\n", self.target));
        for p in &self.panes {
            s.push_str(&format!("pane {}\n", p.active_tab));
            for t in &p.tabs {
                s.push_str(&format!(
                    "tab {} {} {} {} {} {} {}\n",
                    t.sort,
                    if t.desc { 1 } else { 0 },
                    t.mode,
                    t.scroll,
                    t.hist_pos,
                    escape_path(Path::new(&t.filter)),
                    escape_path(&t.path)
                ));
                s.push_str(&format!(
                    "cols {} {} {} {} {}\n",
                    t.thumb, t.name_w, t.col_w[0], t.col_w[1], t.col_w[2]
                ));
                for h in &t.history {
                    s.push_str(&format!("hist {}\n", escape_path(h)));
                }
            }
        }
        atomic_write(path, s.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_non_utf8_and_control_bytes() {
        let p = PathBuf::from(std::ffi::OsString::from_vec(b"/tmp/a b\nc%\xff".to_vec()));
        let e = escape_path(&p);
        assert!(!e.contains('\n'));
        assert_eq!(unescape_path(&e).unwrap(), p);
        assert!(unescape_path("%zz").is_none());
    }

    #[test]
    fn config_roundtrips_values_and_bookmarks() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config");
        let mut c = Config {
            density: Density::Compact,
            thumb_size: ThumbSize::Large,
            cache_mb: 512,
            ..Config::default()
        };
        c.bookmarks.push(PathBuf::from("/tmp"));
        c.save_to(&path).unwrap();
        let (got, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!(got.density, Density::Compact);
        assert_eq!(got.thumb_size, ThumbSize::Large);
        assert_eq!(got.cache_mb, 512);
        assert_eq!(got.bookmarks, vec![PathBuf::from("/tmp")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_config_falls_back_with_warnings() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        std::fs::write(
            &path,
            "workers = nope\ncache_mb = 99999\nunknown = 1\nbookmark = /tmp\n",
        )
        .unwrap();
        let (got, warns) = Config::load_from(&path);
        assert_eq!(got.workers, 3);
        assert_eq!(got.cache_mb, 4096);
        assert_eq!(got.bookmarks, vec![PathBuf::from("/tmp")]);
        assert!(warns.len() >= 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_one_config_migrates_to_the_millscale_profile() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-v1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        // A pre-keyboard config: no keyboard fields and the old view shortcuts
        // were hard-coded, never persisted. New defaults must apply.
        std::fs::write(&path, "version = 1\nshow_hidden = true\n").unwrap();
        let (cfg, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert!(cfg.show_hidden);
        assert_eq!(cfg.keyboard_profile, Profile::Millscale);
        assert_eq!(cfg.keyboard_base, Builtin::Millscale);
        assert!(cfg.keyboard_overrides.is_empty());
        let k = cfg.keymap();
        assert_eq!(
            k.resolve(keymap::parse_chord("Ctrl+1").unwrap()),
            Some(Cmd::ViewGrid)
        );
        assert_eq!(
            k.resolve(keymap::parse_chord("Ctrl+2").unwrap()),
            Some(Cmd::ViewList)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keyboard_profile_and_overrides_round_trip() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-kb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config");
        let mut cfg = Config::default();
        let mut k = cfg.keymap();
        k.set_override(
            Cmd::Rename,
            vec![keymap::parse_chord("Ctrl+Shift+R").unwrap()],
        );
        k.set_override(Cmd::ToggleDiagnostics, vec![]);
        cfg.set_keymap(&k);
        cfg.save_to(&path).unwrap();
        let (got, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!(got.keyboard_profile, Profile::Custom);
        let restored = got.keymap();
        assert_eq!(
            restored.resolve(keymap::parse_chord("Ctrl+Shift+R").unwrap()),
            Some(Cmd::Rename)
        );
        assert!(restored.effective(Cmd::ToggleDiagnostics).is_empty());
        // Unrelated settings survive the keyboard fields.
        assert_eq!(got.cache_mb, cfg.cache_mb);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_roundtrips_paths_and_history() {
        let dir = std::env::temp_dir().join(format!("ms-sess-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("session");
        let s = Session {
            preset: LayoutPreset::Quad,
            ratios: vec![0.4, 0.6],
            active: 2,
            target: 0,
            panes: vec![
                SessionPane {
                    tabs: vec![SessionTab {
                        path: PathBuf::from("/home/user/a b"),
                        history: vec![PathBuf::from("/"), PathBuf::from("/home")],
                        hist_pos: 1,
                        sort: 2,
                        desc: true,
                        mode: 1,
                        filter: String::new(),
                        scroll: 42,
                        thumb: 3,
                        name_w: 480,
                        col_w: [120, 160, 200],
                    }],
                    active_tab: 0,
                },
                SessionPane {
                    tabs: vec![SessionTab {
                        path: PathBuf::from("/tmp"),
                        history: vec![PathBuf::from("/tmp")],
                        hist_pos: 0,
                        sort: 0,
                        desc: false,
                        mode: 2,
                        filter: "rust".into(),
                        scroll: 0,
                        thumb: 0,
                        name_w: 0,
                        col_w: [0, 0, 0],
                    }],
                    active_tab: 0,
                },
            ],
        };
        s.save_to(&path).unwrap();
        let g = Session::load_from(&path).expect("parse");
        assert_eq!(g.preset, LayoutPreset::Quad);
        assert_eq!(g.panes[0].tabs[0].path, PathBuf::from("/home/user/a b"));
        assert_eq!(g.panes[0].tabs[0].history.len(), 2);
        assert_eq!(g.panes[0].tabs[0].hist_pos, 1);
        assert_eq!(g.panes[0].tabs[0].thumb, 3);
        assert_eq!(g.panes[0].tabs[0].name_w, 480);
        assert_eq!(g.panes[0].tabs[0].col_w, [120, 160, 200]);
        assert_eq!(g.panes[1].tabs[0].filter, "rust");
        assert_eq!(g.active, 2);
        assert_eq!(g.ratios, vec![0.4, 0.6]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
