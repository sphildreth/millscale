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
use crate::theme::{Density, THUMB_MAX, THUMB_MIN, TextScale, ThemeId, ThumbSize};

/// What activating a file with Enter/double-click does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Activation {
    /// Open through the desktop's MIME association (xdg-open).
    System,
    /// Open Millscale's native Quick Look.
    Preview,
}

impl Activation {
    pub fn key(self) -> &'static str {
        match self {
            Activation::System => "system",
            Activation::Preview => "preview",
        }
    }
    pub fn from_key(v: &str) -> Option<Self> {
        match v {
            "system" | "default" | "xdg-open" => Some(Activation::System),
            "preview" | "quick-look" | "internal" => Some(Activation::Preview),
            _ => None,
        }
    }
}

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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowPlacement {
    Restore,
    Primary,
    Manager,
}

impl WindowPlacement {
    pub fn label(self) -> &'static str {
        match self {
            WindowPlacement::Restore => "Restore previous",
            WindowPlacement::Primary => "Primary display",
            WindowPlacement::Manager => "Window manager",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            WindowPlacement::Restore => "restore",
            WindowPlacement::Primary => "primary",
            WindowPlacement::Manager => "manager",
        }
    }
    pub fn from_key(v: &str) -> Option<Self> {
        match v {
            "restore" => Some(WindowPlacement::Restore),
            "primary" => Some(WindowPlacement::Primary),
            "manager" => Some(WindowPlacement::Manager),
            _ => None,
        }
    }
    pub fn next(self) -> Self {
        match self {
            WindowPlacement::Restore => WindowPlacement::Primary,
            WindowPlacement::Primary => WindowPlacement::Manager,
            WindowPlacement::Manager => WindowPlacement::Restore,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Contrast {
    /// Follow the desktop's high-contrast preference when it can be detected.
    #[default]
    Auto,
    Normal,
    High,
}

impl Contrast {
    pub fn key(self) -> &'static str {
        match self {
            Contrast::Auto => "auto",
            Contrast::Normal => "normal",
            Contrast::High => "high",
        }
    }
    pub fn from_key(v: &str) -> Option<Self> {
        match v {
            "auto" => Some(Contrast::Auto),
            "normal" => Some(Contrast::Normal),
            "high" => Some(Contrast::High),
            _ => None,
        }
    }
}

/// What Millscale does with its own files after an *outgoing* drag-and-drop
/// gesture that the destination negotiated as a **move**. The destination has
/// already taken its copy by the time Millscale learns the gesture succeeded,
/// so this decision is purely about disposing of the originals.
///
/// `Trash` is the default and is the only recoverable option: it routes the
/// originals through the same freedesktop Trash engine as the `Delete` key, so
/// a drag the user did not intend can be undone. `Permanent` is true `mv`
/// semantics and must be chosen deliberately; it never runs implicitly.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DndMoveSource {
    #[default]
    Trash,
    Permanent,
}

impl DndMoveSource {
    pub fn label(self) -> &'static str {
        match self {
            DndMoveSource::Trash => "Move to Trash",
            DndMoveSource::Permanent => "Delete permanently",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            DndMoveSource::Trash => "trash",
            DndMoveSource::Permanent => "permanent",
        }
    }
    pub fn from_key(v: &str) -> Option<Self> {
        match v {
            "trash" => Some(DndMoveSource::Trash),
            "permanent" => Some(DndMoveSource::Permanent),
            _ => None,
        }
    }
    pub fn next(self) -> Self {
        match self {
            DndMoveSource::Trash => DndMoveSource::Permanent,
            DndMoveSource::Permanent => DndMoveSource::Trash,
        }
    }
}

/// A user-managed bookmark. The path is the only navigation operand; the
/// label is display text and never participates in a file operation. An empty
/// label means "derive the last path component".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    pub label: Option<String>,
    pub path: PathBuf,
}

impl Bookmark {
    pub fn new(label: Option<String>, path: PathBuf) -> Self {
        Self { label, path }
    }
    pub fn with_path(path: PathBuf) -> Self {
        Self { label: None, path }
    }
    pub fn display_label(&self) -> String {
        if let Some(l) = self.label.as_ref().filter(|l| !l.trim().is_empty()) {
            return l.clone();
        }
        self.path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.path.display().to_string())
    }
}

/// Insert a bookmark at `index` (or the end). Returns false for a duplicate
/// path or when the 64-entry bound is reached. This function performs no
/// filesystem access and never changes the referenced directory.
pub fn bookmark_add(list: &mut Vec<Bookmark>, bookmark: Bookmark, index: Option<usize>) -> bool {
    if list.iter().any(|b| b.path == bookmark.path) || list.len() >= 64 {
        return false;
    }
    let at = index.unwrap_or(list.len()).min(list.len());
    list.insert(at, bookmark);
    true
}

/// Remove by position. The path is not touched.
pub fn bookmark_remove(list: &mut Vec<Bookmark>, index: usize) -> bool {
    if index < list.len() {
        list.remove(index);
        true
    } else {
        false
    }
}

/// Move an entry to an insertion position in the current list. `to` is an
/// insertion index (0..=len), not a post-removal index.
pub fn bookmark_move(list: &mut Vec<Bookmark>, from: usize, to: usize) -> bool {
    if from >= list.len() {
        return false;
    }
    let mut to = to.min(list.len());
    let b = list.remove(from);
    if to > from {
        to -= 1;
    }
    list.insert(to, b);
    true
}

#[derive(Clone, Debug)]
pub struct Config {
    pub start_location: StartLocation,
    pub restore_session: bool,
    /// File activation policy: system MIME association (default) or preview.
    pub activation: Activation,
    pub show_hidden: bool,
    pub sidebar: SidebarMode,
    pub fkey_strip: bool,
    pub density: Density,
    pub text_scale: TextScale,
    /// UI language code: `en`, `de` or the `qps` pseudo-locale.
    pub language: String,
    /// Runtime semantic palette; defaults to Graphite.
    pub theme: ThemeId,
    pub contrast: Contrast,
    pub thumb_size: ThumbSize,
    /// Editable logical image boxes for the five presets.
    pub thumb_presets: [[i32; 2]; 5],
    /// `None` derives the display scale from Xft.dpi.
    pub ui_scale: Option<f32>,
    pub layout: LayoutPreset,
    pub images: bool,
    pub videos: bool,
    pub frame_pct: u8,
    pub prefetch_rows: u8,
    pub workers: u8,
    pub meta_workers: u8,
    /// Aggregate decoder-worker address-space ceiling in MiB.
    pub worker_mem_mb: u32,
    pub cache_mb: u32,
    pub diagnostics: bool,
    pub folders_first: bool,
    pub trash_visible: bool,
    pub network_visible: bool,
    pub delete_key_permanent: bool,
    /// Show the "confirm this operation" dialog before a plan starts. Off by
    /// default: names typed into a prompt are already the user's confirmation,
    /// and the conflict overlay still asks before overwriting anything.
    pub confirm_operations: bool,
    /// Keep a clean, successful copy/move operation report open until the user
    /// closes it. Off by default so completed operations do not leave a modal
    /// behind; failures and operations with skipped items always report.
    pub confirm_operation_close: bool,
    /// Send a desktop notification when a long or failed file operation ends.
    pub notifications: bool,
    /// Disposition of Millscale's own files after an outgoing drag negotiated a
    /// move. Recoverable (Trash) by default; see [`DndMoveSource`].
    pub dnd_move_source: DndMoveSource,
    pub window_placement: WindowPlacement,
    /// X11 mouse button numbers for history navigation. 8/9 are the standard
    /// X11 side buttons; 4/5 remain vertical wheel unless deliberately remapped.
    pub mouse_back_button: u8,
    pub mouse_forward_button: u8,
    pub terminal: Option<PathBuf>,
    /// Absolute path to the editor used by F4. When unset, `$VISUAL` and then
    /// `$EDITOR` are resolved, and the desktop default is the final fallback.
    pub editor: Option<PathBuf>,
    /// Manually added network/mount locations for the Network sidebar section
    /// (MS-208). Absolute paths; manual mounts are always accepted.
    pub network_paths: Vec<String>,
    /// Explicit user-defined actions (MS-210): argv templates, never a shell.
    pub actions: Vec<crate::actions::CustomAction>,
    pub bookmarks: Vec<Bookmark>,
    /// Active keyboard profile and user overrides. Built-in definitions are in
    /// `commands.rs`; only the active profile and explicit overrides persist.
    pub keyboard_profile: Profile,
    pub keyboard_base: Builtin,
    pub keyboard_overrides: std::collections::BTreeMap<Cmd, Vec<Chord>>,
}

/// Shared clamps for settings and their CLI overrides. The CLI must not be a
/// way to bypass the resource contract.
pub const fn clamp_workers(value: u32) -> u8 {
    if value < 1 {
        1
    } else if value > 8 {
        8
    } else {
        value as u8
    }
}

pub const fn clamp_cache_mb(value: u32) -> u32 {
    if value < 16 {
        16
    } else if value > 4096 {
        4096
    } else {
        value
    }
}

pub const fn clamp_worker_mem_mb(value: u32) -> u32 {
    if value < 128 {
        128
    } else if value > 8192 {
        8192
    } else {
        value
    }
}

pub const fn clamp_content_mem_mb(value: u32) -> u32 {
    if value < 16 {
        16
    } else if value > 8192 {
        8192
    } else {
        value
    }
}

pub const fn clamp_queue(value: u32) -> usize {
    if value < 8 {
        8
    } else if value > 4096 {
        4096
    } else {
        value as usize
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            start_location: StartLocation::LastSession,
            restore_session: true,
            activation: Activation::System,
            show_hidden: false,
            sidebar: SidebarMode::Expanded,
            fkey_strip: true,
            density: Density::Normal,
            text_scale: TextScale::Normal,
            language: "en".into(),
            theme: ThemeId::Graphite,
            contrast: Contrast::Auto,
            thumb_size: ThumbSize::Medium,
            thumb_presets: [[112, 84], [150, 112], [186, 140], [221, 166], [320, 240]],
            ui_scale: None,
            layout: LayoutPreset::DualH,
            images: true,
            videos: true,
            frame_pct: 15,
            prefetch_rows: 3,
            workers: 3,
            meta_workers: 4,
            worker_mem_mb: 1536,
            cache_mb: 256,
            diagnostics: false,
            folders_first: true,
            trash_visible: true,
            network_visible: true,
            delete_key_permanent: false,
            confirm_operations: false,
            confirm_operation_close: false,
            notifications: true,
            dnd_move_source: DndMoveSource::Trash,
            window_placement: WindowPlacement::Restore,
            mouse_back_button: 8,
            mouse_forward_button: 9,
            terminal: None,
            editor: None,
            network_paths: Vec::new(),
            actions: Vec::new(),
            bookmarks: Vec::new(),
            keyboard_profile: Profile::Millscale,
            keyboard_base: Builtin::Millscale,
            keyboard_overrides: std::collections::BTreeMap::new(),
        }
    }
}

impl Config {
    pub fn preset_box(&self, preset: ThumbSize) -> (i32, i32) {
        let b = self.thumb_presets[preset.index()];
        (
            b[0].clamp(THUMB_MIN, THUMB_MAX),
            b[1].clamp(THUMB_MIN, THUMB_MAX),
        )
    }

    pub fn set_preset_box(&mut self, preset: ThumbSize, w: i32, h: i32) {
        self.thumb_presets[preset.index()] =
            [w.clamp(THUMB_MIN, THUMB_MAX), h.clamp(THUMB_MIN, THUMB_MAX)];
    }

    pub fn nearest_preset(&self, w: i32, h: i32) -> ThumbSize {
        nearest_preset_of(&self.thumb_presets, w, h)
    }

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
                    Ok(ver) if ver <= 3 => {}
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
                "language" => {
                    cfg.language = crate::i18n::normalize(v).to_string();
                }
                "theme" => match ThemeId::from_key(v) {
                    Some(t) => cfg.theme = t,
                    None => bad(&mut warnings),
                },
                "contrast" => match Contrast::from_key(v) {
                    Some(c) => cfg.contrast = c,
                    None => bad(&mut warnings),
                },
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
                "thumbnail_size" => match ThumbSize::from_key(v) {
                    Some(p) => cfg.thumb_size = p,
                    None => bad(&mut warnings),
                },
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
                    Ok(n) => cfg.workers = clamp_workers(n as u32),
                    Err(_) => bad(&mut warnings),
                },
                "meta_workers" => match v.parse::<u8>() {
                    Ok(n) => cfg.meta_workers = n.clamp(1, 16),
                    Err(_) => bad(&mut warnings),
                },
                "worker_mem_mb" => match v.parse::<u32>() {
                    Ok(n) => cfg.worker_mem_mb = clamp_worker_mem_mb(n),
                    Err(_) => bad(&mut warnings),
                },
                "cache_mb" => match v.parse::<u32>() {
                    Ok(n) => cfg.cache_mb = clamp_cache_mb(n),
                    Err(_) => bad(&mut warnings),
                },
                "diagnostics" => cfg.diagnostics = v == "true" || v == "1",
                "bookmark" => {
                    // Version 3: `<label> <escaped path>`. The path is always
                    // the final token (spaces inside it are escaped), so a
                    // hand-written label may contain literal spaces while the
                    // writer still emits `%20`. A single token is a version 2
                    // path with a derived label.
                    let parsed = match v.rsplit_once(' ') {
                        Some((label, path)) => unescape_text(label.trim()).and_then(|label| {
                            unescape_path(path.trim()).map(|p| {
                                let label = label.trim();
                                Bookmark::new((!label.is_empty()).then(|| label.to_string()), p)
                            })
                        }),
                        None => unescape_path(v).map(Bookmark::with_path),
                    };
                    match parsed {
                        Some(b) if b.path.is_absolute() => cfg.bookmarks.push(b),
                        _ => bad(&mut warnings),
                    }
                }
                "activation" => match Activation::from_key(v) {
                    Some(a) => cfg.activation = a,
                    None => bad(&mut warnings),
                },
                "folders_first" => cfg.folders_first = v != "false" && v != "0",
                "trash_visible" => cfg.trash_visible = v != "false" && v != "0",
                "network_visible" => cfg.network_visible = v != "false" && v != "0",
                "delete_key_permanent" => cfg.delete_key_permanent = v == "true" || v == "1",
                "confirm_operations" => cfg.confirm_operations = v == "true" || v == "1",
                "confirm_operation_close" => {
                    cfg.confirm_operation_close = v == "true" || v == "1";
                }
                "notifications" => cfg.notifications = v != "false" && v != "0",
                "dnd_move_source" => match DndMoveSource::from_key(v) {
                    Some(p) => cfg.dnd_move_source = p,
                    None => bad(&mut warnings),
                },
                "window_placement" => match WindowPlacement::from_key(v) {
                    Some(p) => cfg.window_placement = p,
                    None => bad(&mut warnings),
                },
                "ui_scale" => {
                    if v == "auto" {
                        cfg.ui_scale = None;
                    } else {
                        match v.parse::<f32>() {
                            Ok(n) if (0.5..=4.0).contains(&n) => cfg.ui_scale = Some(n),
                            _ => bad(&mut warnings),
                        }
                    }
                }
                "mouse_back_button" => match v.parse::<u8>() {
                    Ok(n) if (2..=255).contains(&n) => cfg.mouse_back_button = n,
                    _ => bad(&mut warnings),
                },
                "mouse_forward_button" => match v.parse::<u8>() {
                    Ok(n) if (2..=255).contains(&n) => cfg.mouse_forward_button = n,
                    _ => bad(&mut warnings),
                },
                "terminal" => match unescape_path(v) {
                    Some(p) if p.is_absolute() => cfg.terminal = Some(p),
                    _ => bad(&mut warnings),
                },
                "editor" => match unescape_path(v) {
                    Some(p) if p.is_absolute() => cfg.editor = Some(p),
                    _ => bad(&mut warnings),
                },
                "network_path" => match unescape_path(v) {
                    Some(p) if p.is_absolute() => {
                        let s = p.display().to_string();
                        if !s.is_empty()
                            && cfg.network_paths.len() < crate::app::NETWORK_PATHS_MAX
                            && !cfg.network_paths.contains(&s)
                        {
                            cfg.network_paths.push(s);
                        }
                    }
                    _ => bad(&mut warnings),
                },
                "action" => {
                    if cfg.actions.len() >= crate::actions::ACTIONS_MAX {
                        warnings.push(format!(
                            "line {}: more than {} actions; ignored",
                            n + 1,
                            crate::actions::ACTIONS_MAX
                        ));
                        continue;
                    }
                    match crate::actions::parse_escaped_argv(v) {
                        Some(a) => match crate::actions::check_action(&a.name, &a.argv) {
                            Ok(()) => cfg.actions.push(a),
                            Err(e) => {
                                warnings.push(format!("line {}: action rejected: {e}", n + 1))
                            }
                        },
                        None => warnings.push(format!(
                            "line {}: action is malformed; expected name and argv elements",
                            n + 1
                        )),
                    }
                }
                k if k.starts_with("thumbnail_preset.") => {
                    let name = &k["thumbnail_preset.".len()..];
                    let Some(preset) = ThumbSize::from_key(name) else {
                        warnings.push(format!("line {}: unknown thumbnail preset {name}", n + 1));
                        continue;
                    };
                    match parse_box(v) {
                        Some((w, h)) => cfg.set_preset_box(preset, w, h),
                        None => bad(&mut warnings),
                    }
                }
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
            .retain(|b| b.path.is_absolute() && seen.insert(b.path.clone()));
        cfg.bookmarks.truncate(64);
        if cfg.mouse_back_button == cfg.mouse_forward_button {
            let replacement = if cfg.mouse_back_button == 9 { 8 } else { 9 };
            warnings.push(format!(
                "mouse_back_button and mouse_forward_button both use button {}; forward restored to {replacement}",
                cfg.mouse_back_button
            ));
            cfg.mouse_forward_button = replacement;
        }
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
        s.push_str("version = 3\n");
        s.push_str(&format!("start_location = {}\n", self.start_location.key()));
        s.push_str(&format!("restore_session = {}\n", self.restore_session));
        s.push_str(&format!("activation = {}\n", self.activation.key()));
        s.push_str(&format!("show_hidden = {}\n", self.show_hidden));
        s.push_str(&format!("language = {}\n", self.language));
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
        s.push_str(&format!("theme = {}\n", self.theme.key()));
        s.push_str(&format!("contrast = {}\n", self.contrast.key()));
        s.push_str(&format!(
            "text_scale = {}\n",
            match self.text_scale {
                TextScale::Small => "small",
                TextScale::Normal => "normal",
                TextScale::Large => "large",
            }
        ));
        s.push_str(&format!("thumbnail_size = {}\n", self.thumb_size.key()));
        for preset in ThumbSize::ALL {
            let (w, h) = self.preset_box(preset);
            s.push_str(&format!("thumbnail_preset.{} = {w}x{h}\n", preset.key()));
        }
        s.push_str(&format!(
            "ui_scale = {}\n",
            self.ui_scale
                .map(|v| format!("{v:.3}"))
                .unwrap_or_else(|| "auto".into())
        ));
        s.push_str(&format!("folders_first = {}\n", self.folders_first));
        s.push_str(&format!("trash_visible = {}\n", self.trash_visible));
        s.push_str(&format!("network_visible = {}\n", self.network_visible));
        s.push_str(&format!(
            "delete_key_permanent = {}\n",
            self.delete_key_permanent
        ));
        s.push_str(&format!(
            "confirm_operations = {}\n",
            self.confirm_operations
        ));
        s.push_str(&format!(
            "confirm_operation_close = {}\n",
            self.confirm_operation_close
        ));
        s.push_str(&format!("notifications = {}\n", self.notifications));
        s.push_str(&format!(
            "dnd_move_source = {}\n",
            self.dnd_move_source.key()
        ));
        s.push_str(&format!(
            "window_placement = {}\n",
            self.window_placement.key()
        ));
        s.push_str(&format!("mouse_back_button = {}\n", self.mouse_back_button));
        s.push_str(&format!(
            "mouse_forward_button = {}\n",
            self.mouse_forward_button
        ));
        if let Some(t) = &self.terminal {
            s.push_str(&format!("terminal = {}\n", escape_path(t)));
        }
        if let Some(e) = &self.editor {
            s.push_str(&format!("editor = {}\n", escape_path(e)));
        }
        for np in &self.network_paths {
            let p = PathBuf::from(np);
            if p.is_absolute() {
                s.push_str(&format!("network_path = {}\n", escape_path(&p)));
            }
        }
        for a in &self.actions {
            if let Some(line) = crate::actions::encode_escaped_argv(a) {
                s.push_str(&format!("action = {line}\n"));
            }
        }
        s.push_str(&format!("default_layout = {}\n", self.layout.key()));
        s.push_str(&format!("image_thumbnails = {}\n", self.images));
        s.push_str(&format!("video_thumbnails = {}\n", self.videos));
        s.push_str(&format!("frame_pct = {}\n", self.frame_pct));
        s.push_str(&format!("prefetch_rows = {}\n", self.prefetch_rows));
        s.push_str(&format!("workers = {}\n", self.workers));
        s.push_str(&format!("meta_workers = {}\n", self.meta_workers));
        s.push_str(&format!("worker_mem_mb = {}\n", self.worker_mem_mb));
        s.push_str(&format!("cache_mb = {}\n", self.cache_mb));
        s.push_str(&format!("diagnostics = {}\n", self.diagnostics));
        for b in &self.bookmarks {
            match b.label.as_deref().filter(|l| !l.trim().is_empty()) {
                Some(label) => s.push_str(&format!(
                    "bookmark = {} {}\n",
                    escape_text(label),
                    escape_path(&b.path)
                )),
                None => s.push_str(&format!("bookmark = {}\n", escape_path(&b.path))),
            }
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
pub fn escape_bytes(bytes: &[u8]) -> String {
    let mut s = String::new();
    for &b in bytes {
        // Spaces are escaped too: config and session records are
        // space-separated. `%XX` preserves every non-UTF-8 byte.
        if (0x21..0x7f).contains(&b) && b != b'%' {
            s.push(b as char);
        } else {
            s.push('%');
            s.push_str(&format!("{b:02X}"));
        }
    }
    s
}

pub fn unescape_bytes(s: &str) -> Option<Vec<u8>> {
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
    Some(out)
}

pub fn escape_path(p: &Path) -> String {
    escape_bytes(p.as_os_str().as_bytes())
}

pub fn unescape_path(s: &str) -> Option<PathBuf> {
    unescape_bytes(s).map(|b| PathBuf::from(std::ffi::OsString::from_vec(b)))
}

pub fn escape_text(s: &str) -> String {
    escape_bytes(s.as_bytes())
}

pub fn unescape_text(s: &str) -> Option<String> {
    String::from_utf8(unescape_bytes(s)?).ok()
}

pub fn nearest_preset_of(presets: &[[i32; 2]; 5], w: i32, h: i32) -> ThumbSize {
    let mut best = ThumbSize::Medium;
    let mut best_d = i64::MAX;
    for p in ThumbSize::ALL {
        let b = presets[p.index()];
        let d = ((b[0] - w) as i64).pow(2) + ((b[1] - h) as i64).pow(2);
        if d < best_d {
            best_d = d;
            best = p;
        }
    }
    best
}

fn parse_box(v: &str) -> Option<(i32, i32)> {
    let (w, h) = v.split_once('x')?;
    let w: i32 = w.trim().parse().ok()?;
    let h: i32 = h.trim().parse().ok()?;
    if !(THUMB_MIN..=THUMB_MAX).contains(&w) || !(THUMB_MIN..=THUMB_MAX).contains(&h) {
        return None;
    }
    Some((w, h))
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
    pub group_by: u8,
    pub preview_pane: bool,
    pub scroll: i64,
    /// Legacy preset index from version 2 sessions.
    pub thumb: u8,
    /// Exact logical thumbnail box. `None` means use the configured preset.
    pub thumb_box: Option<(i32, i32)>,
    pub folders_first: bool,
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

    /// Tolerant reader. A missing or malformed line is skipped; an unknown
    /// field from a newer version is skipped, but a declared newer format
    /// version is rejected as a whole so an old binary cannot misinterpret
    /// state. Version 2 is the historical unversioned format.
    pub fn load_from(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut preset = LayoutPreset::DualH;
        let mut ratios = Vec::new();
        let mut active = 0usize;
        let mut target = 1usize;
        let mut panes: Vec<SessionPane> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once(' ') else {
                continue;
            };
            match k {
                "version" => match v.trim().parse::<u32>() {
                    Ok(ver) if ver <= 3 => {}
                    // A newer writer may rely on fields this binary cannot
                    // interpret; start fresh instead of half-restoring.
                    _ => return None,
                },
                "layout" => {
                    if let Some(p) = match v.trim() {
                        "single" => Some(LayoutPreset::Single),
                        "dual-h" => Some(LayoutPreset::DualH),
                        "dual-v" => Some(LayoutPreset::DualV),
                        "triple" => Some(LayoutPreset::Triple),
                        "quad" => Some(LayoutPreset::Quad),
                        _ => None,
                    } {
                        preset = p;
                    }
                }
                "ratios" => {
                    ratios = v
                        .split(',')
                        .filter_map(|x| x.parse::<f32>().ok())
                        .map(|x| x.clamp(0.1, 0.9))
                        .collect();
                }
                "active" => {
                    if let Ok(n) = v.trim().parse() {
                        active = n;
                    }
                }
                "target" => {
                    if let Ok(n) = v.trim().parse() {
                        target = n;
                    }
                }
                "pane" => {
                    let Ok(active_tab) = v.trim().parse() else {
                        continue;
                    };
                    panes.push(SessionPane {
                        tabs: Vec::new(),
                        active_tab,
                    });
                }
                "tab" => {
                    // tab <sort> <desc> <mode> <scroll> <histpos> <filter> <path>
                    let mut it = v.splitn(7, ' ');
                    let parsed = (|| {
                        let sort: u8 = it.next()?.parse().ok()?;
                        let desc = it.next()? == "1";
                        let mode: u8 = it.next()?.parse().ok()?;
                        let scroll: i64 = it.next()?.parse().ok()?;
                        let hist_pos: usize = it.next()?.parse().ok()?;
                        let filter = unescape_path(it.next()?)?;
                        let path = unescape_path(it.next()?)?;
                        Some((sort, desc, mode, scroll, hist_pos, filter, path))
                    })();
                    let Some((sort, desc, mode, scroll, hist_pos, filter, path)) = parsed else {
                        continue;
                    };
                    let Some(pane) = panes.last_mut() else {
                        continue;
                    };
                    pane.tabs.push(SessionTab {
                        path,
                        history: Vec::new(),
                        hist_pos,
                        sort: sort.min(3),
                        desc,
                        mode: mode.min(3),
                        filter: filter.to_string_lossy().to_string(),
                        group_by: 0,
                        preview_pane: false,
                        scroll,
                        thumb: 1,
                        thumb_box: None,
                        folders_first: true,
                        name_w: 0,
                        col_w: [0; 3],
                    });
                }
                "group" => {
                    if let Some(tab) = panes.last_mut().and_then(|p| p.tabs.last_mut()) {
                        tab.group_by = v.trim().parse::<u8>().unwrap_or(0).min(3);
                    }
                }
                "preview" => {
                    if let Some(tab) = panes.last_mut().and_then(|p| p.tabs.last_mut()) {
                        tab.preview_pane = v.trim() == "1";
                    }
                }
                "cols" => {
                    let Some(tab) = panes.last_mut().and_then(|p| p.tabs.last_mut()) else {
                        continue;
                    };
                    let mut it = v.split_whitespace();
                    let parsed = (|| {
                        let thumb = it.next()?.parse::<u8>().ok()?.min(4);
                        let name_w = it.next()?.parse::<i32>().ok()?.max(0);
                        let mut col_w = [0; 3];
                        for w in &mut col_w {
                            *w = it.next()?.parse::<i32>().ok()?.max(0);
                        }
                        Some((thumb, name_w, col_w))
                    })();
                    if let Some((thumb, name_w, col_w)) = parsed {
                        tab.thumb = thumb;
                        tab.name_w = name_w;
                        tab.col_w = col_w;
                    }
                }
                "view" => {
                    let Some(tab) = panes.last_mut().and_then(|p| p.tabs.last_mut()) else {
                        continue;
                    };
                    let mut it = v.split_whitespace();
                    let parsed = (|| {
                        let folders = it.next()? == "1";
                        let w: i32 = it.next()?.parse().ok()?;
                        let h: i32 = it.next()?.parse().ok()?;
                        Some((folders, w, h))
                    })();
                    if let Some((folders, w, h)) = parsed {
                        tab.folders_first = folders;
                        if (THUMB_MIN..=THUMB_MAX).contains(&w)
                            && (THUMB_MIN..=THUMB_MAX).contains(&h)
                        {
                            tab.thumb_box = Some((w, h));
                        }
                    }
                }
                "hist" => {
                    let Some(path) = unescape_path(v) else {
                        continue;
                    };
                    if let Some(tab) = panes.last_mut().and_then(|p| p.tabs.last_mut()) {
                        tab.history.push(path);
                    }
                }
                _ => {
                    // Unknown field: tolerate for forward-compatible additive
                    // data. The version check above still rejects a whole
                    // newer format.
                }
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
        atomic_write(path, self.to_text().as_bytes())
    }

    /// Serialise the session for embedding in a named workspace record.
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        s.push_str("version 3\n");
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
                if t.group_by != 0 {
                    s.push_str(&format!("group {}\n", t.group_by));
                }
                if t.preview_pane {
                    s.push_str("preview 1\n");
                }
                if let Some((w, h)) = t.thumb_box {
                    s.push_str(&format!(
                        "view {} {} {}\n",
                        if t.folders_first { 1 } else { 0 },
                        w,
                        h
                    ));
                }
                for h in &t.history {
                    s.push_str(&format!("hist {}\n", escape_path(h)));
                }
            }
        }
        s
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
            editor: Some(PathBuf::from("/usr/bin/vim")),
            ..Config::default()
        };
        c.bookmarks.push(Bookmark::new(
            Some("Temp space".into()),
            PathBuf::from("/tmp"),
        ));
        c.save_to(&path).unwrap();
        let (got, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!(got.density, Density::Compact);
        assert_eq!(got.thumb_size, ThumbSize::Large);
        assert_eq!(got.cache_mb, 512);
        assert_eq!(got.editor, Some(PathBuf::from("/usr/bin/vim")));
        assert_eq!(got.worker_mem_mb, Config::default().worker_mem_mb);
        assert_eq!(
            got.bookmarks,
            vec![Bookmark::new(
                Some("Temp space".into()),
                PathBuf::from("/tmp")
            )]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn contrast_round_trips_and_rejects_unknown_values() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-contrast-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        let mut cfg = Config {
            contrast: Contrast::High,
            ..Config::default()
        };
        cfg.save_to(&path).unwrap();
        let (got, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!(got.contrast, Contrast::High);
        cfg.contrast = Contrast::Auto;
        cfg.save_to(&path).unwrap();
        let (got, _) = Config::load_from(&path);
        assert_eq!(got.contrast, Contrast::Auto);
        std::fs::write(&path, "version = 3\ncontrast = sideways\n").unwrap();
        let (got, warns) = Config::load_from(&path);
        assert_eq!(got.contrast, Contrast::Auto);
        assert!(!warns.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn desktop_notifications_default_on_and_round_trip() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-notify-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        let mut cfg = Config::default();
        assert!(cfg.notifications, "notifications default on");
        cfg.notifications = false;
        cfg.save_to(&path).unwrap();
        let (got, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert!(!got.notifications);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn operation_confirmation_is_opt_in_and_round_trips() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-confirm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        let mut cfg = Config::default();
        assert!(!cfg.confirm_operations, "confirmation must default off");
        cfg.save_to(&path).unwrap();
        let (got, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert!(!got.confirm_operations);
        cfg.confirm_operations = true;
        cfg.save_to(&path).unwrap();
        let (got, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert!(got.confirm_operations);
        assert!(
            !got.confirm_operation_close,
            "completed operation reports close by default"
        );
        cfg.confirm_operation_close = true;
        cfg.save_to(&path).unwrap();
        let (got, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert!(got.confirm_operation_close);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A drag that lands as a move must default to the recoverable disposal, and
    /// `permanent` must survive a save/load cycle so the opt-out is deliberate
    /// and sticky rather than per-session.
    #[test]
    fn drag_move_source_defaults_to_trash_and_round_trips() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-dndmove-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        let mut cfg = Config::default();
        assert_eq!(
            cfg.dnd_move_source,
            DndMoveSource::Trash,
            "drag-move disposal must default to recoverable"
        );
        cfg.save_to(&path).unwrap();
        let (got, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!(got.dnd_move_source, DndMoveSource::Trash);

        cfg.dnd_move_source = DndMoveSource::Permanent;
        cfg.save_to(&path).unwrap();
        let (got, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!(got.dnd_move_source, DndMoveSource::Permanent);

        // An unrecognised value is reported and falls back, never silently
        // upgraded to the irreversible option.
        std::fs::write(&path, "version = 3\ndnd_move_source = yolo\n").unwrap();
        let (got, warns) = Config::load_from(&path);
        assert_eq!(got.dnd_move_source, DndMoveSource::Trash);
        assert!(!warns.is_empty(), "bad value must warn: {warns:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drag_move_source_cycles_between_the_two_policies() {
        assert_eq!(DndMoveSource::Trash.next(), DndMoveSource::Permanent);
        assert_eq!(DndMoveSource::Permanent.next(), DndMoveSource::Trash);
        for k in ["trash", "permanent"] {
            assert_eq!(DndMoveSource::from_key(k).unwrap().key(), k);
        }
        assert!(DndMoveSource::from_key("ask-me-later").is_none());
        assert!(DndMoveSource::Permanent.label().contains("permanently"));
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
        assert_eq!(
            got.bookmarks,
            vec![Bookmark::with_path(PathBuf::from("/tmp"))]
        );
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
                        group_by: 1,
                        preview_pane: true,
                        scroll: 42,
                        thumb: 3,
                        thumb_box: Some((240, 180)),
                        folders_first: false,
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
                        group_by: 0,
                        preview_pane: false,
                        scroll: 0,
                        thumb: 0,
                        thumb_box: Some((112, 84)),
                        folders_first: true,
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
        assert_eq!(g.panes[0].tabs[0].thumb_box, Some((240, 180)));
        assert!(g.panes[0].tabs[0].preview_pane);
        assert_eq!(g.panes[0].tabs[0].group_by, 1);
        assert!(!g.panes[0].tabs[0].folders_first);
        assert_eq!(g.panes[0].tabs[0].name_w, 480);
        assert_eq!(g.panes[0].tabs[0].col_w, [120, 160, 200]);
        assert_eq!(g.panes[1].tabs[0].filter, "rust");
        assert_eq!(g.active, 2);
        assert_eq!(g.ratios, vec![0.4, 0.6]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_two_bookmarks_migrate_to_labelled_entries() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-bm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        std::fs::write(
            &path,
            "version = 2\nbookmark = /tmp/a%20b\nbookmark = Archive /var/tmp\n",
        )
        .unwrap();
        let (cfg, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!(cfg.bookmarks.len(), 2);
        assert_eq!(cfg.bookmarks[0].path, PathBuf::from("/tmp/a b"));
        assert_eq!(cfg.bookmarks[0].display_label(), "a b");
        assert_eq!(cfg.bookmarks[1].display_label(), "Archive");
        assert_eq!(cfg.bookmarks[1].path, PathBuf::from("/var/tmp"));

        // The writer emits version 3 and round-trips the labels/order.
        let p2 = dir.join("config2");
        cfg.save_to(&p2).unwrap();
        let (again, warns) = Config::load_from(&p2);
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!(again.bookmarks, cfg.bookmarks);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mouse_button_mapping_round_trips_and_rejects_duplicates() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-mouse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        let cfg = Config {
            mouse_back_button: 6,
            mouse_forward_button: 7,
            ..Config::default()
        };
        cfg.save_to(&path).unwrap();
        let (got, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!((got.mouse_back_button, got.mouse_forward_button), (6, 7));

        std::fs::write(
            &path,
            "version = 3\nmouse_back_button = 8\nmouse_forward_button = 8\n",
        )
        .unwrap();
        let (got, warns) = Config::load_from(&path);
        assert_eq!(got.mouse_back_button, 8);
        assert_eq!(got.mouse_forward_button, 9);
        assert!(warns.iter().any(|w| w.contains("mouse_forward_button")));

        std::fs::write(
            &path,
            "version = 3\nmouse_back_button = 9\nmouse_forward_button = 9\n",
        )
        .unwrap();
        let (got, _) = Config::load_from(&path);
        assert_eq!((got.mouse_back_button, got.mouse_forward_button), (9, 8));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_round_trips_and_rejects_unknown_names() {
        assert_eq!(Config::default().theme, crate::theme::ThemeId::Graphite);
        let dir = std::env::temp_dir().join(format!("ms-cfg-theme-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        for t in crate::theme::ThemeId::ALL {
            let cfg = Config {
                theme: t,
                ..Config::default()
            };
            cfg.save_to(&path).unwrap();
            let (got, warns) = Config::load_from(&path);
            assert!(warns.is_empty(), "{warns:?}");
            assert_eq!(got.theme, t);
        }
        std::fs::write(&path, "version = 3\ntheme = not-a-theme\n").unwrap();
        let (got, warns) = Config::load_from(&path);
        assert_eq!(got.theme, crate::theme::ThemeId::Graphite);
        assert!(warns.iter().any(|w| w.contains("theme")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn activation_round_trips_and_defaults_to_system() {
        assert_eq!(Config::default().activation, Activation::System);
        let dir =
            std::env::temp_dir().join(format!("ms-cfg-activation-policy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        let cfg = Config {
            activation: Activation::Preview,
            ..Config::default()
        };
        cfg.save_to(&path).unwrap();
        let (got, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!(got.activation, Activation::Preview);
        std::fs::write(&path, "version = 3\nactivation = system\n").unwrap();
        assert_eq!(Config::load_from(&path).0.activation, Activation::System);
        std::fs::write(&path, "version = 3\nactivation = nonsense\n").unwrap();
        let (got, warns) = Config::load_from(&path);
        assert_eq!(got.activation, Activation::System);
        assert!(warns.iter().any(|w| w.contains("activation")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn newer_config_keeps_known_settings_and_warns() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        std::fs::write(
            &path,
            "version = 99\ncache_mb = 512\nfuture_field = value\n",
        )
        .unwrap();
        let (cfg, warns) = Config::load_from(&path);
        assert_eq!(cfg.cache_mb, 512);
        assert!(warns.iter().any(|w| w.contains("version")));
        assert!(warns.iter().any(|w| w.contains("future_field")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_and_malformed_config_use_defaults() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-miss-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("does-not-exist");
        let (cfg, warns) = Config::load_from(&missing);
        assert!(warns.is_empty());
        assert_eq!(cfg.cache_mb, Config::default().cache_mb);

        let bad = dir.join("bad");
        std::fs::write(
            &bad,
            "this is not key value\n= broken\nbookmark = relative\n",
        )
        .unwrap();
        let (cfg, warns) = Config::load_from(&bad);
        assert!(cfg.bookmarks.is_empty());
        assert!(!warns.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn session_version_two_and_malformed_lines_are_tolerated() {
        // Unversioned (historical version 2) session.
        let old = "layout dual-h\nratios 0.5\nactive 0\ntarget 1\npane 0\ntab 0 0 0 0 0 %2Ftmp %2Ftmp\ncols 1 0 0 0 0\nhist %2Ftmp\n";
        let s = Session::parse(old).expect("old session");
        assert_eq!(s.panes.len(), 1);
        assert_eq!(s.panes[0].tabs[0].thumb, 1);
        assert!(s.panes[0].tabs[0].thumb_box.is_none());
        assert!(s.panes[0].tabs[0].folders_first); // safe default

        // Unknown lines and malformed numeric fields are skipped, not fatal.
        let mixed = "version 3\nlayout dual-h\nactive nope\npane 0\ntab 0 0 0 0 0 %2Ftmp %2Ftmp\ncols 1 0 0 0 0\nview 0 240 180\nunknown future data\n";
        let s = Session::parse(mixed).expect("tolerant session");
        assert_eq!(s.panes[0].tabs[0].thumb_box, Some((240, 180)));
        assert!(!s.panes[0].tabs[0].folders_first);

        // A newer declared format is rejected as a whole.
        assert!(Session::parse("version 4\nlayout dual-h\n").is_none());
        // Missing/garbage sessions fall back cleanly.
        assert!(Session::parse("").is_none());
        assert!(Session::parse("not a session\n").is_none());
    }

    #[test]
    fn bookmark_order_labels_and_duplicates_are_handled_without_fs_access() {
        let mut list = Vec::new();
        assert!(bookmark_add(
            &mut list,
            Bookmark::new(Some("First".into()), PathBuf::from("/a")),
            None
        ));
        assert!(bookmark_add(
            &mut list,
            Bookmark::new(Some("Second".into()), PathBuf::from("/b")),
            None
        ));
        assert!(!bookmark_add(
            &mut list,
            Bookmark::new(Some("Duplicate".into()), PathBuf::from("/a")),
            None
        ));
        assert!(bookmark_add(
            &mut list,
            Bookmark::new(Some("Third".into()), PathBuf::from("/c")),
            Some(1)
        ));
        assert_eq!(
            list.iter().map(|b| b.display_label()).collect::<Vec<_>>(),
            vec!["First", "Third", "Second"]
        );
        list[1].label = Some("Renamed".into());
        assert_eq!(list[1].display_label(), "Renamed");
        assert!(bookmark_move(&mut list, 0, 3));
        assert_eq!(
            list.iter().map(|b| b.path.clone()).collect::<Vec<_>>(),
            vec![
                PathBuf::from("/c"),
                PathBuf::from("/b"),
                PathBuf::from("/a")
            ]
        );
        assert!(bookmark_remove(&mut list, 1));
        assert_eq!(list.len(), 2);
        assert!(!bookmark_remove(&mut list, 9));
    }

    #[test]
    fn custom_actions_roundtrip_and_invalid_lines_are_rejected() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-activation-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        std::fs::write(
            &path,
            "version = 3\naction = Slideshow /usr/bin/viewer --start %F\naction = Bad\naction = Empty  \naction = Embed /usr/bin/x --file=%f\n",
        )
        .unwrap();
        let (cfg, warns) = Config::load_from(&path);
        assert_eq!(cfg.actions.len(), 1, "{warns:?}");
        assert_eq!(warns.len(), 3, "{warns:?}");
        assert_eq!(cfg.actions[0].name, "Slideshow");
        assert_eq!(cfg.actions[0].argv[1], "--start");
        assert_eq!(cfg.actions[0].argv[2], "%F");
        // Round-trip: save reloads identically.
        cfg.save_to(&path).unwrap();
        let (cfg2, warns2) = Config::load_from(&path);
        assert!(warns2.is_empty(), "{warns2:?}");
        assert_eq!(cfg2.actions, cfg.actions);
        // Spaces, quotes and shell syntax survive as literal argv bytes.
        let cfg3 = Config {
            actions: vec![crate::actions::CustomAction {
                name: "Tricky $(); \"quotes\"".into(),
                argv: vec![
                    "/usr/bin/x with spaces".into(),
                    "arg; with; semis".into(),
                    "%d".into(),
                ],
            }],
            ..Config::default()
        };
        cfg3.save_to(&path).unwrap();
        let (cfg4, warns4) = Config::load_from(&path);
        assert!(warns4.is_empty(), "{warns4:?}");
        assert_eq!(cfg4.actions[0].name, "Tricky $(); \"quotes\"");
        assert_eq!(cfg4.actions[0].argv[1], "arg; with; semis");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn network_paths_roundtrip_and_reject_relative_paths() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-net-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        std::fs::write(
            &path,
            "version = 3\nnetwork_path = /mnt/incoming\nnetwork_path = relative/nope\nnetwork_path = /mnt/incoming\n",
        )
        .unwrap();
        let (mut cfg, warns) = Config::load_from(&path);
        assert_eq!(cfg.network_paths, vec!["/mnt/incoming"]);
        assert_eq!(
            warns.len(),
            1,
            "relative path warns; duplicate silently deduped: {warns:?}"
        );
        cfg.network_paths.push("/mnt/storage".into());
        cfg.save_to(&path).unwrap();
        let (cfg2, warns2) = Config::load_from(&path);
        assert!(warns2.is_empty());
        assert_eq!(cfg2.network_paths, vec!["/mnt/incoming", "/mnt/storage"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bookmark_labels_with_spaces_are_readable_in_hand_written_config() {
        let dir = std::env::temp_dir().join(format!("ms-cfg-label-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config");
        std::fs::write(
            &path,
            "version = 3\nbookmark = Alpha Labels /tmp/alpha\nbookmark = %C3%9Cmlaut /tmp/u\n",
        )
        .unwrap();
        let (cfg, warns) = Config::load_from(&path);
        assert!(warns.is_empty(), "{warns:?}");
        assert_eq!(cfg.bookmarks[0].display_label(), "Alpha Labels");
        assert_eq!(cfg.bookmarks[1].display_label(), "Ümlaut");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
