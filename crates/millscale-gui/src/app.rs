//! Millscale application shell.
//!
//! State, input, scheduling and overlay logic live here. Drawing is in
//! `render.rs`; background I/O in `work.rs` and the content engine. The UI
//! thread never enumerates, stats, decodes or reads a previewed file.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Write as _;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use crate::gfx::{Canvas, Fonts};
use crate::model::*;
use crate::telemetry::Telemetry;
use crate::x11::*;
use millscale_content::{DiskCache, Engine, Limits, Outcome, Quality, Request as ContentRequest};

use crate::about::{AboutFocus, AboutLayout, AboutState};
use crate::brand::BrandMark;
use crate::commands::{self, Cmd};
use crate::config::{
    Config, LayoutPreset, Session, SessionPane, SessionTab, SidebarMode, StartLocation,
};
use crate::geom::Rect;
use crate::icons::Icon;
use crate::ipc::{self, Entry as LaunchEntry, Launch, LaunchArg as IpcArg};
use crate::keymap::{self, Chord, Context, Keymap, Profile};
use crate::platform::{BackendKind, Event as PlatformEvent};
use crate::theme::{self, Metrics};
use crate::work::{MetaReq, Msg, TextReq, Work};

type GridPlacement = (usize, i32, i32);
type GridHeader = (i32, String);

// ---------------------------------------------------------------- arguments

pub struct Args {
    pub left: Option<PathBuf>,
    pub right: Option<PathBuf>,
    pub w: u16,
    pub h: u16,
    pub exit_after: Option<f64>,
    pub scroll_bench: Option<f64>,
    pub rescan_every: Option<u64>,
    pub cache_dir: Option<PathBuf>,
    pub cache_mb: Option<usize>,
    pub no_cache: bool,
    pub clear_cache: bool,
    /// `None` uses the persisted `workers` setting; an explicit CLI value
    /// overrides it for this run.
    pub content_workers: Option<usize>,
    pub content_queue: usize,
    pub content_mem_mb: usize,
    pub worker_mem_mb: Option<u32>,
    pub mode: Mode,
    pub sort: SortKey,
    pub no_session: bool,
    pub dump: Option<String>,
    /// Deterministic overlay for documentation captures and scripted review.
    pub overlay: Option<String>,
    pub settings_cat: Option<usize>,
    /// Scripted endurance run in seconds (test harness; no user input needed).
    pub endurance: Option<f64>,
    /// Colon-separated directories cycled by the endurance harness.
    pub endurance_dirs: Vec<PathBuf>,
    /// Deterministic one-shot copy-path trigger for clipboard verification.
    pub copy_path: bool,
    /// Scripted verification hooks (never used in normal browsing).
    pub copy_kind: Option<CopyKind>,
    pub select_all_once: bool,
    pub open_terminal_once: bool,
    pub import_bookmarks_once: bool,
    pub thumb_box: Option<(i32, i32)>,
    pub folders_first: Option<bool>,
    pub bookmark_add: bool,
    pub bookmark_rename: Option<(usize, String)>,
    pub bookmark_remove: Option<usize>,
    pub bookmark_move: Option<(usize, usize)>,
    pub bookmark_open_tab: Option<usize>,
    pub workspace_save: Option<String>,
    pub workspace_restore: Option<String>,
    pub workspace_rename: Option<(String, String)>,
    pub workspace_delete: Option<String>,
    pub open_trash_once: bool,
    /// Decoded desktop launch targets (positional paths, file URIs, Trash).
    pub launch: Option<Launch>,
    /// Raw positional/--select arguments, before metadata classification.
    pub open_args: Vec<IpcArg>,
    pub select_arg: Option<IpcArg>,
    /// Start a separate top-level window instead of forwarding the open.
    pub new_window: bool,
    /// True when this process was started to handle a desktop open.
    pub handler: bool,
    /// Headless D-Bus activation mode (ADR-0031).
    pub service: bool,
    /// Explicit per-user FileManager1 enable/disable helpers (ADR-0031).
    pub install_filemanager1: bool,
    pub uninstall_filemanager1: bool,
    /// Scripted input sequence for UI event-path verification (test harness).
    pub script: Vec<ScriptStep>,
    pub script_log: Option<PathBuf>,
    /// Start an XDND drag of the selection to this X11 window (test harness).
    pub xdnd_drag: Option<u32>,
    /// Render a synthetic discovery report instead of touching the network
    /// (documentation/test harness only).
    pub discovery_fixture: Option<PathBuf>,
    /// Headless search benchmark: root directory, query and name/content mode.
    pub search_bench: Option<PathBuf>,
    pub search_query: Option<String>,
    pub search_content: bool,
    /// Explicit logical scale override for scaling validation.
    pub ui_scale: Option<f32>,
    /// Window-system backend selection (`auto` prefers Wayland only on a
    /// Wayland-only session; X11 remains the default when both are present).
    pub backend: BackendKind,
}

/// One step of the deterministic UI harness. It drives the same `key`, `click`
/// and command entry points as real X11 input; only the event source differs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptStep {
    Wait(u64),
    Key {
        sym: u32,
        shift: bool,
        ctrl: bool,
        alt: bool,
    },
    Type(String),
    Wheel(i32),
    Click(i32, i32),
    /// Click in physical X11 coordinates; converted through the display scale
    /// exactly as a real button event is.
    ClickPhysical(i32, i32),
    AssertSelected(String),
    AssertEntries(usize),
    AssertEdit(bool),
    AssertOverlay(String),
    AssertMessage(String),
    AssertOpenWithMin(usize),
    /// At least this many live recursive-search results.
    AssertSearchMin(usize),
    /// Whether the simple "Search inside files" option is enabled.
    AssertSearchContents(bool),
    AssertDefault(String),
    AssertExists(PathBuf),
    Note(String),
    Quit,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            left: None,
            right: None,
            w: 1600,
            h: 1000,
            exit_after: None,
            scroll_bench: None,
            rescan_every: None,
            cache_dir: None,
            cache_mb: None,
            no_cache: false,
            clear_cache: false,
            content_workers: None,
            content_queue: 256,
            content_mem_mb: 320,
            worker_mem_mb: None,
            mode: Mode::Detailed,
            sort: SortKey::Name,
            no_session: false,
            dump: None,
            overlay: None,
            settings_cat: None,
            endurance: None,
            endurance_dirs: Vec::new(),
            copy_path: false,
            copy_kind: None,
            select_all_once: false,
            open_terminal_once: false,
            import_bookmarks_once: false,
            thumb_box: None,
            folders_first: None,
            bookmark_add: false,
            bookmark_rename: None,
            bookmark_remove: None,
            bookmark_move: None,
            bookmark_open_tab: None,
            workspace_save: None,
            workspace_restore: None,
            workspace_rename: None,
            workspace_delete: None,
            open_trash_once: false,
            launch: None,
            open_args: Vec::new(),
            select_arg: None,
            new_window: false,
            handler: false,
            service: false,
            install_filemanager1: false,
            uninstall_filemanager1: false,
            script: Vec::new(),
            script_log: None,
            xdnd_drag: None,
            discovery_fixture: None,
            search_bench: None,
            search_query: None,
            search_content: false,
            ui_scale: None,
            backend: BackendKind::Auto,
        }
    }
}

pub fn parse_args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        let mut val = || it.next();
        match k.as_str() {
            "--left" => a.left = val().map(PathBuf::from),
            "--right" => a.right = val().map(PathBuf::from),
            "--w" => a.w = val().and_then(|v| v.parse().ok()).unwrap_or(a.w),
            "--h" => a.h = val().and_then(|v| v.parse().ok()).unwrap_or(a.h),
            "--exit-after" => a.exit_after = val().and_then(|v| v.parse().ok()),
            "--scroll-bench" => a.scroll_bench = val().and_then(|v| v.parse().ok()),
            "--rescan-every" => a.rescan_every = val().and_then(|v| v.parse().ok()),
            "--cache-dir" => a.cache_dir = val().map(PathBuf::from),
            "--cache-mb" => a.cache_mb = val().and_then(|v| v.parse().ok()),
            "--no-cache" => a.no_cache = true,
            "--clear-cache" => a.clear_cache = true,
            "--content-workers" => a.content_workers = val().and_then(|v| v.parse().ok()),
            "--content-queue" => {
                a.content_queue = val()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(a.content_queue)
            }
            "--content-mem-mb" => {
                a.content_mem_mb = val()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(a.content_mem_mb)
            }
            "--worker-mem-mb" => {
                a.worker_mem_mb = val().and_then(|v| v.parse().ok());
            }
            "--mode" => {
                a.mode = match val().as_deref() {
                    Some("thumbs") => Mode::Thumbs,
                    _ => Mode::Detailed,
                }
            }
            "--sort" => {
                a.sort = match val().as_deref() {
                    Some("size") => SortKey::Size,
                    Some("date") | Some("mtime") => SortKey::Mtime,
                    Some("type") => SortKey::Type,
                    _ => SortKey::Name,
                }
            }
            "--dump" => a.dump = val(),
            "--overlay" => a.overlay = val(),
            "--settings-cat" => a.settings_cat = val().and_then(|v| v.parse().ok()),
            "--endurance" => a.endurance = val().and_then(|v| v.parse().ok()),
            "--copy-path" => a.copy_path = true,
            "--copy-kind" => {
                a.copy_kind = match val().as_deref() {
                    Some("filename") => Some(CopyKind::Filename),
                    Some("parent") => Some(CopyKind::Parent),
                    Some("directory") => Some(CopyKind::Directory),
                    _ => Some(CopyKind::Full),
                }
            }
            "--select-all" => a.select_all_once = true,
            "--open-terminal" => a.open_terminal_once = true,
            "--import-bookmarks" => a.import_bookmarks_once = true,
            "--thumb-box" => a.thumb_box = val().and_then(|v| parse_preset_box(&v)),
            "--folders-first" => {
                a.folders_first = match val().as_deref() {
                    Some("off") | Some("false") | Some("0") => Some(false),
                    _ => Some(true),
                }
            }
            "--bookmark-add" => a.bookmark_add = true,
            "--bookmark-rename" => {
                a.bookmark_rename = val().and_then(|v| {
                    let (i, label) = v.split_once('=')?;
                    Some((i.parse().ok()?, label.to_string()))
                })
            }
            "--bookmark-remove" => a.bookmark_remove = val().and_then(|v| v.parse().ok()),
            "--bookmark-move" => {
                a.bookmark_move = val().and_then(|v| {
                    let (from, to) = v.split_once(':')?;
                    Some((from.parse().ok()?, to.parse().ok()?))
                })
            }
            "--bookmark-open-tab" => a.bookmark_open_tab = val().and_then(|v| v.parse().ok()),
            "--workspace-save" => a.workspace_save = val(),
            "--workspace-restore" => a.workspace_restore = val(),
            "--workspace-rename" => {
                a.workspace_rename = val().and_then(|v| {
                    let (from, to) = v.split_once('=')?;
                    Some((from.to_string(), to.to_string()))
                })
            }
            "--workspace-delete" => a.workspace_delete = val(),
            "--open-trash" => a.open_trash_once = true,
            "--script" => {
                if let Some(path) = val() {
                    match std::fs::read_to_string(&path) {
                        Ok(text) => match parse_script(&text) {
                            Ok(steps) => a.script = steps,
                            Err(e) => {
                                eprintln!("millscale: {path}: {e}");
                                std::process::exit(2);
                            }
                        },
                        Err(e) => {
                            eprintln!("millscale: cannot read script {path}: {e}");
                            std::process::exit(2);
                        }
                    }
                }
            }
            "--script-log" => a.script_log = val().map(PathBuf::from),
            "--discovery-fixture" => a.discovery_fixture = val().map(PathBuf::from),
            "--search-bench" => a.search_bench = val().map(PathBuf::from),
            "--search-query" => a.search_query = val(),
            "--search-content" => a.search_content = true,
            "--ui-scale" => a.ui_scale = val().and_then(|v| v.parse().ok()),
            "--backend" => {
                a.backend = match val().as_deref() {
                    Some("wayland") => BackendKind::Wayland,
                    Some("x11") => BackendKind::X11,
                    _ => BackendKind::Auto,
                }
            }
            "--xdnd-drag" => {
                a.xdnd_drag = val().and_then(|v| {
                    let v = v.trim();
                    u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()
                })
            }
            "--endurance-dirs" => {
                a.endurance_dirs = val()
                    .map(|v| {
                        v.split(':')
                            .filter(|s| !s.is_empty())
                            .map(PathBuf::from)
                            .collect()
                    })
                    .unwrap_or_default()
            }
            "--no-session" => a.no_session = true,
            "--select" => {
                a.select_arg = val().map(|v| IpcArg::from_text(&v));
            }
            "--new-window" => a.new_window = true,
            "--service" => a.service = true,
            "--install-filemanager1" => a.install_filemanager1 = true,
            "--uninstall-filemanager1" => a.uninstall_filemanager1 = true,
            // Forwarding is the default for an external open. The flag is
            // accepted so desktop Actions can be explicit.
            "--new-tab" => {}
            "--" => {
                for rest in it.by_ref() {
                    a.open_args.push(IpcArg::from_text(&rest));
                }
                break;
            }
            "-h" | "--help" => {
                print_help();
                std::process::exit(0);
            }
            _ if k.starts_with('-') => {
                eprintln!("millscale: unknown option {k}");
                std::process::exit(2);
            }
            _ => a.open_args.push(IpcArg::from_text(&k)),
        }
    }
    if a.install_filemanager1 && a.uninstall_filemanager1 {
        eprintln!(
            "millscale: --install-filemanager1 and --uninstall-filemanager1 are mutually exclusive"
        );
        std::process::exit(2);
    }
    let helper = a.install_filemanager1 || a.uninstall_filemanager1;
    if (a.service || helper) && (a.select_arg.is_some() || !a.open_args.is_empty() || a.new_window)
    {
        eprintln!(
            "millscale: --service and the FileManager1 helper options cannot be combined with a window or open target"
        );
        std::process::exit(2);
    }
    if helper && a.service {
        eprintln!("millscale: --service cannot be combined with the FileManager1 helper options");
        std::process::exit(2);
    }
    if a.select_arg.is_some() || !a.open_args.is_empty() {
        // This process was started to handle an external open. It must not
        // restore or overwrite the user's saved session (ADR-0027).
        a.no_session = true;
        a.handler = true;
        let startup_id = std::env::var("XDG_ACTIVATION_TOKEN")
            .or_else(|_| std::env::var("DESKTOP_STARTUP_ID"))
            .unwrap_or_default();
        match ipc::launch_from_args(&a.open_args, a.select_arg.as_ref(), false, startup_id) {
            Ok(l) => {
                a.launch = l;
            }
            Err(e) => {
                eprintln!("millscale: {e}");
                std::process::exit(2);
            }
        }
    }
    a
}

/// Keysym and modifiers for a scripted key name. Supports `ctrl+`, `shift+`
/// and `alt+` prefixes, named keys and single printable characters.
fn script_key(name: &str) -> Option<ScriptStep> {
    let mut rest = name.trim();
    let (mut shift, mut ctrl, mut alt) = (false, false, false);
    loop {
        let lower = rest.to_ascii_lowercase();
        if lower.starts_with("ctrl+") {
            ctrl = true;
            rest = &rest[5..];
        } else if lower.starts_with("shift+") {
            shift = true;
            rest = &rest[6..];
        } else if lower.starts_with("alt+") {
            alt = true;
            rest = &rest[4..];
        } else {
            break;
        }
    }
    let lower = rest.to_ascii_lowercase();
    let sym = match lower.as_str() {
        "return" | "enter" => KEY_RETURN,
        "escape" | "esc" => KEY_ESCAPE,
        "tab" => KEY_TAB,
        "space" => KEY_SPACE,
        "up" => KEY_UP,
        "down" => KEY_DOWN,
        "left" => KEY_LEFT,
        "right" => KEY_RIGHT,
        "home" => KEY_HOME,
        "end" => KEY_END,
        "prior" | "pageup" => KEY_PRIOR,
        "next" | "pagedown" => KEY_NEXT,
        "delete" | "del" => KEY_DELETE,
        "backspace" => KEY_BACKSPACE,
        "plus" => {
            shift = true;
            '+' as u32
        }
        "minus" => '-' as u32,
        f if f.starts_with('f') && f.len() >= 2 && f.len() <= 3 => {
            let n: u32 = f[1..].parse().ok()?;
            if !(1..=12).contains(&n) {
                return None;
            }
            0xffbe + (n - 1)
        }
        _ => {
            let mut chars = rest.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            if c.is_ascii_uppercase() {
                shift = true;
            }
            c.to_ascii_lowercase() as u32
        }
    };
    Some(ScriptStep::Key {
        sym,
        shift,
        ctrl,
        alt,
    })
}

/// Parse the deterministic UI script format. One step per line; `#` comments.
fn parse_script(text: &str) -> Result<Vec<ScriptStep>, String> {
    let mut out = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (cmd, rest) = match line.split_once(char::is_whitespace) {
            Some((a, b)) => (a, b.trim()),
            None => (line, ""),
        };
        let at = n + 1;
        let step = match cmd {
            "wait" => ScriptStep::Wait(
                rest.parse()
                    .map_err(|_| format!("line {at}: wait needs milliseconds"))?,
            ),
            "key" => script_key(rest).ok_or_else(|| format!("line {at}: unknown key '{rest}'"))?,
            "type" => {
                if !rest.is_ascii() {
                    return Err(format!("line {at}: type supports ASCII only"));
                }
                ScriptStep::Type(rest.to_string())
            }
            "wheel" => {
                let dir = match rest {
                    "up" => -1,
                    "down" => 1,
                    _ => return Err(format!("line {at}: wheel needs up|down")),
                };
                ScriptStep::Wheel(dir)
            }
            "click-physical" => {
                let mut it = rest.split_whitespace();
                let x = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("line {at}: click-physical needs X Y"))?;
                let y = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("line {at}: click-physical needs X Y"))?;
                if it.next().is_some() {
                    return Err(format!("line {at}: click-physical takes exactly X Y"));
                }
                ScriptStep::ClickPhysical(x, y)
            }
            "assert-selected" => ScriptStep::AssertSelected(rest.to_string()),
            "assert-entries" => ScriptStep::AssertEntries(
                rest.parse()
                    .map_err(|_| format!("line {at}: expected an entry count"))?,
            ),
            "assert-edit" => ScriptStep::AssertEdit(match rest {
                "some" | "open" | "true" => true,
                "none" | "closed" | "false" => false,
                _ => return Err(format!("line {at}: assert-edit some|none")),
            }),
            "click" => {
                let mut it = rest.split_whitespace();
                let x = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("line {at}: click needs X Y"))?;
                let y = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("line {at}: click needs X Y"))?;
                if it.next().is_some() {
                    return Err(format!("line {at}: click takes exactly X Y"));
                }
                ScriptStep::Click(x, y)
            }
            "assert-overlay" => ScriptStep::AssertOverlay(rest.to_string()),
            "assert-msg" => ScriptStep::AssertMessage(rest.to_string()),
            "assert-open-with-min" => ScriptStep::AssertOpenWithMin(
                rest.parse()
                    .map_err(|_| format!("line {at}: expected a count"))?,
            ),
            "assert-search-min" => ScriptStep::AssertSearchMin(
                rest.parse()
                    .map_err(|_| format!("line {at}: expected a count"))?,
            ),
            "assert-search-contents" => ScriptStep::AssertSearchContents(match rest {
                "on" | "true" | "yes" => true,
                "off" | "false" | "no" => false,
                _ => return Err(format!("line {at}: assert-search-contents on|off")),
            }),
            "assert-default" => ScriptStep::AssertDefault(rest.to_string()),
            "assert-exists" => ScriptStep::AssertExists(PathBuf::from(rest)),
            "note" => ScriptStep::Note(rest.to_string()),
            "quit" => ScriptStep::Quit,
            _ => return Err(format!("line {at}: unknown command '{cmd}'")),
        };
        out.push(step);
    }
    if out.is_empty() {
        return Err("script is empty".into());
    }
    Ok(out)
}

/// Parse a synthetic discovery report for the documentation harness:
/// `kind|host|share|mountpoint|note`.
fn fixture_discovery(path: &Path) -> Vec<crate::discover::Share> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() < 3 {
            continue;
        }
        let kind = match parts[0] {
            "smb" => crate::discover::Kind::Smb,
            "nfs" => crate::discover::Kind::Nfs,
            _ => continue,
        };
        let mounted_at = parts
            .get(3)
            .copied()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        out.push(crate::discover::Share {
            kind,
            host: parts[1].trim().to_string(),
            share: parts[2].trim().to_string(),
            mounted_at,
            note: parts
                .get(4)
                .copied()
                .map(|s| s.trim().to_string())
                .unwrap_or_default(),
        });
        if out.len() >= crate::discover::MAX_SHARES {
            break;
        }
    }
    out
}

/// Headless search benchmark used for the MS-115 performance evidence. It reads
/// only the explicit root and never writes anywhere.
pub fn run_search_bench(args: &Args, root: PathBuf) {
    let text = args.search_query.clone().unwrap_or_default();
    let content = args.search_content;
    let query = crate::search::Query {
        root,
        name: if content { String::new() } else { text.clone() },
        content: if content { text.clone() } else { String::new() },
        content_optional: false,
        include_dirs: true,
        include_hidden: false,
        recursive: true,
        same_filesystem: true,
        ..crate::search::Query::default()
    };
    if let Err(e) = query.validate() {
        eprintln!("millscale: search bench: {e}");
        std::process::exit(2);
    }
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let (hits, summary) =
        crate::search::run_to_completion(query.clone(), &cancel, crate::search::Limits::default());
    let secs = (summary.elapsed_ms / 1000.0).max(0.000_001);
    println!(
        "search-bench root={} kind={} query={:?} hits={} visited={} unreadable={} binary={} too_large={} truncated={} limit={:?} elapsed_ms={:.3} hits_per_s={:.1}",
        query.root.display(),
        if content { "content" } else { "name" },
        text,
        summary.hits,
        summary.progress.visited,
        summary.progress.unreadable,
        summary.progress.binary,
        summary.progress.too_large,
        summary.truncated,
        summary.limit,
        summary.elapsed_ms,
        hits.len() as f64 / secs
    );
}

fn overlay_name(o: Overlay) -> &'static str {
    match o {
        Overlay::None => "none",
        Overlay::Palette => "palette",
        Overlay::Settings => "settings",
        Overlay::Quick => "quick",
        Overlay::Props => "props",
        Overlay::About => "about",
        Overlay::Menu => "menu",
        Overlay::Help => "help",
        Overlay::Diagnostics => "diagnostics",
        Overlay::Confirm => "confirm",
        Overlay::Conflict => "conflict",
        Overlay::Operation => "operation",
        Overlay::Trash => "trash",
        Overlay::BatchRename => "batch-rename",
        Overlay::ArchiveList => "archive-list",
        Overlay::ActionPick => "action-pick",
        Overlay::OpenWith => "open-with",
        Overlay::Discovery => "discovery",
        Overlay::Search => "search",
    }
}

fn print_help() {
    println!(
        "Millscale — native file manager

usage: millscale [options] [PATH|URI]...

  PATH|URI ...             open directories/files; local file:// and trash:// are supported
  --select PATH            open the parent and select PATH
  --new-window             start a separate window instead of forwarding
  --new-tab                forward into a tab (default for a desktop open)
  --service                run headless on the session bus until a request needs a window
  --install-filemanager1   install the explicit per-user FileManager1 activation files
  --uninstall-filemanager1 remove only the files created by --install-filemanager1
  --                       end option parsing; the rest are paths
  --left DIR --right DIR   initial directories (overrides the saved session)
  --w N --h N              initial window size (default 1600x1000)
  --mode detailed|thumbs   initial view for new panes
  --sort name|size|date    initial sort
  --no-session             do not restore the saved session
  --cache-dir DIR          thumbnail cache directory (default $XDG_CACHE_HOME/millscale/thumbs)
  --cache-mb N             disk cache budget override
  --no-cache               run without the persistent thumbnail cache
  --clear-cache            clear a Millscale-owned cache directory at startup
  --exit-after SECS        exit automatically (scripted runs)
  --overlay NAME           open palette|settings|quick|viewer|props|about|help|diagnostics|openwith|search
  --settings-cat N         open Settings on category N (capture harness)
  --copy-path              copy the selected path once after listing (test harness)
  --copy-kind KIND         full|filename|parent|directory (test harness)
  --select-all             select all entries once (test harness)
  --open-terminal          open a terminal once (test harness)
  --import-bookmarks       import GTK/Nemo bookmarks once (test harness)
  --thumb-box WxH          set the active tab thumbnail box (test harness)
  --folders-first on|off   set the active tab folders-first (test harness)
  --bookmark-add           add the active directory once (test harness)
  --bookmark-rename I=NAME rename bookmark label once (test harness)
  --bookmark-remove I      remove bookmark once (test harness)
  --bookmark-move F:T      move bookmark once (test harness)
  --bookmark-open-tab I    open bookmark in a new tab once (test harness)
  --workspace-save NAME    save the current workspace once (test harness)
  --workspace-restore NAME restore a named workspace once (test harness)
  --workspace-rename A=B   rename a named workspace once (test harness)
  --workspace-delete NAME  delete a named workspace once (test harness)
  --open-trash             open the Trash view once (test harness)
  --scroll-bench SECS      scripted continuous-scroll benchmark
  --rescan-every MS        rescan the active pane periodically (benchmark harness)
  --endurance SECS         scripted navigation/scroll/settings soak (test harness)
  --endurance-dirs LIST    colon-separated directories for the soak
  --content-workers N      decoder worker pool override for this run
  --content-queue N        content scheduler queue capacity
  --content-mem-mb N       content scheduler memory permit estimate (MiB)
  --worker-mem-mb N        hard aggregate decoder-worker address-space cap (MiB)
  --dump FILE              write telemetry JSON on exit
  -h, --help               this text

keys: F1 help · F5 copy · F6 move · F7 new folder · F8 trash · F10 menu
      Space quick look · F3 viewer · Ctrl+1 thumbnails · Ctrl+2 details
      Ctrl+K palette · Ctrl+L path · Ctrl+, settings · Ctrl+Shift+1..5 layouts
      Tab pane · Alt+Left/Right/Up history/parent · Ctrl+T/W tabs · Ctrl+Q quit"
    );
}

// ---------------------------------------------------------------- overlays

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Overlay {
    None,
    Palette,
    Settings,
    Quick,
    Props,
    About,
    Menu,
    Help,
    Diagnostics,
    Confirm,
    Conflict,
    Operation,
    Trash,
    BatchRename,
    ArchiveList,
    ActionPick,
    OpenWith,
    Discovery,
    Search,
}

/// Visible rows in the Open With chooser before it scrolls.
pub const OPEN_WITH_ROWS: usize = 8;
/// Visible rows in the network discovery overlay.
pub const DISCOVERY_ROWS: usize = 9;
/// Hard cap on a single-line edit value. Pasting a megabyte into a path or
/// filter field must not turn every keystroke into a full-string scan.
pub const MAX_EDIT_CHARS: usize = 4096;
/// Transient thumbnail failures stop retrying after this many attempts.
pub const MAX_THUMB_ATTEMPTS: u8 = 4;

/// Normalize clipboard or typed input for a single-line field: trailing line
/// breaks are ignored, interior line breaks and tabs become spaces, and any
/// remaining control character is dropped.
pub fn sanitize_edit_input(raw: &str) -> String {
    // A Windows line ending is one break, not two spaces.
    raw.trim_end_matches(['\r', '\n'])
        .replace("\r\n", " ")
        .chars()
        .map(|c| {
            if c == '\r' || c == '\n' || c == '\t' {
                ' '
            } else {
                c
            }
        })
        .filter(|c| !c.is_control())
        .take(MAX_EDIT_CHARS)
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SearchMode {
    Simple,
    Advanced,
}

/// Text fields in the Search overlay. One `EditTarget` variant maps each field to
/// the shared inline editor.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SearchField {
    Simple,
    Name,
    Content,
    Types,
    Min,
    Max,
}

/// Focusable controls. Text focus owns an `Edit`; checkbox/button focus does not,
/// so Space and Enter can toggle or run without inserting characters.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SearchFocus {
    SimpleQuery,
    SimpleRecursive,
    SimpleContents,
    SimpleHidden,
    AdvName,
    AdvContent,
    AdvTypes,
    AdvMin,
    AdvMax,
    AdvCase,
    AdvWord,
    AdvPath,
    AdvDirs,
    AdvHidden,
    AdvRecursive,
    AdvSameFilesystem,
    Run,
    Results,
}

impl SearchFocus {
    pub fn text_field(self) -> Option<SearchField> {
        match self {
            Self::SimpleQuery => Some(SearchField::Simple),
            Self::AdvName => Some(SearchField::Name),
            Self::AdvContent => Some(SearchField::Content),
            Self::AdvTypes => Some(SearchField::Types),
            Self::AdvMin => Some(SearchField::Min),
            Self::AdvMax => Some(SearchField::Max),
            _ => None,
        }
    }
}

/// Live search state. The worker owns the walk; this state owns the bounded
/// batches that have arrived and the form values the user is editing.
pub struct SearchState {
    pub root: PathBuf,
    pub mode: SearchMode,
    pub focus: SearchFocus,
    pub simple: String,
    pub simple_contents: bool,
    pub name: String,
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
    pub running: bool,
    /// Form changed since the last run; the status line says so.
    pub dirty: bool,
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
    pub rx: Option<Receiver<crate::search::Event>>,
    pub hits: Vec<crate::search::Hit>,
    /// Parallel to `hits`: multi-selection for result actions.
    pub selected: Vec<bool>,
    pub saved: Vec<crate::searches::SavedSearch>,
    pub show_saved: bool,
    pub saved_sel: usize,
    pub progress: crate::search::Progress,
    pub summary: Option<crate::search::Summary>,
    pub error: Option<String>,
    pub sel: usize,
    pub scroll: usize,
    pub started: Instant,
    pub elapsed_ms: f64,
}

impl SearchState {
    pub fn new(root: PathBuf, include_hidden: bool) -> Self {
        Self {
            root,
            mode: SearchMode::Simple,
            focus: SearchFocus::SimpleQuery,
            simple: String::new(),
            simple_contents: false,
            name: String::new(),
            content: String::new(),
            types: String::new(),
            min_kib: String::new(),
            max_kib: String::new(),
            case_sensitive: false,
            whole_word: false,
            match_path: false,
            include_dirs: true,
            include_hidden,
            recursive: true,
            same_filesystem: true,
            running: false,
            dirty: false,
            cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            rx: None,
            hits: Vec::new(),
            selected: Vec::new(),
            saved: crate::searches::load(),
            show_saved: false,
            saved_sel: 0,
            progress: crate::search::Progress::default(),
            summary: None,
            error: None,
            sel: 0,
            scroll: 0,
            started: Instant::now(),
            elapsed_ms: 0.0,
        }
    }

    pub fn field_text(&self, field: SearchField) -> &str {
        match field {
            SearchField::Simple => &self.simple,
            SearchField::Name => &self.name,
            SearchField::Content => &self.content,
            SearchField::Types => &self.types,
            SearchField::Min => &self.min_kib,
            SearchField::Max => &self.max_kib,
        }
    }

    pub fn field_mut(&mut self, field: SearchField) -> &mut String {
        match field {
            SearchField::Simple => &mut self.simple,
            SearchField::Name => &mut self.name,
            SearchField::Content => &mut self.content,
            SearchField::Types => &mut self.types,
            SearchField::Min => &mut self.min_kib,
            SearchField::Max => &mut self.max_kib,
        }
    }

    pub fn is_checked(&self, focus: SearchFocus) -> Option<bool> {
        match focus {
            SearchFocus::SimpleRecursive | SearchFocus::AdvRecursive => Some(self.recursive),
            SearchFocus::SimpleContents => Some(self.simple_contents),
            SearchFocus::SimpleHidden | SearchFocus::AdvHidden => Some(self.include_hidden),
            SearchFocus::AdvCase => Some(self.case_sensitive),
            SearchFocus::AdvWord => Some(self.whole_word),
            SearchFocus::AdvPath => Some(self.match_path),
            SearchFocus::AdvDirs => Some(self.include_dirs),
            SearchFocus::AdvSameFilesystem => Some(self.same_filesystem),
            _ => None,
        }
    }

    pub fn toggle_selected(&mut self) {
        if let Some(slot) = self.selected.get_mut(self.sel) {
            *slot = !*slot;
        }
    }

    pub fn select_all_results(&mut self) {
        let all = !self.selected.is_empty() && self.selected.iter().all(|v| *v);
        self.selected.fill(!all);
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        let marked: Vec<PathBuf> = self
            .hits
            .iter()
            .zip(self.selected.iter())
            .filter(|(_, on)| **on)
            .map(|(hit, _)| hit.path.clone())
            .collect();
        if marked.is_empty() {
            self.hits
                .get(self.sel)
                .map(|hit| vec![hit.path.clone()])
                .unwrap_or_default()
        } else {
            marked
        }
    }

    pub fn saved_record(&self, name: String) -> crate::searches::SavedSearch {
        let mut record = crate::searches::SavedSearch {
            name,
            simple: self.simple.clone(),
            simple_contents: self.simple_contents,
            name_query: self.name.clone(),
            content: self.content.clone(),
            types: self.types.clone(),
            min_kib: self.min_kib.clone(),
            max_kib: self.max_kib.clone(),
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            match_path: self.match_path,
            include_dirs: self.include_dirs,
            include_hidden: self.include_hidden,
            recursive: self.recursive,
            same_filesystem: self.same_filesystem,
            ..crate::searches::SavedSearch::default()
        };
        record.set_mode(self.mode);
        record
    }

    pub fn apply_saved(&mut self, record: &crate::searches::SavedSearch) {
        self.mode = record.mode();
        self.simple = record.simple.clone();
        self.simple_contents = record.simple_contents;
        self.name = record.name_query.clone();
        self.content = record.content.clone();
        self.types = record.types.clone();
        self.min_kib = record.min_kib.clone();
        self.max_kib = record.max_kib.clone();
        self.case_sensitive = record.case_sensitive;
        self.whole_word = record.whole_word;
        self.match_path = record.match_path;
        self.include_dirs = record.include_dirs;
        self.include_hidden = record.include_hidden;
        self.recursive = record.recursive;
        self.same_filesystem = record.same_filesystem;
        self.dirty = true;
        self.focus = SearchFocus::Results;
    }

    pub fn toggle(&mut self, focus: SearchFocus) {
        match focus {
            SearchFocus::SimpleRecursive | SearchFocus::AdvRecursive => {
                self.recursive = !self.recursive;
            }
            SearchFocus::SimpleContents => self.simple_contents = !self.simple_contents,
            SearchFocus::SimpleHidden | SearchFocus::AdvHidden => {
                self.include_hidden = !self.include_hidden;
            }
            SearchFocus::AdvCase => self.case_sensitive = !self.case_sensitive,
            SearchFocus::AdvWord => self.whole_word = !self.whole_word,
            SearchFocus::AdvPath => self.match_path = !self.match_path,
            SearchFocus::AdvDirs => self.include_dirs = !self.include_dirs,
            SearchFocus::AdvSameFilesystem => self.same_filesystem = !self.same_filesystem,
            _ => return,
        }
        self.dirty = true;
        self.error = None;
    }

    pub fn focus_order(&self) -> Vec<SearchFocus> {
        match self.mode {
            SearchMode::Simple => vec![
                SearchFocus::SimpleQuery,
                SearchFocus::SimpleRecursive,
                SearchFocus::SimpleContents,
                SearchFocus::SimpleHidden,
                SearchFocus::Run,
                SearchFocus::Results,
            ],
            SearchMode::Advanced => vec![
                SearchFocus::AdvName,
                SearchFocus::AdvContent,
                SearchFocus::AdvTypes,
                SearchFocus::AdvMin,
                SearchFocus::AdvMax,
                SearchFocus::AdvCase,
                SearchFocus::AdvWord,
                SearchFocus::AdvPath,
                SearchFocus::AdvDirs,
                SearchFocus::AdvHidden,
                SearchFocus::AdvRecursive,
                SearchFocus::AdvSameFilesystem,
                SearchFocus::Run,
                SearchFocus::Results,
            ],
        }
    }

    pub fn query(&self) -> crate::search::Query {
        let parse = |s: &str| s.trim().parse::<u64>().unwrap_or(0);
        match self.mode {
            SearchMode::Simple => crate::search::Query {
                root: self.root.clone(),
                name: self.simple.clone(),
                content: if self.simple_contents {
                    self.simple.clone()
                } else {
                    String::new()
                },
                content_optional: true,
                types: String::new(),
                min_kib: 0,
                max_kib: 0,
                case_sensitive: false,
                whole_word: false,
                match_path: false,
                include_dirs: true,
                include_hidden: self.include_hidden,
                recursive: self.recursive,
                same_filesystem: true,
            },
            SearchMode::Advanced => crate::search::Query {
                root: self.root.clone(),
                name: self.name.clone(),
                content: self.content.clone(),
                content_optional: false,
                types: self.types.clone(),
                min_kib: parse(&self.min_kib),
                max_kib: parse(&self.max_kib),
                case_sensitive: self.case_sensitive,
                whole_word: self.whole_word,
                match_path: self.match_path,
                include_dirs: self.include_dirs,
                include_hidden: self.include_hidden,
                recursive: self.recursive,
                same_filesystem: self.same_filesystem,
            },
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditTarget {
    Path,
    Filter,
    Palette,
    HelpSearch,
    KeyboardSearch,
    BookmarkLabel(usize),
    ThumbPreset(crate::theme::ThumbSize),
    TerminalPath,
    Rename,
    BatchPattern,
    BatchStart,
    NewFolder,
    NewFile,
    Symlink,
    Mode,
    AdminChmod,
    AdminChown,
    AdminRename,
    AdminAcl,
    AdminXattr,
    CompressZip,
    CompressTarGz,
    CompressTarZst,
    ExtractName,
    ExtractSelectedName,
    TrashRestoreTo,
    WorkspaceSave,
    WorkspaceRestore,
    WorkspaceRename,
    AddNetwork,
    WorkspaceDelete,
    OpenWithSearch,
    OpenWithName,
    OpenWithCommand,
    Search(SearchField),
    SearchSave,
}

pub struct Edit {
    pub target: EditTarget,
    pub text: String,
    pub cursor: usize,
    /// Value restored when the edit is cancelled.
    pub saved: String,
    /// True until the user moves the caret or types: a path edit starts with
    /// its whole value "selected" so Ctrl+L, type, Enter replaces the path.
    pub select_all: bool,
}

/// Edit targets whose field is drawn inline by their owning surface (path and
/// filter in the toolbar, searches inside their overlay). Everything else uses
/// the shared modal prompt. Kept pure so the prompt/inline contract can be
/// asserted without a display server.
pub fn edit_target_is_inline(target: EditTarget) -> bool {
    matches!(
        target,
        EditTarget::Path
            | EditTarget::BatchPattern
            | EditTarget::BatchStart
            | EditTarget::Palette
            | EditTarget::HelpSearch
            | EditTarget::KeyboardSearch
            | EditTarget::OpenWithSearch
            | EditTarget::OpenWithName
            | EditTarget::OpenWithCommand
            | EditTarget::Search(_)
    )
}

#[derive(Default)]
pub struct PaletteState {
    pub sel: usize,
    pub scroll: usize,
    pub matches: Vec<usize>,
}

#[derive(Default)]
pub struct SettingsUi {
    pub cat: usize,
    pub focus: usize,
    /// Vertical scroll for the category rows.
    pub scroll: i32,
    /// Keyboard Shortcuts screen state.
    pub kb_sel: usize,
    pub kb_scroll: usize,
    pub kb_shortcut: usize,
    pub kb_search: String,
    pub capture: Option<KeyboardCapture>,
    pub conflict: Option<KeyboardConflict>,
    pub kb_show: KeyboardFilter,
    pub kb_category: Option<commands::Category>,
    pub reset_arm: Option<Instant>,
    /// Waiting for the next mouse-button press in Settings.
    pub mouse_capture: Option<MouseNav>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyboardFilter {
    #[default]
    All,
    Assigned,
    Unassigned,
    Modified,
}

impl KeyboardFilter {
    pub fn label(self) -> &'static str {
        match self {
            KeyboardFilter::All => "All",
            KeyboardFilter::Assigned => "Assigned",
            KeyboardFilter::Unassigned => "Unassigned",
            KeyboardFilter::Modified => "Modified",
        }
    }
    pub fn next(self) -> Self {
        match self {
            KeyboardFilter::All => KeyboardFilter::Assigned,
            KeyboardFilter::Assigned => KeyboardFilter::Unassigned,
            KeyboardFilter::Unassigned => KeyboardFilter::Modified,
            KeyboardFilter::Modified => KeyboardFilter::All,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyboardCapture {
    /// Replace the selected shortcut slot.
    Replace(Cmd, usize),
    /// Append a new shortcut to the command.
    Add(Cmd),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct KeyboardConflict {
    pub cmd: Cmd,
    pub chord: Chord,
    pub other: Cmd,
    pub slot: Option<usize>,
}

/// Filesystem items placed on the X11 clipboard. This only advertises URIs;
/// no file content is read or written until a paste is explicitly confirmed.
#[derive(Clone, Debug)]
pub struct ClipboardFiles {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseNav {
    Back,
    Forward,
}

/// Resolve configured X11 mouse buttons. Kept pure so the mapping is testable
/// without a display server.
pub fn mouse_navigation(button: u8, back: u8, forward: u8) -> Option<MouseNav> {
    if button == back {
        Some(MouseNav::Back)
    } else if button == forward {
        Some(MouseNav::Forward)
    } else {
        None
    }
}

/// The plan, dialog title, detail text and confirm label for disposing of
/// Millscale's own originals after an *outgoing* drag-and-drop gesture finished
/// as a move. The destination already holds its copy at this point, so the only
/// question is how the originals go away — recoverably, or not.
///
/// Kept as a pure function so the destructive decision is unit-testable without
/// a compositor, and so the caller cannot accidentally inline a removal.
pub fn dnd_move_disposal(
    policy: crate::config::DndMoveSource,
    paths: Vec<PathBuf>,
) -> (crate::ops::Plan, &'static str, String, &'static str) {
    let count = paths.len();
    match policy {
        crate::config::DndMoveSource::Trash => (
            crate::ops::Plan::trash(paths),
            "Finish drag as move",
            format!(
                "Move {count} item(s) to Trash. The destination already has its copy; the \
                 originals stay recoverable in Trash."
            ),
            "Move to Trash",
        ),
        crate::config::DndMoveSource::Permanent => (
            crate::ops::Plan::delete(paths),
            "Finish drag as move",
            format!(
                "Permanently delete {count} item(s). The destination already has its copy. \
                 This cannot be undone."
            ),
            "Delete permanently",
        ),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ArchiveFormat {
    Zip,
    TarGz,
    TarZst,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CopyKind {
    Full,
    Filename,
    Parent,
    Directory,
}

pub struct QuickState {
    pub tab_key: TabId,
    pub entry: u32,
    pub viewer: bool,
    pub text: Option<Result<(String, bool), String>>,
    pub text_nonce: u64,
    /// Animated GIF playback for the F3 viewer.
    pub gif: Option<crate::work::GifPlayback>,
    pub gif_nonce: u64,
    /// Parsed/rendered document for text-like files.
    pub doc: Option<crate::textview::Doc>,
    pub scroll: usize,
    /// Inclusive line selection.
    pub sel: Option<(usize, usize)>,
    /// Show the exact source instead of the rendered Markdown/JSON view.
    pub raw: bool,
    /// JSON display: tree (true) or pretty formatted (false).
    pub json_tree: bool,
    /// Image viewer: fit multiplier, pixel pan and quarter-turn rotation.
    pub zoom: f32,
    pub pan: (i32, i32),
    pub rotation: u8,
    pub rotated: Option<(Vec<crate::gfx::Px>, u32, u32)>,
    /// Show a bounded hex dump instead of "No preview available".
    pub hex: bool,
}

#[derive(Clone, Copy)]
pub struct PropsState {
    pub tab_key: TabId,
    pub entry: u32,
}

pub struct IdentityView {
    pub uid: u32,
    pub gid: u32,
    pub user: Option<String>,
    pub group: Option<String>,
}

#[derive(Clone, Copy, Default)]
pub struct DirSizeState {
    pub bytes: u64,
    pub files: u64,
    pub dirs: u64,
    pub errors: u64,
    pub cancelled: bool,
    pub free: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MenuKind {
    #[default]
    Application,
    Context,
    Sort,
    Bookmark(usize),
}

pub struct ConfirmState {
    pub title: String,
    pub detail: String,
    pub confirm_label: &'static str,
    pub plan: Option<crate::ops::Plan>,
    pub empty_trash: bool,
    pub delete_trash: bool,
    /// Single non-directory to remove through the administrator path.
    pub admin_delete: Option<PathBuf>,
}

pub struct ConflictState {
    pub conflicts: Vec<PathBuf>,
    pub responder: std::sync::mpsc::Sender<crate::ops::Policy>,
}

pub struct TrashState {
    pub entries: Vec<crate::ops::TrashEntry>,
    pub sel: usize,
    pub scroll: usize,
    pub error: Option<String>,
}

/// Picker state for configured custom actions (MS-210).
pub struct ActionPickState {
    pub sel: usize,
    pub scroll: usize,
}

/// Result of one background Open With step. Loading, launching and default
/// changes all run off the UI thread; the UI only applies the message.
pub enum OpenWithMsg {
    Loaded {
        apps: Vec<crate::openwith::DesktopApp>,
        mime: String,
        default_id: Option<String>,
        custom: Vec<crate::openwith_custom::CustomItem>,
        custom_diagnostics: Vec<String>,
        custom_writable: bool,
        error: Option<String>,
    },
    Launched {
        name: String,
        result: Result<u32, String>,
    },
    DefaultSet {
        app_id: String,
        result: Result<(), String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenWithRow {
    /// A desktop application, optionally pinned by a custom item. A matching
    /// pin replaces the ordinary row rather than duplicating it.
    App { app: usize, pin: Option<u64> },
    /// A custom command supplied by the user.
    Command { item: u64 },
}

#[derive(Clone, Debug)]
pub struct OpenWithManager {
    pub sel: usize,
    pub scroll: usize,
    pub confirm_remove: bool,
    pub pending: bool,
    pub from_chooser: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenWithEditorSource {
    Application,
    Command,
}

#[derive(Clone, Debug)]
pub struct OpenWithEditor {
    /// `None` creates an item; `Some` edits an existing one.
    pub id: Option<u64>,
    pub source_kind: OpenWithEditorSource,
    pub app_id: Option<String>,
    pub name: String,
    pub command: String,
    pub scope: crate::openwith_custom::Scope,
    /// The detected file type offered as a scope choice for a new item. Editing
    /// leaves scope fixed, as does opening the editor from the manager.
    pub allow_mime: Option<String>,
    pub from_manager: bool,
    pub manager_from_chooser: bool,
    pub dirty: bool,
    pub confirm_leave: bool,
    /// The text field to resume after choosing to keep editing a dirty draft.
    pub focus_field: Option<EditTarget>,
    pub error: Option<String>,
    pub pending: bool,
}

#[derive(Clone, Debug)]
pub struct OpenWithAppPicker {
    pub editor: Box<OpenWithEditor>,
    pub matches: Vec<usize>,
    pub sel: usize,
    pub scroll: usize,
}

#[derive(Clone, Debug)]
pub enum OpenWithPage {
    Chooser,
    Manager(OpenWithManager),
    Editor(Box<OpenWithEditor>),
    AppPicker(Box<OpenWithAppPicker>),
}

/// Completion of a catalogue mutation. It is delivered through an application
/// channel so closing the chooser before the atomic write completes cannot drop
/// an error or leave the next view on stale state.
pub enum OpenWithCustomMsg {
    Done {
        action: OpenWithCustomAction,
        result: Result<(u64, crate::openwith_custom::Catalogue), String>,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum OpenWithCustomAction {
    Add,
    Update,
    Remove,
}

/// Searchable XDG application chooser (MS-202) and the custom-item editor.
/// Rows are recomputed only when the filter, catalogue or loaded applications
/// change.
pub struct OpenWithState {
    pub paths: Vec<PathBuf>,
    pub mime: String,
    pub apps: Vec<crate::openwith::DesktopApp>,
    pub rows: Vec<OpenWithRow>,
    pub custom: Vec<crate::openwith_custom::CustomItem>,
    pub custom_diagnostics: Vec<String>,
    pub custom_writable: bool,
    /// Search text remembered while the manager or editor covers the chooser.
    pub query: String,
    pub page: OpenWithPage,
    pub default_id: Option<String>,
    pub sel: usize,
    pub scroll: usize,
    pub loading: bool,
    pub error: Option<String>,
    pub tx: Sender<OpenWithMsg>,
    pub rx: Receiver<OpenWithMsg>,
}

/// Inspector state for the archive-listing overlay: a read-only view of one
/// archive's entries, filled by the bounded `ms-archive-list` worker.
pub struct ArchiveListState {
    pub archive: PathBuf,
    pub token: u64,
    pub identity: Option<crate::ops::ArchiveIdentity>,
    pub entries: Vec<crate::ops::ArchiveEntry>,
    /// Directory components inside the archive, from the root.
    pub current: Vec<String>,
    /// Children of `current`, synthesised from entry paths so TAR archives that
    /// omit explicit directory entries still browse correctly.
    pub children: Vec<ArchiveChild>,
    pub preview: Option<crate::ops::ArchivePreview>,
    pub preview_loading: bool,
    pub preview_index: Option<u64>,
    pub truncated: bool,
    pub loading: bool,
    pub sel: usize,
    pub scroll: usize,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct ArchiveChild {
    pub name: String,
    pub is_dir: bool,
    pub index: Option<u64>,
    pub size: u64,
    pub date: String,
}

impl ArchiveListState {
    /// Rebuild the visible children of `current` from the flat entry list. This
    /// is pure and bounded by the listing cap; no archive I/O happens here.
    pub fn rebuild_children(&mut self) {
        let prefix = self.current.join("/");
        let mut dirs: HashMap<String, ArchiveChild> = HashMap::new();
        let mut files: Vec<ArchiveChild> = Vec::new();
        for entry in &self.entries {
            let name = entry.name.trim_end_matches('/');
            let rel = if prefix.is_empty() {
                name
            } else if name == prefix {
                continue;
            } else if let Some(rest) = name.strip_prefix(&format!("{prefix}/")) {
                rest
            } else {
                continue;
            };
            if rel.is_empty() {
                continue;
            }
            if let Some((first, _rest)) = rel.split_once('/') {
                dirs.entry(first.to_string())
                    .or_insert_with(|| ArchiveChild {
                        name: first.to_string(),
                        is_dir: true,
                        index: None,
                        size: 0,
                        date: String::new(),
                    });
            } else if entry.is_dir {
                dirs.entry(rel.to_string()).or_insert_with(|| ArchiveChild {
                    name: rel.to_string(),
                    is_dir: true,
                    index: None,
                    size: entry.size,
                    date: entry.date.clone(),
                });
            } else {
                files.push(ArchiveChild {
                    name: rel.to_string(),
                    is_dir: false,
                    index: Some(entry.index),
                    size: entry.size,
                    date: entry.date.clone(),
                });
            }
        }
        let mut children: Vec<ArchiveChild> = dirs.into_values().collect();
        children.sort_by_key(|a| a.name.to_lowercase());
        files.sort_by_key(|a| a.name.to_lowercase());
        children.extend(files);
        self.children = children;
        self.sel = self.sel.min(self.children.len().saturating_sub(1));
        self.scroll = self.scroll.min(self.children.len().saturating_sub(10));
    }
}

/// Focusable controls in the batch-rename dialog.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BatchFocus {
    Pattern,
    Start,
    Preserve,
    List,
}

/// Validation state of one preview row. Only `Ok` and `Unchanged` may commit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BatchRowState {
    Ok,
    Unchanged,
    Invalid,
    Duplicate,
    Exists,
}

pub struct BatchPreview {
    pub old: String,
    pub new: String,
    pub state: BatchRowState,
}

/// Live batch-rename form. The preview is recomputed from the tab's loaded
/// names without filesystem I/O; the operation worker revalidates every target
/// before staging.
pub struct BatchRenameState {
    pub dir: PathBuf,
    pub sources: Vec<PathBuf>,
    pub pattern: String,
    pub start: String,
    pub preserve_ext: bool,
    pub focus: BatchFocus,
    pub preview: Vec<BatchPreview>,
    pub error: Option<String>,
    pub scroll: usize,
}

/// User-initiated SMB/NFS discovery state. Results are ephemeral; nothing is
/// persisted and no credentials are involved.
pub struct DiscoveryState {
    pub shares: Vec<crate::discover::Share>,
    pub notes: Vec<String>,
    pub truncated: bool,
    pub sel: usize,
    pub scroll: usize,
    pub loading: bool,
    pub cancelled: bool,
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
    pub rx: Option<Receiver<crate::discover::Report>>,
}

pub struct OpProgress {
    pub done: u32,
    pub total: u32,
    pub current: String,
    pub handle: crate::ops::Handle,
}

pub struct OpReport {
    pub summary: String,
    pub error: Option<String>,
    pub items: Vec<(PathBuf, crate::ops::ItemOutcome, Option<String>)>,
    pub failed: Vec<PathBuf>,
    pub plan: Option<crate::ops::Plan>,
    pub scroll: usize,
}

#[derive(Default)]
pub struct MenuState {
    pub sel: usize,
    pub kind: MenuKind,
    pub anchor: (i32, i32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hover {
    None,
    Tool(Tool),
    Fkey(u8),
    Sidebar(usize),
    Tab(PaneId, usize),
    TabClose(PaneId, usize),
    NewTab(PaneId),
    Crumb(PaneId, usize),
    Refresh(PaneId),
    SortLabel(PaneId),
    SortDir(PaneId),
    Row(TabId, usize),
    Cell(TabId, usize),
    PaneView(PaneId, bool),
    ThumbSlider(PaneId),
    Scrollbar(PaneId),
    Divider(usize),
    PaletteRow(usize),
    SettingsRow(usize),
    SettingsCat(usize),
    MenuRow(usize),
    QuickButton(u8),
    CloseDialog,
    Diagnostics,
    DialogButton(u8),
    TrashRow(usize),
    ArchiveRow(usize),
    AboutRow(usize),
    AboutLink(usize),
    AboutScrollbar,
    AboutToggle,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Back,
    Forward,
    Up,
    Home,
    Filter,
    Search,
    ViewList,
    ViewGrid,
    Layout,
    Palette,
    Settings,
    Menu,
    Path,
}

pub enum Drag {
    Divider {
        path: Vec<u8>,
    },
    Column {
        tab_key: TabId,
        /// 0 name, 1 size, 2 type, 3 modified.
        col: u8,
        start_x: i32,
        start_w: i32,
    },
    ThumbSlider {
        pane: PaneId,
        track: Rect,
    },
    Rows {
        start: (i32, i32),
        moved: bool,
        paths: Vec<PathBuf>,
    },
    Bookmark {
        index: usize,
        start: (i32, i32),
        moved: bool,
    },
    Scrollbar {
        pane: PaneId,
        track: Rect,
        start_y: i32,
        start_scroll: i64,
    },
}

/// How long two primary-button presses on the same entry still form one
/// double-click. The reference host's desktop double-click setting is 400 ms;
/// a small margin keeps a genuine double-click working without treating two
/// deliberate clicks as one. The interval is measured from the backend event
/// timestamp when available, so a slow frame between the presses cannot break
/// the gesture.
pub const DOUBLE_CLICK_MS: u32 = 420;

/// The previous primary-button press on a listing row.
///
/// Double-clicks are recognised by entry identity (pane, tab and the entry's
/// full path), never by exact screen position: the pointer commonly moves a
/// pixel or two between clicks, and the SPEC forbids using a UI position as
/// identity. The backend event time is kept beside the local arrival time so a
/// busy UI thread cannot stretch the measured interval.
#[derive(Clone, Debug)]
pub struct LastClick {
    pub at: Instant,
    /// Backend event timestamp in milliseconds. X11 and Wayland both supply
    /// one; the deterministic script harness deliberately does not.
    pub event_ms: Option<u32>,
    pub pane: PaneId,
    pub tab: TabId,
    /// Full path of the clicked entry (cwd joined with its raw name).
    pub path: PathBuf,
}

impl LastClick {
    /// True when this press completes the double-click started by `self`.
    pub fn pairs_with(&self, pane: PaneId, tab: TabId, path: &Path, event_ms: Option<u32>) -> bool {
        if self.pane != pane || self.tab != tab || self.path != path {
            return false;
        }
        // Event timestamps are backend-monotonic 32-bit milliseconds. Comparing
        // them rather than the processing time keeps a frame that took longer
        // than the threshold from swallowing a genuine double-click. A wrapped
        // difference stays correct for any span below 2^31 ms.
        let elapsed_ms = match (self.event_ms, event_ms) {
            (Some(first), Some(second)) => second.wrapping_sub(first) as u64,
            _ => self.at.elapsed().as_millis() as u64,
        };
        elapsed_ms <= DOUBLE_CLICK_MS as u64
    }
}

/// One in-flight XDND drag from Millscale to another application.
pub struct ExternalDrag {
    pub target: u32,
    pub paths: Vec<PathBuf>,
    pub accepted: bool,
    /// Last action proposed to the target.
    pub requested_action: u32,
    /// Action the target accepted in its most recent XdndStatus.
    pub status_action: u32,
    pub last: (i16, i16),
    pub dropped: bool,
    pub deadline: Option<Instant>,
}

/// One in-flight XDND drop from an external application into Millscale.
pub struct XdndIncoming {
    pub source: u32,
    pub action: u32,
    pub offers_uris: bool,
    pub dest: Option<PathBuf>,
    pub dropped: bool,
    pub timestamp: u32,
}

#[derive(Clone)]
pub struct SidebarItem {
    pub label: String,
    pub path: PathBuf,
    pub icon: Icon,
    pub header: bool,
    /// Cached availability. `true` while a probe is pending so a slow network
    /// mount is never presented as missing by default.
    pub exists: bool,
    pub bookmark: Option<usize>,
    /// A non-navigation sidebar action (for example "Add current folder").
    pub action: Option<Cmd>,
    /// Index into `config.network_paths` when this is a manually added
    /// network location (can be removed); `None` for discovered mounts.
    pub network: Option<usize>,
    /// A recent-file entry: clicking opens the parent and selects the file
    /// instead of trying to browse the file itself.
    pub reveal: bool,
    /// Removable-device target (`/dev/...` or a GVFS URI) and its current
    /// mount point/eject capability. `None` for ordinary sidebar rows.
    pub device: Option<String>,
    pub device_mount: Option<PathBuf>,
    pub device_eject: bool,
}

impl SidebarItem {
    pub fn header(label: &str, icon: Icon) -> Self {
        Self {
            label: label.into(),
            path: PathBuf::new(),
            icon,
            header: true,
            exists: true,
            bookmark: None,
            action: None,
            network: None,
            reveal: false,
            device: None,
            device_mount: None,
            device_eject: false,
        }
    }
}

// ---------------------------------------------------------------- app

pub struct App {
    pub x: crate::platform::Window,
    pub fonts: Option<Fonts>,
    pub canvas: Canvas,
    pub brand: Option<BrandMark>,
    pub cfg: Config,
    /// Unit tests construct Apps without a configuration sandbox; never write
    /// the operator's real config/session from those instances.
    no_persist: bool,
    pub metrics: Metrics,

    pub panes: Vec<Pane>,
    pub layout: LayoutNode,
    pub preset: LayoutPreset,
    pub active: PaneId,
    pub target: PaneId,
    next_pane: PaneId,
    next_tab: TabId,

    pub work: Work,
    pub rx: Receiver<Msg>,
    /// Scoped inotify watcher for live directory change notifications.
    pub watch: crate::watch::Watcher,
    /// Last watch set sent to the watcher (throttled updates).
    watch_sent: Option<Vec<PathBuf>>,
    watch_last_send: Option<Instant>,
    /// Directories with coalesced change events awaiting rescan.
    fs_dirty: HashMap<PathBuf, Instant>,
    pub content: Engine,
    pub content_rx: Receiver<millscale_content::Msg>,
    pub cache: Option<Arc<DiskCache>>,
    pub content_snap: millscale_content::StatsSnapshot,
    pub cache_snap: millscale_content::CacheStats,
    pub tel: Telemetry,
    pub reasons: Vec<String>,
    pub last_failure: Option<(String, Instant)>,

    pub overlay: Overlay,
    pub edit: Option<Edit>,
    /// Pending dead-key combining mark for the next text input.
    dead_compose: Option<char>,
    /// Pending Multi_key compose sequence.
    multi_compose: Option<String>,
    pub palette: PaletteState,
    pub settings_ui: SettingsUi,
    pub quick: Option<QuickState>,
    pub props: Option<PropsState>,
    pub props_size: Option<DirSizeState>,
    props_size_entry: Option<(TabId, u32)>,
    props_size_handle: Option<crate::ops::Handle>,
    pub props_identity: Option<IdentityView>,
    props_identity_entry: Option<(TabId, u32)>,
    props_identity_handle: Option<crate::ops::Handle>,
    pub props_checksum: Option<(PathBuf, String, u64)>,
    props_checksum_entry: Option<(TabId, u32)>,
    props_checksum_handle: Option<crate::ops::Handle>,
    pub about: Option<AboutState>,
    /// Lazy, embedded About mark at the current logical target size.
    pub about_logo: Option<BrandMark>,
    about_logo_px: u32,
    pub menu: MenuState,
    pub confirm: Option<ConfirmState>,
    pub conflict: Option<ConflictState>,
    pub progress: Option<OpProgress>,
    /// Per-item results for the most recent copy/move, used by the report and
    /// retry path.
    pub op_items: Vec<(PathBuf, crate::ops::ItemOutcome, Option<String>)>,
    pub report: Option<OpReport>,
    op_plan: Option<crate::ops::Plan>,
    op_started: Instant,
    op_queue: std::collections::VecDeque<crate::ops::Plan>,
    pub trash: Option<TrashState>,
    pub trash_loading: bool,
    pub archive_list: Option<ArchiveListState>,
    pub archive_list_handle: Option<crate::ops::Handle>,
    pub archive_preview_handle: Option<crate::ops::Handle>,
    archive_token: u64,
    pending_archive_extract: Option<(
        PathBuf,
        Vec<u64>,
        PathBuf,
        Option<crate::ops::ArchiveIdentity>,
    )>,
    pub batch_rename: Option<BatchRenameState>,
    pub action_pick: Option<ActionPickState>,
    pub open_with: Option<OpenWithState>,
    custom_open_with_tx: Sender<OpenWithCustomMsg>,
    custom_open_with_rx: Receiver<OpenWithCustomMsg>,
    pub discovery: Option<DiscoveryState>,
    pub search: Option<SearchState>,
    /// A search result asked the active tab to select this raw file name after
    /// the directory scan completes.
    pending_reveal: Option<(TabId, PathBuf, Vec<u8>)>,
    /// A Properties request that must wait for the parent scan to select the
    /// requested entry.
    pending_props: Option<TabId>,
    /// Raise/focus the window once the first handler-launch paint is ready.
    pending_activate: bool,
    /// Launch-supplied Wayland activation token for the pending raise.
    pending_startup_id: Option<String>,
    /// The desktop activation service, when this process owns the name.
    pub ipc: Option<ipc::Ipc>,
    /// AT-SPI/AccessKit bridge for the custom-painted UI.
    a11y: Option<crate::accessibility::Service>,
    a11y_actions: Option<std::sync::mpsc::Receiver<crate::accessibility::Request>>,
    a11y_tick: Instant,
    /// One bounded GVFS connect/disconnect is allowed at a time.
    gvfs_busy: bool,
    gvfs_id: u64,
    gvfs_pending: Option<(u64, crate::gvfs::Op, String)>,
    /// Last removable device selected in the sidebar, used by the mount,
    /// unmount and eject commands.
    device_sel: Option<SidebarItem>,
    device_busy: bool,
    device_id: u64,
    device_pending: Option<(u64, crate::devices::Op, String, Option<PathBuf>)>,
    admin_busy: bool,
    admin_id: u64,
    admin_pending: Option<(u64, String)>,
    admin_undo: Option<crate::ops::Undo>,
    foreign_paste_pending: bool,
    /// A `Ctrl+V` in a text field is waiting for the system clipboard owner to
    /// deliver plain text. The reply arrives as a SelectionNotify (X11) or
    /// ClipboardText (Wayland) event; the UI never blocks on it.
    text_paste_pending: bool,
    pub op_tx: std::sync::mpsc::Sender<crate::ops::Msg>,
    pub op_rx: std::sync::mpsc::Receiver<crate::ops::Msg>,
    pub undo_stack: Vec<crate::ops::Journal>,
    pub redo_stack: Vec<crate::ops::Journal>,
    /// Direction of the journal worker currently running, if any.
    pub journal_pending: Option<crate::ops::Direction>,
    pub hover: Hover,
    pub clipboard: Option<String>,
    /// File clipboard payload advertised alongside the text path clipboard.
    pub clipboard_files: Option<ClipboardFiles>,
    pub keymap: Keymap,
    pub help_query: String,
    pub help_scroll: usize,
    /// Recently closed tabs, newest last, for Ctrl+Shift+T.
    pub closed_tabs: Vec<(PaneId, Tab)>,
    /// Keycodes currently held down. Used to suppress non-repeatable commands.
    pressed_keys: HashSet<u8>,
    pub mouse: (i32, i32),
    pub drag: Option<Drag>,
    pub xdnd_out: Option<ExternalDrag>,
    pub xdnd_in: Option<XdndIncoming>,
    /// Current modifier intent for an outgoing X11 drag (ADR-0033).
    drag_shift: bool,
    drag_ctrl: bool,
    /// A compositor-managed Wayland drag is in progress for the row gesture.
    wayland_drag: bool,
    /// A mouse drag is extending the Quick Look/viewer line selection.
    quick_drag: bool,
    pub msg: Option<(String, Instant, bool)>,
    pub last_click: Option<LastClick>,

    pub dirty: Vec<Rect>,
    pub dirty_all: bool,
    pub running: bool,
    pub show_metrics: bool,
    pub devices: Vec<SidebarItem>,
    pub networks: Vec<SidebarItem>,
    pub places: Vec<SidebarItem>,
    sidebar_gen: u64,
    sidebar_refresh: bool,
    /// Availability aligned with `cfg.bookmarks`; `None` while probing.
    pub bookmark_avail: Vec<Option<bool>>,
    pub workspaces: crate::workspaces::WorkspaceStore,
    /// Bookmark selected by a sidebar context menu, so the registry command
    /// always knows its operand instead of guessing from pointer state.
    pub bookmark_sel: Option<usize>,
    /// Selected manual network location (MS-208) for removal commands.
    pub network_sel: Option<usize>,
    /// Vertical scroll offset of the sidebar content in logical pixels.
    pub sidebar_scroll: i32,
    bookmark_gen: u64,
    bookmark_import_gen: u64,
    bookmark_refresh: bool,
    /// Effective display scale used for physical thumbnail requests.
    pub ui_scale: f32,
    /// Observed X11 window state/geometry used by the placement record.
    pub window_state: crate::window::WindowState,
    pub window_normal: Option<Rect>,
    window_dirty: bool,
    window_last_save: Instant,
    session_warned: bool,

    pub startup: Instant,
    pub startup_painted: bool,
    pub nav_t0: Option<Instant>,
    pub first_thumb_ms: Option<f64>,
    pub viewport_done_ms: Option<f64>,
    pub pending_preview: HashMap<TabId, u64>,

    pub tel_tick: Instant,
    pub last_present: Instant,
    pub scroll_start: Option<Instant>,
    pub scroll_tick: Instant,
    pub scroll_dir: bool,
    pub last_rescan: Instant,
    endurance_phase: usize,
    endurance_next: Instant,
    endurance_scroll_tick: Instant,
    endurance_scroll_up: bool,
    pub args: Args,
    script_index: usize,
    script_wait_until: Instant,
    script_start: Instant,
    script_log_file: Option<std::fs::File>,
    script_failed: bool,
    script_done: bool,
    pending_overlay: Option<String>,
    copied_once: bool,
    scripted_done: bool,
}

impl App {
    pub fn new(args: Args) -> Result<Self, Box<dyn std::error::Error>> {
        Self::new_with_ipc(args, None)
    }

    /// Construct the application with an optional pre-acquired desktop
    /// service. `main` forwards a handler launch before constructing a window;
    /// tests pass `None` and `new` acquires the service in-process.
    pub fn new_with_ipc(
        args: Args,
        service: Option<ipc::Ipc>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let (cfg, warns) = if std::env::var_os("MILLSCALE_NO_CONFIG").is_some() {
            (Config::default(), Vec::new())
        } else {
            Config::load()
        };
        let mut cfg = cfg;
        let mut warns = warns;
        let theme = if cfg.contrast == crate::config::Contrast::High
            || (cfg.contrast == crate::config::Contrast::Auto && desktop_high_contrast())
        {
            crate::theme::ThemeId::HighContrast
        } else {
            cfg.theme
        };
        crate::theme::set_theme(theme);
        if let Some(scale) = args.ui_scale {
            cfg.ui_scale = Some(scale.clamp(1.0, 2.5));
        }
        if let Some(mb) = args.cache_mb {
            cfg.cache_mb = crate::config::clamp_cache_mb(u32::try_from(mb).unwrap_or(u32::MAX));
        }
        if let Some(mb) = args.worker_mem_mb {
            cfg.worker_mem_mb = crate::config::clamp_worker_mem_mb(mb);
        }
        let isolated = std::env::var_os("MILLSCALE_NO_CONFIG").is_some();
        let saved_window = if isolated {
            None
        } else {
            crate::window::WindowRecord::load()
        };
        let mut x = crate::platform::Window::open(
            args.backend,
            args.w,
            args.h,
            "Millscale",
            cfg.window_placement,
            saved_window.as_ref(),
        )?;
        x.set_title("Millscale");
        let ui_scale = cfg
            .ui_scale
            .or_else(|| x.recommended_scale())
            .map(|s| s.clamp(1.0, 2.5))
            .unwrap_or(1.0);
        x.set_scale(ui_scale);
        x.w = ((args.w as f32) / ui_scale).round().max(1.0) as u16;
        x.h = ((args.h as f32) / ui_scale).round().max(1.0) as u16;
        x.set_physical_size(args.w, args.h);
        let observed_geom = x.window_geometry();
        let initial_window_state = x.initial_state;
        let fonts = Fonts::load().map_err(std::io::Error::other)?;
        let brand = BrandMark::load((28.0 * ui_scale).round() as u32);
        let metrics = Metrics::new(cfg.density, cfg.text_scale);

        // Every background channel wakes the event loop through one self-pipe,
        // letting A settled loop sleep with an infinite timeout.
        let waker = x.waker();
        let notify: Option<crate::platform::Notify> = Some(Arc::new(move || waker.wake()));
        let (work, rx) = Work::spawn_with_waker(2, cfg.meta_workers as usize, 1, notify.clone());
        let watch = crate::watch::Watcher::start_with_waker(work.msg_tx(), work.notify());
        let cache = if args.no_cache {
            None
        } else {
            let dir = args
                .cache_dir
                .clone()
                .unwrap_or_else(millscale_content::default_cache_dir);
            let budget = (cfg.cache_mb as usize) << 20;
            if args.clear_cache {
                // Explicit CLI maintenance still runs synchronously so the
                // clear finishes before browsing starts.
                let c = std::sync::Arc::new(DiskCache::open(dir, budget));
                c.clear();
                Some(c)
            } else {
                // Sweeping 10k–25k shard entries belongs on a background
                // thread; startup paints before it completes.
                Some(DiskCache::open_async(dir, budget))
            }
        };
        let (content, content_rx) = Engine::new_with_waker(
            Limits {
                // The persisted setting is the normal source; the CLI exists
                // for scripted runs and overrides it for this process.
                workers: content_worker_count(&args, &cfg),
                queue_max: crate::config::clamp_queue(
                    u32::try_from(args.content_queue).unwrap_or(u32::MAX),
                ),
                mem_max: (crate::config::clamp_content_mem_mb(
                    u32::try_from(args.content_mem_mb).unwrap_or(u32::MAX),
                ) as u64)
                    << 20,
                worker_aggregate_mb: cfg.worker_mem_mb as u64,
                ..Default::default()
            },
            cache.clone(),
            notify,
        );

        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        let cwd = std::env::current_dir().unwrap_or_else(|_| home.clone());
        // Start location is authoritative when there is no explicit CLI path.
        let start_left = match cfg.start_location {
            StartLocation::Home => home.clone(),
            StartLocation::LastSession | StartLocation::CurrentDir => cwd.clone(),
        };
        let left = args.left.clone().unwrap_or_else(|| start_left.clone());
        let right = args.right.clone().unwrap_or_else(|| home.clone());

        let show_metrics = app_show_metrics(&cfg);
        let mut keymap = cfg.keymap();
        let ambiguities = keymap.ambiguities();
        if let Some((chord, a, b)) = ambiguities.first() {
            // A hand-edited config can create an ambiguous shortcut. Refuse the
            // overrides rather than letting registry order decide silently.
            warns.push(format!(
                "keyboard shortcuts: {} is assigned to both {} and {}; overrides ignored and profile defaults restored",
                chord.display(),
                commands::command(*a).label,
                commands::command(*b).label
            ));
            keymap.reset_all();
            cfg.set_keymap(&keymap);
        }
        let (op_tx, op_rx) = std::sync::mpsc::channel();
        let (custom_open_with_tx, custom_open_with_rx) = mpsc::channel();
        let mut app = App {
            x,
            fonts: Some(fonts),
            canvas: Canvas::new(),
            brand,
            cfg,
            no_persist: false,
            metrics,
            panes: Vec::new(),
            layout: LayoutNode::Leaf(1),
            preset: LayoutPreset::DualH,
            active: 1,
            target: 2,
            next_pane: 1,
            next_tab: 1,
            work,
            rx,
            watch,
            watch_sent: None,
            watch_last_send: None,
            fs_dirty: HashMap::new(),
            content,
            content_rx,
            cache,
            content_snap: Default::default(),
            cache_snap: Default::default(),
            tel: Telemetry::new(),
            reasons: vec![String::new()],
            last_failure: None,
            overlay: Overlay::None,
            edit: None,
            dead_compose: None,
            multi_compose: None,
            palette: PaletteState::default(),
            settings_ui: SettingsUi::default(),
            quick: None,
            props: None,
            props_size: None,
            props_size_entry: None,
            props_size_handle: None,
            props_identity: None,
            props_identity_entry: None,
            props_identity_handle: None,
            props_checksum: None,
            props_checksum_entry: None,
            props_checksum_handle: None,
            about: None,
            about_logo: None,
            about_logo_px: 0,
            menu: MenuState::default(),
            confirm: None,
            conflict: None,
            progress: None,
            op_items: Vec::new(),
            report: None,
            op_plan: None,
            op_started: Instant::now(),
            op_queue: std::collections::VecDeque::new(),
            trash: None,
            trash_loading: false,
            archive_list: None,
            archive_list_handle: None,
            archive_preview_handle: None,
            archive_token: 0,
            pending_archive_extract: None,
            batch_rename: None,
            action_pick: None,
            open_with: None,
            custom_open_with_tx,
            custom_open_with_rx,
            discovery: None,
            search: None,
            pending_reveal: None,
            pending_props: None,
            pending_activate: false,
            pending_startup_id: None,
            ipc: None,
            a11y: None,
            a11y_actions: None,
            a11y_tick: Instant::now(),
            gvfs_busy: false,
            gvfs_id: 0,
            gvfs_pending: None,
            device_sel: None,
            device_busy: false,
            device_id: 0,
            device_pending: None,
            admin_busy: false,
            admin_id: 0,
            admin_pending: None,
            admin_undo: None,
            foreign_paste_pending: false,
            text_paste_pending: false,
            op_tx,
            op_rx,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            journal_pending: None,
            hover: Hover::None,
            clipboard: None,
            clipboard_files: None,
            keymap,
            help_query: String::new(),
            help_scroll: 0,
            closed_tabs: Vec::new(),
            pressed_keys: HashSet::new(),
            mouse: (0, 0),
            drag: None,
            xdnd_out: None,
            xdnd_in: None,
            drag_shift: false,
            drag_ctrl: false,
            wayland_drag: false,
            quick_drag: false,
            msg: None,
            last_click: None,
            dirty: Vec::new(),
            dirty_all: true,
            running: true,
            show_metrics,
            devices: Vec::new(),
            networks: Vec::new(),
            places: Vec::new(),
            sidebar_gen: 1,
            sidebar_refresh: true,
            bookmark_avail: Vec::new(),
            workspaces: if isolated {
                crate::workspaces::WorkspaceStore::default()
            } else {
                crate::workspaces::WorkspaceStore::load()
            },
            bookmark_sel: None,
            network_sel: None,
            sidebar_scroll: 0,
            bookmark_gen: 0,
            bookmark_import_gen: 0,
            bookmark_refresh: true,
            ui_scale,
            window_state: initial_window_state,
            window_normal: if initial_window_state == crate::window::WindowState::Normal {
                observed_geom.map(|(x, y, w, h)| Rect::new(x, y, w as i32, h as i32))
            } else {
                saved_window.as_ref().and_then(|r| r.normal).or_else(|| {
                    observed_geom.map(|(x, y, w, h)| Rect::new(x, y, w as i32, h as i32))
                })
            },
            window_dirty: false,
            window_last_save: Instant::now(),
            session_warned: false,
            startup: Instant::now(),
            startup_painted: false,
            nav_t0: None,
            first_thumb_ms: None,
            viewport_done_ms: None,
            pending_preview: HashMap::new(),
            tel_tick: Instant::now(),
            last_present: Instant::now(),
            scroll_start: args.scroll_bench.map(|_| Instant::now()),
            scroll_tick: Instant::now(),
            scroll_dir: true,
            last_rescan: Instant::now(),
            endurance_phase: 0,
            endurance_next: Instant::now() + Duration::from_secs(2),
            endurance_scroll_tick: Instant::now(),
            endurance_scroll_up: false,
            args,
            script_index: 0,
            script_wait_until: Instant::now(),
            script_start: Instant::now(),
            script_log_file: None,
            script_failed: false,
            script_done: false,
            pending_overlay: None,
            copied_once: false,
            scripted_done: false,
        };

        // The sidebar reads mount tables and probes mount paths. That work is
        // scheduled onto the auxiliary pool below, so a hung network mount
        // cannot delay first paint or the first input.
        app.bookmark_avail = vec![None; app.cfg.bookmarks.len()];
        app.bookmark_refresh = !app.cfg.bookmarks.is_empty();
        if let Some(c) = &app.cache
            && !c.trusted()
        {
            app.set_msg(
                "Thumbnail cache is unavailable (not a Millscale-owned directory); browsing continues without it",
                true,
            );
        }
        for w in warns {
            app.set_msg(&format!("config: {w}"), true);
        }

        let fresh_window = std::env::var_os("MILLSCALE_NO_SESSION_RESTORE").is_some();
        let session = if !isolated
            && !fresh_window
            && !app.args.no_session
            && app.cfg.restore_session
            && app.cfg.start_location == StartLocation::LastSession
        {
            Session::load()
        } else {
            None
        };
        let explicit = app.args.left.is_some() || app.args.right.is_some();
        match (session, explicit) {
            (Some(s), false) => app.restore_session(s),
            _ => app.fresh_session(&left, &right),
        }
        if let Some(launch) = app.args.launch.clone() {
            app.apply_cold_launch(launch);
            app.pending_activate = true;
        }
        app.startup = Instant::now();
        app.nav_t0 = Some(Instant::now());
        app.navigate_all();
        app.pending_overlay = app.args.overlay.clone();
        if let Some(o) = app.args.overlay.clone()
            && matches!(
                o.as_str(),
                "palette" | "settings" | "help" | "diagnostics" | "about"
            )
        {
            match o.as_str() {
                "palette" => app.open_palette(),
                "settings" => {
                    app.overlay = Overlay::Settings;
                    if let Some(n) = app.args.settings_cat {
                        app.settings_ui.cat = n.min(settings_categories().len() - 1);
                    }
                }
                "quick" => app.open_quick(false),
                "viewer" => app.open_quick(true),
                "props" => app.open_props(),
                "about" => app.open_about(),
                "help" => app.open_help(),
                "diagnostics" => {
                    app.show_metrics = true;
                    app.overlay = Overlay::Diagnostics;
                }
                _ => {}
            }
            app.invalidate_all();
            app.pending_overlay = None;
        }
        if let Some(path) = app.args.script_log.clone() {
            match std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&path)
            {
                Ok(f) => app.script_log_file = Some(f),
                Err(e) => eprintln!("millscale: cannot open script log {}: {e}", path.display()),
            }
        }
        if let Some(service) = service {
            // The service may have been acquired before the window existed so
            // its first request could create this window. Install the real
            // event-loop waker now that the window is available.
            let waker = app.x.waker();
            service.set_notify(std::sync::Arc::new(move || waker.wake()));
            app.ipc = Some(service);
        } else {
            let waker = app.x.waker();
            let notify: crate::platform::Notify = std::sync::Arc::new(move || waker.wake());
            app.ipc = ipc::serve(notify);
        }
        let (mut a11y, a11y_actions) = crate::accessibility::Service::new();
        a11y.set_bounds(app.x.w, app.x.h);
        app.a11y = Some(a11y);
        app.a11y_actions = Some(a11y_actions);
        if let Some(marker) = crate::opjournal::take_stale() {
            app.set_msg(
                &format!(
                    "A previous {} was interrupted ({} item(s), pid {}); review the affected files",
                    marker.kind, marker.items, marker.pid
                ),
                true,
            );
        }
        if app.ipc.as_ref().is_some_and(|i| !i.owns_file_manager1()) {
            app.set_msg(
                "Another service owns org.freedesktop.FileManager1; \
                 desktop \"Show in folder\" may still open it (see docs/desktop-integration.md)",
                true,
            );
        }
        Ok(app)
    }

    /// Convert an inverse request into a journal command. The journal stores an
    /// explicit shell-free argv and runs it through the same PolicyKit path.
    fn admin_undo(request: crate::admin::Request) -> crate::ops::Undo {
        let escalated = request.pkexec();
        crate::ops::Undo::AdminCommand {
            label: request.label,
            program: escalated.program,
            args: escalated.args,
        }
    }

    /// Split an absolute entry path into its parent and raw file name.
    fn split_entry(file: &Path) -> (PathBuf, Vec<u8>) {
        let parent = file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("/"))
            .to_path_buf();
        let name = file
            .file_name()
            .map(|n| n.as_bytes().to_vec())
            .unwrap_or_default();
        (parent, name)
    }

    /// Apply a cold handler launch to the tabs before the initial scan starts.
    /// The first target occupies the existing active tab; further targets are
    /// additional ephemeral tabs in the active pane.
    fn apply_cold_launch(&mut self, launch: Launch) {
        let Launch {
            entries,
            startup_id,
        } = launch;
        self.pending_startup_id = (!startup_id.is_empty()).then_some(startup_id);
        let mut first = true;
        for entry in entries {
            match entry {
                LaunchEntry::Trash => {
                    let kind = ipc::VirtualLocation::Trash;
                    if first {
                        self.set_active_tab_virtual(kind);
                    } else {
                        self.push_virtual_tab(kind, true);
                    }
                    first = false;
                }
                LaunchEntry::Virtual(kind) => {
                    if first {
                        self.set_active_tab_virtual(kind);
                    } else {
                        self.push_virtual_tab(kind, true);
                    }
                    first = false;
                }
                LaunchEntry::Dir(dir) => {
                    if first {
                        self.set_active_tab_dir(dir);
                    } else {
                        self.push_tab_before_scan(dir, None);
                    }
                    first = false;
                }
                LaunchEntry::File(file) => {
                    let (parent, name) = App::split_entry(&file);
                    if first {
                        self.set_active_tab_dir(parent.clone());
                        if let Some(key) = self.active_tab_key() {
                            self.pending_reveal = Some((key, parent, name));
                        }
                    } else {
                        self.push_tab_before_scan(parent, Some(name));
                    }
                    first = false;
                }
                LaunchEntry::Properties(file) => {
                    let (parent, name) = App::split_entry(&file);
                    if first {
                        self.set_active_tab_dir(parent.clone());
                        if let Some(key) = self.active_tab_key() {
                            self.pending_reveal = Some((key, parent, name));
                            self.pending_props = Some(key);
                        }
                    } else if let Some(key) = self.push_tab_before_scan(parent, Some(name)) {
                        self.pending_props = Some(key);
                    }
                    first = false;
                }
            }
        }
    }

    /// Apply an open request forwarded by the desktop service. Each target
    /// opens in its own ephemeral tab; Properties waits for the parent scan.
    fn apply_running_launch(&mut self, launch: Launch) {
        let Launch {
            entries,
            startup_id,
        } = launch;
        self.pending_startup_id = (!startup_id.is_empty()).then_some(startup_id);
        for entry in entries {
            match entry {
                LaunchEntry::Trash => {
                    self.open_external_virtual_tab(ipc::VirtualLocation::Trash);
                }
                LaunchEntry::Virtual(kind) => {
                    self.open_external_virtual_tab(kind);
                }
                LaunchEntry::Dir(dir) => {
                    self.open_external_tab(dir, None);
                }
                LaunchEntry::File(file) => {
                    let (parent, name) = App::split_entry(&file);
                    self.open_external_tab(parent, Some(name));
                }
                LaunchEntry::Properties(file) => {
                    let (parent, name) = App::split_entry(&file);
                    if let Some(key) = self.open_external_tab(parent, Some(name)) {
                        self.pending_props = Some(key);
                    }
                }
            }
        }
        self.pending_activate = true;
        self.invalidate_all();
    }

    fn set_active_tab_dir(&mut self, dir: PathBuf) {
        if let Some(key) = self.active_tab_key()
            && let Some(tab) = self.tab_by_key_mut(key)
        {
            tab.cwd = dir;
            tab.virtual_kind = None;
            tab.virtual_rows.clear();
            tab.external = true;
        }
    }

    fn push_tab_before_scan(&mut self, dir: PathBuf, select: Option<Vec<u8>>) -> Option<TabId> {
        let pane_id = self
            .visible_panes()
            .iter()
            .copied()
            .find(|&id| id == self.active)
            .or_else(|| self.panes.first().map(|p| p.id))?;
        let tab = self.new_tab(pane_id, dir.clone());
        let key = tab.key;
        let mut tab = tab;
        tab.external = true;
        if let Some(p) = self.pane_mut(pane_id) {
            p.tabs.push(tab);
            p.active = p.tabs.len() - 1;
        }
        if let Some(name) = select {
            self.pending_reveal = Some((key, dir, name));
        }
        Some(key)
    }

    fn open_external_tab(&mut self, dir: PathBuf, select: Option<Vec<u8>>) -> Option<TabId> {
        let key = self.push_tab_before_scan(dir, select)?;
        let tab_gen = self.work.gens.bump(key);
        if let Some(t) = self.tab_by_key_mut(key) {
            t.generation = tab_gen;
            t.scanning = true;
            let path = t.cwd.clone();
            self.scan_now(key, tab_gen, path);
        }
        Some(key)
    }

    /// Create a new virtual tab in the active pane without scheduling its
    /// worker request. Callers either schedule it (running launches, user
    /// commands) or let `navigate_all` schedule it during startup.
    fn push_virtual_tab(&mut self, kind: ipc::VirtualLocation, external: bool) -> Option<TabId> {
        let pane_id = self
            .visible_panes()
            .iter()
            .copied()
            .find(|&id| id == self.active)
            .or_else(|| self.panes.first().map(|p| p.id))?;
        let mut tab = self.new_tab(pane_id, PathBuf::new());
        let key = tab.key;
        tab.external = external;
        tab.history.entries.clear();
        tab.history.pos = 0;
        tab.begin_virtual(kind);
        if let Some(p) = self.pane_mut(pane_id) {
            p.tabs.push(tab);
            p.active = p.tabs.len() - 1;
        }
        Some(key)
    }

    /// Open a local directory in a new tab. Used by virtual-row Open/Reveal
    /// actions so the virtual listing remains available. A tab opened from an
    /// ephemeral handler tab inherits the ephemeral flag.
    fn open_local_tab(&mut self, dir: PathBuf, select: Option<Vec<u8>>) -> Option<TabId> {
        let pane_id = self
            .visible_panes()
            .iter()
            .copied()
            .find(|&id| id == self.active)
            .or_else(|| self.panes.first().map(|p| p.id))?;
        let external = self.active_tab().is_some_and(|t| t.external);
        let mut tab = self.new_tab(pane_id, dir.clone());
        let key = tab.key;
        tab.external = external;
        if let Some(p) = self.pane_mut(pane_id) {
            p.tabs.push(tab);
            p.active = p.tabs.len() - 1;
        }
        if let Some(name) = select {
            self.pending_reveal = Some((key, dir.clone(), name));
        }
        let tab_gen = self.work.gens.bump(key);
        if let Some(t) = self.tab_by_key_mut(key) {
            t.generation = tab_gen;
            t.scanning = true;
        }
        self.scan_now(key, tab_gen, dir);
        Some(key)
    }

    fn open_external_virtual_tab(&mut self, kind: ipc::VirtualLocation) -> Option<TabId> {
        let key = self.push_virtual_tab(kind.clone(), true)?;
        self.schedule_virtual_tab(key, kind);
        Some(key)
    }

    /// Schedule (or reschedule) the worker read for one virtual tab. Bumps the
    /// tab generation so an older result can never populate a replacement.
    fn schedule_virtual_tab(&mut self, key: TabId, kind: ipc::VirtualLocation) {
        let tab_gen = self.work.gens.bump(key);
        if let Some(t) = self.tab_by_key_mut(key) {
            t.generation = tab_gen;
            t.begin_virtual(kind.clone());
        }
        let ok = match &kind {
            ipc::VirtualLocation::Remote(uri) => {
                self.work.virtual_remote(key, tab_gen, uri.clone())
            }
            _ => self
                .work
                .virtual_list(key, tab_gen, kind.clone(), self.cfg.network_paths.clone()),
        };
        if !ok {
            if let Some(t) = self.tab_by_key_mut(key) {
                t.scanning = false;
                t.err = Some("background worker queue is busy; press Ctrl+R to retry".to_string());
            }
            self.set_msg("Background worker queue is busy; try again", true);
        }
        self.invalidate_all();
    }

    fn reload_active_virtual(&mut self) {
        if let Some(tab) = self.active_tab()
            && let Some(kind) = tab.virtual_kind.clone()
        {
            let key = tab.key;
            self.schedule_virtual_tab(key, kind);
        }
    }

    /// Open a virtual location as a new browseable tab (sidebar, command and
    /// path-bar actions). External launches use the cold/running launch paths.
    pub fn open_virtual_location(&mut self, kind: ipc::VirtualLocation) {
        let Some(key) = self.push_virtual_tab(kind.clone(), false) else {
            return;
        };
        self.schedule_virtual_tab(key, kind);
    }

    fn set_active_tab_virtual(&mut self, kind: ipc::VirtualLocation) {
        if let Some(key) = self.active_tab_key()
            && let Some(t) = self.tab_by_key_mut(key)
        {
            t.external = true;
            t.begin_virtual(kind);
        }
    }

    // ------------------------------------------------------------ session

    fn fresh_session(&mut self, left: &Path, right: &Path) {
        let preset = if self.args.left.is_some() && self.args.right.is_none() {
            LayoutPreset::Single
        } else {
            self.cfg.layout
        };
        self.preset = preset;
        let n = preset.panes();
        let dirs = [
            left.to_path_buf(),
            right.to_path_buf(),
            left.to_path_buf(),
            right.to_path_buf(),
        ];
        self.panes.clear();
        for dir in dirs.iter().take(n) {
            let id = self.alloc_pane_id();
            let tab = self.new_tab(id, dir.clone());
            self.panes.push(Pane::new(id, tab));
        }
        let ids: Vec<PaneId> = self.panes.iter().map(|p| p.id).collect();
        self.layout = LayoutNode::from_preset(preset, &ids);
        self.active = ids[0];
        self.target = if ids.len() > 1 { ids[1] } else { ids[0] };
    }

    fn restore_session(&mut self, s: Session) {
        // Do not stat restored paths here: a stale network mount would block
        // the UI thread during startup. The scan worker reports the error and
        // the pane remains interactive.
        let valid: Vec<SessionPane> = s.panes;
        if valid.is_empty() {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/"));
            let left = self.args.left.clone().unwrap_or_else(|| home.clone());
            let right = self.args.right.clone().unwrap_or(home);
            self.fresh_session(&left, &right);
            return;
        }
        self.preset = s.preset;
        self.panes.clear();
        for sp in valid.iter().take(4) {
            let id = self.alloc_pane_id();
            let mut tabs = Vec::new();
            for st in sp.tabs.iter() {
                let key = self.alloc_tab_id();
                let mut tab = Tab::new(
                    key,
                    st.path.clone(),
                    self.cfg.show_hidden,
                    self.cfg.thumb_size,
                );
                tab.fresh_load = true;
                tab.sort = SortKey::from_u8(st.sort);
                tab.desc = st.desc;
                tab.mode = Mode::from_u8(st.mode);
                tab.filter = st.filter.clone();
                tab.group_by = crate::model::GroupBy::from_u8(st.group_by);
                tab.preview_pane = st.preview_pane;
                tab.scroll = st.scroll.max(0);
                tab.folders_first = st.folders_first;
                let preset = crate::theme::ThumbSize::from_u8(st.thumb);
                let (w, h) = st.thumb_box.unwrap_or_else(|| self.cfg.preset_box(preset));
                tab.set_thumb_box(w, h, self.cfg.nearest_preset(w, h));
                tab.name_w = (st.name_w > 0).then_some(st.name_w);
                for (i, w) in st.col_w.iter().enumerate() {
                    tab.col_w[i] = (*w > 0).then_some(*w);
                }
                if !st.history.is_empty() {
                    tab.history.entries = st.history.clone();
                    tab.history.pos = st.hist_pos.min(st.history.len() - 1);
                }
                tabs.push(tab);
            }
            if tabs.is_empty() {
                continue;
            }
            let active = sp.active_tab.min(tabs.len() - 1);
            self.panes.push(Pane { id, tabs, active });
        }
        if self.panes.is_empty() {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/"));
            self.fresh_session(&home, &home);
            return;
        }
        let ids: Vec<PaneId> = self.panes.iter().map(|p| p.id).collect();
        self.layout = LayoutNode::from_preset(self.preset, &ids);
        let mut i = 0;
        self.layout.apply_ratios(&s.ratios, &mut i);
        self.active = ids.get(s.active).copied().unwrap_or(ids[0]);
        self.target = ids.get(s.target).copied().unwrap_or(ids[0]);
        if self.target == self.active {
            self.target = *ids
                .iter()
                .find(|&&id| id != self.active)
                .unwrap_or(&self.active);
        }
        for p in &mut self.panes {
            let t = p.tab().key;
            p.tab_mut().generation = self.work.gens.bump(t);
        }
    }

    fn alloc_pane_id(&mut self) -> PaneId {
        let id = self.next_pane;
        self.next_pane += 1;
        id
    }
    fn alloc_tab_id(&mut self) -> TabId {
        let id = self.next_tab;
        self.next_tab += 1;
        id
    }

    fn new_tab(&mut self, _pane: PaneId, cwd: PathBuf) -> Tab {
        let key = self.alloc_tab_id();
        let mut t = Tab::new(key, cwd, self.cfg.show_hidden, self.cfg.thumb_size);
        let (w, h) = self.cfg.preset_box(self.cfg.thumb_size);
        t.set_thumb_box(w, h, self.cfg.thumb_size);
        t.folders_first = self.cfg.folders_first;
        t.mode = self.args.mode;
        t.sort = self.args.sort;
        t.fresh_load = true;
        t
    }

    /// Start (or restart) the initial read for every open tab.
    fn navigate_all(&mut self) {
        let mut reqs = Vec::new();
        let mut virtuals = Vec::new();
        for p in &mut self.panes {
            for t in &mut p.tabs {
                if let Some(kind) = t.virtual_kind.clone() {
                    virtuals.push((t.key, kind));
                    continue;
                }
                t.generation = self.work.gens.bump(t.key);
                t.scanning = true;
                reqs.push((t.key, t.generation, t.cwd.clone()));
            }
        }
        for (key, tab_gen, path) in reqs {
            self.scan_now(key, tab_gen, path);
        }
        for (key, kind) in virtuals {
            self.schedule_virtual_tab(key, kind);
        }
    }

    // ------------------------------------------------------------ lookups

    pub fn pane(&self, id: PaneId) -> Option<&Pane> {
        self.panes.iter().find(|p| p.id == id)
    }
    pub fn pane_idx(&self, id: PaneId) -> Option<usize> {
        self.panes.iter().position(|p| p.id == id)
    }
    pub fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        self.panes.iter_mut().find(|p| p.id == id)
    }
    pub fn active_pane(&self) -> Option<&Pane> {
        self.pane(self.active)
    }
    pub fn active_tab(&self) -> Option<&Tab> {
        self.active_pane().map(|p| p.tab())
    }
    pub fn active_pane_mut(&mut self) -> Option<&mut Pane> {
        let idx = self.pane_idx(self.active)?;
        self.panes.get_mut(idx)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.pane_mut(self.active).map(|p| p.tab_mut())
    }

    pub fn tab_by_key(&self, key: TabId) -> Option<&Tab> {
        self.panes
            .iter()
            .flat_map(|p| p.tabs.iter())
            .find(|t| t.key == key)
    }
    pub fn tab_by_key_mut(&mut self, key: TabId) -> Option<&mut Tab> {
        self.panes
            .iter_mut()
            .flat_map(|p| p.tabs.iter_mut())
            .find(|t| t.key == key)
    }
    pub fn pane_of_tab(&self, key: TabId) -> Option<PaneId> {
        self.panes
            .iter()
            .find(|p| p.tabs.iter().any(|t| t.key == key))
            .map(|p| p.id)
    }

    pub fn visible_panes(&self) -> Vec<PaneId> {
        self.layout.leaves()
    }

    pub fn set_msg(&mut self, text: &str, error: bool) {
        self.msg = Some((text.to_string(), Instant::now(), error));
    }

    pub fn status_text(&self) -> Option<(String, bool)> {
        if let Some((t, at, e)) = &self.msg
            && at.elapsed() < Duration::from_secs(8)
        {
            return Some((t.clone(), *e));
        }
        None
    }

    /// Commands that are safe on a typed virtual listing. File mutations,
    /// drag/clipboard payloads, path editing, archive/admin actions and mode
    /// switches are excluded so no generic path operation can see a virtual row.
    fn virtual_command_allowed(cmd: Cmd) -> bool {
        matches!(
            cmd,
            Cmd::Help
                | Cmd::About
                | Cmd::Open
                | Cmd::Back
                | Cmd::Forward
                | Cmd::Home
                | Cmd::NextPane
                | Cmd::PrevPane
                | Cmd::Filter
                | Cmd::Refresh
                | Cmd::OpenTrash
                | Cmd::RestoreTrash
                | Cmd::RestoreTrashTo
                | Cmd::EmptyTrash
                | Cmd::ConnectServer
                | Cmd::MountDevice
                | Cmd::UnmountDevice
                | Cmd::EjectDevice
                | Cmd::DiscoverShares
                | Cmd::Trash
                | Cmd::PermanentDelete
                | Cmd::Undo
                | Cmd::Redo
                | Cmd::QuickLook
                | Cmd::Viewer
                | Cmd::Properties
                | Cmd::OpenExternal
                | Cmd::SelectAll
                | Cmd::ToggleSelection
                | Cmd::InvertSelection
                | Cmd::ViewList
                | Cmd::ToggleHidden
                | Cmd::ToggleSidebar
                | Cmd::ZoomIn
                | Cmd::ZoomOut
                | Cmd::ZoomReset
                | Cmd::SortName
                | Cmd::SortSize
                | Cmd::SortDate
                | Cmd::SortType
                | Cmd::ToggleSortDirection
                | Cmd::ToggleFoldersFirst
                | Cmd::ToggleFkeys
                | Cmd::CycleLanguage
                | Cmd::LayoutSingle
                | Cmd::LayoutDualH
                | Cmd::LayoutDualV
                | Cmd::LayoutTriple
                | Cmd::LayoutQuad
                | Cmd::WorkspaceSave
                | Cmd::WorkspaceRestore
                | Cmd::WorkspaceRename
                | Cmd::WorkspaceDelete
                | Cmd::SwapPanes
                | Cmd::NextDestination
                | Cmd::NewTab
                | Cmd::CloseTab
                | Cmd::NextTab
                | Cmd::PrevTab
                | Cmd::ReopenTab
                | Cmd::NewWindow
                | Cmd::Palette
                | Cmd::Settings
                | Cmd::Menu
                | Cmd::ContextMenu
                | Cmd::ToggleDiagnostics
                | Cmd::Quit
                | Cmd::Dismiss
        )
    }

    pub fn command_reason(&self, cmd: Cmd) -> Option<&'static str> {
        if let Some(tab) = self.active_tab()
            && tab.is_virtual()
        {
            if !Self::virtual_command_allowed(cmd) {
                return Some("This action is not available in a virtual location");
            }
            let trash_tab = tab.virtual_kind == Some(ipc::VirtualLocation::Trash);
            if matches!(
                cmd,
                Cmd::Trash
                    | Cmd::PermanentDelete
                    | Cmd::RestoreTrash
                    | Cmd::RestoreTrashTo
                    | Cmd::EmptyTrash
            ) && !trash_tab
            {
                return Some("Open Trash and select an item first");
            }
        }
        match cmd {
            // Commands report an honest reason when they cannot run (nothing
            // selected, a busy operation, no destination pane) instead of
            // pretending to work.
            Cmd::Undo => {
                if self.journal_pending.is_some() {
                    Some("A file operation is already running")
                } else if self.undo_stack.is_empty() {
                    Some("No reversible operation is available")
                } else {
                    None
                }
            }
            Cmd::Redo => {
                if self.journal_pending.is_some() {
                    Some("A file operation is already running")
                } else if self.redo_stack.is_empty() {
                    Some("Nothing to redo")
                } else {
                    None
                }
            }
            Cmd::Chmod => {
                let t = self.active_tab()?;
                if t.len() == 0 {
                    Some("Nothing is selected")
                } else {
                    None
                }
            }
            Cmd::Edit => {
                let t = self.active_tab()?;
                if t.len() == 0 {
                    Some("Nothing is selected")
                } else if t.is_dir(t.sel.min(t.len() - 1)) {
                    Some("Edit is available for files only")
                } else {
                    None
                }
            }
            Cmd::Copy | Cmd::Move => {
                let t = self.active_tab()?;
                if t.len() == 0 {
                    return Some("This folder is empty");
                }
                let target = self.active_tab_for(self.target)?;
                if target.cwd == t.cwd && self.visible_panes().len() == 1 {
                    Some("No separate destination directory in this layout")
                } else {
                    None
                }
            }
            Cmd::PasteFiles => None,
            Cmd::RestoreTrash | Cmd::RestoreTrashTo => {
                if self.selected_trash_entries().is_empty() {
                    Some("Open Trash and select an item first")
                } else {
                    None
                }
            }
            Cmd::EmptyTrash => {
                if self.trash.is_some()
                    || self.trash_loading
                    || self
                        .active_tab()
                        .is_some_and(|t| t.virtual_kind == Some(ipc::VirtualLocation::Trash))
                {
                    None
                } else {
                    Some("Open Trash first")
                }
            }
            Cmd::CompressZip | Cmd::CompressTarGz | Cmd::CompressTarZst => {
                let t = self.active_tab()?;
                if t.len() == 0 {
                    Some("This folder is empty")
                } else {
                    None
                }
            }
            Cmd::ExtractArchive => {
                let t = self.active_tab()?;
                if t.len() == 0 {
                    return Some("This folder is empty");
                }
                match self.selected_extractable_archive_name() {
                    Some(_) => None,
                    None => Some("Select a ZIP, TAR or bzip2 file"),
                }
            }
            Cmd::ListArchive => {
                let t = self.active_tab()?;
                if t.len() == 0 {
                    return Some("This folder is empty");
                }
                if self.selected_archive_name().is_some() {
                    None
                } else if self.selected_extractable_archive_name().is_some() {
                    Some("A .bz2 file is a single compressed file; use Extract archive")
                } else {
                    Some("Select a ZIP or TAR archive")
                }
            }
            Cmd::RunCustomAction => {
                if self.cfg.actions.is_empty() {
                    Some("No custom actions are configured")
                } else {
                    None
                }
            }
            Cmd::AddNetworkLocation => {
                if self.cfg.network_paths.len() >= NETWORK_PATHS_MAX {
                    Some("Network location list is full (16)")
                } else {
                    None
                }
            }
            Cmd::MountDevice => {
                let sel = self.active_device_selection();
                if self.device_busy {
                    Some("A device operation is already running")
                } else if sel.as_ref().and_then(|d| d.device.as_ref()).is_none() {
                    Some("Select a removable device in the sidebar or Computer")
                } else if sel.as_ref().and_then(|d| d.device_mount.as_ref()).is_some() {
                    Some("The selected device is already mounted")
                } else {
                    None
                }
            }
            Cmd::UnmountDevice => {
                let sel = self.active_device_selection();
                if self.device_busy {
                    Some("A device operation is already running")
                } else if sel.as_ref().and_then(|d| d.device_mount.as_ref()).is_none() {
                    Some("Select a mounted removable device first")
                } else {
                    None
                }
            }
            Cmd::EjectDevice => {
                let sel = self.active_device_selection();
                if self.device_busy {
                    Some("A device operation is already running")
                } else if sel.as_ref().is_none_or(|d| !d.device_eject) {
                    Some("Select an ejectable device first")
                } else {
                    None
                }
            }
            Cmd::ConnectServer => {
                if self.gvfs_busy {
                    Some("A network connection attempt is already running")
                } else {
                    None
                }
            }
            Cmd::DisconnectServer => {
                if self.gvfs_busy {
                    Some("A network connection attempt is already running")
                } else if self
                    .active_tab()
                    .is_none_or(|tab| crate::gvfs::path_to_uri(&tab.cwd).is_none())
                {
                    Some("Open a GVFS network folder first")
                } else {
                    None
                }
            }
            Cmd::RemoveNetworkLocation => {
                if self.network_sel.is_none() {
                    Some("Choose a network location in the sidebar first")
                } else {
                    None
                }
            }
            Cmd::Trash | Cmd::PermanentDelete => {
                let t = self.active_tab()?;
                if t.len() == 0 {
                    Some("This folder is empty")
                } else {
                    None
                }
            }
            Cmd::Rename | Cmd::NewFolder => {
                let t = self.active_tab()?;
                if t.len() == 0 && cmd == Cmd::Rename {
                    Some("This folder is empty")
                } else {
                    None
                }
            }
            Cmd::BatchRename => {
                let t = self.active_tab()?;
                let n = if t.selected.is_empty() {
                    usize::from(t.len() > 0)
                } else {
                    t.selected.len()
                };
                if n < 2 {
                    Some("Select at least two items")
                } else {
                    None
                }
            }
            Cmd::CopyFiles | Cmd::CutFiles => {
                let t = self.active_tab()?;
                if t.len() == 0 {
                    Some("Nothing is selected")
                } else {
                    None
                }
            }
            Cmd::ToggleSelection | Cmd::InvertSelection => {
                let t = self.active_tab()?;
                if t.len() == 0 {
                    Some("This folder is empty")
                } else {
                    None
                }
            }
            Cmd::NextTab | Cmd::PrevTab => {
                let p = self.active_pane()?;
                if p.tabs.len() < 2 {
                    Some("This pane has only one tab")
                } else {
                    None
                }
            }
            Cmd::ReopenTab => {
                if self.closed_tabs.is_empty() {
                    Some("No recently closed tab")
                } else {
                    None
                }
            }
            Cmd::SwapPanes | Cmd::SyncDir | Cmd::NextDestination => {
                if self.visible_panes().len() < 2 {
                    Some("Switch to a layout with at least two panes")
                } else {
                    None
                }
            }
            Cmd::ZoomIn | Cmd::ZoomOut | Cmd::ZoomReset => {
                let t = self.active_tab()?;
                if t.mode != Mode::Thumbs {
                    Some("Switch to thumbnail view to change thumbnail size")
                } else {
                    None
                }
            }
            Cmd::OpenExternal => {
                let Some(t) = self.active_tab() else {
                    return Some("No active pane");
                };
                if t.len() == 0 {
                    return Some("Nothing is selected");
                }
                let e = t.entry(t.sel.min(t.len() - 1));
                if t.table.ents[e as usize].dtype == millscale_io::DT_DIR {
                    Some("Open externally is available for files only")
                } else {
                    None
                }
            }
            Cmd::DiscoverShares => None,
            Cmd::ManageOpenWith => None,
            Cmd::OpenWith => {
                if self.active_tab().map(|t| t.len()).unwrap_or(0) == 0 {
                    return Some("Nothing is selected");
                }
                if self.open_with_selection().is_empty() {
                    Some("Open with is available for files only")
                } else {
                    None
                }
            }
            Cmd::QuickLook | Cmd::Viewer | Cmd::Properties => {
                let t = self.active_tab()?;
                if t.len() == 0 {
                    Some("Nothing is selected")
                } else {
                    None
                }
            }
            Cmd::CopyFilename | Cmd::CopyParent => {
                let t = self.active_tab()?;
                if t.len() == 0 {
                    Some("This folder is empty")
                } else {
                    None
                }
            }
            Cmd::BookmarkSelection => {
                let t = self.active_tab()?;
                if t.len() == 0 {
                    Some("This folder is empty")
                } else if !self.selection_has_directory() {
                    Some("Select at least one folder to bookmark")
                } else {
                    None
                }
            }
            Cmd::BookmarkRename
            | Cmd::BookmarkRemove
            | Cmd::BookmarkMoveUp
            | Cmd::BookmarkMoveDown
            | Cmd::BookmarkOpenTab => {
                if self.bookmark_sel.is_some() {
                    None
                } else {
                    Some("Choose a bookmark from the sidebar first")
                }
            }
            Cmd::Terminal => {
                let t = self.active_tab()?;
                if t.cwd.as_os_str().is_empty() {
                    Some("No directory to open")
                } else {
                    None
                }
            }
            // Always available: these commands either have no operand or report
            // their own empty-selection reason in the dispatcher.
            Cmd::Help
            | Cmd::About
            | Cmd::Open
            | Cmd::Parent
            | Cmd::Back
            | Cmd::Forward
            | Cmd::Home
            | Cmd::NextPane
            | Cmd::PrevPane
            | Cmd::PathEdit
            | Cmd::Filter
            | Cmd::FindFiles
            | Cmd::Refresh
            | Cmd::AddBookmark
            | Cmd::BookmarkImport
            | Cmd::OpenTrash
            | Cmd::NewFile
            | Cmd::Duplicate
            | Cmd::Symlink
            | Cmd::CleanTemp
            | Cmd::CopyPath
            | Cmd::CopyDirectory
            | Cmd::SelectAll
            | Cmd::ViewList
            | Cmd::ViewGrid
            | Cmd::ViewColumns
            | Cmd::ViewTree
            | Cmd::CycleGroupBy
            | Cmd::TogglePreviewPane
            | Cmd::ToggleHidden
            | Cmd::ToggleSidebar
            | Cmd::SortName
            | Cmd::SortSize
            | Cmd::SortDate
            | Cmd::SortType
            | Cmd::ToggleSortDirection
            | Cmd::ToggleFoldersFirst
            | Cmd::ToggleFkeys
            | Cmd::CycleLanguage
            | Cmd::LayoutSingle
            | Cmd::LayoutDualH
            | Cmd::LayoutDualV
            | Cmd::LayoutTriple
            | Cmd::LayoutQuad
            | Cmd::WorkspaceSave
            | Cmd::WorkspaceRestore
            | Cmd::WorkspaceRename
            | Cmd::WorkspaceDelete
            | Cmd::NewTab
            | Cmd::CloseTab
            | Cmd::NewWindow
            | Cmd::Palette
            | Cmd::Settings
            | Cmd::Menu
            | Cmd::ContextMenu
            | Cmd::ToggleDiagnostics
            | Cmd::Quit
            | Cmd::Dismiss => None,
            Cmd::AdminChmod
            | Cmd::AdminChown
            | Cmd::AdminRename
            | Cmd::AdminDelete
            | Cmd::AdminAcl
            | Cmd::AdminXattr => {
                if self.admin_busy {
                    Some("An administrator operation is already running")
                } else if self.operation_paths().len() != 1 {
                    Some("Select exactly one item for an administrator change")
                } else {
                    None
                }
            }
        }
    }

    pub fn run_command(&mut self, cmd: Cmd) {
        if let Some(reason) = self.command_reason(cmd) {
            self.set_msg(reason, false);
            return;
        }
        if self
            .active_tab()
            .is_some_and(|t| t.virtual_kind == Some(ipc::VirtualLocation::Trash))
            && matches!(cmd, Cmd::Trash | Cmd::PermanentDelete)
        {
            self.confirm_delete_trash();
            return;
        }
        match cmd {
            Cmd::Help => self.open_help(),
            Cmd::About => self.open_about(),
            Cmd::Viewer => self.open_quick(true),
            Cmd::QuickLook => self.open_quick(false),
            Cmd::Open => {
                if self.active_tab().is_some_and(|t| t.mode == Mode::Tree) {
                    self.tree_activate();
                } else {
                    self.activate_selection();
                }
            }
            Cmd::NextPane => self.cycle_pane(true),
            Cmd::PrevPane => self.cycle_pane(false),
            Cmd::Parent => self.up(),
            Cmd::Back => self.history_step(-1),
            Cmd::Forward => self.history_step(1),
            Cmd::ViewList => self.set_mode(Mode::Detailed),
            Cmd::ViewGrid => self.set_mode(Mode::Thumbs),
            Cmd::Palette => self.open_palette(),
            Cmd::PathEdit => self.start_edit(EditTarget::Path),
            Cmd::Filter => self.start_edit(EditTarget::Filter),
            Cmd::Settings => {
                self.overlay = Overlay::Settings;
                self.settings_ui = SettingsUi::default();
                self.invalidate_all();
            }
            Cmd::NewTab => self.new_tab_here(),
            Cmd::CloseTab => self.close_active_tab(),
            Cmd::SelectAll => self.select_all(),
            Cmd::ViewTree => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.mode = Mode::Tree;
                    tab.tree_sel = tab.tree_sel.min(tab.tree_rows.len().saturating_sub(1));
                    tab.rebuild_tree();
                }
                self.invalidate_all();
            }
            Cmd::ViewColumns => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.mode = Mode::Column;
                }
                self.request_parent_for_active();
                self.invalidate_all();
            }
            Cmd::CycleGroupBy => {
                let mut label = String::new();
                if let Some(tab) = self.active_tab_mut() {
                    tab.group_by = tab.group_by.next();
                    label = tab.group_by.label().to_string();
                    tab.resort();
                }
                self.set_msg(&format!("Group by {label}"), false);
                self.invalidate_all();
            }
            Cmd::TogglePreviewPane => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.preview_pane = !tab.preview_pane;
                }
                self.invalidate_all();
            }
            Cmd::ToggleHidden => self.toggle_hidden(),
            Cmd::Refresh => self.refresh(),
            Cmd::Properties => self.open_props(),
            Cmd::Rename => self.prompt_rename(),
            Cmd::BatchRename => self.prompt_batch_rename(),
            Cmd::NewFolder => self.start_edit_with_text(EditTarget::NewFolder, String::new()),
            Cmd::NewFile => self.start_edit_with_text(EditTarget::NewFile, String::new()),
            Cmd::Duplicate => self.duplicate_selection(),
            Cmd::Symlink => self.start_edit_with_text(EditTarget::Symlink, String::new()),
            Cmd::AdminChmod => {
                let mode = self
                    .active_tab()
                    .filter(|t| t.len() > 0)
                    .and_then(|t| t.meta.get(t.sel.min(t.len() - 1)).filter(|m| m.loaded))
                    .map(|m| format!("{:03o}", m.mode & 0o777))
                    .unwrap_or_else(|| "644".into());
                self.start_edit_with_text(EditTarget::AdminChmod, mode);
            }
            Cmd::AdminRename => {
                let name = self
                    .active_tab()
                    .filter(|t| t.len() > 0)
                    .map(|t| {
                        String::from_utf8_lossy(t.raw_name(t.sel.min(t.len() - 1))).into_owned()
                    })
                    .unwrap_or_default();
                if name.is_empty() {
                    self.set_msg("Select exactly one item for an administrator rename", true);
                } else {
                    self.start_edit_with_text(EditTarget::AdminRename, name);
                }
            }
            Cmd::AdminDelete => self.prompt_admin_delete(),
            Cmd::AdminAcl => self.start_edit_with_text(EditTarget::AdminAcl, String::new()),
            Cmd::AdminXattr => self.start_edit_with_text(EditTarget::AdminXattr, String::new()),
            Cmd::AdminChown => {
                let owner = self
                    .active_tab()
                    .filter(|t| t.len() > 0)
                    .and_then(|t| t.meta.get(t.sel.min(t.len() - 1)).filter(|m| m.loaded))
                    .map(|m| format!("{}:{}", m.uid, m.gid))
                    .unwrap_or_default();
                self.start_edit_with_text(EditTarget::AdminChown, owner);
            }
            Cmd::Chmod => {
                let mode = self
                    .active_tab()
                    .filter(|t| t.len() > 0)
                    .and_then(|t| t.meta.get(t.sel.min(t.len() - 1)).filter(|m| m.loaded))
                    .map(|m| format!("{:o}", m.mode & 0o7777))
                    .unwrap_or_else(|| "644".into());
                self.start_edit_with_text(EditTarget::Mode, mode);
            }
            Cmd::CleanTemp => self.clean_temp(),
            Cmd::Copy => self.prompt_transfer(false),
            Cmd::Move => self.prompt_transfer(true),
            Cmd::PasteFiles => self.paste_clipboard(),
            Cmd::Trash => self.prompt_delete(false),
            Cmd::PermanentDelete => self.prompt_delete(true),
            Cmd::CompressZip => self.prompt_compress(ArchiveFormat::Zip),
            Cmd::CompressTarGz => self.prompt_compress(ArchiveFormat::TarGz),
            Cmd::CompressTarZst => self.prompt_compress(ArchiveFormat::TarZst),
            Cmd::ExtractArchive => self.prompt_extract(),
            Cmd::ListArchive => self.prompt_archive_list(),
            Cmd::RunCustomAction => self.open_action_pick(),
            Cmd::Undo => self.undo_last(),
            Cmd::Redo => self.redo_last(),
            Cmd::Edit => self.open_editor(),
            Cmd::CopyPath => self.copy_paths_text(CopyKind::Full),
            Cmd::CopyFilename => self.copy_paths_text(CopyKind::Filename),
            Cmd::CopyParent => self.copy_paths_text(CopyKind::Parent),
            Cmd::CopyDirectory => self.copy_paths_text(CopyKind::Directory),
            Cmd::CopyFiles => self.clipboard_copy(false),
            Cmd::CutFiles => self.clipboard_copy(true),
            Cmd::ToggleSelection => self.toggle_selection(),
            Cmd::InvertSelection => self.invert_selection(),
            Cmd::Home => {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("/"));
                self.navigate(home);
            }
            Cmd::NextTab => self.cycle_tab(1),
            Cmd::PrevTab => self.cycle_tab(-1),
            Cmd::ReopenTab => self.reopen_tab(),
            Cmd::SwapPanes => self.swap_panes(),
            Cmd::SyncDir => self.sync_dir(),
            Cmd::NextDestination => self.cycle_destination(),
            Cmd::ZoomIn => self.zoom_thumbs(1),
            Cmd::ZoomOut => self.zoom_thumbs(-1),
            Cmd::ZoomReset => self.zoom_thumbs(0),
            Cmd::ContextMenu => self.open_context_menu(),
            Cmd::Quit => self.running = false,
            Cmd::NewWindow => self.spawn_new_window(),
            Cmd::ToggleSidebar => {
                self.cfg.sidebar = match self.cfg.sidebar {
                    SidebarMode::Expanded => SidebarMode::Rail,
                    SidebarMode::Rail => SidebarMode::Hidden,
                    SidebarMode::Hidden => SidebarMode::Expanded,
                };
                self.save_config();
                self.invalidate_all();
            }
            Cmd::AddBookmark => self.add_current_bookmark(),
            Cmd::OpenTrash => self.open_trash(),
            Cmd::AddNetworkLocation => {
                self.start_edit_with_text(EditTarget::AddNetwork, String::new())
            }
            Cmd::ConnectServer => self.start_edit_with_text(EditTarget::Path, "smb://".to_string()),
            Cmd::DisconnectServer => self.disconnect_server(),
            Cmd::MountDevice => self.device_op(crate::devices::Op::Mount),
            Cmd::UnmountDevice => self.device_op(crate::devices::Op::Unmount),
            Cmd::EjectDevice => self.device_op(crate::devices::Op::Eject),
            Cmd::RemoveNetworkLocation => self.remove_network_location(),
            Cmd::RestoreTrash => self.restore_trash_selected(),
            Cmd::RestoreTrashTo => self.prompt_restore_to(),
            Cmd::EmptyTrash => self.empty_trash(),
            Cmd::BookmarkSelection => self.add_selected_bookmarks(),
            Cmd::BookmarkRename => self.bookmark_rename_prompt(),
            Cmd::BookmarkRemove => {
                if let Some(i) = self.bookmark_sel {
                    self.remove_bookmark(i);
                }
            }
            Cmd::BookmarkMoveUp => self.bookmark_move(-1),
            Cmd::BookmarkMoveDown => self.bookmark_move(1),
            Cmd::BookmarkOpenTab => self.bookmark_open_new_tab(),
            Cmd::BookmarkImport => self.import_bookmarks(),
            Cmd::SortType => self.set_sort_field(SortKey::Type),
            Cmd::ToggleSortDirection => self.toggle_sort_direction(),
            Cmd::ToggleFoldersFirst => self.toggle_folders_first(),
            Cmd::Terminal => self.open_terminal(),
            Cmd::ToggleDiagnostics => {
                self.show_metrics = !self.show_metrics;
                self.cfg.diagnostics = self.show_metrics;
                self.overlay = if self.show_metrics {
                    Overlay::Diagnostics
                } else {
                    Overlay::None
                };
                self.invalidate_all();
            }
            Cmd::OpenExternal => self.open_external(),
            Cmd::OpenWith => self.open_open_with(),
            Cmd::ManageOpenWith => self.open_open_with_manager(),
            Cmd::DiscoverShares => self.open_discovery(),
            Cmd::FindFiles => self.open_search(),
            Cmd::Dismiss => self.dismiss(),
            Cmd::SortName => self.set_sort_field(SortKey::Name),
            Cmd::SortSize => self.set_sort_field(SortKey::Size),
            Cmd::SortDate => self.set_sort_field(SortKey::Mtime),
            Cmd::LayoutSingle => self.set_preset(LayoutPreset::Single),
            Cmd::LayoutDualH => self.set_preset(LayoutPreset::DualH),
            Cmd::LayoutDualV => self.set_preset(LayoutPreset::DualV),
            Cmd::LayoutTriple => self.set_preset(LayoutPreset::Triple),
            Cmd::LayoutQuad => self.set_preset(LayoutPreset::Quad),
            Cmd::WorkspaceSave => {
                self.start_edit_with_text(EditTarget::WorkspaceSave, String::new())
            }
            Cmd::WorkspaceRestore => {
                let names = self.workspaces.names().join(", ");
                if names.is_empty() {
                    self.set_msg("No named workspaces are saved", false);
                } else {
                    self.set_msg(&format!("Saved workspaces: {names}"), false);
                    self.start_edit_with_text(EditTarget::WorkspaceRestore, String::new());
                }
            }
            Cmd::WorkspaceRename => {
                let names = self.workspaces.names().join(", ");
                if names.is_empty() {
                    self.set_msg("No named workspaces are saved", false);
                } else {
                    self.set_msg(&format!("Rename old=new. Saved: {names}"), false);
                    self.start_edit_with_text(EditTarget::WorkspaceRename, String::new());
                }
            }
            Cmd::WorkspaceDelete => {
                let names = self.workspaces.names().join(", ");
                if names.is_empty() {
                    self.set_msg("No named workspaces are saved", false);
                } else {
                    self.set_msg(&format!("Delete which workspace? {names}"), false);
                    self.start_edit_with_text(EditTarget::WorkspaceDelete, String::new());
                }
            }
            Cmd::CycleLanguage => {
                self.cfg.language = crate::i18n::next(&self.cfg.language).to_string();
                self.set_msg(
                    &format!("Language: {}", crate::i18n::label(&self.cfg.language)),
                    false,
                );
                self.invalidate_all();
            }
            Cmd::ToggleFkeys => {
                self.cfg.fkey_strip = !self.cfg.fkey_strip;
                self.save_config();
                self.invalidate_all();
            }
            Cmd::Menu => {
                self.menu = MenuState::default();
                self.open_overlay(Overlay::Menu);
            }
        }
    }

    // ------------------------------------------------------- command actions

    fn open_help(&mut self) {
        self.overlay = Overlay::Help;
        self.help_query.clear();
        self.help_scroll = 0;
        self.edit = Some(Edit {
            target: EditTarget::HelpSearch,
            text: String::new(),
            cursor: 0,
            saved: String::new(),
            select_all: false,
        });
        self.invalidate_all();
    }

    fn selected_paths(&self) -> Vec<PathBuf> {
        let Some(t) = self.active_tab() else {
            return Vec::new();
        };
        if t.is_virtual() {
            return Vec::new();
        }
        if t.len() == 0 {
            return vec![t.cwd.clone()];
        }
        let mut entries: Vec<u32> = t.selected.iter().copied().collect();
        if entries.is_empty() {
            entries.push(t.entry(t.sel.min(t.len() - 1)));
        }
        entries.retain(|&e| (e as usize) < t.table.ents.len());
        entries.sort_unstable();
        entries.into_iter().map(|e| t.path_of_entry(e)).collect()
    }

    fn copy_paths_text(&mut self, kind: CopyKind) {
        let text = self.clipboard_text(kind);
        if text.is_empty() {
            self.set_msg("Nothing to copy", false);
            return;
        }
        self.clipboard = Some(text);
        self.clipboard_files = None;
        self.x.set_clipboard(self.clipboard.as_deref(), None, false);
        self.set_msg(
            match kind {
                CopyKind::Full => "Full path copied to clipboard",
                CopyKind::Filename => "Filename copied to clipboard",
                CopyKind::Parent => "Parent path copied to clipboard",
                CopyKind::Directory => "Current directory copied to clipboard",
            },
            false,
        );
    }

    /// Build the text representation. Valid UTF-8 is copied literally; invalid
    /// bytes are rendered as `\xNN` so the value is not silently replaced.
    /// Embedded newlines stay literal and therefore remain ambiguous in a
    /// multi-path list; that limitation is documented for the user.
    fn clipboard_text(&self, kind: CopyKind) -> String {
        let Some(t) = self.active_tab() else {
            return String::new();
        };
        if kind == CopyKind::Directory {
            return path_text(&t.cwd);
        }
        if t.len() == 0 {
            return String::new();
        }
        let mut entries: Vec<u32> = t.selected.iter().copied().collect();
        if entries.is_empty() {
            entries.push(t.entry(t.sel.min(t.len() - 1)));
        }
        entries.retain(|&e| (e as usize) < t.table.ents.len());
        entries.sort_unstable();
        let mut out: Vec<String> = Vec::new();
        for e in entries {
            let value = match kind {
                CopyKind::Full => path_text(&t.path_of_entry(e)),
                CopyKind::Filename => bytes_text(t.name_of_entry(e)),
                CopyKind::Parent => t
                    .path_of_entry(e)
                    .parent()
                    .map(path_text)
                    .unwrap_or_default(),
                CopyKind::Directory => unreachable!(),
            };
            if !value.is_empty() && !out.contains(&value) {
                out.push(value);
            }
        }
        out.join("\n")
    }

    /// Advertise selected files as `text/uri-list` plus the GNOME/KDE cut
    /// markers. This is non-destructive: no file is read, copied or moved
    /// until a paste operation (which remains M3-gated) is requested.
    fn clipboard_copy(&mut self, cut: bool) {
        let paths = self.selected_paths();
        if paths.is_empty() {
            self.set_msg("Nothing to copy", false);
            return;
        }
        // The text fallback is the newline-separated path list. File managers
        // read the URI targets first; plain-text editors get a useful value.
        self.clipboard = Some(
            paths
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join("\n"),
        );
        self.clipboard_files = Some(ClipboardFiles {
            paths: paths.clone(),
            cut,
        });
        self.x
            .set_clipboard(self.clipboard.as_deref(), Some(paths.as_slice()), cut);
        let n = paths.len();
        self.set_msg(
            &if cut {
                format!("{n} item(s) cut to clipboard")
            } else {
                format!("{n} item(s) copied to clipboard")
            },
            false,
        );
        self.invalidate_all();
    }

    fn toggle_selection(&mut self) {
        let Some(t) = self.active_tab_mut() else {
            return;
        };
        if t.len() == 0 {
            return;
        }
        let e = t.entry(t.sel.min(t.len() - 1));
        if t.selected.contains(&e) {
            t.selected.remove(&e);
            // Keep the cursor item selected at minimum.
            if t.selected.is_empty() {
                t.selected.insert(e);
            }
        } else {
            t.selected.insert(e);
        }
        t.invalidate_selected_bytes();
        let n = t.selected.len();
        self.set_msg(&format!("{n} items selected"), false);
        self.invalidate_all();
    }

    fn invert_selection(&mut self) {
        let Some(t) = self.active_tab_mut() else {
            return;
        };
        let visible: BTreeSet<u32> = t.view.iter().copied().collect();
        let next: BTreeSet<u32> = visible.difference(&t.selected).copied().collect();
        t.selected = next;
        if t.selected.is_empty() {
            let e = t.entry(t.sel.min(t.len().saturating_sub(1)));
            t.selected.insert(e);
        }
        t.invalidate_selected_bytes();
        let n = t.selected.len();
        self.set_msg(&format!("{n} items selected"), false);
        self.invalidate_all();
    }

    fn cycle_tab(&mut self, dir: i32) {
        let Some(p) = self.active_pane_mut() else {
            return;
        };
        if p.tabs.len() < 2 {
            return;
        }
        let n = p.tabs.len() as i32;
        p.active = ((p.active as i32 + dir).rem_euclid(n)) as usize;
        self.content.bump_generation();
        self.invalidate_all();
    }

    fn reopen_tab(&mut self) {
        let Some((pane, tab)) = self.closed_tabs.pop() else {
            return;
        };
        if self.pane(pane).is_none() {
            // The pane disappeared with a layout change; restore into the
            // active pane rather than dropping the user's closed tab.
            let Some(active) = self.active_pane().map(|p| p.id) else {
                return;
            };
            let key = tab.key;
            let path = tab.cwd.clone();
            if let Some(p) = self.pane_mut(active) {
                p.tabs.push(tab);
                p.active = p.tabs.len() - 1;
            }
            self.work.gens.bump(key);
            self.load_tab(key, path, false);
        } else if let Some(p) = self.pane_mut(pane) {
            let key = tab.key;
            let path = tab.cwd.clone();
            p.tabs.push(tab);
            p.active = p.tabs.len() - 1;
            self.work.gens.bump(key);
            self.load_tab(key, path, false);
        }
        self.set_msg("Tab restored", false);
        self.invalidate_all();
    }

    /// Swap complete pane workspaces: tabs, histories, view settings and focus.
    fn swap_panes(&mut self) {
        let ids = self.visible_panes();
        if ids.len() < 2 {
            return;
        }
        let a = self.active;
        let b = self.target;
        let (Some(ia), Some(ib)) = (self.pane_idx(a), self.pane_idx(b)) else {
            return;
        };
        if ia == ib {
            return;
        }
        self.panes.swap(ia, ib);
        self.active = b;
        self.target = a;
        self.content.bump_generation();
        self.invalidate_all();
    }

    /// Navigate the destination pane to the active pane's directory. Does not
    /// copy, move or delete anything and does not change keyboard focus.
    fn sync_dir(&mut self) {
        let (Some(cwd), target) = (self.active_tab().map(|t| t.cwd.clone()), self.target) else {
            return;
        };
        if target == self.active || !self.visible_panes().contains(&target) {
            self.set_msg("No valid destination pane", false);
            return;
        }
        self.navigate_to_pane(target, cwd);
        self.set_msg("Destination pane synchronized", false);
    }

    fn cycle_destination(&mut self) {
        let ids = self.visible_panes();
        let candidates: Vec<PaneId> = ids.into_iter().filter(|&id| id != self.active).collect();
        if candidates.is_empty() {
            return;
        }
        let next = candidates
            .iter()
            .position(|&id| id == self.target)
            .map(|i| candidates[(i + 1) % candidates.len()])
            .unwrap_or(candidates[0]);
        self.target = next;
        self.set_msg(
            &format!(
                "Destination pane: {}",
                self.active_tab_for(next)
                    .map(|t| t.cwd.display().to_string())
                    .unwrap_or_default()
            ),
            false,
        );
        self.invalidate_all();
    }

    fn active_tab_for(&self, id: PaneId) -> Option<&Tab> {
        self.pane(id).map(|p| p.tab())
    }

    fn zoom_thumbs(&mut self, dir: i32) {
        let default_preset = self.cfg.thumb_size;
        let default_box = self.cfg.preset_box(default_preset);
        let presets = self.cfg.thumb_presets;
        let Some(t) = self.active_tab_mut() else {
            return;
        };
        let changed = if dir == 0 {
            t.set_thumb_box(default_box.0, default_box.1, default_preset);
            self.set_msg(
                &format!("Thumbnail size reset to {}", default_preset.label()),
                false,
            );
            true
        } else {
            let h = (t.thumb_h + dir * 16).clamp(crate::theme::THUMB_MIN, crate::theme::THUMB_MAX);
            if h == t.thumb_h {
                false
            } else {
                // Preserve the current aspect ratio while stepping continuously.
                let ratio = t.thumb_w as f32 / t.thumb_h.max(1) as f32;
                let w = ((h as f32 * ratio).round() as i32)
                    .clamp(crate::theme::THUMB_MIN, crate::theme::THUMB_MAX);
                let preset = crate::config::nearest_preset_of(&presets, w, h);
                t.set_thumb_box(w, h, preset);
                self.set_msg(&format!("Thumbnail size: {w}×{h}"), false);
                true
            }
        };
        if changed {
            // Abandon superseded zoom-step jobs before they touch the disk.
            self.content.bump_generation();
        }
        self.content.bump_generation();
        self.invalidate_all();
    }

    fn apply_preset_change(
        &mut self,
        preset: crate::theme::ThumbSize,
        old: (i32, i32),
        new: (i32, i32),
    ) {
        for p in &mut self.panes {
            for t in &mut p.tabs {
                if (t.thumb_w, t.thumb_h) == old {
                    t.set_thumb_box(new.0, new.1, preset);
                }
            }
        }
        self.content.bump_generation();
        self.invalidate_all();
    }

    fn open_context_menu(&mut self) {
        let (rects, _) = self.pane_rects();
        let anchor = rects
            .iter()
            .find(|(id, _)| *id == self.active)
            .map(|(_, r)| (r.x + 24, r.y + 120))
            .unwrap_or((self.mouse.0, self.mouse.1));
        self.menu = MenuState {
            sel: 0,
            kind: MenuKind::Context,
            anchor,
        };
        self.open_overlay(Overlay::Menu);
    }

    fn spawn_new_window(&mut self) {
        let Ok(exe) = std::env::current_exe() else {
            self.set_msg("Cannot locate the Millscale binary", true);
            return;
        };
        match std::process::Command::new(exe)
            .env("MILLSCALE_NO_SESSION_RESTORE", "1")
            .spawn()
        {
            Ok(_) => self.set_msg("Opened a new Millscale window", false),
            Err(e) => self.set_msg(&format!("cannot open a new window: {e}"), true),
        }
    }

    fn save_config(&mut self) {
        if self.no_persist || std::env::var_os("MILLSCALE_NO_CONFIG").is_some() {
            return;
        }
        if let Err(e) = self.cfg.save() {
            self.set_msg(&format!("could not save settings: {e}"), true);
        }
    }

    // ------------------------------------------------------------ overlays

    fn open_overlay(&mut self, o: Overlay) {
        self.overlay = o;
        self.edit = None;
        if o == Overlay::Menu {
            self.menu = MenuState::default();
        }
        if o != Overlay::Quick {
            self.quick = None;
        }
        if o != Overlay::Props {
            self.props = None;
        }
        if o != Overlay::About {
            self.about = None;
        }
        self.invalidate_all();
    }

    fn dismiss(&mut self) {
        if self.edit.is_some() {
            let t = self.edit.take().unwrap();
            if t.target == EditTarget::Filter
                && let Some(tab) = self.active_tab_mut()
            {
                tab.filter.clear();
                tab.rebuild_view();
            }
            self.invalidate_all();
            return;
        }
        if self.overlay == Overlay::ArchiveList {
            self.close_archive();
            return;
        }
        if self.overlay == Overlay::BatchRename {
            self.batch_cancel();
            return;
        }
        if self.overlay != Overlay::None {
            self.overlay = Overlay::None;
            self.quick = None;
            self.props = None;
            self.about = None;
            self.batch_rename = None;
            self.invalidate_all();
            return;
        }
        if let Some(t) = self.active_tab_mut()
            && !t.filter.is_empty()
        {
            t.filter.clear();
            t.rebuild_view();
            self.invalidate_all();
        }
        self.dirty_all = true;
    }

    fn open_quick(&mut self, viewer: bool) {
        let Some(t) = self.active_tab() else { return };
        if t.len() == 0 {
            self.set_msg("Nothing is selected", false);
            return;
        }
        let item = t.sel.min(t.len() - 1);
        let path = if t.is_virtual() {
            t.preview_path(item)
        } else {
            Some(t.path(item))
        };
        let Some(path) = path else {
            self.set_msg("This virtual location has no previewable path", true);
            return;
        };
        let (key, entry, ext, is_dir, is_link, tab_gen) = (
            t.key,
            t.entry(item),
            t.ext(item).to_ascii_lowercase(),
            t.is_dir(item),
            t.dtype(item) == millscale_io::DT_LNK,
            t.generation,
        );
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        self.quick = Some(QuickState {
            tab_key: key,
            entry,
            viewer,
            text: None,
            text_nonce: nonce,
            gif: None,
            gif_nonce: nonce,
            doc: None,
            scroll: 0,
            sel: None,
            raw: false,
            json_tree: true,
            zoom: 1.0,
            pan: (0, 0),
            rotation: 0,
            rotated: None,
            hex: false,
        });
        self.overlay = Overlay::Quick;
        // Thumbnail requests are paused while the preview is open; any queued
        // ones will be dropped as unwanted. Clear the display hint so they are
        // resubmitted when the overlay closes.
        for p in &mut self.panes {
            for t in &mut p.tabs {
                for st in &mut t.thumbs {
                    if *st == ThumbState::Queued {
                        *st = ThumbState::None;
                    }
                }
            }
        }
        // Text previews are bounded and off-thread; only for non-media files.
        if ext == "gif" {
            let gif_path = path.clone();
            let _ = self.work.gif(key, nonce, gif_path);
        }
        if !is_image_ext(&ext) && !is_video_ext(&ext) && !is_dir && !is_link {
            let ok = self.work.text(TextReq {
                key,
                generation: tab_gen,
                nonce,
                path,
                max_bytes: 512 * 1024,
                hex: false,
            });
            if !ok && let Some(q) = &mut self.quick {
                q.text = Some(Err("text preview queue is busy".into()));
            }
        }
        self.invalidate_all();
    }

    fn open_props(&mut self) {
        let Some(t) = self.active_tab() else { return };
        if t.len() == 0 {
            return;
        }
        let item = t.sel.min(t.len() - 1);
        let path = if t.is_virtual() {
            t.preview_path(item)
        } else {
            Some(t.path(item))
        };
        let Some(path) = path else {
            self.set_msg("This virtual location has no properties target", true);
            return;
        };
        let key = t.key;
        let entry = t.entry(item);
        let entry_is_dir = t.is_dir(item);
        let identity = t
            .meta
            .get(item)
            .filter(|meta| meta.loaded)
            .map(|meta| (meta.uid, meta.gid));
        self.props = Some(PropsState {
            tab_key: key,
            entry,
        });
        self.props_size = None;
        self.props_size_entry = Some((key, entry));
        self.props_size_handle = None;
        if entry_is_dir {
            self.props_size_handle = Some(crate::ops::start_dir_size(
                path,
                self.op_tx.clone(),
                self.work.notify(),
            ));
        }
        self.props_identity = None;
        self.props_identity_entry = Some((key, entry));
        self.props_checksum = None;
        self.props_checksum_entry = Some((key, entry));
        self.props_checksum_handle = None;
        self.props_identity_handle = None;
        if let Some((uid, gid)) = identity {
            self.props_identity_handle = Some(crate::ops::start_identity(
                uid,
                gid,
                self.op_tx.clone(),
                self.work.notify(),
            ));
        }
        self.overlay = Overlay::Props;
        self.request_props_preview();
        self.invalidate_all();
    }

    /// Open the single About overlay instance. Repeating the command while it is
    /// open is a no-op, so no duplicate dialog can be created.
    fn compute_checksum(&mut self) {
        let Some(props) = self.props else { return };
        let Some(tab) = self.tab_by_key(props.tab_key) else {
            return;
        };
        let pos = tab
            .view
            .iter()
            .position(|&e| e == props.entry)
            .unwrap_or(tab.sel);
        if tab.is_dir(pos) {
            self.set_msg("Checksum is available for files only", true);
            return;
        }
        let path = tab.path(pos);
        self.props_checksum = None;
        self.props_checksum_entry = Some((props.tab_key, props.entry));
        self.props_checksum_handle = Some(crate::ops::start_checksum(
            path,
            self.op_tx.clone(),
            self.work.notify(),
        ));
        self.set_msg("Computing SHA-256…", false);
        self.invalidate_all();
    }

    fn open_about(&mut self) {
        if self.overlay == Overlay::About && self.about.is_some() {
            return;
        }
        if self.overlay != Overlay::About {
            self.overlay = Overlay::About;
            self.edit = None;
            self.quick = None;
            self.props = None;
            self.about = Some(AboutState::default());
        }
        let layout = self.about_layout();
        self.ensure_about_logo(layout.logo.w);
        self.invalidate_all();
    }

    fn close_about(&mut self) {
        if self.overlay == Overlay::About {
            self.overlay = Overlay::None;
            self.about = None;
            self.invalidate_all();
        }
    }

    /// Decode the bundled primary mark only when About is first opened (or the
    /// target size changes). Embedded bytes, no filesystem or network access.
    fn ensure_about_logo(&mut self, logical: i32) {
        let px = ((logical.max(1) as f32) * self.ui_scale).round().max(1.0) as u32;
        if self.about_logo.is_some() && self.about_logo_px == px {
            return;
        }
        self.about_logo_px = px;
        self.about_logo = BrandMark::load(px);
    }

    fn about_move(&mut self, delta: isize) {
        let rows = self.about_layout().visible_rows();
        if let Some(a) = &mut self.about {
            a.move_by(delta, rows);
        }
        self.invalidate_all();
    }

    fn about_page(&mut self, dir: isize) {
        let rows = self.about_layout().visible_rows();
        if let Some(a) = &mut self.about {
            a.page(dir, rows);
        }
        self.invalidate_all();
    }

    fn about_toggle(&mut self) {
        let rows = self.about_layout().visible_rows();
        let Some(a) = &mut self.about else { return };
        let showing = !a.show_transitive;
        a.set_transitive(showing, rows);
        let count = a.entries().len();
        a.note(if showing {
            format!("Showing {count} resolved crates")
        } else {
            format!("Showing {count} direct crates")
        });
        self.invalidate_all();
    }

    fn about_open_selected(&mut self) {
        let link = self
            .about
            .as_ref()
            .and_then(AboutState::selected)
            .and_then(crate::about::crate_link);
        if let Some(url) = link {
            self.about_open_url(&url);
        } else if let Some(a) = &mut self.about
            && let Some(e) = a.selected()
        {
            a.note(format!("{} {} has no declared link", e.name, e.version));
        }
    }

    fn about_copy_row(&mut self) {
        let Some(e) = self.about.as_ref().and_then(AboutState::selected) else {
            return;
        };
        let text = crate::about::crate_row_text(e);
        let label = format!("Copied {} {}", e.name, e.version);
        self.set_clipboard_text(&text);
        if let Some(a) = &mut self.about {
            a.note(label);
        }
        self.invalidate_all();
    }

    fn about_copy_diagnostics(&mut self) {
        let backend = if self.x.is_wayland() {
            "Wayland"
        } else {
            "X11"
        };
        let text = crate::about::diagnostics_summary(&crate::about::Diagnostics {
            backend,
            ui_scale: self.ui_scale,
            theme: theme::active().label(),
            revision: crate::about::BUILD_REVISION,
        });
        self.set_clipboard_text(&text);
        if let Some(a) = &mut self.about {
            a.note("Diagnostic information copied");
        }
        self.set_msg("Diagnostic information copied to clipboard", false);
        self.invalidate_all();
    }

    fn set_clipboard_text(&mut self, text: &str) {
        self.clipboard = Some(text.to_string());
        self.clipboard_files = None;
        self.x.set_clipboard(Some(text), None, false);
    }

    fn about_open_url(&mut self, url: &str) {
        let Some(url) = crate::about::safe_url(url) else {
            self.set_msg("Only http(s) links are opened", true);
            return;
        };
        match std::process::Command::new("xdg-open")
            .arg(url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(_) => self.set_msg("Opened link in the system browser", false),
            Err(e) => self.set_msg(&format!("cannot open link: {e}"), true),
        }
    }

    fn about_activate(&mut self) {
        let Some(focus) = self.about.as_ref().map(|a| a.focus) else {
            return;
        };
        match focus {
            AboutFocus::List => self.about_open_selected(),
            AboutFocus::GitHub => self.about_open_url(crate::about::REPOSITORY),
            AboutFocus::License => {
                self.about_open_url("https://github.com/sphildreth/millscale/blob/main/LICENSE")
            }
            AboutFocus::CopyInfo => self.about_copy_diagnostics(),
            AboutFocus::Transitive => self.about_toggle(),
            AboutFocus::Close => self.close_about(),
        }
    }

    fn about_click(&mut self, x: i32, y: i32) {
        let l = self.about_layout();
        if self.point_in_close(x, y) || l.close.contains(x, y) {
            self.close_about();
            return;
        }
        for (i, focus) in [
            AboutFocus::GitHub,
            AboutFocus::License,
            AboutFocus::CopyInfo,
        ]
        .into_iter()
        .enumerate()
        {
            if l.buttons[i].contains(x, y) {
                if let Some(a) = &mut self.about {
                    a.focus = focus;
                }
                self.about_activate();
                self.invalidate_all();
                return;
            }
        }
        if l.toggle.contains(x, y) {
            if let Some(a) = &mut self.about {
                a.focus = AboutFocus::Transitive;
            }
            self.about_toggle();
            return;
        }
        if !l.list.contains(x, y) {
            return;
        }
        if l.scrollbar_track().contains(x, y) {
            self.about_page(1);
            return;
        }
        let rows = l.visible_rows();
        let cols = l.columns();
        for i in 0..rows {
            let row = l.row_rect(i);
            if !row.contains(x, y) {
                continue;
            }
            let Some(a) = &mut self.about else { return };
            let idx = a.scroll + i;
            if idx >= a.entries().len() {
                return;
            }
            a.sel = idx;
            a.follow(rows);
            a.focus = AboutFocus::List;
            let link = crate::about::crate_link(&a.entries()[idx]);
            let on_link = x >= cols.link_x && x < cols.link_x + 16;
            self.invalidate_all();
            if on_link && let Some(url) = link {
                self.about_open_url(&url);
            }
            return;
        }
    }

    /// Properties asks the shared scheduler for a thumbnail and media metadata
    /// once metadata is available. It never decodes on the UI thread.
    fn request_props_preview(&mut self) {
        let Some(ps) = self.props else { return };
        let Some(tab) = self.tab_by_key(ps.tab_key) else {
            return;
        };
        let entry = ps.entry as usize;
        if entry >= tab.meta.len() {
            return;
        }
        let meta = tab.meta[entry];
        let Some(pos) = tab.view.iter().position(|&e| e as usize == entry) else {
            return;
        };
        let ext = tab.ext(pos).to_ascii_lowercase();
        let Some(kind) = media_kind(&ext) else {
            return;
        };
        if !meta.loaded
            || tab.thumbs.get(entry) == Some(&ThumbState::Queued)
            || tab.thumb_px(entry).is_some()
        {
            return;
        }
        if tab
            .media(entry)
            .and_then(|m| m.retry_at)
            .is_some_and(|at| at > Instant::now())
        {
            return;
        }
        let Some(path) = tab.source_path(pos) else {
            return;
        };
        let req = ContentRequest {
            id: content_id(ps.tab_key, ps.entry as u64, false),
            generation: self.content.generation(),
            path,
            src_size: meta.size,
            src_mtime: meta.mtime,
            src_dev: meta.dev,
            src_ino: meta.ino,
            tw: 300,
            th: 225,
            quality: Quality::Thumb,
            priority: 2,
            frame_pct: if kind == 1 { self.cfg.frame_pct } else { 0 },
        };
        if self.content.submit(req)
            && let Some(tab) = self.tab_by_key_mut(ps.tab_key)
            && let Some(st) = tab.thumbs.get_mut(entry)
            && *st == ThumbState::None
        {
            *st = ThumbState::Queued;
        }
    }

    fn open_palette(&mut self) {
        self.overlay = Overlay::Palette;
        self.quick = None;
        self.palette = PaletteState::default();
        self.edit = Some(Edit {
            target: EditTarget::Palette,
            text: String::new(),
            cursor: 0,
            saved: String::new(),
            select_all: false,
        });
        self.refresh_palette();
        self.invalidate_all();
    }

    fn refresh_palette(&mut self) {
        let q = self
            .edit
            .as_ref()
            .filter(|e| e.target == EditTarget::Palette)
            .map(|e| e.text.to_lowercase())
            .unwrap_or_default();
        let mut matches = Vec::new();
        for (i, c) in commands::COMMANDS.iter().enumerate() {
            if !c.palette {
                continue;
            }
            let shortcuts = self
                .keymap
                .effective(c.id)
                .iter()
                .map(Chord::display)
                .collect::<Vec<_>>()
                .join(" ");
            let hay = format!(
                "{} {} {} {}",
                c.label,
                c.desc,
                c.category.label(),
                shortcuts
            )
            .to_lowercase();
            if q.is_empty() || hay.contains(&q) {
                matches.push(i);
            }
        }
        // Commands that cannot run in this build sort after available ones.
        matches.sort_by_key(|&i| self.command_reason(commands::COMMANDS[i].id).is_some());
        self.palette.matches = matches;
        self.palette.sel = 0;
        self.palette.scroll = 0;
    }

    fn start_edit_with_text(&mut self, target: EditTarget, text: String) {
        self.dead_compose = None;
        self.multi_compose = None;
        self.edit = Some(Edit {
            target,
            cursor: text.chars().count(),
            saved: text.clone(),
            text,
            select_all: true,
        });
        self.invalidate_all();
    }

    fn start_edit(&mut self, target: EditTarget) {
        let saved = match target {
            EditTarget::Path => self
                .active_tab()
                .map(|t| t.cwd.display().to_string())
                .unwrap_or_default(),
            EditTarget::Filter => self
                .active_tab()
                .map(|t| t.filter.clone())
                .unwrap_or_default(),
            EditTarget::Palette
            | EditTarget::OpenWithSearch
            | EditTarget::OpenWithName
            | EditTarget::OpenWithCommand => String::new(),
            EditTarget::Search(field) => self
                .search
                .as_ref()
                .map(|s| s.field_text(field).to_string())
                .unwrap_or_default(),
            EditTarget::HelpSearch => self.help_query.clone(),
            EditTarget::AddNetwork => String::new(),
            EditTarget::KeyboardSearch => self.settings_ui.kb_search.clone(),
            EditTarget::BookmarkLabel(i) => self
                .cfg
                .bookmarks
                .get(i)
                .and_then(|b| b.label.clone())
                .unwrap_or_default(),
            EditTarget::ThumbPreset(p) => {
                let (w, h) = self.cfg.preset_box(p);
                format!("{w}x{h}")
            }
            EditTarget::TerminalPath => self
                .cfg
                .terminal
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            EditTarget::Rename => self
                .active_tab()
                .filter(|t| t.len() > 0)
                .map(|t| t.display_name(t.sel.min(t.len() - 1)))
                .unwrap_or_default(),
            EditTarget::NewFolder | EditTarget::NewFile | EditTarget::Symlink => String::new(),
            EditTarget::Mode => String::new(),
            EditTarget::SearchSave => String::new(),
            EditTarget::BatchPattern => self
                .batch_rename
                .as_ref()
                .map(|b| b.pattern.clone())
                .unwrap_or_default(),
            EditTarget::BatchStart => self
                .batch_rename
                .as_ref()
                .map(|b| b.start.clone())
                .unwrap_or_else(|| "1".into()),
            EditTarget::CompressZip | EditTarget::CompressTarGz | EditTarget::CompressTarZst => {
                let suffix = match target {
                    EditTarget::CompressZip => ".zip",
                    EditTarget::CompressTarGz => ".tar.gz",
                    _ => ".tar.zst",
                };
                let stem = self
                    .operation_paths()
                    .first()
                    .and_then(|p| p.file_stem())
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "archive".into());
                format!("{stem}{suffix}")
            }
            EditTarget::TrashRestoreTo => self
                .selected_trash_entries()
                .first()
                .and_then(|e| e.original.parent().map(|p| p.to_path_buf()))
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            EditTarget::ExtractSelectedName => String::new(),
            EditTarget::ExtractName => self
                .operation_paths()
                .first()
                .and_then(|p| p.file_name())
                .map(|s| {
                    let s = s.to_string_lossy();
                    s.trim_end_matches(".zip")
                        .trim_end_matches(".tar.bz2")
                        .trim_end_matches(".tbz2")
                        .trim_end_matches(".tbz")
                        .trim_end_matches(".bz2")
                        .trim_end_matches(".tar.gz")
                        .trim_end_matches(".tgz")
                        .trim_end_matches(".tar.zst")
                        .trim_end_matches(".tzst")
                        .trim_end_matches(".tar")
                        .to_string()
                })
                .unwrap_or_else(|| "extracted".into()),
            EditTarget::WorkspaceSave
            | EditTarget::WorkspaceRestore
            | EditTarget::WorkspaceRename
            | EditTarget::WorkspaceDelete
            | EditTarget::AdminChmod
            | EditTarget::AdminChown
            | EditTarget::AdminAcl
            | EditTarget::AdminXattr => String::new(),
            EditTarget::AdminRename => self
                .active_tab()
                .filter(|t| t.len() > 0)
                .map(|t| String::from_utf8_lossy(t.raw_name(t.sel.min(t.len() - 1))).into_owned())
                .unwrap_or_default(),
        };
        self.edit = Some(Edit {
            target,
            cursor: saved.chars().count(),
            text: saved.clone(),
            saved,
            select_all: matches!(
                target,
                EditTarget::Path
                    | EditTarget::CompressZip
                    | EditTarget::CompressTarGz
                    | EditTarget::CompressTarZst
                    | EditTarget::ExtractName
            ),
        });
        if target == EditTarget::Filter {
            self.overlay = Overlay::None;
        }
        self.invalidate_all();
    }

    /// Geometry of the shared modal input prompt. Drawing and hit-testing use
    /// one definition so an outside click can always be distinguished from a
    /// click on the field.
    pub fn edit_prompt_rect(&self) -> Rect {
        let w = 560.min((self.x.w as i32 - 48).max(200));
        let h = 168;
        Rect::new((self.x.w as i32 - w) / 2, (self.x.h as i32 - h) / 2, w, h)
    }

    pub fn edit_prompt_field_rect(&self) -> Rect {
        let r = self.edit_prompt_rect();
        Rect::new(r.x + 20, r.y + 78, r.w - 40, 38)
    }

    /// Whether this edit is drawn as an inline control owned by a surface, or
    /// as the shared modal prompt. The filter is inline while the toolbar has
    /// room for the full box and becomes modal when the toolbar collapses it
    /// to an icon (narrow windows and high display scales).
    pub fn uses_modal_edit_prompt(&self, target: EditTarget) -> bool {
        if edit_target_is_inline(target) {
            return false;
        }
        if target == EditTarget::Filter {
            return self
                .toolbar_rects()
                .filter
                .is_none_or(|r| r.w <= crate::theme::CONTROL_H);
        }
        true
    }

    /// Abandon the active edit without running its command. Live-mutated
    /// search/filter state is restored to the value captured when the edit was
    /// opened; every other target has no side effects before commit.
    fn cancel_edit(&mut self) {
        self.dead_compose = None;
        self.multi_compose = None;
        self.text_paste_pending = false;
        let Some(edit) = self.edit.take() else { return };
        match edit.target {
            EditTarget::Filter => {
                if let Some(t) = self.active_tab_mut() {
                    t.filter = edit.saved;
                    t.rebuild_view();
                }
            }
            EditTarget::HelpSearch => self.help_query = edit.saved,
            EditTarget::KeyboardSearch => self.settings_ui.kb_search = edit.saved,
            EditTarget::Search(field) => {
                if let Some(st) = &mut self.search {
                    *st.field_mut(field) = edit.saved;
                }
            }
            EditTarget::BatchPattern => {
                if let Some(b) = &mut self.batch_rename {
                    b.pattern = edit.saved;
                }
                self.batch_recompute();
            }
            EditTarget::BatchStart => {
                if let Some(b) = &mut self.batch_rename {
                    b.start = edit.saved;
                }
                self.batch_recompute();
            }
            EditTarget::ExtractSelectedName => self.pending_archive_extract = None,
            _ => {}
        }
        self.invalidate_all();
    }

    fn commit_edit(&mut self) {
        self.dead_compose = None;
        self.multi_compose = None;
        // A reply that arrives after the field is gone must not land in the
        // next field the user happens to open.
        self.text_paste_pending = false;
        let Some(edit) = self.edit.take() else { return };
        match edit.target {
            EditTarget::Path => {
                // An untouched field must not round-trip a lossy display path
                // into a different directory for non-UTF-8 names.
                if edit.text == edit.saved {
                    self.invalidate_all();
                    return;
                }
                let raw = edit.text.trim().to_string();
                if raw.is_empty() {
                    self.invalidate_all();
                    return;
                }
                if raw.contains("://") {
                    self.connect_server(&raw);
                    return;
                }
                let expanded = if let Some(rest) = raw.strip_prefix("~/") {
                    std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .unwrap_or_default()
                        .join(rest)
                } else if raw == "~" {
                    std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .unwrap_or_default()
                } else {
                    PathBuf::from(&raw)
                };
                let path = if expanded.is_absolute() {
                    expanded
                } else {
                    self.active_tab()
                        .map(|t| t.cwd.join(&expanded))
                        .unwrap_or(expanded)
                };
                // Validation belongs to the scan worker: canonicalising a
                // network path here could freeze the UI thread.
                self.navigate(path);
            }
            EditTarget::Filter => {
                if let Some(t) = self.active_tab_mut() {
                    t.filter = edit.text;
                    t.rebuild_view();
                }
            }
            EditTarget::Palette => {
                self.run_palette_selection();
            }
            EditTarget::Search(_) => {
                // The text is applied live; the caller decides whether Enter
                // starts a run (the edit key path) or only commits the field.
            }
            EditTarget::OpenWithSearch => {
                self.open_with_search_enter();
            }
            EditTarget::OpenWithName => {
                if let Some(editor) = self.open_with_editor_mut()
                    && editor.name != edit.text
                {
                    editor.name = edit.text;
                    editor.dirty = true;
                    editor.error = None;
                }
            }
            EditTarget::OpenWithCommand => {
                if let Some(editor) = self.open_with_editor_mut()
                    && editor.command != edit.text
                {
                    editor.command = edit.text;
                    editor.dirty = true;
                    editor.error = None;
                }
            }
            EditTarget::HelpSearch => {
                self.help_query = edit.text;
            }
            EditTarget::KeyboardSearch => {
                self.settings_ui.kb_search = edit.text;
                self.settings_ui.kb_sel = 0;
                self.settings_ui.kb_scroll = 0;
            }
            EditTarget::BookmarkLabel(i) => {
                let label = edit.text.trim();
                if let Some(b) = self.cfg.bookmarks.get_mut(i) {
                    b.label = (!label.is_empty()).then(|| label.to_string());
                    self.save_config();
                    self.set_msg("Bookmark label saved; folder unchanged", false);
                }
            }
            EditTarget::ThumbPreset(preset) => match parse_preset_box(&edit.text) {
                Some((w, h)) => {
                    let old = self.cfg.preset_box(preset);
                    self.cfg.set_preset_box(preset, w, h);
                    self.apply_preset_change(preset, old, (w, h));
                    self.save_config();
                    self.set_msg(
                        &format!("{} preset: {w}×{h} logical pixels", preset.label()),
                        false,
                    );
                }
                None => self.set_msg(
                    "Enter width×height between 48 and 512, for example 240x180",
                    true,
                ),
            },
            EditTarget::TerminalPath => {
                let text = edit.text.trim();
                if text.is_empty() {
                    self.cfg.terminal = None;
                    self.save_config();
                    self.set_msg(
                        "Terminal override cleared; automatic detection is used",
                        false,
                    );
                } else {
                    let p = PathBuf::from(text);
                    if p.is_absolute() {
                        self.cfg.terminal = Some(p);
                        self.save_config();
                        self.set_msg("Terminal override saved", false);
                    } else {
                        self.set_msg("Enter an absolute path to the terminal executable", true);
                    }
                }
            }
            EditTarget::Rename => {
                let Some(path) = self.operation_paths().into_iter().next() else {
                    self.set_msg("Nothing to rename", true);
                    self.invalidate_all();
                    return;
                };
                let name = edit.text.trim().to_string();
                match crate::ops::Plan::rename(path, name) {
                    Some(plan) => self.request_confirm(
                        plan,
                        "Rename",
                        "Rename the selected item. The name is the only change.",
                        "Rename",
                    ),
                    None => self.set_msg("Cannot rename this item", true),
                }
            }
            EditTarget::BatchPattern => {
                if let Some(b) = &mut self.batch_rename {
                    b.pattern = edit.text;
                }
                self.batch_recompute();
            }
            EditTarget::BatchStart => {
                let value = edit.text.trim();
                if value.parse::<u32>().is_ok_and(|v| v > 0) {
                    if let Some(b) = &mut self.batch_rename {
                        b.start = value.to_string();
                    }
                    self.batch_recompute();
                } else {
                    self.set_msg("Starting number must be a positive integer", true);
                }
            }
            EditTarget::NewFolder => {
                let Some(dir) = self.active_tab().map(|t| t.cwd.clone()) else {
                    return;
                };
                let name = edit.text.trim().to_string();
                if name.is_empty() {
                    self.set_msg("Folder name is empty", true);
                    self.invalidate_all();
                    return;
                }
                let plan = crate::ops::Plan::new_folder(dir, name);
                self.request_confirm(
                    plan,
                    "New folder",
                    "Create a new directory in the active pane.",
                    "Create",
                );
            }
            EditTarget::NewFile => {
                let Some(dir) = self.active_tab().map(|t| t.cwd.clone()) else {
                    return;
                };
                let name = edit.text.trim().to_string();
                if name.is_empty() {
                    self.set_msg("File name is empty", true);
                    self.invalidate_all();
                    return;
                }
                let plan = crate::ops::Plan::new_file(dir, name);
                self.request_confirm(
                    plan,
                    "New file",
                    "Create an empty file in the active pane.",
                    "Create",
                );
            }
            EditTarget::Symlink => {
                let Some(dir) = self.active_tab().map(|t| t.cwd.clone()) else {
                    return;
                };
                let target = edit.text.trim();
                if target.is_empty() {
                    self.set_msg("Link target is empty", true);
                    self.invalidate_all();
                    return;
                }
                let target = PathBuf::from(target);
                let Some(name) = target.file_name().map(|s| s.to_string_lossy().to_string()) else {
                    self.set_msg("Enter a path with a name", true);
                    self.invalidate_all();
                    return;
                };
                let plan = crate::ops::Plan::symlink(target, dir, name);
                self.request_confirm(
                    plan,
                    "Create link",
                    "Create a symbolic link in the active pane.",
                    "Create",
                );
            }
            EditTarget::AdminChmod => {
                let paths = self.operation_paths();
                if paths.len() != 1 {
                    self.set_msg(
                        "Select exactly one item for an administrator mode change",
                        true,
                    );
                    self.invalidate_all();
                    return;
                }
                let old_mode = self
                    .active_tab()
                    .and_then(|t| t.meta.get(t.sel.min(t.len().saturating_sub(1))))
                    .filter(|m| m.loaded)
                    .map(|m| m.mode & 0o777);
                let undo = old_mode
                    .and_then(|mode| crate::admin::chmod(&paths[0], &format!("{mode:03o}")).ok())
                    .map(Self::admin_undo);
                match crate::admin::chmod(&paths[0], &edit.text) {
                    Ok(request) => self.start_admin(request, undo),
                    Err(e) => {
                        self.set_msg(&e, true);
                        self.invalidate_all();
                    }
                }
            }
            EditTarget::AdminChown => {
                let paths = self.operation_paths();
                if paths.len() != 1 {
                    self.set_msg(
                        "Select exactly one item for an administrator owner change",
                        true,
                    );
                    self.invalidate_all();
                    return;
                }
                let old_owner = self
                    .active_tab()
                    .and_then(|t| t.meta.get(t.sel.min(t.len().saturating_sub(1))))
                    .filter(|m| m.loaded)
                    .map(|m| format!("{}:{}", m.uid, m.gid));
                let undo = old_owner
                    .and_then(|owner| crate::admin::chown(&paths[0], &owner).ok())
                    .map(Self::admin_undo);
                match crate::admin::chown(&paths[0], &edit.text) {
                    Ok(request) => self.start_admin(request, undo),
                    Err(e) => {
                        self.set_msg(&e, true);
                        self.invalidate_all();
                    }
                }
            }
            EditTarget::AdminRename => {
                let paths = self.operation_paths();
                if paths.len() != 1 {
                    self.set_msg("Select exactly one item for an administrator rename", true);
                    self.invalidate_all();
                    return;
                }
                let old = paths[0].clone();
                let old_name = old
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let request = match crate::admin::rename(&old, &edit.text) {
                    Ok(request) => request,
                    Err(e) => {
                        self.set_msg(&e, true);
                        self.invalidate_all();
                        return;
                    }
                };
                let undo = old
                    .parent()
                    .map(|p| p.join(edit.text.trim()))
                    .and_then(|target| crate::admin::rename(&target, &old_name).ok())
                    .map(Self::admin_undo);
                self.start_admin(request, undo);
            }
            EditTarget::AdminAcl => {
                let paths = self.operation_paths();
                if paths.len() != 1 {
                    self.set_msg(
                        "Select exactly one item for an administrator ACL edit",
                        true,
                    );
                    self.invalidate_all();
                    return;
                }
                match crate::admin::setfacl(&paths[0], &edit.text) {
                    Ok(request) => self.start_admin(request, None),
                    Err(e) => {
                        self.set_msg(&e, true);
                        self.invalidate_all();
                    }
                }
            }
            EditTarget::AdminXattr => {
                let paths = self.operation_paths();
                if paths.len() != 1 {
                    self.set_msg("Select exactly one item for an extended attribute", true);
                    self.invalidate_all();
                    return;
                }
                let Some((name, value)) = edit.text.split_once('=') else {
                    self.set_msg("Use user.name=value", true);
                    self.invalidate_all();
                    return;
                };
                let request = if value.is_empty() {
                    crate::admin::remove_xattr(&paths[0], name)
                } else {
                    crate::admin::setxattr(&paths[0], name, value)
                };
                match request {
                    Ok(request) => self.start_admin(request, None),
                    Err(e) => {
                        self.set_msg(&e, true);
                        self.invalidate_all();
                    }
                }
            }
            EditTarget::Mode => {
                let text = edit.text.trim().trim_start_matches("0o");
                let Ok(mode) = u32::from_str_radix(text, 8) else {
                    self.set_msg("Enter an octal mode such as 644 or 755", true);
                    self.invalidate_all();
                    return;
                };
                if mode & !0o777 != 0 {
                    self.set_msg("Mode must be 000–777; setuid/setgid are not granted", true);
                    self.invalidate_all();
                    return;
                }
                let paths = self.operation_paths();
                if paths.is_empty() {
                    self.set_msg("Nothing is selected", true);
                    self.invalidate_all();
                    return;
                }
                self.request_confirm(
                    crate::ops::Plan::chmod(paths, mode),
                    "Change permissions",
                    "Set the selected items' mode bits. Ownership is not changed.",
                    "Apply",
                );
            }
            EditTarget::SearchSave => {
                let name = edit.text.trim().to_string();
                if name.is_empty() {
                    self.set_msg("Saved search name is empty", true);
                    self.invalidate_all();
                    return;
                }
                let Some(st) = &mut self.search else { return };
                let record = st.saved_record(name);
                st.saved.push(record);
                let ok = crate::searches::save(&st.saved);
                st.show_saved = false;
                match ok {
                    Ok(()) => self.set_msg("Search saved", false),
                    Err(e) => self.set_msg(&format!("could not save searches: {e}"), true),
                }
                self.invalidate_all();
            }
            EditTarget::CompressZip | EditTarget::CompressTarGz | EditTarget::CompressTarZst => {
                let zip = edit.target == EditTarget::CompressZip;
                let zst = edit.target == EditTarget::CompressTarZst;
                let sources = self.operation_paths();
                let Some(dir) = self.active_tab().map(|t| t.cwd.clone()) else {
                    return;
                };
                let name = edit.text.trim().to_string();
                if name.is_empty() {
                    self.set_msg("Archive name is empty", true);
                    self.invalidate_all();
                    return;
                }
                let plan = if zip {
                    crate::ops::Plan::compress_zip(sources, dir, name)
                } else if zst {
                    crate::ops::Plan::compress_tar_zst(sources, dir, name)
                } else {
                    crate::ops::Plan::compress_tar_gz(sources, dir, name)
                };
                self.request_confirm(
                    plan,
                    if zip {
                        "Create ZIP"
                    } else if zst {
                        "Create tar.zst"
                    } else {
                        "Create tar.gz"
                    },
                    "Create the archive from the selected items. Existing files are never overwritten without a conflict decision.",
                    "Create",
                );
            }
            EditTarget::ExtractSelectedName => {
                let name = edit.text.trim().to_string();
                if name.is_empty() {
                    self.set_msg("Folder name is empty", true);
                    return;
                }
                let Some((archive, indices, dest, identity)) = self.pending_archive_extract.take()
                else {
                    self.set_msg("No archive selection to extract", true);
                    return;
                };
                let count = indices.len();
                let plan = crate::ops::Plan::extract_entries(
                    archive,
                    dest.clone(),
                    indices,
                    name,
                    identity,
                );
                self.request_confirm(
                    plan,
                    "Extract selected",
                    &format!(
                        "Extract {count} selected archive entr{} into {}.",
                        if count == 1 { "y" } else { "ies" },
                        dest.display()
                    ),
                    "Extract",
                );
            }
            EditTarget::ExtractName => {
                let Some(archive) = self.operation_paths().into_iter().next() else {
                    self.set_msg("No archive selected", true);
                    self.invalidate_all();
                    return;
                };
                let Some(dir) = archive.parent().map(|p| p.to_path_buf()) else {
                    self.set_msg("Cannot determine destination", true);
                    self.invalidate_all();
                    return;
                };
                let name = edit.text.trim().to_string();
                if name.is_empty() || name.contains('/') {
                    self.set_msg("Enter a single folder name", true);
                    self.invalidate_all();
                    return;
                }
                self.request_confirm(
                    crate::ops::Plan::extract(archive, dir, name),
                    "Extract archive",
                    "Extract into a new folder. Path traversal, symlinks and unsafe entries are refused.",
                    "Extract",
                );
            }
            EditTarget::TrashRestoreTo => {
                let entries = self.selected_trash_entries();
                if entries.is_empty() {
                    self.set_msg("No Trash item selected", true);
                    self.invalidate_all();
                    return;
                }
                let text = edit.text.trim();
                if text.is_empty() {
                    self.set_msg("Enter a destination directory", true);
                    self.invalidate_all();
                    return;
                }
                let mut dir = PathBuf::from(text);
                if !dir.is_absolute() {
                    let cwd = self
                        .active_tab()
                        .map(|t| t.cwd.clone())
                        .filter(|p| !p.as_os_str().is_empty());
                    if let Some(cwd) = cwd {
                        dir = cwd.join(dir);
                    } else {
                        self.set_msg("Enter an absolute destination directory", true);
                        self.invalidate_all();
                        return;
                    }
                }
                let total = entries.len() as u32;
                let handle = crate::ops::start_trash_restore_to(entries, dir, self.op_tx.clone());
                self.progress = Some(OpProgress {
                    done: 0,
                    total,
                    current: "Restoring…".into(),
                    handle,
                });
                self.overlay = Overlay::Operation;
            }
            EditTarget::WorkspaceSave => {
                let Some(name) = crate::workspaces::normalize_name(&edit.text) else {
                    self.set_msg("Enter a workspace name (1–64 characters)", true);
                    self.invalidate_all();
                    return;
                };
                let session = self.current_session();
                let replaced = self.workspaces.get(&name).is_some();
                if self.workspaces.put(&name, session) {
                    match self.workspaces.save() {
                        Ok(()) => self.set_msg(
                            &if replaced {
                                format!("Workspace “{name}” updated")
                            } else {
                                format!("Workspace “{name}” saved")
                            },
                            false,
                        ),
                        Err(e) => self.set_msg(&format!("could not save workspace: {e}"), true),
                    }
                } else {
                    self.set_msg("No space for another workspace (limit 32)", true);
                }
            }
            EditTarget::AddNetwork => {
                if edit.text == edit.saved {
                    self.invalidate_all();
                    return;
                }
                self.add_network_location(&edit.text);
            }
            EditTarget::WorkspaceRestore => {
                let name = edit.text.trim();
                let Some(session) = self.workspaces.get(name).map(|w| w.session.clone()) else {
                    self.set_msg(&format!("No workspace named “{name}”"), true);
                    self.invalidate_all();
                    return;
                };
                self.restore_session(session);
                self.navigate_all();
                self.content.bump_generation();
                self.set_msg(&format!("Restored workspace “{name}”"), false);
            }
            EditTarget::WorkspaceRename => {
                let Some((from, to)) = edit.text.split_once('=') else {
                    self.set_msg("Enter old=new to rename a workspace", true);
                    self.invalidate_all();
                    return;
                };
                if self.workspaces.rename(from.trim(), to.trim()) {
                    match self.workspaces.save() {
                        Ok(()) => self.set_msg("Workspace renamed", false),
                        Err(e) => self.set_msg(&format!("could not save workspace: {e}"), true),
                    }
                } else {
                    self.set_msg("Unknown workspace or name already in use", true);
                }
            }
            EditTarget::WorkspaceDelete => {
                let name = edit.text.trim();
                if self.workspaces.remove(name) {
                    match self.workspaces.save() {
                        Ok(()) => self.set_msg(&format!("Workspace “{name}” deleted"), false),
                        Err(e) => self.set_msg(&format!("could not save workspace: {e}"), true),
                    }
                } else {
                    self.set_msg(&format!("No workspace named “{name}”"), true);
                }
            }
        }
        self.invalidate_all();
    }

    /// Keep the selected palette row inside the visible window.
    fn palette_follow(&mut self) {
        let r = self.palette_rect();
        let max_rows = ((r.bottom() - 16 - (r.y + 104)) / 52).max(1) as usize;
        if self.palette.sel < self.palette.scroll {
            self.palette.scroll = self.palette.sel;
        } else if self.palette.sel >= self.palette.scroll + max_rows {
            self.palette.scroll = self.palette.sel + 1 - max_rows;
        }
    }

    fn run_palette_selection(&mut self) {
        let Some(&idx) = self.palette.matches.get(self.palette.sel) else {
            return;
        };
        let cmd = commands::COMMANDS[idx].id;
        self.overlay = Overlay::None;
        self.edit = None;
        self.run_command(cmd);
        self.invalidate_all();
    }

    // ------------------------------------------------------------ navigation

    fn active_tab_key(&self) -> Option<TabId> {
        self.active_tab().map(|t| t.key)
    }

    /// Open the parent of a recent file and ask the scan result to select it.
    fn reveal_sidebar_path(&mut self, path: PathBuf) {
        let (parent, name) = App::split_entry(&path);
        self.navigate(parent.clone());
        if let Some(key) = self.active_tab_key() {
            self.pending_reveal = Some((key, parent, name));
        }
    }

    fn connect_server(&mut self, target: &str) {
        if self.gvfs_busy {
            self.set_msg("A network connection attempt is already running", true);
            return;
        }
        let uri = match crate::gvfs::validate_target(target) {
            Ok(uri) => uri,
            Err(e) => {
                self.set_msg(&e, true);
                return;
            }
        };
        self.gvfs_id = self.gvfs_id.wrapping_add(1);
        let id = self.gvfs_id;
        self.gvfs_pending = Some((id, crate::gvfs::Op::Mount, uri.clone()));
        if self.work.gvfs(id, crate::gvfs::Op::Mount, uri.clone()) {
            self.gvfs_busy = true;
            self.set_msg(&format!("Connecting to {uri}…"), false);
        } else {
            self.gvfs_pending = None;
            self.set_msg("Background worker queue is busy; try again", true);
        }
    }

    fn prompt_admin_delete(&mut self) {
        let paths = self.operation_paths();
        if paths.len() != 1 {
            self.set_msg(
                "Select exactly one non-directory for an administrator delete",
                true,
            );
            return;
        }
        let path = paths[0].clone();
        self.confirm = Some(ConfirmState {
            title: "Delete as administrator".into(),
            detail: format!(
                "Permanently delete {} through PolicyKit. Directories are refused; this cannot be undone and does not use Trash.",
                path.display()
            ),
            confirm_label: "Delete permanently",
            plan: None,
            empty_trash: false,
            delete_trash: false,
            admin_delete: Some(path),
        });
        self.overlay = Overlay::Confirm;
        self.invalidate_all();
    }

    fn start_admin(&mut self, request: crate::admin::Request, undo: Option<crate::ops::Undo>) {
        if self.admin_busy {
            self.set_msg("An administrator operation is already running", true);
            return;
        }
        self.admin_id = self.admin_id.wrapping_add(1);
        let id = self.admin_id;
        let label = request.label.clone();
        self.admin_pending = Some((id, label));
        self.admin_undo = undo;
        if self.work.admin(id, request) {
            self.admin_busy = true;
            self.set_msg("Waiting for administrator authorization…", false);
        } else {
            self.admin_pending = None;
            self.set_msg("Background worker queue is busy; try again", true);
        }
    }

    fn virtual_device_selection(&self) -> Option<SidebarItem> {
        let tab = self.active_tab()?;
        if tab.virtual_kind.as_ref() != Some(&ipc::VirtualLocation::Computer) {
            return None;
        }
        let row = tab.virtual_row(tab.sel.min(tab.len().saturating_sub(1)))?;
        match &row.item {
            VirtualItem::Computer {
                path,
                device,
                ejectable,
            } => {
                let device = device.clone()?;
                Some(SidebarItem {
                    label: row.name.clone(),
                    path: path.clone().unwrap_or_default(),
                    icon: Icon::Drive,
                    header: false,
                    exists: row.is_dir,
                    bookmark: None,
                    action: None,
                    network: None,
                    reveal: false,
                    device: Some(device),
                    device_mount: path.clone(),
                    device_eject: *ejectable,
                })
            }
            _ => None,
        }
    }

    fn active_device_selection(&self) -> Option<SidebarItem> {
        self.virtual_device_selection()
            .or_else(|| self.device_sel.clone())
    }

    fn device_op(&mut self, op: crate::devices::Op) {
        let sel = self.active_device_selection();
        self.device_op_for(sel, op);
    }

    fn device_op_for(&mut self, sel: Option<SidebarItem>, op: crate::devices::Op) {
        if self.device_busy {
            self.set_msg("A device operation is already running", true);
            return;
        }
        let Some(sel) = sel else {
            self.set_msg("Select a removable device in the sidebar first", true);
            return;
        };
        let Some(device) = sel.device.clone() else {
            self.set_msg("Select a removable device in the sidebar first", true);
            return;
        };
        if op == crate::devices::Op::Mount && sel.device_mount.is_some() {
            self.set_msg("The selected device is already mounted", false);
            return;
        }
        if op == crate::devices::Op::Unmount && sel.device_mount.is_none() {
            self.set_msg("The selected device is not mounted", false);
            return;
        }
        self.device_id = self.device_id.wrapping_add(1);
        let id = self.device_id;
        self.device_pending = Some((id, op, device.clone(), sel.device_mount.clone()));
        if self
            .work
            .device(id, op, device.clone(), sel.device_mount.clone())
        {
            self.device_busy = true;
            let verb = match op {
                crate::devices::Op::Mount => "Mounting",
                crate::devices::Op::Unmount => "Unmounting",
                crate::devices::Op::Eject => "Ejecting",
            };
            self.set_msg(&format!("{verb} {}…", sel.label), false);
        } else {
            self.device_pending = None;
            self.set_msg("Background worker queue is busy; try again", true);
        }
    }

    fn disconnect_server(&mut self) {
        if self.gvfs_busy {
            self.set_msg("A network connection attempt is already running", true);
            return;
        }
        let Some(uri) = self
            .active_tab()
            .and_then(|tab| crate::gvfs::path_to_uri(&tab.cwd))
        else {
            self.set_msg(
                "Open a GVFS network folder first (Connect to Server), then disconnect",
                true,
            );
            return;
        };
        self.gvfs_id = self.gvfs_id.wrapping_add(1);
        let id = self.gvfs_id;
        self.gvfs_pending = Some((id, crate::gvfs::Op::Unmount, uri.clone()));
        if self.work.gvfs(id, crate::gvfs::Op::Unmount, uri.clone()) {
            self.gvfs_busy = true;
            self.set_msg(&format!("Disconnecting from {uri}…"), false);
        } else {
            self.gvfs_pending = None;
            self.set_msg("Background worker queue is busy; try again", true);
        }
    }

    pub fn navigate(&mut self, path: PathBuf) {
        // Remote locations are mounted through GVFS instead of being
        // fabricated as local paths (MS-29/MS-208).
        if let Some(text) = path.to_str()
            && text.contains("://")
        {
            if let Ok(entry) = ipc::LaunchArg::from_text(text).classify_open() {
                match entry {
                    ipc::Entry::Virtual(ipc::VirtualLocation::Remote(_)) => {}
                    ipc::Entry::Virtual(kind) => {
                        self.open_virtual_location(kind);
                        return;
                    }
                    ipc::Entry::Trash => {
                        self.open_virtual_location(ipc::VirtualLocation::Trash);
                        return;
                    }
                    _ => {}
                }
            }
            self.connect_server(text);
            return;
        }
        let Some(key) = self.active_tab_key() else {
            return;
        };
        self.load_tab(key, path, true);
    }

    pub fn navigate_to_pane(&mut self, id: PaneId, path: PathBuf) {
        let Some(key) = self.pane(id).map(|p| p.tab().key) else {
            return;
        };
        self.load_tab(key, path, true);
    }

    /// Submit a directory scan and fail visibly if the bounded scan pool is
    /// saturated, instead of leaving a tab "scanning" forever.
    fn scan_now(&mut self, key: TabId, generation: u64, path: PathBuf) {
        let sort_by_name = self
            .tab_by_key(key)
            .map(|t| t.sort == SortKey::Name)
            .unwrap_or(true);
        if !self.work.scan(key, generation, path, sort_by_name)
            && let Some(t) = self.tab_by_key_mut(key)
        {
            t.scanning = false;
            t.err = Some("directory scan queue is busy; press Ctrl+R to retry".into());
            self.invalidate_all();
        }
    }

    fn load_tab(&mut self, key: TabId, path: PathBuf, push: bool) {
        let initial = self.work.gens.current(key) == 0;
        let tab_gen = self.work.gens.bump(key);
        if !initial {
            self.content.bump_generation();
        }
        let Some(tab) = self.tab_by_key_mut(key) else {
            return;
        };
        if push {
            tab.history.push(path.clone());
        }
        tab.cwd = path.clone();
        tab.virtual_kind = None;
        tab.virtual_rows.clear();
        tab.generation = tab_gen;
        tab.scanning = true;
        tab.scroll = 0;
        tab.sel = 0;
        tab.selected.clear();
        tab.invalidate_selected_bytes();
        tab.anchor = None;
        tab.err = None;
        tab.table = Default::default();
        tab.order.clear();
        tab.view.clear();
        tab.fresh_load = true;
        tab.meta.clear();
        tab.thumbs.clear();
        tab.media.clear();
        tab.preview_img = None;
        tab.preview_entry = None;
        tab.meta_cursor = 0;
        tab.loaded_meta_count = 0;
        tab.full_meta = false;
        tab.sort_pending = false;
        tab.last_preview = 0;
        tab.last_sel = Instant::now() - Duration::from_millis(300);
        // Any navigation ends the current pointer gesture. Without this a
        // press in the old directory could pair with a press at the same screen
        // position in the new one and open an entry the user never clicked.
        self.last_click = None;
        self.scan_now(key, tab_gen, path);
        self.request_parent(key);
        self.nav_t0 = Some(Instant::now());
        self.tel.listing_paint_ms = None;
        self.first_thumb_ms = None;
        self.viewport_done_ms = None;
        self.invalidate_all();
    }

    fn history_step(&mut self, dir: i32) {
        let Some(tab) = self.active_tab() else { return };
        let key = tab.key;
        let target = if dir < 0 {
            let mut t = tab.history.clone();
            let p = t.back();
            // `back` already moved the copy; mirror it into the tab after load.
            (p, Some(t.pos))
        } else {
            let mut t = tab.history.clone();
            let p = t.forward();
            (p, Some(t.pos))
        };
        if let (Some(path), Some(pos)) = target {
            if path.as_os_str().is_empty() {
                return;
            }
            if let Some(tab) = self.tab_by_key_mut(key) {
                tab.history.pos = pos;
            }
            self.load_tab(key, path, false);
        }
    }

    fn up(&mut self) {
        let Some(tab) = self.active_tab() else { return };
        if tab.is_virtual() {
            self.set_msg("A virtual location has no parent directory", false);
            return;
        }
        let mut p = tab.cwd.clone();
        if !p.pop() {
            self.set_msg("Already at the filesystem root", false);
            return;
        }
        self.navigate(p);
    }

    fn activate_selection(&mut self) {
        if let Some(tab) = self.active_tab()
            && tab.is_virtual()
        {
            if tab.len() == 0 {
                return;
            }
            let Some(row) = tab.virtual_row(tab.sel.min(tab.len() - 1)).cloned() else {
                return;
            };
            match row.item {
                VirtualItem::Recent { path, exists } => {
                    if !exists {
                        self.set_msg(
                            &format!("The recent item no longer exists: {}", path.display()),
                            true,
                        );
                        return;
                    }
                    if row.is_dir {
                        self.open_local_tab(path, None);
                    } else {
                        let (parent, name) = App::split_entry(&path);
                        self.open_local_tab(parent, Some(name));
                    }
                }
                VirtualItem::Computer { path, device, .. } => {
                    if let Some(path) = path
                        && path.is_dir()
                    {
                        self.open_local_tab(path, None);
                    } else if device.is_some() {
                        self.device_op(crate::devices::Op::Mount);
                    } else {
                        self.set_msg("The mount is not available", true);
                    }
                }
                VirtualItem::Network { path, .. } => {
                    if let Some(path) = path {
                        self.open_local_tab(path, None);
                    } else {
                        self.set_msg("The network location is not mounted", true);
                    }
                }
                VirtualItem::Trash(_) => self.restore_trash_selected(),
                VirtualItem::ConnectServer => {
                    self.start_edit_with_text(EditTarget::Path, "smb://".to_string());
                }
            }
            return;
        }
        let Some(tab) = self.active_tab() else { return };
        if tab.len() == 0 {
            return;
        }
        let item = tab.sel.min(tab.len() - 1);
        if !tab.is_dir(item) {
            match self.cfg.activation {
                crate::config::Activation::System => self.open_external(),
                crate::config::Activation::Preview => self.open_quick(false),
            }
            return;
        }
        let path = tab.path(item);
        self.navigate(path);
    }

    fn cycle_pane(&mut self, forward: bool) {
        let ids = self.visible_panes();
        if ids.len() < 2 {
            return;
        }
        let pos = ids.iter().position(|&id| id == self.active).unwrap_or(0);
        let next = if forward {
            (pos + 1) % ids.len()
        } else {
            (pos + ids.len() - 1) % ids.len()
        };
        self.focus_pane(ids[next]);
    }

    pub fn focus_pane(&mut self, id: PaneId) {
        if self.active == id {
            return;
        }
        let visible = self.visible_panes();
        if !visible.contains(&id) {
            return;
        }
        self.active = id;
        // In a two-pane layout the other pane is unambiguously the destination.
        // With three or four panes the user's explicit destination is kept; it
        // must not drift with historical focus changes.
        if visible.len() == 2 {
            if let Some(&other) = visible.iter().find(|&&p| p != id) {
                self.target = other;
            }
        } else {
            if self.target == id
                && let Some(&other) = visible.iter().find(|&&p| p != id)
            {
                self.target = other;
            }
            debug_assert_ne!(self.target, self.active);
        }
        self.invalidate_all();
    }

    fn set_mode(&mut self, mode: Mode) {
        if self
            .active_tab()
            .is_some_and(|t| t.is_virtual() && mode != Mode::Detailed)
        {
            self.set_msg("Virtual locations use the detailed list", false);
            return;
        }
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        if tab.mode == mode {
            return;
        }
        tab.mode = mode;
        tab.scroll = 0;
        let key = tab.key;
        let tab_gen = self.work.gens.bump(key);
        let Some(tab) = self.tab_by_key_mut(key) else {
            return;
        };
        tab.generation = tab_gen;
        for s in &mut tab.thumbs {
            if *s == ThumbState::Queued {
                *s = ThumbState::None;
            }
        }
        self.content.bump_generation();
        self.ensure_visible(self.active);
        self.invalidate_all();
    }

    /// Choose a sort field without changing the direction. Menu selections and
    /// registry commands use this path; a repeated choice is a no-op.
    fn set_sort_field(&mut self, key: SortKey) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        if tab.sort == key {
            return;
        }
        tab.sort = key;
        tab.full_meta = false;
        tab.meta_cursor = 0;
        tab.sort_pending = tab.len() > 0
            && matches!(key, SortKey::Size | SortKey::Mtime)
            && !tab.meta.iter().all(|m| m.loaded);
        tab.resort();
        tab.sel = 0;
        tab.select_cursor();
        tab.scroll = 0;
        self.invalidate_all();
    }

    /// Detailed-column header behaviour: select the column, or reverse the
    /// direction when it is already the active column.
    fn sort_header(&mut self, key: SortKey) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        if tab.sort == key {
            tab.desc = !tab.desc;
        } else {
            tab.sort = key;
            tab.desc = false;
            tab.full_meta = false;
            tab.meta_cursor = 0;
            tab.sort_pending = tab.len() > 0
                && matches!(key, SortKey::Size | SortKey::Mtime)
                && !tab.meta.iter().all(|m| m.loaded);
        }
        tab.resort();
        tab.sel = 0;
        tab.select_cursor();
        tab.scroll = 0;
        self.invalidate_all();
    }

    fn toggle_sort_direction(&mut self) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        tab.desc = !tab.desc;
        tab.resort();
        self.ensure_visible(self.active);
        self.invalidate_all();
    }

    fn toggle_folders_first(&mut self) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        tab.folders_first = !tab.folders_first;
        tab.resort();
        self.ensure_visible(self.active);
        self.invalidate_all();
    }

    fn toggle_hidden(&mut self) {
        self.cfg.show_hidden = !self.cfg.show_hidden;
        let show = self.cfg.show_hidden;
        for p in &mut self.panes {
            for t in &mut p.tabs {
                t.show_hidden = show;
                t.rebuild_view();
            }
        }
        self.save_config();
        self.set_msg(
            if show {
                "Showing hidden files"
            } else {
                "Hiding dotfiles"
            },
            false,
        );
        self.invalidate_all();
    }

    fn refresh(&mut self) {
        let Some(tab) = self.active_tab() else { return };
        let key = tab.key;
        if let Some(kind) = tab.virtual_kind.clone() {
            self.schedule_virtual_tab(key, kind);
            self.set_msg("Refreshed", false);
            return;
        }
        let path = tab.cwd.clone();
        self.load_tab(key, path, false);
        self.set_msg("Refreshed", false);
    }

    /// A real local directory for actions that need one while a virtual tab is
    /// active (New Tab, adding a pane). Never returns the empty virtual cwd.
    fn local_start_dir(&self) -> PathBuf {
        self.active_tab()
            .filter(|t| !t.is_virtual() && !t.cwd.as_os_str().is_empty())
            .map(|t| t.cwd.clone())
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("/"))
    }

    fn new_tab_here(&mut self) {
        let Some(pane_id) = self
            .visible_panes()
            .iter()
            .copied()
            .find(|&id| id == self.active)
        else {
            return;
        };
        let cwd = self.local_start_dir();
        let tab = self.new_tab(pane_id, cwd);
        let key = tab.key;
        if let Some(p) = self.pane_mut(pane_id) {
            p.tabs.push(tab);
            p.active = p.tabs.len() - 1;
        }
        let tab_gen = self.work.gens.bump(key);
        if let Some(t) = self.tab_by_key_mut(key) {
            t.generation = tab_gen;
            t.scanning = true;
            let path = t.cwd.clone();
            self.scan_now(key, tab_gen, path);
        }
        self.invalidate_all();
    }

    fn close_active_tab(&mut self) {
        let Some(pane_id) = self.pane_idx(self.active).map(|i| self.panes[i].id) else {
            return;
        };
        let removed_tab = {
            let Some(p) = self.pane_mut(pane_id) else {
                return;
            };
            if p.tabs.len() <= 1 {
                self.set_msg("A pane always keeps one tab", false);
                return;
            }
            let tab = p.tabs.remove(p.active);
            p.active = p.active.min(p.tabs.len() - 1);
            tab
        };
        self.work.gens.remove(removed_tab.key);
        // Keep a bounded reopen history. The tab object carries its directory
        // and view state, so Ctrl+Shift+T restores more than just a path.
        self.closed_tabs.push((pane_id, removed_tab));
        if self.closed_tabs.len() > 16 {
            self.closed_tabs.remove(0);
        }
        self.content.bump_generation();
        self.invalidate_all();
    }

    fn select_all(&mut self) {
        let n = {
            let Some(tab) = self.active_tab_mut() else {
                return;
            };
            tab.selected = tab.view.iter().copied().collect();
            tab.anchor = tab.view.first().copied();
            tab.invalidate_selected_bytes();
            tab.selected.len()
        };
        self.set_msg(&format!("{n} items selected"), false);
        self.invalidate_all();
    }

    fn add_current_bookmark(&mut self) {
        let Some(path) = self.active_tab().map(|t| t.cwd.clone()) else {
            return;
        };
        self.add_bookmark(path, None, None);
    }

    fn add_selected_bookmarks(&mut self) {
        let paths: Vec<PathBuf> = {
            let Some(t) = self.active_tab() else { return };
            let mut entries: Vec<u32> = t.selected.iter().copied().collect();
            if entries.is_empty() && t.len() > 0 {
                entries.push(t.entry(t.sel.min(t.len() - 1)));
            }
            entries.sort_unstable();
            entries.retain(|&e| (e as usize) < t.table.ents.len());
            entries
                .into_iter()
                .filter(|&e| t.table.ents[e as usize].dtype == millscale_io::DT_DIR)
                .map(|e| t.path_of_entry(e))
                .collect()
        };
        if paths.is_empty() {
            self.set_msg("Select at least one folder to bookmark", true);
            return;
        }
        let mut added = 0usize;
        for p in paths {
            if self.add_bookmark_inner(p, None, None, false) {
                added += 1;
            }
        }
        self.finish_bookmark_change();
        self.set_msg(
            &if added == 0 {
                "Selected folders are already bookmarked".to_string()
            } else {
                format!("{added} folder(s) bookmarked")
            },
            false,
        );
    }

    fn selection_has_directory(&self) -> bool {
        let Some(t) = self.active_tab() else {
            return false;
        };
        t.selected.iter().any(|&e| {
            t.table
                .ents
                .get(e as usize)
                .map(|ent| ent.dtype == millscale_io::DT_DIR)
                .unwrap_or(false)
        })
    }

    /// Add a bookmark. `index` is the insertion point for drag-and-drop;
    /// `label` is only display text.
    fn add_bookmark(&mut self, path: PathBuf, label: Option<String>, index: Option<usize>) {
        let added = self.add_bookmark_inner(path, label, index, true);
        if added {
            self.finish_bookmark_change();
        }
    }

    fn add_bookmark_inner(
        &mut self,
        path: PathBuf,
        label: Option<String>,
        index: Option<usize>,
        announce: bool,
    ) -> bool {
        let bookmark = crate::config::Bookmark::new(label, path);
        let path_key = bookmark.path.clone();
        let inserted = crate::config::bookmark_add(&mut self.cfg.bookmarks, bookmark, index);
        if !inserted {
            if announce {
                let duplicate = self.cfg.bookmarks.iter().any(|b| b.path == path_key);
                if duplicate {
                    self.set_msg("This folder is already bookmarked", false);
                } else {
                    self.set_msg("Bookmark limit reached (64)", true);
                }
            }
            return false;
        }
        if announce {
            self.set_msg("Bookmark added", false);
        }
        true
    }

    fn finish_bookmark_change(&mut self) {
        self.bookmark_gen = self.bookmark_gen.wrapping_add(1);
        self.bookmark_avail = vec![None; self.cfg.bookmarks.len()];
        self.bookmark_refresh = true;
        self.bookmark_sel = self.bookmark_sel.filter(|&i| i < self.cfg.bookmarks.len());
        self.save_config();
        self.invalidate_all();
    }

    fn remove_bookmark(&mut self, index: usize) {
        if index >= self.cfg.bookmarks.len() {
            return;
        }
        if !crate::config::bookmark_remove(&mut self.cfg.bookmarks, index) {
            return;
        }
        if self.bookmark_sel == Some(index) {
            self.bookmark_sel = None;
        } else if let Some(s) = self.bookmark_sel
            && s > index
        {
            self.bookmark_sel = Some(s - 1);
        }
        self.finish_bookmark_change();
        self.set_msg("Bookmark removed; the folder was not changed", false);
    }

    fn bookmark_rename_prompt(&mut self) {
        let Some(i) = self.bookmark_sel else { return };
        let Some(b) = self.cfg.bookmarks.get(i) else {
            return;
        };
        let current = b.label.clone().unwrap_or_default();
        self.start_edit_with_text(EditTarget::BookmarkLabel(i), current);
    }

    fn bookmark_move(&mut self, delta: i32) {
        let Some(i) = self.bookmark_sel else { return };
        let j = i as i32 + delta;
        if j < 0 || j as usize >= self.cfg.bookmarks.len() {
            return;
        }
        let j = j as usize;
        self.cfg.bookmarks.swap(i, j);
        self.bookmark_sel = Some(j);
        self.finish_bookmark_change();
        self.set_msg("Bookmark order saved", false);
    }

    fn bookmark_open_new_tab(&mut self) {
        let Some(i) = self.bookmark_sel else { return };
        let Some(p) = self.cfg.bookmarks.get(i) else {
            return;
        };
        let path = p.path.clone();
        let pane_id = self.active;
        let tab = self.new_tab(pane_id, path.clone());
        let key = tab.key;
        if let Some(p) = self.pane_mut(pane_id) {
            p.tabs.push(tab);
            p.active = p.tabs.len() - 1;
        }
        let generation = self.work.gens.bump(key);
        if let Some(t) = self.tab_by_key_mut(key) {
            t.generation = generation;
            t.scanning = true;
            self.scan_now(key, generation, path);
        }
        self.invalidate_all();
    }

    fn import_bookmarks(&mut self) {
        self.bookmark_import_gen = self.bookmark_import_gen.wrapping_add(1);
        if !self.work.import_bookmarks(self.bookmark_import_gen) {
            self.set_msg("Bookmark import could not be scheduled", true);
        } else {
            self.set_msg("Reading GTK/Nemo bookmarks…", false);
        }
    }

    fn open_terminal(&mut self) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let dir = if tab.selected.len() == 1 {
            let e = *tab.selected.iter().next().unwrap();
            if tab
                .table
                .ents
                .get(e as usize)
                .map(|ent| ent.dtype == millscale_io::DT_DIR)
                .unwrap_or(false)
            {
                tab.path_of_entry(e)
            } else {
                tab.cwd.clone()
            }
        } else {
            tab.cwd.clone()
        };
        if !self
            .work
            .open_terminal(dir.clone(), self.cfg.terminal.clone())
        {
            self.set_msg("Terminal launch could not be scheduled", true);
            return;
        }
        self.set_msg(&format!("Opening terminal in {}…", dir.display()), false);
    }

    fn open_trash(&mut self) {
        self.open_virtual_location(ipc::VirtualLocation::Trash);
    }

    fn reload_trash(&mut self) {
        if self.trash.is_some() {
            self.trash_loading = true;
            crate::ops::start_trash_list(self.op_tx.clone());
        }
    }

    fn empty_trash(&mut self) {
        let state = ConfirmState {
            title: "Empty Trash".into(),
            detail: "Permanently delete every item in the home Trash. Mounted Trash entries remain and can be deleted individually. This cannot be undone."
                .into(),
            confirm_label: "Empty Trash",
            plan: None,
            empty_trash: true,
            delete_trash: false,
            admin_delete: None,
        };
        if self.cfg.confirm_operations {
            self.confirm = Some(state);
            self.overlay = Overlay::Confirm;
            self.invalidate_all();
        } else {
            self.run_confirmed(state);
        }
    }

    fn confirm_delete_trash(&mut self) {
        let state = ConfirmState {
            title: "Delete permanently".into(),
            detail: "Permanently delete the selected Trash item. This cannot be undone.".into(),
            confirm_label: "Delete",
            plan: None,
            empty_trash: false,
            delete_trash: true,
            admin_delete: None,
        };
        if self.cfg.confirm_operations {
            self.confirm = Some(state);
            self.overlay = Overlay::Confirm;
            self.invalidate_all();
        } else {
            self.run_confirmed(state);
        }
    }

    /// Selected Trash entries from the active browseable Trash tab, with the
    /// old modal state as a compatibility fallback.
    fn selected_trash_entries(&self) -> Vec<crate::ops::TrashEntry> {
        if let Some(tab) = self.active_tab()
            && tab.virtual_kind == Some(ipc::VirtualLocation::Trash)
            && tab.len() > 0
        {
            let mut entries: Vec<u32> = tab.selected.iter().copied().collect();
            if entries.is_empty() {
                entries.push(tab.entry(tab.sel.min(tab.len() - 1)));
            }
            entries.sort_unstable();
            entries.dedup();
            return entries
                .into_iter()
                .filter_map(|e| match &tab.virtual_rows.get(e as usize)?.item {
                    VirtualItem::Trash(entry) => Some(entry.clone()),
                    _ => None,
                })
                .collect();
        }
        self.trash
            .as_ref()
            .and_then(|state| state.entries.get(state.sel).cloned())
            .into_iter()
            .collect()
    }

    fn prompt_restore_to(&mut self) {
        if self.selected_trash_entries().is_empty() {
            self.set_msg("Open Trash and select an item first", false);
            return;
        }
        self.start_edit(EditTarget::TrashRestoreTo);
    }

    fn restore_trash_selected(&mut self) {
        let entries = self.selected_trash_entries();
        if entries.is_empty() {
            self.set_msg("No Trash item selected", true);
            return;
        }
        let total = entries.len() as u32;
        let handle = crate::ops::start_trash_restore(entries, self.op_tx.clone());
        self.progress = Some(OpProgress {
            done: 0,
            total,
            current: "Restoring…".into(),
            handle,
        });
        self.overlay = Overlay::Operation;
        self.invalidate_all();
    }

    fn delete_trash_selected(&mut self) {
        let entries = self.selected_trash_entries();
        if entries.is_empty() {
            self.set_msg("No Trash item selected", true);
            return;
        }
        let total = entries.len() as u32;
        let handle = crate::ops::start_trash_delete(entries, self.op_tx.clone());
        self.progress = Some(OpProgress {
            done: 0,
            total,
            current: "Deleting…".into(),
            handle,
        });
        self.overlay = Overlay::Operation;
        self.invalidate_all();
    }

    fn operation_paths(&self) -> Vec<PathBuf> {
        let Some(t) = self.active_tab() else {
            return Vec::new();
        };
        if t.is_virtual() || t.len() == 0 {
            return Vec::new();
        }
        let mut entries: Vec<u32> = t.selected.iter().copied().collect();
        if entries.is_empty() {
            entries.push(t.entry(t.sel.min(t.len() - 1)));
        }
        entries.sort_unstable();
        entries.dedup();
        entries
            .into_iter()
            .filter(|&e| (e as usize) < t.table.ents.len())
            .map(|e| t.path_of_entry(e))
            .filter(|p| p != &t.cwd)
            .collect()
    }

    fn operation_bytes(&self) -> u64 {
        let Some(t) = self.active_tab() else { return 0 };
        t.selected
            .iter()
            .filter_map(|&e| t.meta.get(e as usize).map(|m| m.size))
            .sum()
    }

    fn prompt_rename(&mut self) {
        let Some(t) = self.active_tab() else { return };
        if t.len() == 0 {
            return;
        }
        let name = t.display_name(t.sel.min(t.len() - 1));
        self.start_edit_with_text(EditTarget::Rename, name);
    }

    /// Open the batch-rename form for the current multi-selection. The form
    /// computes a live preview from names already loaded in the tab; no stat or
    /// read happens on the UI thread, and the operation worker revalidates every
    /// target before staging.
    fn prompt_batch_rename(&mut self) {
        let Some(t) = self.active_tab() else { return };
        let sources = self.operation_paths();
        if sources.len() < 2 {
            self.set_msg("Select at least two items", false);
            return;
        }
        let mut names = Vec::with_capacity(sources.len());
        for path in &sources {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                self.set_msg("Batch rename supports UTF-8 names only", true);
                return;
            };
            names.push(name.to_string());
        }
        let pattern = "{name}-{n}".to_string();
        self.batch_rename = Some(BatchRenameState {
            dir: t.cwd.clone(),
            sources,
            pattern: pattern.clone(),
            start: "1".into(),
            preserve_ext: true,
            focus: BatchFocus::Pattern,
            preview: Vec::new(),
            error: None,
            scroll: 0,
        });
        self.overlay = Overlay::BatchRename;
        self.batch_recompute();
        self.start_edit_with_text(EditTarget::BatchPattern, pattern);
        self.invalidate_all();
    }

    fn batch_recompute(&mut self) {
        let existing: HashSet<String> = self
            .active_tab()
            .map(|t| (0..t.len()).map(|i| t.display_name(i)).collect())
            .unwrap_or_default();
        let selected_names: HashSet<String> = self
            .batch_rename
            .as_ref()
            .map(|b| {
                b.sources
                    .iter()
                    .filter_map(|p| p.file_name())
                    .map(|n| n.to_string_lossy().to_string())
                    .collect()
            })
            .unwrap_or_default();
        let visible = self.batch_visible_rows(self.batch_rename_rect());
        let Some(state) = self.batch_rename.as_mut() else {
            return;
        };
        let start = state.start.trim().parse::<u32>().unwrap_or(1).max(1);
        let width = format!("{}", start.saturating_add(state.sources.len() as u32)).len();
        let mut preview = Vec::with_capacity(state.sources.len());
        let mut targets: HashSet<String> = HashSet::new();
        let mut global_error = None;
        for (i, path) in state.sources.iter().enumerate() {
            let old = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let (stem, ext) = split_batch_name(&old);
            let n = start.saturating_add(i as u32);
            let mut new = match expand_batch_pattern(&state.pattern, stem, ext, n, width) {
                Ok(new) => new,
                Err(e) => {
                    global_error.get_or_insert(e);
                    String::new()
                }
            };
            if state.preserve_ext
                && !state.pattern.contains("{ext}")
                && !ext.is_empty()
                && !new.is_empty()
            {
                new.push('.');
                new.push_str(ext);
            }
            let row_state = if new.is_empty() {
                global_error.get_or_insert_with(|| "A new name is empty".into());
                BatchRowState::Invalid
            } else if new == "." || new == ".." || new.contains('/') || new.contains('\0') {
                BatchRowState::Invalid
            } else if !targets.insert(new.clone()) {
                BatchRowState::Duplicate
            } else if new != old && existing.contains(&new) && !selected_names.contains(&new) {
                BatchRowState::Exists
            } else if new == old {
                BatchRowState::Unchanged
            } else {
                BatchRowState::Ok
            };
            preview.push(BatchPreview {
                old,
                new,
                state: row_state,
            });
        }
        if global_error.is_none()
            && preview.iter().any(|p| {
                matches!(
                    p.state,
                    BatchRowState::Invalid | BatchRowState::Duplicate | BatchRowState::Exists
                )
            })
        {
            global_error = Some("Fix the highlighted names before renaming".into());
        }
        state.preview = preview;
        state.error = global_error;
        let max_scroll = state.preview.len().saturating_sub(visible);
        state.scroll = state.scroll.min(max_scroll);
    }

    fn batch_toggle_preserve(&mut self) {
        if let Some(state) = self.batch_rename.as_mut() {
            state.preserve_ext = !state.preserve_ext;
        }
        self.batch_recompute();
        self.invalidate_all();
    }

    fn batch_move(&mut self, delta: isize) {
        let visible = self.batch_visible_rows(self.batch_rename_rect());
        if let Some(state) = self.batch_rename.as_mut() {
            let max = state.preview.len().saturating_sub(visible);
            state.scroll = state.scroll.saturating_add_signed(delta).min(max);
        }
        self.invalidate_all();
    }

    fn batch_focus_next(&mut self, backward: bool) {
        let Some(state) = self.batch_rename.as_mut() else {
            return;
        };
        let order = [
            BatchFocus::Pattern,
            BatchFocus::Start,
            BatchFocus::Preserve,
            BatchFocus::List,
        ];
        let current = order.iter().position(|f| *f == state.focus).unwrap_or(0);
        let next = if backward {
            (current + order.len() - 1) % order.len()
        } else {
            (current + 1) % order.len()
        };
        state.focus = order[next];
        let focus = state.focus;
        match focus {
            BatchFocus::Pattern => {
                let pattern = self
                    .batch_rename
                    .as_ref()
                    .map(|s| s.pattern.clone())
                    .unwrap_or_default();
                self.start_edit_with_text(EditTarget::BatchPattern, pattern);
            }
            BatchFocus::Start => {
                let start = self
                    .batch_rename
                    .as_ref()
                    .map(|s| s.start.clone())
                    .unwrap_or_default();
                self.start_edit_with_text(EditTarget::BatchStart, start);
            }
            _ => {}
        }
        self.invalidate_all();
    }

    fn batch_commit(&mut self) {
        let Some(state) = self.batch_rename.as_ref() else {
            return;
        };
        if state.error.is_some()
            || state.preview.iter().any(|p| {
                matches!(
                    p.state,
                    BatchRowState::Invalid | BatchRowState::Duplicate | BatchRowState::Exists
                )
            })
        {
            self.set_msg("Batch rename has unresolved name conflicts", true);
            return;
        }
        let mut renames = Vec::new();
        for (row, source) in state.preview.iter().zip(state.sources.iter()) {
            if row.state == BatchRowState::Ok {
                renames.push((source.clone(), row.new.clone()));
            }
        }
        if renames.is_empty() {
            self.set_msg("Every selected item already has that name", false);
            return;
        }
        let Some(plan) = crate::ops::Plan::batch_rename(renames) else {
            self.set_msg("Batch rename needs one parent directory", true);
            return;
        };
        let count = plan.renames.len();
        let dir = state.dir.clone();
        self.batch_rename = None;
        self.edit = None;
        self.request_confirm(
            plan,
            "Batch rename",
            &format!(
                "Rename {count} item(s) in {}. Existing items are never overwritten.",
                dir.display()
            ),
            "Rename",
        );
    }

    fn batch_cancel(&mut self) {
        self.edit = None;
        self.batch_rename = None;
        self.overlay = Overlay::None;
        self.invalidate_all();
    }

    fn prompt_compress(&mut self, format: ArchiveFormat) {
        if self.operation_paths().is_empty() {
            self.set_msg("Nothing selected", true);
            return;
        }
        self.start_edit(match format {
            ArchiveFormat::Zip => EditTarget::CompressZip,
            ArchiveFormat::TarGz => EditTarget::CompressTarGz,
            ArchiveFormat::TarZst => EditTarget::CompressTarZst,
        });
    }

    fn prompt_extract(&mut self) {
        self.start_edit(EditTarget::ExtractName);
    }

    fn selected_file_name_lowercase(&self) -> Option<String> {
        let t = self.active_tab()?;
        if t.len() == 0 {
            return None;
        }
        Some(t.name(t.sel.min(t.len() - 1)).to_ascii_lowercase())
    }

    /// File name of the selected archive, if the active selection names a
    /// supported browsable archive. A plain `.bz2` is deliberately excluded:
    /// it is one compressed payload, not an entry-indexed archive.
    fn selected_archive_name(&self) -> Option<String> {
        self.selected_file_name_lowercase()
            .filter(|name| archive_name_is_listable(name))
    }

    /// File name of the selected archive or single compressed file, if the
    /// active selection can be extracted.
    fn selected_extractable_archive_name(&self) -> Option<String> {
        self.selected_file_name_lowercase()
            .filter(|name| archive_name_is_extractable(name))
    }

    /// Open the read-only archive inspector for the selected archive. Listing
    /// happens on the bounded `ms-archive-list` worker; the UI thread never
    /// reads archive headers or content.
    fn prompt_archive_list(&mut self) {
        let t = self.active_tab();
        let Some(archive) = t.map(|t| t.path(t.sel.min(t.len().saturating_sub(1)))) else {
            return;
        };
        if let Some(handle) = self.archive_list_handle.take() {
            handle
                .cancel
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(handle) = self.archive_preview_handle.take() {
            handle
                .cancel
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.archive_token = self.archive_token.wrapping_add(1);
        let token = self.archive_token;
        self.archive_list = Some(ArchiveListState {
            archive: archive.clone(),
            token,
            identity: None,
            entries: Vec::new(),
            current: Vec::new(),
            children: Vec::new(),
            preview: None,
            preview_loading: false,
            preview_index: None,
            truncated: false,
            loading: true,
            sel: 0,
            scroll: 0,
            error: None,
        });
        self.overlay = Overlay::ArchiveList;
        let handle = crate::ops::start_archive_list(archive, token, self.op_tx.clone());
        self.archive_list_handle = Some(handle);
        self.invalidate_all();
    }

    fn archive_move(&mut self, delta: isize) {
        let Some(state) = self.archive_list.as_mut() else {
            return;
        };
        if state.children.is_empty() {
            return;
        }
        let next =
            (state.sel as isize + delta).clamp(0, state.children.len() as isize - 1) as usize;
        state.sel = next;
        if next < state.scroll {
            state.scroll = next;
        } else if next >= state.scroll + 10 {
            state.scroll = next + 1 - 10;
        }
        self.archive_request_preview();
        self.invalidate_all();
    }

    fn archive_enter(&mut self) {
        let Some(state) = self.archive_list.as_ref() else {
            return;
        };
        let Some(child) = state.children.get(state.sel).cloned() else {
            return;
        };
        if !child.is_dir {
            self.archive_request_preview();
            return;
        }
        if let Some(state) = self.archive_list.as_mut() {
            state.current.push(child.name);
            state.sel = 0;
            state.scroll = 0;
            state.preview = None;
            state.preview_loading = false;
            state.preview_index = None;
            state.rebuild_children();
        }
        self.archive_request_preview();
        self.invalidate_all();
    }

    fn archive_up(&mut self) {
        let Some(state) = self.archive_list.as_mut() else {
            return;
        };
        if state.current.pop().is_some() {
            state.sel = 0;
            state.scroll = 0;
            state.preview = None;
            state.preview_loading = false;
            state.preview_index = None;
            state.rebuild_children();
            self.archive_request_preview();
            self.invalidate_all();
        }
    }

    /// Start a bounded preview worker for the selected entry. Directory rows
    /// clear the preview; repeated calls for the same loaded file are no-ops.
    fn archive_request_preview(&mut self) {
        if let Some(handle) = self.archive_preview_handle.take() {
            handle
                .cancel
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let Some(state) = self.archive_list.as_mut() else {
            return;
        };
        if state.loading {
            return;
        }
        let Some(child) = state.children.get(state.sel).cloned() else {
            state.preview = None;
            state.preview_loading = false;
            state.preview_index = None;
            return;
        };
        if child.is_dir {
            state.preview = None;
            state.preview_loading = false;
            state.preview_index = None;
            return;
        }
        let Some(index) = child.index else {
            return;
        };
        if state.preview_index == Some(index) && state.preview.is_some() {
            return;
        }
        state.preview = None;
        state.preview_loading = true;
        state.preview_index = Some(index);
        let token = state.token;
        let archive = state.archive.clone();
        let identity = state.identity;
        let handle = crate::ops::start_archive_preview(
            archive,
            token,
            index,
            child.name,
            identity,
            self.op_tx.clone(),
        );
        self.archive_preview_handle = Some(handle);
    }

    fn archive_extract_selected(&mut self) {
        let Some(state) = self.archive_list.as_ref() else {
            return;
        };
        let Some(child) = state.children.get(state.sel).cloned() else {
            return;
        };
        let target_path = if state.current.is_empty() {
            child.name.clone()
        } else {
            format!("{}/{}", state.current.join("/"), child.name)
        };
        let indices: Vec<u64> = if child.is_dir {
            let prefix = format!("{target_path}/");
            state
                .entries
                .iter()
                .filter(|e| {
                    let name = e.name.trim_end_matches('/');
                    name == target_path || name.starts_with(&prefix)
                })
                .map(|e| e.index)
                .collect()
        } else {
            child.index.into_iter().collect()
        };
        if indices.is_empty() {
            self.set_msg("No archive entries are selected", true);
            return;
        }
        let Some(dest) = self.active_tab().map(|t| t.cwd.clone()) else {
            return;
        };
        let default = if child.is_dir {
            child.name.clone()
        } else {
            child
                .name
                .rsplit_once('.')
                .map(|(stem, _)| stem.to_string())
                .unwrap_or_else(|| child.name.clone())
        };
        self.pending_archive_extract = Some((state.archive.clone(), indices, dest, state.identity));
        self.start_edit_with_text(
            EditTarget::ExtractSelectedName,
            if default.is_empty() {
                "extracted".into()
            } else {
                format!("{default}-extract")
            },
        );
        self.invalidate_all();
    }

    fn close_archive(&mut self) {
        if let Some(h) = self.archive_list_handle.take() {
            h.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(h) = self.archive_preview_handle.take() {
            h.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.archive_list = None;
        self.pending_archive_extract = None;
        self.overlay = Overlay::None;
        self.invalidate_all();
    }

    /// Add the entered absolute path to the manual Network locations. Manual
    /// mounts are always accepted; navigation to remote schemes is explained,
    /// never fabricated.
    fn add_network_location(&mut self, raw: &str) {
        let raw = raw.trim();
        if raw.is_empty() {
            self.set_msg("Network path is empty", true);
            return;
        }
        let expanded = if let Some(rest) = raw.strip_prefix("~/") {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join(rest)
        } else {
            PathBuf::from(raw)
        };
        if !expanded.is_absolute() {
            self.set_msg(
                "Enter an absolute path of an already-mounted location",
                true,
            );
            return;
        }
        let text = expanded.display().to_string();
        if self.cfg.network_paths.contains(&text) {
            self.set_msg("That network location is already listed", false);
            return;
        }
        if self.cfg.network_paths.len() >= NETWORK_PATHS_MAX {
            self.set_msg("Network location list is full", true);
            return;
        }
        self.cfg.network_paths.push(text.clone());
        if let Err(e) = self.cfg.save() {
            self.set_msg(&format!("could not save configuration: {e}"), true);
        }
        self.sidebar_gen = self.sidebar_gen.wrapping_add(1);
        self.sidebar_refresh = true;
        self.invalidate_all();
        self.set_msg(&format!("Added {text} to Network"), false);
    }

    fn remove_network_location(&mut self) {
        let Some(i) = self.network_sel else {
            return;
        };
        if i >= self.cfg.network_paths.len() {
            self.set_msg("That network location is no longer configured", true);
            self.network_sel = None;
            return;
        }
        let removed = self.cfg.network_paths.remove(i);
        self.network_sel = None;
        if let Err(e) = self.cfg.save() {
            self.set_msg(&format!("could not save configuration: {e}"), true);
        }
        self.sidebar_gen = self.sidebar_gen.wrapping_add(1);
        self.sidebar_refresh = true;
        self.invalidate_all();
        self.set_msg(&format!("Removed {removed} from Network"), false);
    }

    /// Open the explicit custom-action picker. Actions are user-configured
    /// argv templates; the picker only chooses which one to run.
    fn open_action_pick(&mut self) {
        if self.cfg.actions.is_empty() {
            self.set_msg("No custom actions are configured", true);
            return;
        }
        self.action_pick = Some(ActionPickState { sel: 0, scroll: 0 });
        self.overlay = Overlay::ActionPick;
        self.invalidate_all();
    }

    pub fn action_pick_list(&self) -> Vec<String> {
        self.cfg.actions.iter().map(|a| a.name.clone()).collect()
    }

    /// Expand and launch the chosen action on its own detached worker. The
    /// expansion is literal argv substitution; no shell is evaluated.
    fn choose_action(&mut self, idx: usize) {
        let Some(a) = self.cfg.actions.get(idx).cloned() else {
            return;
        };
        let dir = self
            .active_tab()
            .map(|t| t.cwd.clone())
            .unwrap_or_else(|| PathBuf::from("/"));
        let selected = self.selected_paths();
        let argv = match crate::actions::expand_argv(&a.argv, &selected, &dir) {
            Ok(argv) => argv,
            Err(e) => {
                self.set_msg(&format!("action '{}': {e}", a.name), true);
                return;
            }
        };
        self.overlay = Overlay::None;
        self.action_pick = None;
        self.invalidate_all();
        let tx = self.work.msg_tx();
        crate::actions::spawn_and_report(argv, dir, tx);
        self.set_msg(&format!("Running action: {}", a.name), false);
    }

    pub fn action_pick_rect(&self) -> Rect {
        self.dialog_rect(0.6, 0.6)
    }

    pub fn action_pick_rows(&self, r: Rect) -> Vec<Rect> {
        let n = self.action_pick_list().len();
        let top = r.y + 64;
        (0..n.min(10))
            .map(|i| Rect::new(r.x + 16, top + (i as i32) * 30, r.w - 32, 28))
            .collect()
    }

    fn prompt_transfer(&mut self, move_: bool) {
        let sources = self.operation_paths();
        if sources.is_empty() {
            self.set_msg("Nothing selected", true);
            return;
        }
        let dest = self
            .active_tab_for(self.target)
            .or_else(|| self.active_tab())
            .map(|t| t.cwd.clone());
        let Some(dest) = dest else {
            self.set_msg("No destination pane", true);
            return;
        };
        let plan = if move_ {
            crate::ops::Plan::move_to(sources, dest.clone())
        } else {
            crate::ops::Plan::copy(sources, dest.clone())
        };
        let noun = if move_ { "Move" } else { "Copy" };
        self.request_confirm(
            plan,
            noun,
            &format!(
                "{noun} {} item(s) ({}) to {}. Conflicts are resolved as encountered; cancel stops further work.",
                self.operation_paths().len(),
                format_size(self.operation_bytes()),
                dest.display()
            ),
            noun,
        );
    }

    fn paste_clipboard(&mut self) {
        let Some(files) = self.clipboard_files.clone() else {
            self.foreign_paste_pending = true;
            self.set_msg("Reading the system clipboard…", false);
            self.x.request_clipboard();
            return;
        };
        let Some(dest) = self.active_tab().map(|t| t.cwd.clone()) else {
            return;
        };
        let plan = if files.cut {
            crate::ops::Plan::move_to(files.paths, dest.clone())
        } else {
            crate::ops::Plan::copy(files.paths, dest.clone())
        };
        self.request_confirm(
            plan,
            if files.cut { "Move here" } else { "Paste here" },
            &format!(
                "{} pasted into {}.",
                if files.cut { "Move" } else { "Copy" },
                dest.display()
            ),
            if files.cut { "Move" } else { "Paste" },
        );
    }

    fn prompt_delete(&mut self, permanent: bool) {
        let sources = self.operation_paths();
        if sources.is_empty() {
            self.set_msg("Nothing selected", true);
            return;
        }
        let plan = if permanent {
            crate::ops::Plan::delete(sources)
        } else {
            crate::ops::Plan::trash(sources)
        };
        self.request_confirm(
            plan,
            if permanent {
                "Delete permanently"
            } else {
                "Move to Trash"
            },
            &format!(
                "{} selected item(s) ({}). {}",
                self.operation_paths().len(),
                format_size(self.operation_bytes()),
                if permanent {
                    "This is irreversible and bypasses Trash."
                } else {
                    "Trash is recoverable while the filesystem supports it."
                }
            ),
            if permanent { "Delete" } else { "Trash" },
        );
    }

    fn request_confirm(
        &mut self,
        plan: crate::ops::Plan,
        title: &str,
        detail: &str,
        confirm_label: &'static str,
    ) {
        let state = ConfirmState {
            title: title.to_string(),
            detail: detail.to_string(),
            confirm_label,
            plan: Some(plan),
            empty_trash: false,
            delete_trash: false,
            admin_delete: None,
        };
        if self.cfg.confirm_operations {
            self.confirm = Some(state);
            self.overlay = Overlay::Confirm;
            self.invalidate_all();
        } else {
            self.run_confirmed(state);
        }
    }

    /// Execute what the confirm dialog would have run. The dialog is optional
    /// (`confirm_operations`), so the keyboard and pointer handlers must share
    /// this path with the immediate-start path.
    fn run_confirmed(&mut self, c: ConfirmState) {
        if let Some(path) = c.admin_delete {
            match crate::admin::delete(&path) {
                Ok(request) => self.start_admin(request, None),
                Err(e) => self.set_msg(&e, true),
            }
            return;
        }
        if c.empty_trash {
            let handle = crate::ops::start_empty_trash(self.op_tx.clone());
            self.progress = Some(OpProgress {
                done: 0,
                total: 1,
                current: "Emptying Trash…".into(),
                handle,
            });
            self.overlay = Overlay::Operation;
            self.invalidate_all();
        } else if c.delete_trash {
            self.delete_trash_selected();
        } else if let Some(plan) = c.plan {
            self.start_plan(plan);
        }
    }

    fn duplicate_selection(&mut self) {
        let sources = self.operation_paths();
        if sources.is_empty() {
            self.set_msg("Nothing is selected", false);
            return;
        }
        let Some(dir) = self.active_tab().map(|t| t.cwd.clone()) else {
            return;
        };
        self.start_plan(crate::ops::Plan::duplicate(sources, dir));
    }

    /// A clean, successful copy or move needs no acknowledgement by default.
    /// Failures, skipped items and every other operation keep the report.
    fn operation_report_auto_closes(&self, summary: &crate::ops::Summary) -> bool {
        !self.cfg.confirm_operation_close
            && summary.failed == 0
            && summary.skipped == 0
            && matches!(
                self.op_plan.as_ref().map(|plan| plan.kind),
                Some(crate::ops::Kind::Copy | crate::ops::Kind::Move)
            )
            && self
                .op_items
                .iter()
                .all(|(_, outcome, _)| *outcome == crate::ops::ItemOutcome::Done)
    }

    fn start_next_queued(&mut self) {
        if self.progress.is_some() || self.report.is_some() {
            return;
        }
        if let Some(plan) = self.op_queue.pop_front() {
            self.start_plan(plan);
        }
    }

    fn retry_failed(&mut self) {
        let Some(report) = self.report.take() else {
            return;
        };
        let Some(mut plan) = report.plan.clone() else {
            return;
        };
        if report.failed.is_empty()
            || !matches!(plan.kind, crate::ops::Kind::Copy | crate::ops::Kind::Move)
        {
            self.report = Some(report);
            return;
        }
        plan.sources = report.failed.clone();
        self.overlay = Overlay::None;
        self.start_plan(plan);
    }

    fn clean_temp(&mut self) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        if tab.cwd.as_os_str().is_empty() {
            self.set_msg("No directory to scan", true);
            return;
        }
        let dir = tab.cwd.clone();
        let handle = crate::ops::start_temp_scan(dir, self.op_tx.clone(), self.work.notify());
        self.progress = Some(OpProgress {
            done: 0,
            total: 1,
            current: "Scanning for stale temporary files…".into(),
            handle,
        });
        self.overlay = Overlay::Operation;
        self.invalidate_all();
    }

    fn start_plan(&mut self, plan: crate::ops::Plan) {
        if self.progress.is_some() || self.report.is_some() {
            if self.op_queue.len() >= 8 {
                self.set_msg("Operation queue is full (8); wait or cancel", true);
                return;
            }
            self.op_queue.push_back(plan);
            let n = self.op_queue.len();
            self.set_msg(&format!("Operation queued ({n} waiting)"), false);
            return;
        }
        self.op_items.clear();
        self.report = None;
        self.op_plan = Some(plan.clone());
        self.op_started = Instant::now();
        let waker = self.x.waker();
        let notify: Option<crate::platform::Notify> = Some(Arc::new(move || waker.wake()));
        let handle = crate::ops::start_with_waker(plan, self.op_tx.clone(), notify);
        self.progress = Some(OpProgress {
            done: 0,
            total: 0,
            current: "Preparing…".into(),
            handle,
        });
        self.confirm = None;
        self.conflict = None;
        self.overlay = Overlay::Operation;
        self.invalidate_all();
    }

    fn answer_conflict(&mut self, policy: crate::ops::Policy) {
        if let Some(c) = self.conflict.take() {
            let _ = c.responder.send(policy);
        }
        self.overlay = if self.progress.is_some() {
            Overlay::Operation
        } else {
            Overlay::None
        };
        self.invalidate_all();
    }

    fn refresh_all(&mut self) {
        let mut reqs = Vec::new();
        let mut virtuals = Vec::new();
        for pane in &mut self.panes {
            for tab in &mut pane.tabs {
                if let Some(kind) = tab.virtual_kind.clone() {
                    virtuals.push((tab.key, kind));
                    continue;
                }
                tab.generation = self.work.gens.bump(tab.key);
                tab.scanning = true;
                reqs.push((tab.key, tab.generation, tab.cwd.clone()));
            }
        }
        for (key, generation, path) in reqs {
            self.scan_now(key, generation, path);
        }
        for (key, kind) in virtuals {
            self.schedule_virtual_tab(key, kind);
        }
        self.content.bump_generation();
        self.invalidate_all();
    }

    fn handle_op_msg(&mut self, msg: crate::ops::Msg) {
        match msg {
            crate::ops::Msg::Item {
                path,
                outcome,
                reason,
            } => {
                self.op_items.push((path, outcome, reason));
            }
            crate::ops::Msg::Progress {
                done,
                total,
                current,
            } => {
                if let Some(p) = &mut self.progress {
                    p.done = done;
                    p.total = total;
                    p.current = current;
                }
                self.invalidate_all();
            }
            crate::ops::Msg::TrashEntries { entries, error } => {
                self.trash_loading = false;
                if self.trash.is_some() {
                    let sel = self.trash.as_ref().map(|t| t.sel).unwrap_or(0);
                    self.trash = Some(TrashState {
                        sel: sel.min(entries.len().saturating_sub(1)),
                        scroll: 0,
                        entries,
                        error,
                    });
                    self.overlay = Overlay::Trash;
                    self.invalidate_all();
                }
            }
            crate::ops::Msg::ArchiveListing {
                archive,
                token,
                identity,
                entries,
                truncated,
                error,
            } => {
                if self.archive_list.as_ref().map(|a| a.token) != Some(token) {
                    return;
                }
                self.archive_list_handle = None;
                let mut state = ArchiveListState {
                    archive,
                    token,
                    identity,
                    entries,
                    current: Vec::new(),
                    children: Vec::new(),
                    preview: None,
                    preview_loading: false,
                    preview_index: None,
                    truncated,
                    loading: false,
                    sel: 0,
                    scroll: 0,
                    error,
                };
                state.rebuild_children();
                self.archive_list = Some(state);
                self.overlay = Overlay::ArchiveList;
                self.archive_request_preview();
                self.invalidate_all();
            }
            crate::ops::Msg::ArchivePreview {
                token,
                index,
                result,
            } => {
                let Some(state) = self.archive_list.as_mut() else {
                    return;
                };
                if state.token != token || state.preview_index != Some(index) {
                    return;
                }
                state.preview_loading = false;
                state.preview = Some(match result {
                    Ok(preview) => preview,
                    Err(reason) => crate::ops::ArchivePreview::Unavailable { reason },
                });
                self.archive_preview_handle = None;
                self.invalidate_all();
            }
            crate::ops::Msg::NeedPolicy {
                conflicts,
                responder,
            } => {
                self.conflict = Some(ConflictState {
                    conflicts,
                    responder,
                });
                self.overlay = Overlay::Conflict;
                self.invalidate_all();
            }
            crate::ops::Msg::Done { summary, journal } => {
                self.record_journal(journal);
                self.progress = None;
                self.conflict = None;
                self.refresh_all();
                if self.trash.is_some() {
                    self.reload_trash();
                    self.overlay = Overlay::Trash;
                } else {
                    self.overlay = Overlay::None;
                }
                self.archive_list_handle = None;
                let text = crate::ops::completion_text(&summary);
                let notify = self.cfg.notifications
                    && (self.op_started.elapsed() >= Duration::from_secs(2) || summary.failed > 0);
                if notify {
                    let urgency = if summary.failed > 0 {
                        crate::notify::Urgency::Critical
                    } else {
                        crate::notify::Urgency::Normal
                    };
                    let title = if summary.failed > 0 {
                        "File operation finished with errors"
                    } else {
                        "File operation complete"
                    };
                    crate::notify::send(title, &text, urgency);
                }
                let auto_close = self.operation_report_auto_closes(&summary);
                let items = std::mem::take(&mut self.op_items);
                if !items.is_empty() && !auto_close {
                    let failed = items
                        .iter()
                        .filter(|(_, outcome, _)| *outcome == crate::ops::ItemOutcome::Failed)
                        .map(|(path, _, _)| path.clone())
                        .collect();
                    self.report = Some(OpReport {
                        summary: text,
                        error: None,
                        items,
                        failed,
                        plan: self.op_plan.take(),
                        scroll: 0,
                    });
                    self.overlay = Overlay::Operation;
                } else {
                    self.op_plan = None;
                    self.set_msg(&text, false);
                    self.start_next_queued();
                }
            }
            crate::ops::Msg::Failed { error, journal } => {
                // A failed operation may still have reversed-capable actions
                // for the part that completed; keep exactly those.
                self.record_journal(journal);
                self.progress = None;
                self.conflict = None;
                self.overlay = Overlay::None;
                self.refresh_all();
                if self.cfg.notifications {
                    crate::notify::send(
                        "File operation failed",
                        &error,
                        crate::notify::Urgency::Critical,
                    );
                }
                let items = std::mem::take(&mut self.op_items);
                if !items.is_empty() {
                    let failed = items
                        .iter()
                        .filter(|(_, outcome, _)| *outcome == crate::ops::ItemOutcome::Failed)
                        .map(|(path, _, _)| path.clone())
                        .collect();
                    self.report = Some(OpReport {
                        summary: "File operation failed".into(),
                        error: Some(error),
                        items,
                        failed,
                        plan: self.op_plan.take(),
                        scroll: 0,
                    });
                    self.overlay = Overlay::Operation;
                } else {
                    self.set_msg(&format!("File operation failed: {error}"), true);
                    self.start_next_queued();
                }
            }
            crate::ops::Msg::Refused { error, journal } => {
                // Nothing changed, so keep the listing and multi-selection.
                // Rescanning here made a refused F8 flash and clear the
                // selection the user had just made.
                self.record_journal(journal);
                self.progress = None;
                self.conflict = None;
                self.overlay = Overlay::None;
                self.set_msg(&format!("File operation refused: {error}"), true);
                self.start_next_queued();
                self.invalidate_all();
            }
            crate::ops::Msg::Cancelled { journal } => {
                self.record_journal(journal);
                self.progress = None;
                self.conflict = None;
                self.overlay = Overlay::None;
                self.refresh_all();
                self.set_msg("File operation cancelled", false);
                self.start_next_queued();
            }
            crate::ops::Msg::Checksum {
                path,
                hex,
                bytes,
                error,
            } => {
                if let Some(props) = &self.props
                    && self.props_checksum_entry == Some((props.tab_key, props.entry))
                {
                    self.props_checksum_handle = None;
                    match (hex, error) {
                        (Some(hex), None) => {
                            self.props_checksum = Some((path, hex, bytes));
                            self.set_msg(&format!("SHA-256 computed for {bytes} bytes"), false);
                        }
                        (_, Some(error)) => {
                            self.set_msg(&format!("checksum failed: {error}"), true);
                        }
                        _ => {}
                    }
                    self.invalidate_all();
                }
            }
            crate::ops::Msg::Identity {
                uid,
                gid,
                user,
                group,
            } => {
                if let Some(props) = &self.props
                    && self.props_identity_entry == Some((props.tab_key, props.entry))
                {
                    self.props_identity = Some(IdentityView {
                        uid,
                        gid,
                        user,
                        group,
                    });
                    self.props_identity_handle = None;
                    self.invalidate_all();
                }
            }
            crate::ops::Msg::DirSize {
                path,
                bytes,
                files,
                dirs,
                errors,
                cancelled,
                free_bytes,
                error,
            } => {
                if self.props_size_entry
                    != Some((
                        self.props.as_ref().map(|p| p.tab_key).unwrap_or(0),
                        u32::MAX,
                    ))
                    && let Some(props) = &self.props
                    && self.props_size_entry == Some((props.tab_key, props.entry))
                    && let Some(tab) = self.tab_by_key(props.tab_key)
                {
                    let pos = tab
                        .view
                        .iter()
                        .position(|&e| e == props.entry)
                        .unwrap_or(tab.sel);
                    if tab.path(pos) == path {
                        self.props_size = Some(DirSizeState {
                            bytes,
                            files,
                            dirs,
                            errors,
                            cancelled,
                            free: free_bytes,
                        });
                        self.props_size_handle = None;
                        if let Some(error) = error {
                            self.set_msg(&format!("cannot size {}: {error}", path.display()), true);
                        }
                        self.invalidate_all();
                    }
                }
            }
            crate::ops::Msg::JournalDone {
                direction,
                entry,
                completed,
                error,
            } => self.handle_journal_done(direction, entry, completed, error),
            crate::ops::Msg::TempCandidates { dir, files, error } => {
                self.progress = None;
                self.overlay = Overlay::None;
                if let Some(error) = error {
                    self.set_msg(&format!("cannot scan for temporary files: {error}"), true);
                    self.invalidate_all();
                    return;
                }
                if files.is_empty() {
                    self.set_msg(
                        &format!("No stale temporary files in {}", dir.display()),
                        false,
                    );
                    self.invalidate_all();
                    return;
                }
                let count = files.len();
                let bytes: u64 = files.iter().map(|(_, size)| size).sum();
                let paths: Vec<PathBuf> = files.into_iter().map(|(path, _)| path).collect();
                self.confirm = Some(ConfirmState {
                    title: "Delete stale temporary files".into(),
                    detail: format!(
                        "{count} file(s), {bytes} bytes left by an interrupted Millscale operation in {}. Deleting them is permanent.",
                        dir.display()
                    ),
                    confirm_label: "Delete",
                    plan: Some(crate::ops::Plan::delete(paths)),
                    empty_trash: false,
                    delete_trash: false,
                    admin_delete: None,
                });
                self.overlay = Overlay::Confirm;
                self.invalidate_all();
            }
        }
    }

    /// Add one operation group to the undo history and invalidate the redo
    /// branch. Groups with no reversible action (permanent deletion, a no-op
    /// refusal) are not recorded.
    fn record_journal(&mut self, journal: crate::ops::Journal) {
        if journal.undo.is_empty() {
            return;
        }
        self.redo_stack.clear();
        self.undo_stack.push(journal);
        Self::trim_history(&mut self.undo_stack);
    }

    /// Bound history by group count and total actions. The old flat vector grew
    /// for the life of the process; a directory manager can run for days.
    fn trim_history(stack: &mut Vec<crate::ops::Journal>) {
        const MAX_GROUPS: usize = 32;
        const MAX_ACTIONS: usize = 8192;
        while stack.len() > MAX_GROUPS {
            stack.remove(0);
        }
        while stack.iter().map(|j| j.undo.len()).sum::<usize>() > MAX_ACTIONS && stack.len() > 1 {
            stack.remove(0);
        }
    }

    fn undo_last(&mut self) {
        if self.journal_pending.is_some() {
            self.set_msg("A file operation is already running", true);
            return;
        }
        let Some(entry) = self.undo_stack.pop() else {
            self.set_msg("No reversible operation is available", false);
            return;
        };
        self.start_journal(crate::ops::Direction::Undo, entry);
    }

    fn redo_last(&mut self) {
        if self.journal_pending.is_some() {
            self.set_msg("A file operation is already running", true);
            return;
        }
        let Some(entry) = self.redo_stack.pop() else {
            self.set_msg("Nothing to redo", false);
            return;
        };
        self.start_journal(crate::ops::Direction::Redo, entry);
    }

    fn start_journal(&mut self, direction: crate::ops::Direction, entry: crate::ops::Journal) {
        let total = match direction {
            crate::ops::Direction::Undo => entry.undo.len(),
            crate::ops::Direction::Redo => entry.redo.len(),
        };
        let label = entry.label.clone();
        let waker = self.x.waker();
        let notify: Option<crate::platform::Notify> = Some(Arc::new(move || waker.wake()));
        let handle = crate::ops::start_journal(direction, entry, self.op_tx.clone(), notify);
        self.journal_pending = Some(direction);
        self.progress = Some(OpProgress {
            done: 0,
            total: total.max(1) as u32,
            current: format!(
                "{} {}…",
                if direction == crate::ops::Direction::Undo {
                    "Undoing"
                } else {
                    "Redoing"
                },
                label
            ),
            handle,
        });
        self.overlay = Overlay::Operation;
        self.invalidate_all();
    }

    fn handle_journal_done(
        &mut self,
        direction: crate::ops::Direction,
        entry: crate::ops::Journal,
        completed: usize,
        error: Option<String>,
    ) {
        self.journal_pending = None;
        self.progress = None;
        self.conflict = None;
        self.overlay = Overlay::None;
        let label = if entry.label.is_empty() {
            "operation".to_string()
        } else {
            entry.label.clone()
        };
        if let Some(error) = error {
            // A zero-action failure can be retried safely; a partial reversal
            // cannot be represented as the same group, so drop it rather than
            // offer a misleading retry.
            if completed == 0 {
                match direction {
                    crate::ops::Direction::Undo => self.undo_stack.push(entry),
                    crate::ops::Direction::Redo => self.redo_stack.push(entry),
                }
            }
            self.refresh_all();
            self.set_msg(
                &format!(
                    "{} {label} stopped after {completed} action(s): {error}",
                    if direction == crate::ops::Direction::Undo {
                        "Undo"
                    } else {
                        "Redo"
                    }
                ),
                true,
            );
            self.invalidate_all();
            return;
        }
        match direction {
            crate::ops::Direction::Undo => {
                let redoable = !entry.redo.is_empty();
                if redoable {
                    self.redo_stack.push(entry);
                    Self::trim_history(&mut self.redo_stack);
                    self.set_msg(&format!("Undid {label}"), false);
                } else {
                    self.set_msg(
                        &format!("Undid {label}; this operation cannot be redone"),
                        false,
                    );
                }
            }
            crate::ops::Direction::Redo => {
                self.undo_stack.push(entry);
                Self::trim_history(&mut self.undo_stack);
                self.set_msg(&format!("Redid {label}"), false);
            }
        }
        self.refresh_all();
        if self.trash.is_some() {
            self.reload_trash();
            self.overlay = Overlay::Trash;
        }
        self.invalidate_all();
    }

    /// Start one user-initiated discovery pass on a background worker. The UI
    /// shows a progress state; Escape cancels and kills any child query.
    fn open_discovery(&mut self) {
        if let Some(path) = self.args.discovery_fixture.clone() {
            let shares = fixture_discovery(&path);
            self.discovery = Some(DiscoveryState {
                shares,
                notes: vec!["Synthetic discovery fixture (no network query)".into()],
                truncated: false,
                sel: 0,
                scroll: 0,
                loading: false,
                cancelled: false,
                cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                rx: None,
            });
            self.overlay = Overlay::Discovery;
            self.invalidate_all();
            return;
        }
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        self.discovery = Some(DiscoveryState {
            shares: Vec::new(),
            notes: Vec::new(),
            truncated: false,
            sel: 0,
            scroll: 0,
            loading: true,
            cancelled: false,
            cancel: cancel.clone(),
            rx: Some(rx),
        });
        self.overlay = Overlay::Discovery;
        self.invalidate_all();
        let waker = self.x.waker();
        let spawned = std::thread::Builder::new()
            .name("ms-discover".into())
            .spawn(move || {
                let report = crate::discover::discover(&cancel, crate::discover::DEFAULT_BUDGET);
                let _ = tx.send(report);
                waker.wake();
            });
        if let Err(e) = spawned {
            self.set_msg(&format!("cannot start network discovery: {e}"), true);
            self.discovery = None;
            self.overlay = Overlay::None;
        }
    }

    fn close_discovery(&mut self) {
        if let Some(st) = &self.discovery {
            st.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.discovery = None;
        if self.overlay == Overlay::Discovery {
            self.overlay = Overlay::None;
        }
        self.invalidate_all();
    }

    fn poll_discovery(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let received = match self
            .discovery
            .as_mut()
            .and_then(|s| s.rx.as_mut())
            .map(|rx| rx.try_recv())
        {
            Some(Ok(report)) => Some(report),
            Some(Err(TryRecvError::Disconnected)) => Some(crate::discover::Report {
                shares: Vec::new(),
                notes: vec!["The discovery worker stopped unexpectedly".into()],
                cancelled: false,
                truncated: false,
            }),
            Some(Err(TryRecvError::Empty)) | None => None,
        };
        let Some(report) = received else { return };
        if let Some(st) = &mut self.discovery {
            st.shares = report.shares;
            st.notes = report.notes;
            st.truncated = report.truncated;
            st.cancelled = report.cancelled;
            st.loading = false;
            st.rx = None;
            st.sel = 0;
            st.scroll = 0;
        }
        self.invalidate_all();
    }

    fn discovery_move(&mut self, delta: isize) {
        let Some(st) = &mut self.discovery else {
            return;
        };
        let n = st.shares.len();
        if n == 0 {
            return;
        }
        st.sel = (st.sel as isize + delta).clamp(0, n as isize - 1) as usize;
        if st.sel < st.scroll {
            st.scroll = st.sel;
        } else if st.sel >= st.scroll + DISCOVERY_ROWS {
            st.scroll = st.sel + 1 - DISCOVERY_ROWS;
        }
        self.invalidate_all();
    }

    fn discovery_choose(&mut self) {
        let Some(share) = self
            .discovery
            .as_ref()
            .and_then(|s| s.shares.get(s.sel))
            .cloned()
        else {
            return;
        };
        match crate::discover::share_action(&share) {
            crate::discover::ShareAction::Navigate(path) => {
                self.close_discovery();
                self.navigate(path);
            }
            crate::discover::ShareAction::Explain(text) => self.set_msg(&text, false),
        }
    }

    pub fn discovery_rect(&self) -> Rect {
        self.dialog_rect(0.66, 0.76)
    }

    pub fn discovery_rows(&self, r: Rect) -> Vec<Rect> {
        let top = r.y + 96;
        let row_h = 40;
        let max_rows = (((r.bottom() - 64 - top) / row_h).max(1) as usize).min(DISCOVERY_ROWS);
        (0..max_rows)
            .map(|i| Rect::new(r.x + 12, top + i as i32 * row_h, r.w - 24, row_h - 2))
            .collect()
    }

    // ------------------------------------------------------------ search

    /// Open the recursive find overlay rooted at the active directory. A pane
    /// filter is carried over as the initial query: the most common reason to
    /// search is "where is the file I was just filtering for?".
    fn open_search(&mut self) {
        let root = self
            .active_tab()
            .map(|t| t.cwd.clone())
            .unwrap_or_else(|| PathBuf::from("/"));
        let filter = self
            .active_tab()
            .map(|t| t.filter.clone())
            .unwrap_or_default();
        let hidden = self
            .active_tab()
            .map(|t| t.show_hidden)
            .unwrap_or(self.cfg.show_hidden);
        let mut st = SearchState::new(root, hidden);
        st.simple = filter;
        self.search = Some(st);
        self.overlay = Overlay::Search;
        self.edit = None;
        self.focus_search(SearchFocus::SimpleQuery);
        self.invalidate_all();
    }

    fn start_search_edit(&mut self, field: SearchField) {
        let Some(st) = &self.search else { return };
        let text = st.field_text(field).to_string();
        self.edit = Some(Edit {
            target: EditTarget::Search(field),
            cursor: text.chars().count(),
            saved: text.clone(),
            text,
            select_all: false,
        });
        self.invalidate_all();
    }

    fn focus_search(&mut self, focus: SearchFocus) {
        if let Some(st) = &mut self.search {
            st.focus = focus;
        }
        if let Some(field) = focus.text_field() {
            self.start_search_edit(field);
        } else {
            self.edit = None;
            self.invalidate_all();
        }
    }

    fn search_cycle(&mut self, delta: isize) {
        let Some(st) = &self.search else { return };
        let order = st.focus_order();
        let Some(pos) = order.iter().position(|f| *f == st.focus) else {
            return;
        };
        let next = order[(pos as isize + delta).rem_euclid(order.len() as isize) as usize];
        self.focus_search(next);
    }

    fn search_set_mode(&mut self, mode: SearchMode) {
        let focus = match mode {
            SearchMode::Simple => SearchFocus::SimpleQuery,
            SearchMode::Advanced => SearchFocus::AdvName,
        };
        if let Some(st) = &mut self.search {
            if st.mode != mode {
                st.mode = mode;
                st.dirty = true;
            }
            st.focus = focus;
        }
        self.focus_search(focus);
    }

    /// Start (or restart) a run. The old worker is cancelled and its receiver
    /// dropped before the new one is created; results from either generation can
    /// never be mixed into the new listing.
    fn start_search(&mut self) {
        self.edit = None;
        let error = {
            let Some(st) = &self.search else { return };
            let mut error = None;
            if st.mode == SearchMode::Advanced {
                for (label, text) in [("Minimum", &st.min_kib), ("Maximum", &st.max_kib)] {
                    if !text.trim().is_empty() && text.trim().parse::<u64>().is_err() {
                        error = Some(format!("{label} size must be a whole number of KiB"));
                    }
                }
            }
            error.or_else(|| st.query().validate().err())
        };
        if let Some(error) = error {
            if let Some(st) = &mut self.search {
                st.error = Some(error);
                st.dirty = false;
            }
            self.invalidate_all();
            return;
        }
        let Some(st) = &mut self.search else { return };
        if st.running {
            st.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            st.rx = None;
        }
        let query = st.query();
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel(8);
        st.cancel = cancel.clone();
        st.rx = Some(rx);
        st.hits.clear();
        st.selected.clear();
        st.progress = crate::search::Progress::default();
        st.summary = None;
        st.error = None;
        st.sel = 0;
        st.scroll = 0;
        st.elapsed_ms = 0.0;
        st.started = Instant::now();
        st.running = true;
        st.dirty = false;
        st.focus = SearchFocus::Results;
        self.tel.search_content_mode = !query.content.trim().is_empty();
        self.tel.search_recursive = query.recursive;
        self.tel.search_running = true;
        self.tel.search_hits = 0;
        self.tel.search_visited = 0;
        self.tel.search_binary = 0;
        self.tel.search_too_large = 0;
        self.tel.search_elapsed_ms = 0.0;
        let waker = self.x.waker();
        let spawned = std::thread::Builder::new()
            .name("ms-search".into())
            .spawn(move || {
                crate::search::run(query, &cancel, move || waker.wake(), tx);
            });
        if let Err(e) = spawned
            && let Some(st) = &mut self.search
        {
            st.running = false;
            st.error = Some(format!("cannot start search: {e}"));
        }
        self.invalidate_all();
    }

    /// The Run control is a Start/Stop toggle: while a run is in flight it
    /// cancels promptly, keeps the partial results and reports "cancelled".
    fn search_run_or_stop(&mut self) {
        let running = self.search.as_ref().is_some_and(|s| s.running);
        if running {
            self.stop_search();
        } else {
            self.start_search();
        }
    }

    fn stop_search(&mut self) {
        let Some(st) = &mut self.search else { return };
        st.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        st.rx = None;
        st.running = false;
        self.tel.search_running = false;
        st.summary = Some(crate::search::Summary {
            hits: st.hits.len(),
            progress: st.progress,
            cancelled: true,
            truncated: false,
            limit: None,
            elapsed_ms: st.started.elapsed().as_secs_f64() * 1000.0,
            error: None,
        });
        self.invalidate_all();
    }

    fn close_search(&mut self) {
        if let Some(st) = &self.search {
            st.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.search = None;
        self.tel.search_running = false;
        if self.overlay == Overlay::Search {
            self.overlay = Overlay::None;
        }
        if self
            .edit
            .as_ref()
            .is_some_and(|e| matches!(e.target, EditTarget::Search(_)))
        {
            self.edit = None;
        }
        self.invalidate_all();
    }

    /// Drain a bounded number of worker events per tick. The worker wakes the
    /// loop after every send, so this is event-driven while results stream and
    /// never blocks.
    fn poll_search(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let mut events = Vec::new();
        let mut disconnected = false;
        if let Some(st) = &mut self.search {
            if let Some(rx) = &st.rx {
                for _ in 0..16 {
                    match rx.try_recv() {
                        Ok(event) => events.push(event),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
            }
            st.elapsed_ms = st.started.elapsed().as_secs_f64() * 1000.0;
        }
        if events.is_empty() && !disconnected {
            return;
        }
        let mut appended = false;
        if let Some(st) = &mut self.search {
            for event in events {
                match event {
                    crate::search::Event::Batch { hits, progress } => {
                        st.progress = progress;
                        let room = crate::search::MAX_HITS.saturating_sub(st.hits.len());
                        if room > 0 {
                            appended |= !hits.is_empty();
                            let added = hits.into_iter().take(room).collect::<Vec<_>>();
                            st.selected.extend(std::iter::repeat_n(false, added.len()));
                            st.hits.extend(added);
                        }
                    }
                    crate::search::Event::Progress(progress) => st.progress = progress,
                    crate::search::Event::Done(summary) => {
                        st.running = false;
                        st.elapsed_ms = summary.elapsed_ms;
                        st.progress = summary.progress;
                        st.summary = Some(summary);
                        st.rx = None;
                    }
                    crate::search::Event::Failed(error) => {
                        st.running = false;
                        st.error = Some(error);
                        st.rx = None;
                    }
                }
            }
            if disconnected && st.running {
                st.running = false;
                st.rx = None;
                if st.summary.is_none() && st.error.is_none() {
                    st.error = Some("The search worker stopped unexpectedly".into());
                }
            }
            st.sel = st.sel.min(st.hits.len().saturating_sub(1));
            let _ = appended;
        }
        if let Some(st) = &self.search {
            self.tel.search_hits = st.hits.len();
            self.tel.search_visited = st.progress.visited;
            self.tel.search_binary = st.progress.binary;
            self.tel.search_too_large = st.progress.too_large;
            self.tel.search_elapsed_ms = st.elapsed_ms;
            self.tel.search_running = st.running;
        }
        self.invalidate_all();
    }

    fn search_move(&mut self, delta: isize) {
        let visible = self.search_layout().result_rows.len().max(1);
        let Some(st) = &mut self.search else { return };
        let n = st.hits.len();
        if n == 0 {
            return;
        }
        st.sel = (st.sel as isize + delta).clamp(0, n as isize - 1) as usize;
        if st.sel < st.scroll {
            st.scroll = st.sel;
        } else if st.sel >= st.scroll + visible {
            st.scroll = st.sel + 1 - visible;
        }
        self.invalidate_all();
    }

    fn apply_saved_search(&mut self) {
        let Some(st) = &mut self.search else { return };
        let Some(record) = st.saved.get(st.saved_sel).cloned() else {
            return;
        };
        st.apply_saved(&record);
        st.show_saved = false;
        self.search_run_or_stop();
        self.invalidate_all();
    }

    fn search_copy_selected(&mut self) {
        let paths = self
            .search
            .as_ref()
            .map(|st| st.selected_paths())
            .unwrap_or_default();
        if paths.is_empty() {
            self.set_msg("No search result is selected", false);
            return;
        }
        let text = paths
            .iter()
            .map(|path| path_text(path))
            .collect::<Vec<_>>()
            .join("\n");
        self.set_clipboard_text(&text);
        self.set_msg(&format!("Copied {} path(s)", paths.len()), false);
    }

    fn search_trash_selected(&mut self) {
        let paths = self
            .search
            .as_ref()
            .map(|st| st.selected_paths())
            .unwrap_or_default();
        if paths.is_empty() {
            self.set_msg("No search result is selected", false);
            return;
        }
        let count = paths.len();
        self.request_confirm(
            crate::ops::Plan::trash(paths),
            "Trash search results",
            &format!(
                "Move {count} search result(s) to Trash. Each source is revalidated before the move."
            ),
            "Trash",
        );
    }

    fn search_activate_focus(&mut self) {
        let Some(focus) = self.search.as_ref().map(|s| s.focus) else {
            return;
        };
        match focus {
            SearchFocus::Run => self.search_run_or_stop(),
            SearchFocus::Results => self.search_choose(),
            _ => {
                if let Some(st) = &mut self.search {
                    st.toggle(focus);
                }
                self.invalidate_all();
            }
        }
    }

    fn search_choose(&mut self) {
        let Some(hit) = self
            .search
            .as_ref()
            .and_then(|s| s.hits.get(s.sel))
            .cloned()
        else {
            return;
        };
        self.reveal_hit(hit);
    }

    /// Reveal a result in the active tab. Directories are opened; a file's
    /// parent is opened and the file is selected by raw bytes after the scan.
    fn reveal_hit(&mut self, hit: crate::search::Hit) {
        let directory = hit.is_dir;
        let name = hit.file_name();
        let path = hit.path;
        let parent = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| path.clone());
        let Some(key) = self.active_tab_key() else {
            return;
        };
        self.close_search();
        if directory {
            self.navigate(path);
            self.set_msg(&format!("Opened {name}"), false);
            return;
        }
        let raw = path
            .file_name()
            .map(|n| n.as_bytes().to_vec())
            .unwrap_or_default();
        if self.active_tab().is_some_and(|t| t.cwd == parent) {
            self.select_raw_name(key, &raw);
        } else {
            self.pending_reveal = Some((key, parent.clone(), raw));
            self.load_tab(key, parent, true);
        }
        self.set_msg(&format!("Selected {name}"), false);
    }

    fn select_raw_name(&mut self, key: TabId, name: &[u8]) {
        let mut found = false;
        if let Some(tab) = self.tab_by_key_mut(key)
            && let Some(pos) = (0..tab.len()).find(|&i| tab.raw_name(i) == name)
        {
            tab.fresh_load = false;
            tab.selected.clear();
            tab.sel = pos;
            tab.anchor = None;
            tab.select_cursor();
            found = true;
        }
        if found {
            self.ensure_visible(self.active);
            self.invalidate_all();
        } else {
            self.set_msg("The found item is no longer in this folder", true);
        }
    }

    fn search_click(&mut self, x: i32, y: i32) {
        let layout = self.search_layout();
        if self.point_in_close(x, y) || !layout.dialog.contains(x, y) {
            self.close_search();
            return;
        }
        if layout.simple_tab.contains(x, y) {
            self.search_set_mode(SearchMode::Simple);
            return;
        }
        if layout.advanced_tab.contains(x, y) {
            self.search_set_mode(SearchMode::Advanced);
            return;
        }
        if layout.run.contains(x, y) {
            self.edit = None;
            self.search_run_or_stop();
            return;
        }
        if layout.close.contains(x, y) {
            self.close_search();
            return;
        }
        for (focus, rect) in &layout.options {
            if rect.contains(x, y) {
                if let Some(st) = &mut self.search {
                    st.focus = *focus;
                    st.toggle(*focus);
                }
                self.edit = None;
                self.invalidate_all();
                return;
            }
        }
        for (i, rect) in layout.result_rows.iter().enumerate() {
            if rect.contains(x, y) {
                let scroll = self.search.as_ref().map(|s| s.scroll).unwrap_or(0);
                if let Some(st) = &mut self.search {
                    let idx = scroll + i;
                    if idx < st.hits.len() {
                        st.sel = idx;
                    }
                    st.focus = SearchFocus::Results;
                }
                self.edit = None;
                self.search_choose();
                return;
            }
        }
        let fields = [
            (
                SearchField::Simple,
                layout.simple_query,
                SearchFocus::SimpleQuery,
            ),
            (SearchField::Name, layout.name, SearchFocus::AdvName),
            (
                SearchField::Content,
                layout.content,
                SearchFocus::AdvContent,
            ),
            (SearchField::Types, layout.types, SearchFocus::AdvTypes),
            (SearchField::Min, layout.min, SearchFocus::AdvMin),
            (SearchField::Max, layout.max, SearchFocus::AdvMax),
        ];
        for (field, rect, focus) in fields {
            if rect.is_some_and(|r| r.contains(x, y)) {
                if let Some(st) = &mut self.search {
                    st.focus = focus;
                }
                self.start_search_edit(field);
                return;
            }
        }
        self.invalidate_all();
    }

    pub fn search_rect(&self) -> Rect {
        let avail_w = (self.x.w as i32 - 40).max(320);
        let avail_h = (self.x.h as i32 - 40).max(280);
        let want_w = ((self.x.w as f32 * 0.78) as i32).clamp(560.min(avail_w), avail_w);
        let want_h = ((self.x.h as f32 * 0.86) as i32).clamp(430.min(avail_h), avail_h);
        Rect::new(
            (self.x.w as i32 - want_w) / 2,
            (self.x.h as i32 - want_h) / 2,
            want_w,
            want_h,
        )
    }

    /// One geometry definition for painting and hit testing. Text-field rects are
    /// `Some` only in the mode that owns them.
    pub fn search_layout(&self) -> SearchLayout {
        let r = self.search_rect();
        let pad = 16;
        let inner_x = r.x + pad;
        let inner_w = (r.w - pad * 2).max(1);
        let tabs_y = r.y + 58;
        let tab_w = 104;
        let tab_h = 30;
        let simple_tab = Rect::new(inner_x, tabs_y, tab_w, tab_h);
        let advanced_tab = Rect::new(inner_x + tab_w + 8, tabs_y, tab_w, tab_h);
        let mut y = tabs_y + tab_h + 12;
        let mut options: Vec<(SearchFocus, Rect)> = Vec::new();
        let mut simple_query = None;
        let (mut name, mut content, mut types, mut min, mut max) = (None, None, None, None, None);
        match self.search.as_ref().map(|s| s.mode) {
            Some(SearchMode::Advanced) => {
                let half = (inner_w - 12) / 2;
                name = Some(Rect::new(inner_x, y, half, 36));
                content = Some(Rect::new(inner_x + half + 12, y, inner_w - half - 12, 36));
                y += 44;
                let types_w = inner_w * 45 / 100;
                let rest = inner_w - types_w - 16;
                let size_w = rest / 2;
                types = Some(Rect::new(inner_x, y, types_w, 36));
                min = Some(Rect::new(inner_x + types_w + 8, y, size_w, 36));
                max = Some(Rect::new(
                    inner_x + types_w + 8 + size_w + 8,
                    y,
                    inner_w - types_w - 16 - size_w - 8,
                    36,
                ));
                y += 44;
                let col_w = (inner_w - 12) / 2;
                let items = [
                    (SearchFocus::AdvCase, "Case sensitive"),
                    (SearchFocus::AdvWord, "Whole word"),
                    (SearchFocus::AdvPath, "Match full path"),
                    (SearchFocus::AdvDirs, "Include folders"),
                    (SearchFocus::AdvHidden, "Include hidden"),
                    (SearchFocus::AdvRecursive, "Subfolders"),
                    (SearchFocus::AdvSameFilesystem, "Stay on filesystem"),
                ];
                for (i, (focus, _)) in items.iter().enumerate() {
                    let col = i % 2;
                    let row = i / 2;
                    options.push((
                        *focus,
                        Rect::new(
                            inner_x + col as i32 * (col_w + 12),
                            y + row as i32 * 27,
                            col_w,
                            26,
                        ),
                    ));
                }
                y += 4 * 27 + 2;
            }
            _ => {
                simple_query = Some(Rect::new(inner_x, y, inner_w, 40));
                y += 48;
                let cw = inner_w / 3;
                options.push((
                    SearchFocus::SimpleRecursive,
                    Rect::new(inner_x, y, cw - 6, 28),
                ));
                options.push((
                    SearchFocus::SimpleContents,
                    Rect::new(inner_x + cw, y, cw - 6, 28),
                ));
                options.push((
                    SearchFocus::SimpleHidden,
                    Rect::new(inner_x + cw * 2, y, cw - 6, 28),
                ));
                y += 34;
            }
        }
        let footer_h = 46;
        let results_top = y + 2;
        let results_h = (r.bottom() - footer_h - results_top).max(44);
        let results = Rect::new(inner_x, results_top, inner_w, results_h);
        let row_h = 44;
        let visible = (results_h / row_h).max(1) as usize;
        let result_rows = (0..visible)
            .map(|i| {
                Rect::new(
                    results.x,
                    results.y + i as i32 * row_h,
                    results.w,
                    row_h - 2,
                )
            })
            .collect();
        let close = Rect::new(inner_x, r.bottom() - 38, 96, 30);
        let run = Rect::new(r.right() - pad - 120, r.bottom() - 38, 120, 30);
        let status = Rect::new(
            close.right() + 8,
            r.bottom() - 35,
            (run.x - close.right() - 16).max(1),
            24,
        );
        SearchLayout {
            dialog: r,
            simple_tab,
            advanced_tab,
            simple_query,
            name,
            content,
            types,
            min,
            max,
            options,
            results,
            result_rows,
            run,
            close,
            status,
        }
    }

    /// Short human-readable run state for the overlay footer.
    pub fn search_status(&self) -> String {
        let Some(st) = &self.search else {
            return String::new();
        };
        if let Some(error) = st
            .error
            .as_ref()
            .or_else(|| st.summary.as_ref().and_then(|s| s.error.as_ref()))
        {
            return format!("Search failed: {error}");
        }
        let progress = &st.progress;
        let visited = format!("{} visited", progress.visited);
        let extras = {
            let mut parts = Vec::new();
            if progress.binary > 0 {
                parts.push(format!("{} binary", progress.binary));
            }
            if progress.too_large > 0 {
                parts.push(format!("{} too large", progress.too_large));
            }
            if progress.unreadable > 0 {
                parts.push(format!("{} unreadable", progress.unreadable));
            }
            if progress.depth_limited > 0 {
                parts.push(format!("{} too deep", progress.depth_limited));
            }
            if parts.is_empty() {
                String::new()
            } else {
                format!(" · {}", parts.join(", "))
            }
        };
        if st.running {
            return format!(
                "Searching… {} result(s) · {visited}{extras} · {:.1} s{}",
                st.hits.len(),
                st.elapsed_ms / 1000.0,
                if st.dirty {
                    " · changed, Tab to Search to restart"
                } else {
                    ""
                }
            );
        }
        if st.dirty {
            return format!(
                "Form changed · press Enter to search · {} result(s) from the previous run",
                st.hits.len()
            );
        }
        if let Some(summary) = &st.summary {
            if summary.cancelled {
                return format!("Cancelled · {} result(s) · {visited}{extras}", summary.hits);
            }
            if summary.truncated {
                return format!(
                    "Stopped at {} · {} result(s) · {visited}{extras}",
                    summary.limit.unwrap_or("a limit"),
                    summary.hits
                );
            }
            return format!(
                "{} result(s) in {:.0} ms · {visited}{extras}",
                summary.hits, summary.elapsed_ms
            );
        }
        format!("Ready to search {} · {visited}", st.root.display())
    }

    /// Files-only selection for Open With, classified without an extra stat.
    fn open_with_selection(&self) -> Vec<PathBuf> {
        let Some(t) = self.active_tab() else {
            return Vec::new();
        };
        if t.is_virtual() || t.len() == 0 {
            return Vec::new();
        }
        let mut entries: Vec<u32> = t.selected.iter().copied().collect();
        if entries.is_empty() {
            entries.push(t.entry(t.sel.min(t.len() - 1)));
        }
        entries.retain(|&e| (e as usize) < t.table.ents.len());
        entries.retain(|&e| t.table.ents[e as usize].dtype != millscale_io::DT_DIR);
        entries.sort_unstable();
        entries.into_iter().map(|e| t.path_of_entry(e)).collect()
    }

    /// Open the searchable XDG application chooser (MS-202). Desktop entries,
    /// the MIME glob database, the current default and the custom catalogue are
    /// read on a background thread; the overlay shows loading until they arrive.
    fn open_open_with(&mut self) {
        let paths = self.open_with_selection();
        if paths.is_empty() {
            self.set_msg("Open with is available for files only", true);
            return;
        }
        self.begin_open_with_load(paths, false);
    }

    /// The custom-item manager does not need a file selection.
    fn open_open_with_manager(&mut self) {
        self.begin_open_with_load(Vec::new(), true);
    }

    fn begin_open_with_load(&mut self, paths: Vec<PathBuf>, manager: bool) {
        let (tx, rx) = mpsc::channel();
        self.open_with = Some(OpenWithState {
            paths: paths.clone(),
            mime: String::new(),
            apps: Vec::new(),
            rows: Vec::new(),
            custom: Vec::new(),
            custom_diagnostics: Vec::new(),
            custom_writable: true,
            query: String::new(),
            page: if manager {
                OpenWithPage::Manager(OpenWithManager {
                    sel: 0,
                    scroll: 0,
                    confirm_remove: false,
                    pending: false,
                    from_chooser: false,
                    error: None,
                })
            } else {
                OpenWithPage::Chooser
            },
            default_id: None,
            sel: 0,
            scroll: 0,
            loading: true,
            error: None,
            tx: tx.clone(),
            rx,
        });
        self.overlay = Overlay::OpenWith;
        if manager {
            self.edit = None;
        } else {
            self.edit = Some(Edit {
                target: EditTarget::OpenWithSearch,
                text: String::new(),
                cursor: 0,
                saved: String::new(),
                select_all: false,
            });
        }
        self.invalidate_all();
        let first = paths.first().cloned();
        let waker = self.x.waker();
        let spawned = std::thread::Builder::new()
            .name("ms-openwith-load".into())
            .spawn(move || {
                let dirs = crate::openwith::XdgDirs::from_env();
                let apps = crate::openwith::load_all_applications(&dirs);
                let custom = crate::openwith_custom::load_from(&dirs.config_home);
                let (mime, default_id) = if let Some(first) = first {
                    let globs = crate::openwith::load_globs(&dirs);
                    let mime = crate::openwith::mime_for_path(&first, &globs);
                    let default_id = crate::openwith::default_for_mime(&dirs, &mime);
                    (mime, default_id)
                } else {
                    (String::new(), None)
                };
                let _ = tx.send(OpenWithMsg::Loaded {
                    apps,
                    mime,
                    default_id,
                    custom: custom.items,
                    custom_diagnostics: custom.diagnostics,
                    custom_writable: custom.writable,
                    error: None,
                });
                waker.wake();
            });
        if let Err(e) = spawned {
            self.set_msg(&format!("cannot load applications: {e}"), true);
            self.overlay = Overlay::None;
            self.open_with = None;
            self.edit = None;
        }
    }

    /// Show the manager over the currently loaded chooser.
    fn open_with_manage(&mut self) {
        let Some(st) = &mut self.open_with else {
            return;
        };
        let from_chooser = matches!(st.page, OpenWithPage::Chooser);
        st.page = OpenWithPage::Manager(OpenWithManager {
            sel: 0,
            scroll: 0,
            confirm_remove: false,
            pending: false,
            from_chooser,
            error: None,
        });
        self.edit = None;
        self.invalidate_all();
    }

    fn open_with_rebuild_rows(st: &mut OpenWithState, filter: &str) {
        let query = filter.to_lowercase();
        let app_matches = |a: &crate::openwith::DesktopApp| {
            query.is_empty()
                || format!(
                    "{} {} {} {}",
                    a.name,
                    a.generic_name.as_deref().unwrap_or(""),
                    a.id,
                    a.exec
                )
                .to_lowercase()
                .contains(&query)
        };
        let mime = st.mime.clone();
        let mut pins: Vec<Option<u64>> = vec![None; st.apps.len()];
        for item in &st.custom {
            if !item.scope.applies_to(&mime) {
                continue;
            }
            if let crate::openwith_custom::Source::Application { desktop_id } = &item.source
                && let Some(idx) = st.apps.iter().position(|a| a.id == *desktop_id)
                && pins[idx].is_none()
                && app_matches(&st.apps[idx])
            {
                pins[idx] = Some(item.id);
            }
        }
        let default_idx = st
            .default_id
            .as_ref()
            .and_then(|id| st.apps.iter().position(|a| a.id == *id));
        let mut included = vec![false; st.apps.len()];
        let mut rows = Vec::new();
        if let Some(idx) = default_idx
            && (!st.apps[idx].no_display || pins[idx].is_some())
            && app_matches(&st.apps[idx])
        {
            rows.push(OpenWithRow::App {
                app: idx,
                pin: pins[idx],
            });
            included[idx] = true;
        }
        for item in &st.custom {
            if !item.scope.applies_to(&mime) {
                continue;
            }
            match &item.source {
                crate::openwith_custom::Source::Command { name, command } => {
                    if query.is_empty()
                        || name.to_lowercase().contains(&query)
                        || command.to_lowercase().contains(&query)
                    {
                        rows.push(OpenWithRow::Command { item: item.id });
                    }
                }
                crate::openwith_custom::Source::Application { desktop_id } => {
                    let Some(idx) = st.apps.iter().position(|a| a.id == *desktop_id) else {
                        continue;
                    };
                    if included[idx] || pins[idx] != Some(item.id) || !app_matches(&st.apps[idx]) {
                        continue;
                    }
                    rows.push(OpenWithRow::App {
                        app: idx,
                        pin: Some(item.id),
                    });
                    included[idx] = true;
                }
            }
        }
        let mut rest: Vec<usize> = (0..st.apps.len())
            .filter(|&i| !included[i] && !st.apps[i].no_display && app_matches(&st.apps[i]))
            .collect();
        rest.sort_by_key(|&i| {
            let a = &st.apps[i];
            (
                if a.supports(&mime) { 0u8 } else { 1u8 },
                a.name.to_lowercase(),
                a.id.clone(),
            )
        });
        for idx in rest {
            rows.push(OpenWithRow::App {
                app: idx,
                pin: None,
            });
        }
        st.rows = rows;
        if st.sel >= st.rows.len() {
            st.sel = st.rows.len().saturating_sub(1);
        }
        st.scroll = st.scroll.min(st.sel);
    }

    fn refresh_open_with(&mut self) {
        let edited = self
            .edit
            .as_ref()
            .filter(|e| e.target == EditTarget::OpenWithSearch)
            .map(|e| e.text.clone());
        let Some(st) = &mut self.open_with else {
            return;
        };
        let filter = edited.unwrap_or_else(|| st.query.clone());
        Self::open_with_rebuild_rows(st, &filter);
    }

    fn refresh_open_with_app_picker(&mut self) {
        let filter = self
            .edit
            .as_ref()
            .filter(|e| e.target == EditTarget::OpenWithSearch)
            .map(|e| e.text.clone())
            .unwrap_or_default()
            .to_lowercase();
        let Some(st) = &mut self.open_with else {
            return;
        };
        let OpenWithPage::AppPicker(picker) = &mut st.page else {
            return;
        };
        picker.matches = st
            .apps
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                filter.is_empty()
                    || format!(
                        "{} {} {} {}",
                        a.name,
                        a.generic_name.as_deref().unwrap_or(""),
                        a.id,
                        a.exec
                    )
                    .to_lowercase()
                    .contains(&filter)
            })
            .map(|(i, _)| i)
            .collect();
        picker.matches.sort_by_key(|&i| {
            let a = &st.apps[i];
            (a.name.to_lowercase(), a.id.clone())
        });
        if picker.sel >= picker.matches.len() {
            picker.sel = picker.matches.len().saturating_sub(1);
        }
        picker.scroll = picker.scroll.min(picker.sel);
    }

    /// Apply results from the Open With worker. Runs from `tick`; never blocks.
    fn poll_open_with(&mut self) {
        while let Some(msg) = self.open_with.as_ref().and_then(|s| s.rx.try_recv().ok()) {
            match msg {
                OpenWithMsg::Loaded {
                    apps,
                    mime,
                    default_id,
                    custom,
                    custom_diagnostics,
                    custom_writable,
                    error,
                } => {
                    if let Some(st) = &mut self.open_with {
                        st.apps = apps;
                        st.mime = mime;
                        st.default_id = default_id;
                        st.custom = custom;
                        st.custom_diagnostics = custom_diagnostics;
                        st.custom_writable = custom_writable;
                        st.error = error;
                        st.loading = false;
                    }
                    self.refresh_open_with();
                }
                OpenWithMsg::Launched { name, result } => match result {
                    Ok(pid) => {
                        self.overlay = Overlay::None;
                        self.open_with = None;
                        self.edit = None;
                        self.set_msg(&format!("Opened with {name} (pid {pid})"), false);
                    }
                    Err(e) => self.set_msg(&format!("cannot open with {name}: {e}"), true),
                },
                OpenWithMsg::DefaultSet { app_id, result } => match result {
                    Ok(()) => {
                        if let Some(st) = &mut self.open_with {
                            st.default_id = Some(app_id.clone());
                        }
                        self.refresh_open_with();
                        self.set_msg(&format!("Default application set to {app_id}"), false);
                    }
                    Err(e) => {
                        self.set_msg(&format!("cannot change default application: {e}"), true)
                    }
                },
            }
        }
        self.invalidate_all();
    }

    /// Apply catalogue mutation completions even if the overlay was closed.
    fn poll_open_with_custom(&mut self) {
        while let Ok(msg) = self.custom_open_with_rx.try_recv() {
            match msg {
                OpenWithCustomMsg::Done { action, result } => match result {
                    Ok((id, catalogue)) => {
                        let mut return_from_editor = false;
                        if let Some(st) = &mut self.open_with {
                            st.custom = catalogue.items;
                            st.custom_diagnostics = catalogue.diagnostics;
                            st.custom_writable = catalogue.writable;
                            match &mut st.page {
                                OpenWithPage::Editor(editor) if editor.pending => {
                                    editor.pending = false;
                                    return_from_editor = true;
                                }
                                OpenWithPage::Manager(manager) => {
                                    manager.pending = false;
                                    manager.confirm_remove = false;
                                    manager.error = None;
                                }
                                _ => {}
                            }
                        }
                        if return_from_editor {
                            self.open_with_finish_editor(action, id);
                        } else if let Some(st) = &mut self.open_with {
                            Self::open_with_rebuild_rows(st, "");
                            if let OpenWithPage::Manager(manager) = &mut st.page {
                                if manager.sel >= st.custom.len() {
                                    manager.sel = st.custom.len().saturating_sub(1);
                                }
                                manager.scroll = manager.scroll.min(manager.sel);
                            }
                        }
                        self.set_msg(
                            match action {
                                OpenWithCustomAction::Add => "Custom Open With item added",
                                OpenWithCustomAction::Update => "Custom Open With item updated",
                                OpenWithCustomAction::Remove => "Custom Open With item removed",
                            },
                            false,
                        );
                        self.invalidate_all();
                    }
                    Err(e) => {
                        if let Some(st) = &mut self.open_with {
                            match &mut st.page {
                                OpenWithPage::Editor(editor) => {
                                    editor.pending = false;
                                    editor.error = Some(e.clone());
                                }
                                OpenWithPage::Manager(manager) => {
                                    manager.pending = false;
                                    manager.confirm_remove = false;
                                    manager.error = Some(e.clone());
                                }
                                _ => {}
                            }
                        }
                        self.set_msg(&e, true);
                        self.invalidate_all();
                    }
                },
            }
        }
    }

    fn open_with_move(&mut self, delta: isize) {
        let Some(st) = &mut self.open_with else {
            return;
        };
        match &mut st.page {
            OpenWithPage::Chooser => {
                let n = st.rows.len();
                if n == 0 {
                    return;
                }
                st.sel = (st.sel as isize + delta).clamp(0, n as isize - 1) as usize;
                if st.sel < st.scroll {
                    st.scroll = st.sel;
                } else if st.sel >= st.scroll + OPEN_WITH_ROWS {
                    st.scroll = st.sel + 1 - OPEN_WITH_ROWS;
                }
            }
            OpenWithPage::Manager(manager) => {
                let n = st.custom.len();
                if n == 0 {
                    return;
                }
                manager.sel = (manager.sel as isize + delta).clamp(0, n as isize - 1) as usize;
                if manager.sel < manager.scroll {
                    manager.scroll = manager.sel;
                } else if manager.sel >= manager.scroll + OPEN_WITH_ROWS {
                    manager.scroll = manager.sel + 1 - OPEN_WITH_ROWS;
                }
            }
            OpenWithPage::AppPicker(picker) => {
                let n = picker.matches.len();
                if n == 0 {
                    return;
                }
                picker.sel = (picker.sel as isize + delta).clamp(0, n as isize - 1) as usize;
                if picker.sel < picker.scroll {
                    picker.scroll = picker.sel;
                } else if picker.sel >= picker.scroll + OPEN_WITH_ROWS {
                    picker.scroll = picker.sel + 1 - OPEN_WITH_ROWS;
                }
            }
            OpenWithPage::Editor(_) => {}
        }
        self.invalidate_all();
    }

    /// Launch the highlighted application or custom command on a detached
    /// worker. The chooser's captured selection is passed as one path per argv
    /// element and is never re-parsed.
    fn open_with_launch(&mut self) {
        let Some(st) = &self.open_with else { return };
        let Some(row) = st.rows.get(st.sel).cloned() else {
            self.set_msg("No application is available for this file type", false);
            return;
        };
        let paths = st.paths.clone();
        let mime = st.mime.clone();
        let tx = st.tx.clone();
        let waker = self.x.waker();
        match row {
            OpenWithRow::App { app, .. } => {
                let Some(application) = st.apps.get(app).cloned() else {
                    self.set_msg("The selected application is unavailable", true);
                    return;
                };
                let name = application.name.clone();
                let _ = std::thread::Builder::new()
                    .name("ms-openwith-launch".into())
                    .spawn(move || {
                        let result = crate::openwith::launch(&application, &paths, &mime)
                            .map_err(|e| e.to_string());
                        let _ = tx.send(OpenWithMsg::Launched { name, result });
                        waker.wake();
                    });
                self.set_msg("Launching application…", false);
            }
            OpenWithRow::Command { item } => {
                let Some(entry) = st.custom.iter().find(|i| i.id == item) else {
                    self.set_msg("The custom Open With item is unavailable", true);
                    return;
                };
                let crate::openwith_custom::Source::Command { name, command } = &entry.source
                else {
                    self.set_msg("The custom Open With item is unavailable", true);
                    return;
                };
                let name = name.clone();
                let command = command.clone();
                let cwd = self.active_tab().map(|t| t.cwd.clone()).or_else(|| {
                    paths
                        .first()
                        .and_then(|p| p.parent().map(Path::to_path_buf))
                });
                let Some(cwd) = cwd else {
                    self.set_msg("Cannot determine a working directory for the command", true);
                    return;
                };
                let _ = std::thread::Builder::new()
                    .name("ms-openwith-command".into())
                    .spawn(move || {
                        let result = crate::openwith_custom::launch_command(&command, &paths, &cwd)
                            .map_err(|e| e.to_string());
                        let _ = tx.send(OpenWithMsg::Launched { name, result });
                        waker.wake();
                    });
                self.set_msg("Launching command…", false);
            }
        }
    }

    /// Explicitly make the highlighted installed application the default for
    /// this MIME type; writes only the user's `mimeapps.list`, on a worker
    /// thread. Commands cannot become system defaults.
    fn open_with_make_default(&mut self) {
        let Some(st) = &self.open_with else { return };
        let Some(row) = st.rows.get(st.sel) else {
            return;
        };
        let OpenWithRow::App { app, .. } = row.clone() else {
            self.set_msg(
                "Custom commands cannot be a system default; choose an installed application",
                false,
            );
            return;
        };
        let Some(application) = st.apps.get(app) else {
            return;
        };
        let app_id = application.id.clone();
        let mime = st.mime.clone();
        let tx = st.tx.clone();
        let waker = self.x.waker();
        let _ = std::thread::Builder::new()
            .name("ms-openwith-default".into())
            .spawn(move || {
                let dirs = crate::openwith::XdgDirs::from_env();
                let result =
                    crate::openwith::set_default(&dirs, &mime, &app_id).map_err(|e| e.to_string());
                let _ = tx.send(OpenWithMsg::DefaultSet { app_id, result });
                waker.wake();
            });
    }

    fn open_with_editor(&self) -> Option<&OpenWithEditor> {
        let st = self.open_with.as_ref()?;
        match &st.page {
            OpenWithPage::Editor(editor) => Some(editor),
            _ => None,
        }
    }

    fn open_with_editor_mut(&mut self) -> Option<&mut OpenWithEditor> {
        let st = self.open_with.as_mut()?;
        match &mut st.page {
            OpenWithPage::Editor(editor) => Some(editor),
            _ => None,
        }
    }

    fn open_with_editor_add(&mut self) {
        let Some(st) = &self.open_with else {
            return;
        };
        if st.loading {
            return;
        }
        if !st.custom_writable {
            self.set_msg(
                &format!(
                    "Custom Open With items are read-only: {}",
                    st.custom_diagnostics.join("; ")
                ),
                true,
            );
            return;
        }
        let from_manager = matches!(st.page, OpenWithPage::Manager(_));
        let manager_from_chooser = match &st.page {
            OpenWithPage::Manager(manager) => manager.from_chooser,
            _ => false,
        };
        let allow_mime = if !from_manager && !st.mime.is_empty() {
            Some(st.mime.clone())
        } else {
            None
        };
        let scope = allow_mime
            .as_ref()
            .map(|m| crate::openwith_custom::Scope::Mime(m.clone()))
            .unwrap_or(crate::openwith_custom::Scope::Any);
        let Some(st) = &mut self.open_with else {
            return;
        };
        st.page = OpenWithPage::Editor(Box::new(OpenWithEditor {
            id: None,
            source_kind: OpenWithEditorSource::Application,
            app_id: None,
            name: String::new(),
            command: String::new(),
            scope,
            allow_mime,
            from_manager,
            manager_from_chooser,
            dirty: false,
            confirm_leave: false,
            focus_field: None,
            error: None,
            pending: false,
        }));
        self.edit = None;
        self.invalidate_all();
    }

    fn open_with_editor_edit(&mut self, id: u64) {
        let Some(st) = &self.open_with else {
            return;
        };
        let Some(item) = st.custom.iter().find(|i| i.id == id).cloned() else {
            self.set_msg("The custom Open With item no longer exists", true);
            return;
        };
        if !st.custom_writable {
            self.set_msg(
                &format!(
                    "Custom Open With items are read-only: {}",
                    st.custom_diagnostics.join("; ")
                ),
                true,
            );
            return;
        }
        let manager_from_chooser = match &st.page {
            OpenWithPage::Manager(manager) => manager.from_chooser,
            _ => false,
        };
        let (source_kind, app_id, name, command) = match item.source {
            crate::openwith_custom::Source::Application { desktop_id } => (
                OpenWithEditorSource::Application,
                Some(desktop_id),
                String::new(),
                String::new(),
            ),
            crate::openwith_custom::Source::Command { name, command } => {
                (OpenWithEditorSource::Command, None, name, command)
            }
        };
        let Some(st) = &mut self.open_with else {
            return;
        };
        st.page = OpenWithPage::Editor(Box::new(OpenWithEditor {
            id: Some(id),
            source_kind,
            app_id,
            name,
            command,
            scope: item.scope,
            allow_mime: None,
            from_manager: true,
            manager_from_chooser,
            dirty: false,
            confirm_leave: false,
            focus_field: None,
            error: None,
            pending: false,
        }));
        self.edit = None;
        self.invalidate_all();
        if matches!(source_kind, OpenWithEditorSource::Command) {
            self.open_with_start_field(EditTarget::OpenWithName);
        }
    }

    fn open_with_commit_editor_field(&mut self) {
        if self.edit.as_ref().is_some_and(|e| {
            matches!(
                e.target,
                EditTarget::OpenWithName | EditTarget::OpenWithCommand
            )
        }) {
            self.commit_edit();
        }
    }

    fn open_with_start_field(&mut self, target: EditTarget) {
        self.open_with_commit_editor_field();
        let Some(editor) = self.open_with_editor_mut() else {
            return;
        };
        let text = match target {
            EditTarget::OpenWithName => editor.name.clone(),
            EditTarget::OpenWithCommand => editor.command.clone(),
            _ => return,
        };
        editor.focus_field = Some(target);
        self.dead_compose = None;
        self.multi_compose = None;
        self.edit = Some(Edit {
            target,
            cursor: text.chars().count(),
            saved: text.clone(),
            text,
            select_all: false,
        });
        self.invalidate_all();
    }

    fn open_with_editor_set_source(&mut self, kind: OpenWithEditorSource) {
        self.open_with_commit_editor_field();
        let app_name = {
            let Some(st) = &self.open_with else { return };
            let Some(editor) = self.open_with_editor() else {
                return;
            };
            if matches!(kind, OpenWithEditorSource::Command)
                && editor.name.is_empty()
                && let Some(id) = &editor.app_id
            {
                st.apps.iter().find(|a| a.id == *id).map(|a| a.name.clone())
            } else {
                None
            }
        };
        let Some(editor) = self.open_with_editor_mut() else {
            return;
        };
        if editor.source_kind != kind {
            editor.source_kind = kind;
            editor.dirty = true;
            editor.error = None;
            editor.focus_field = None;
            if let Some(name) = app_name {
                editor.name = name;
            }
        }
        self.edit = None;
        if matches!(kind, OpenWithEditorSource::Command) {
            self.open_with_start_field(EditTarget::OpenWithName);
        }
        self.invalidate_all();
    }

    fn open_with_editor_set_scope(&mut self, scope: crate::openwith_custom::Scope) {
        self.open_with_commit_editor_field();
        let Some(editor) = self.open_with_editor_mut() else {
            return;
        };
        if editor.id.is_some() || editor.scope == scope {
            return;
        }
        editor.scope = scope;
        editor.dirty = true;
        editor.error = None;
        self.invalidate_all();
    }

    fn open_with_editor_toggle_scope(&mut self) {
        let next = self.open_with_editor().and_then(|editor| {
            editor.allow_mime.as_ref().map(|mime| {
                if editor.scope == crate::openwith_custom::Scope::Any {
                    crate::openwith_custom::Scope::Mime(mime.clone())
                } else {
                    crate::openwith_custom::Scope::Any
                }
            })
        });
        if let Some(scope) = next {
            self.open_with_editor_set_scope(scope);
        }
    }

    fn open_with_open_app_picker(&mut self) {
        self.open_with_commit_editor_field();
        let Some(st) = &mut self.open_with else {
            return;
        };
        let OpenWithPage::Editor(editor) = &mut st.page else {
            return;
        };
        let picker = OpenWithAppPicker {
            editor: editor.clone(),
            matches: Vec::new(),
            sel: 0,
            scroll: 0,
        };
        if let Some(st) = &mut self.open_with {
            st.page = OpenWithPage::AppPicker(Box::new(picker));
        }
        self.open_with_start_search("");
        self.refresh_open_with_app_picker();
        self.invalidate_all();
    }

    fn open_with_start_search(&mut self, text: &str) {
        self.dead_compose = None;
        self.multi_compose = None;
        self.edit = Some(Edit {
            target: EditTarget::OpenWithSearch,
            text: text.to_string(),
            cursor: text.chars().count(),
            saved: text.to_string(),
            select_all: false,
        });
    }

    fn open_with_restore_chooser(&mut self, select: Option<u64>) {
        let mut query = String::new();
        if let Some(st) = &mut self.open_with {
            st.page = OpenWithPage::Chooser;
            query = st.query.clone();
            Self::open_with_rebuild_rows(st, &query);
            if let Some(id) = select
                && let Some(pos) = st.rows.iter().position(|row| match row {
                    OpenWithRow::Command { item } => *item == id,
                    OpenWithRow::App { pin, .. } => *pin == Some(id),
                })
            {
                st.sel = pos;
                st.scroll = pos.saturating_sub(OPEN_WITH_ROWS - 1);
            }
        }
        self.open_with_start_search(&query);
        self.invalidate_all();
    }

    fn open_with_app_picker_back(&mut self) {
        let Some(st) = &mut self.open_with else {
            return;
        };
        let OpenWithPage::AppPicker(picker) = &mut st.page else {
            return;
        };
        let editor = picker.editor.clone();
        st.page = OpenWithPage::Editor(editor);
        self.edit = None;
        self.invalidate_all();
    }

    fn open_with_choose_app(&mut self) {
        let choice = {
            let Some(st) = &self.open_with else { return };
            let OpenWithPage::AppPicker(picker) = &st.page else {
                return;
            };
            picker.matches.get(picker.sel).copied()
        };
        let Some(app_idx) = choice else {
            return;
        };
        let app = {
            let Some(st) = &self.open_with else { return };
            st.apps.get(app_idx).cloned()
        };
        let Some(app) = app else { return };
        let Some(st) = &mut self.open_with else {
            return;
        };
        let OpenWithPage::AppPicker(picker) = &mut st.page else {
            return;
        };
        let mut editor = picker.editor.clone();
        editor.app_id = Some(app.id);
        editor.source_kind = OpenWithEditorSource::Application;
        editor.dirty = true;
        editor.error = None;
        editor.focus_field = None;
        st.page = OpenWithPage::Editor(editor);
        self.edit = None;
        self.invalidate_all();
    }

    fn open_with_editor_cancel(&mut self) {
        if self.open_with_editor().is_some_and(|e| e.pending) {
            return;
        }
        self.open_with_commit_editor_field();
        let Some(editor) = self.open_with_editor_mut() else {
            return;
        };
        if editor.dirty {
            editor.confirm_leave = true;
            self.edit = None;
            self.invalidate_all();
            return;
        }
        self.open_with_editor_discard();
    }

    fn open_with_editor_resume_field(&mut self) {
        let field = self.open_with_editor().and_then(|e| e.focus_field);
        if let Some(editor) = self.open_with_editor_mut() {
            editor.confirm_leave = false;
        }
        if let Some(field) = field {
            self.open_with_start_field(field);
        } else {
            self.invalidate_all();
        }
    }

    fn open_with_editor_discard(&mut self) {
        self.edit = None;
        let Some(st) = &mut self.open_with else {
            return;
        };
        let OpenWithPage::Editor(editor) = &mut st.page else {
            return;
        };
        let id = editor.id;
        let from_manager = editor.from_manager;
        let manager_from_chooser = editor.manager_from_chooser;
        if from_manager {
            let sel = id
                .and_then(|id| st.custom.iter().position(|i| i.id == id))
                .unwrap_or(0)
                .min(st.custom.len().saturating_sub(1));
            st.page = OpenWithPage::Manager(OpenWithManager {
                sel,
                scroll: sel.saturating_sub(OPEN_WITH_ROWS - 1),
                confirm_remove: false,
                pending: false,
                from_chooser: manager_from_chooser,
                error: None,
            });
        } else {
            self.open_with_restore_chooser(None);
            return;
        }
        self.invalidate_all();
    }

    fn open_with_editor_save(&mut self) {
        self.open_with_commit_editor_field();
        let Some(st) = &self.open_with else { return };
        let Some(editor) = self.open_with_editor() else {
            return;
        };
        if editor.pending {
            return;
        }
        let id = editor.id;
        let scope = editor.scope.clone();
        let source = match editor.source_kind {
            OpenWithEditorSource::Application => {
                let Some(app_id) = editor.app_id.clone() else {
                    if let Some(editor) = self.open_with_editor_mut() {
                        editor.error = Some("Choose an installed application first".into());
                    }
                    self.invalidate_all();
                    return;
                };
                if !st.apps.iter().any(|a| a.id == app_id) {
                    if let Some(editor) = self.open_with_editor_mut() {
                        editor.error = Some("The chosen application is no longer available".into());
                    }
                    self.invalidate_all();
                    return;
                }
                crate::openwith_custom::Source::Application { desktop_id: app_id }
            }
            OpenWithEditorSource::Command => crate::openwith_custom::Source::Command {
                name: editor.name.clone(),
                command: editor.command.clone(),
            },
        };
        if let Err(e) = crate::openwith_custom::validate_draft(&source, &scope) {
            let focus_name = e.contains("name");
            if let Some(editor) = self.open_with_editor_mut() {
                editor.error = Some(e);
            }
            if matches!(
                self.open_with_editor().map(|e| e.source_kind),
                Some(OpenWithEditorSource::Command)
            ) {
                self.open_with_start_field(if focus_name {
                    EditTarget::OpenWithName
                } else {
                    EditTarget::OpenWithCommand
                });
            }
            self.invalidate_all();
            return;
        }
        let mutation = if let Some(id) = id {
            crate::openwith_custom::Mutation::Update {
                id,
                source: source.clone(),
            }
        } else {
            crate::openwith_custom::Mutation::Add(crate::openwith_custom::NewItem { source, scope })
        };
        let action = match id {
            Some(_) => OpenWithCustomAction::Update,
            None => OpenWithCustomAction::Add,
        };
        if let Some(editor) = self.open_with_editor_mut() {
            editor.pending = true;
            editor.error = None;
        }
        self.set_msg("Saving custom Open With item…", false);
        let tx = self.custom_open_with_tx.clone();
        let waker = self.x.waker();
        let _ = std::thread::Builder::new()
            .name("ms-openwith-save".into())
            .spawn(move || {
                let dirs = crate::openwith::XdgDirs::from_env();
                let path = crate::openwith_custom::path_in(&dirs.config_home);
                let result = crate::openwith_custom::mutate(&path, mutation);
                let _ = tx.send(OpenWithCustomMsg::Done { action, result });
                waker.wake();
            });
        self.invalidate_all();
    }

    fn open_with_finish_editor(&mut self, _action: OpenWithCustomAction, id: u64) {
        let Some(st) = &mut self.open_with else {
            return;
        };
        let (from_manager, manager_from_chooser) = {
            let OpenWithPage::Editor(editor) = &st.page else {
                return;
            };
            (editor.from_manager, editor.manager_from_chooser)
        };
        if from_manager {
            let sel = st
                .custom
                .iter()
                .position(|i| i.id == id)
                .unwrap_or(0)
                .min(st.custom.len().saturating_sub(1));
            st.page = OpenWithPage::Manager(OpenWithManager {
                sel,
                scroll: sel.saturating_sub(OPEN_WITH_ROWS - 1),
                confirm_remove: false,
                pending: false,
                from_chooser: manager_from_chooser,
                error: None,
            });
            self.edit = None;
        } else {
            self.open_with_restore_chooser(Some(id));
            return;
        }
        self.invalidate_all();
    }

    fn open_with_manager_add(&mut self) {
        self.open_with_editor_add();
    }

    fn open_with_manager_edit(&mut self) {
        let id = {
            let Some(st) = &self.open_with else { return };
            let OpenWithPage::Manager(manager) = &st.page else {
                return;
            };
            st.custom.get(manager.sel).map(|i| i.id)
        };
        if let Some(id) = id {
            self.open_with_editor_edit(id);
        }
    }

    fn open_with_manager_remove_request(&mut self) {
        let Some(st) = &mut self.open_with else {
            return;
        };
        let OpenWithPage::Manager(manager) = &mut st.page else {
            return;
        };
        if manager.pending || st.custom.is_empty() {
            return;
        }
        if !st.custom_writable {
            manager.error = Some(format!(
                "Custom Open With items are read-only: {}",
                st.custom_diagnostics.join("; ")
            ));
            return;
        }
        manager.confirm_remove = true;
        self.invalidate_all();
    }

    fn open_with_manager_confirm_remove(&mut self) {
        let id = {
            let Some(st) = &self.open_with else { return };
            let OpenWithPage::Manager(manager) = &st.page else {
                return;
            };
            if !manager.confirm_remove {
                return;
            }
            st.custom.get(manager.sel).map(|i| i.id)
        };
        let Some(id) = id else { return };
        if let Some(st) = &mut self.open_with
            && let OpenWithPage::Manager(manager) = &mut st.page
        {
            manager.pending = true;
            manager.error = None;
        }
        self.set_msg("Removing custom Open With item…", false);
        let tx = self.custom_open_with_tx.clone();
        let waker = self.x.waker();
        let _ = std::thread::Builder::new()
            .name("ms-openwith-remove".into())
            .spawn(move || {
                let dirs = crate::openwith::XdgDirs::from_env();
                let path = crate::openwith_custom::path_in(&dirs.config_home);
                let result = crate::openwith_custom::mutate(
                    &path,
                    crate::openwith_custom::Mutation::Remove { id },
                );
                let _ = tx.send(OpenWithCustomMsg::Done {
                    action: OpenWithCustomAction::Remove,
                    result,
                });
                waker.wake();
            });
        self.invalidate_all();
    }

    fn open_with_manager_back(&mut self) {
        let from_chooser = {
            let Some(st) = &self.open_with else { return };
            let OpenWithPage::Manager(manager) = &st.page else {
                return;
            };
            if manager.pending {
                return;
            }
            manager.from_chooser
        };
        if from_chooser {
            self.open_with_restore_chooser(None);
        } else {
            self.overlay = Overlay::None;
            self.open_with = None;
            self.edit = None;
            self.invalidate_all();
        }
    }

    fn open_with_search_enter(&mut self) {
        let page = self.open_with.as_ref().map(|s| match &s.page {
            OpenWithPage::Chooser => 0,
            OpenWithPage::AppPicker(_) => 1,
            _ => 2,
        });
        match page {
            Some(0) => self.open_with_launch(),
            Some(1) => self.open_with_choose_app(),
            _ => {}
        }
    }

    fn close_open_with(&mut self) {
        self.open_with = None;
        self.edit = None;
        self.overlay = Overlay::None;
        self.invalidate_all();
    }

    fn open_with_search_escape(&mut self) {
        if self
            .open_with
            .as_ref()
            .is_some_and(|s| matches!(s.page, OpenWithPage::AppPicker(_)))
        {
            self.open_with_app_picker_back();
        } else {
            self.close_open_with();
        }
    }

    fn open_with_click(&mut self, x: i32, y: i32) {
        let Some(st) = &self.open_with else { return };
        let r = self.open_with_rect();
        let outside = self.point_in_close(x, y) || !r.contains(x, y);
        if outside {
            match &st.page {
                OpenWithPage::Editor(editor) if editor.pending => {}
                OpenWithPage::Manager(manager) if manager.pending => {}
                OpenWithPage::Editor(_) => self.open_with_editor_cancel(),
                OpenWithPage::AppPicker(_) => self.open_with_app_picker_back(),
                OpenWithPage::Manager(_) => self.close_open_with(),
                OpenWithPage::Chooser => self.close_open_with(),
            }
            return;
        }
        match st.page.clone() {
            OpenWithPage::Chooser => {
                let buttons = self.open_with_footer_buttons(r, 2);
                if buttons[0].contains(x, y) {
                    self.open_with_editor_add();
                    return;
                }
                if buttons[1].contains(x, y) {
                    self.open_with_manage();
                    return;
                }
                let buttons = self.open_with_search_rect(r);
                if buttons.contains(x, y) {
                    let query = self
                        .open_with
                        .as_ref()
                        .map(|s| s.query.clone())
                        .unwrap_or_default();
                    self.open_with_start_search(&query);
                    self.refresh_open_with();
                    return;
                }
                for (i, rr) in self.open_with_rows(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        let scroll = self.open_with.as_ref().map(|s| s.scroll).unwrap_or(0);
                        if let Some(st) = &mut self.open_with {
                            st.sel = scroll + i;
                        }
                        self.edit = None;
                        self.open_with_launch();
                        return;
                    }
                }
            }
            OpenWithPage::Manager(manager) => {
                let buttons = if manager.confirm_remove {
                    self.open_with_footer_buttons(r, 2)
                } else {
                    self.open_with_footer_buttons(r, 4)
                };
                if manager.confirm_remove {
                    if buttons[0].contains(x, y) {
                        self.open_with_manager_confirm_remove();
                    } else if buttons[1].contains(x, y) {
                        if let Some(st) = &mut self.open_with
                            && let OpenWithPage::Manager(manager) = &mut st.page
                        {
                            manager.confirm_remove = false;
                        }
                        self.invalidate_all();
                    }
                    return;
                }
                if manager.pending {
                    return;
                }
                if buttons[0].contains(x, y) {
                    self.open_with_manager_add();
                    return;
                }
                if buttons[1].contains(x, y) {
                    self.open_with_manager_edit();
                    return;
                }
                if buttons[2].contains(x, y) {
                    self.open_with_manager_remove_request();
                    return;
                }
                if buttons[3].contains(x, y) {
                    self.open_with_manager_back();
                    return;
                }
                for (i, rr) in self.open_with_rows(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        let scroll = self.open_with.as_ref().map(|s| s.scroll).unwrap_or(0);
                        if let Some(st) = &mut self.open_with
                            && let OpenWithPage::Manager(manager) = &mut st.page
                        {
                            manager.sel = scroll + i;
                        }
                        self.invalidate_all();
                        return;
                    }
                }
            }
            OpenWithPage::Editor(editor) => {
                if editor.confirm_leave {
                    let buttons = self.open_with_footer_buttons(r, 2);
                    if buttons[0].contains(x, y) {
                        self.open_with_editor_discard();
                    } else if buttons[1].contains(x, y) {
                        self.open_with_editor_resume_field();
                    }
                    return;
                }
                if editor.pending {
                    return;
                }
                let save = self.open_with_footer_buttons(r, 2);
                if save[0].contains(x, y) {
                    self.open_with_editor_save();
                    return;
                }
                if save[1].contains(x, y) {
                    self.open_with_editor_cancel();
                    return;
                }
                let source = self.open_with_source_buttons(r);
                if source[0].contains(x, y) {
                    self.open_with_editor_set_source(OpenWithEditorSource::Application);
                    return;
                }
                if source[1].contains(x, y) {
                    self.open_with_editor_set_source(OpenWithEditorSource::Command);
                    return;
                }
                if editor.id.is_none() {
                    let scope = self.open_with_scope_buttons(r);
                    let any = crate::openwith_custom::Scope::Any;
                    let mime = editor
                        .allow_mime
                        .as_ref()
                        .map(|m| crate::openwith_custom::Scope::Mime(m.clone()));
                    if scope[0].contains(x, y) {
                        self.open_with_editor_set_scope(any);
                        return;
                    }
                    if let Some(mime) = mime
                        && scope[1].contains(x, y)
                    {
                        self.open_with_editor_set_scope(mime);
                        return;
                    }
                }
                if matches!(editor.source_kind, OpenWithEditorSource::Application) {
                    if self.open_with_choose_app_button(r).contains(x, y) {
                        self.open_with_open_app_picker();
                    }
                    return;
                }
                if self.open_with_name_field(r).contains(x, y) {
                    self.open_with_start_field(EditTarget::OpenWithName);
                } else if self.open_with_command_field(r).contains(x, y) {
                    self.open_with_start_field(EditTarget::OpenWithCommand);
                }
            }
            OpenWithPage::AppPicker(_) => {
                let buttons = self.open_with_footer_buttons(r, 1);
                if buttons[0].contains(x, y) {
                    self.open_with_app_picker_back();
                    return;
                }
                if self.open_with_search_rect(r).contains(x, y) {
                    let query = self
                        .edit
                        .as_ref()
                        .filter(|e| e.target == EditTarget::OpenWithSearch)
                        .map(|e| e.text.clone())
                        .unwrap_or_default();
                    self.open_with_start_search(&query);
                    self.refresh_open_with_app_picker();
                    return;
                }
                for (i, rr) in self.open_with_rows(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        let scroll = self.open_with.as_ref().map(|s| s.scroll).unwrap_or(0);
                        if let Some(st) = &mut self.open_with
                            && let OpenWithPage::AppPicker(picker) = &mut st.page
                        {
                            picker.sel = scroll + i;
                        }
                        self.open_with_choose_app();
                        return;
                    }
                }
            }
        }
    }

    fn open_with_key(&mut self, sym: u32, shift: bool, ctrl: bool) {
        let Some(st) = &self.open_with else { return };
        let page_kind = match &st.page {
            OpenWithPage::Chooser => 0,
            OpenWithPage::Manager(m) => {
                if m.confirm_remove {
                    10
                } else if m.pending {
                    13
                } else {
                    1
                }
            }
            OpenWithPage::Editor(e) => {
                if e.confirm_leave {
                    11
                } else if e.pending {
                    12
                } else {
                    2
                }
            }
            OpenWithPage::AppPicker(_) => 3,
        };
        match page_kind {
            0 => match sym {
                KEY_ESCAPE => self.close_open_with(),
                KEY_UP => self.open_with_move(-1),
                KEY_DOWN => self.open_with_move(1),
                KEY_RETURN => self.open_with_launch(),
                _ if ctrl && !shift && sym == 0x6e => self.open_with_editor_add(),
                _ if ctrl && !shift && sym == 0x6d => self.open_with_manage(),
                _ => {}
            },
            10 => match sym {
                KEY_RETURN => self.open_with_manager_confirm_remove(),
                KEY_ESCAPE => {
                    if let Some(st) = &mut self.open_with
                        && let OpenWithPage::Manager(manager) = &mut st.page
                    {
                        manager.confirm_remove = false;
                    }
                    self.invalidate_all();
                }
                _ => {}
            },
            1 => match sym {
                KEY_ESCAPE => self.open_with_manager_back(),
                KEY_UP => self.open_with_move(-1),
                KEY_DOWN => self.open_with_move(1),
                KEY_RETURN => self.open_with_manager_edit(),
                KEY_DELETE => self.open_with_manager_remove_request(),
                _ if ctrl && !shift && sym == 0x6e => self.open_with_manager_add(),
                _ => {}
            },
            11 => match sym {
                KEY_RETURN => self.open_with_editor_discard(),
                KEY_ESCAPE => self.open_with_editor_resume_field(),
                _ => {}
            },
            2 => match sym {
                KEY_ESCAPE => self.open_with_editor_cancel(),
                KEY_RETURN => self.open_with_editor_save(),
                _ if ctrl && !shift && sym == 0x31 => {
                    self.open_with_editor_set_source(OpenWithEditorSource::Application)
                }
                _ if ctrl && !shift && sym == 0x32 => {
                    self.open_with_editor_set_source(OpenWithEditorSource::Command)
                }
                _ if ctrl && !shift && sym == 0x6f => self.open_with_open_app_picker(),
                _ if ctrl && !shift && sym == 0x74 => self.open_with_editor_toggle_scope(),
                _ if ctrl && !shift && sym == 0x73 => self.open_with_editor_save(),
                _ => {}
            },
            3 => match sym {
                KEY_ESCAPE => self.open_with_app_picker_back(),
                KEY_UP => self.open_with_move(-1),
                KEY_DOWN => self.open_with_move(1),
                KEY_RETURN => self.open_with_choose_app(),
                _ => {}
            },
            _ => {}
        }
    }

    pub fn open_with_rect(&self) -> Rect {
        self.dialog_rect(0.64, 0.74)
    }

    pub fn open_with_rows(&self, r: Rect) -> Vec<Rect> {
        let top = r.y + 128;
        let row_h = 44;
        let max_rows = (((r.bottom() - 48 - top) / row_h).max(1) as usize).min(OPEN_WITH_ROWS);
        (0..max_rows)
            .map(|i| Rect::new(r.x + 12, top + i as i32 * row_h, r.w - 24, row_h - 2))
            .collect()
    }

    pub fn open_with_search_rect(&self, r: Rect) -> Rect {
        Rect::new(r.x + 16, r.y + 70, r.w - 32, 40)
    }

    pub fn open_with_footer_buttons(&self, r: Rect, count: usize) -> Vec<Rect> {
        if count == 0 {
            return Vec::new();
        }
        let gap = 8;
        let avail = (r.w - 24).max(1);
        let width = ((avail - gap * (count as i32 - 1)) / count as i32).clamp(60, 150);
        (0..count)
            .map(|i| {
                Rect::new(
                    r.x + 12 + i as i32 * (width + gap),
                    r.bottom() - 42,
                    width,
                    28,
                )
            })
            .collect()
    }

    pub fn open_with_source_buttons(&self, r: Rect) -> Vec<Rect> {
        vec![
            Rect::new(r.x + 16, r.y + 78, 168, 32),
            Rect::new(r.x + 192, r.y + 78, 168, 32),
        ]
    }

    pub fn open_with_choose_app_button(&self, r: Rect) -> Rect {
        Rect::new(r.x + 16, r.y + 190, 230, 30)
    }

    pub fn open_with_name_field(&self, r: Rect) -> Rect {
        Rect::new(r.x + 16, r.y + 144, r.w - 32, 38)
    }

    pub fn open_with_command_field(&self, r: Rect) -> Rect {
        Rect::new(r.x + 16, r.y + 210, r.w - 32, 38)
    }

    pub fn open_with_scope_buttons(&self, r: Rect) -> Vec<Rect> {
        vec![
            Rect::new(r.x + 16, r.y + 286, 160, 30),
            Rect::new(r.x + 184, r.y + 286, 220, 30),
        ]
    }

    /// Resolve the editor without a shell. A configured value must be an
    /// absolute executable; otherwise `$VISUAL`, then `$EDITOR`, then the
    /// desktop default is used.
    fn choose_editor(
        configured: Option<&Path>,
        visual: Option<&std::ffi::OsStr>,
        editor: Option<&std::ffi::OsStr>,
    ) -> Result<Option<PathBuf>, String> {
        if let Some(path) = configured {
            if !path.is_absolute() {
                return Err("The configured editor must be an absolute path".into());
            }
            return crate::terminal::find_executable(&path.to_string_lossy())
                .map(Some)
                .ok_or_else(|| {
                    format!(
                        "The configured editor is not executable: {}",
                        path.display()
                    )
                });
        }
        for candidate in [visual, editor] {
            let Some(value) = candidate else { continue };
            if let Some(path) = crate::terminal::find_executable(&value.to_string_lossy()) {
                return Ok(Some(path));
            }
        }
        Ok(None)
    }

    fn open_editor(&mut self) {
        let Some(tab) = self.active_tab() else { return };
        if tab.len() == 0 {
            self.set_msg("Nothing is selected", false);
            return;
        }
        let item = tab.sel.min(tab.len() - 1);
        if tab.is_dir(item) {
            self.set_msg("Edit is available for files only", false);
            return;
        }
        let path = tab.path(item);
        let visual = std::env::var_os("VISUAL");
        let editor = std::env::var_os("EDITOR");
        let chosen = Self::choose_editor(
            self.cfg.editor.as_deref(),
            visual.as_deref(),
            editor.as_deref(),
        );
        let program = match chosen {
            Ok(Some(program)) => program,
            Ok(None) => {
                self.open_external();
                return;
            }
            Err(reason) => {
                self.set_msg(&reason, true);
                return;
            }
        };
        let mut cmd = std::process::Command::new(&program);
        cmd.arg(&path);
        cmd.stdin(std::process::Stdio::null());
        cmd.stdout(std::process::Stdio::null());
        cmd.stderr(std::process::Stdio::null());
        match cmd.spawn() {
            Ok(_) => {
                let name = program
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| program.display().to_string());
                self.set_msg(&format!("Opened {} in {name}", tab.name(item)), false);
            }
            Err(e) => self.set_msg(&format!("cannot start {}: {e}", program.display()), true),
        }
    }

    fn open_external(&mut self) {
        let Some(tab) = self.active_tab() else { return };
        if tab.len() == 0 {
            return;
        }
        let item = tab.sel.min(tab.len() - 1);
        if tab.is_dir(item) {
            self.set_msg("Open externally is available for files only", false);
            return;
        }
        let path = if tab.is_virtual() {
            match tab.preview_path(item) {
                Some(path) => path,
                None => {
                    self.set_msg("This virtual location has no openable path", true);
                    return;
                }
            }
        } else {
            tab.path(item)
        };
        match std::process::Command::new("xdg-open")
            .arg(&path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            Ok(_) => self.set_msg(&format!("Opened {} externally", tab.name(item)), false),
            Err(e) => self.set_msg(&format!("cannot open externally: {e}"), true),
        }
    }

    fn set_preset(&mut self, preset: LayoutPreset) {
        self.preset = preset;
        let n = preset.panes();
        // Preserve the current visual order. `panes` is a storage vector and a
        // workspace swap can reorder it; layout positions must follow
        // `visible_panes()`, not storage order.
        let mut ids = self.visible_panes();
        if ids.len() < n {
            for p in &self.panes {
                if ids.len() >= n {
                    break;
                }
                if !ids.contains(&p.id) {
                    ids.push(p.id);
                }
            }
        }
        while ids.len() < n {
            let id = self.alloc_pane_id();
            let cwd = self.local_start_dir();
            let mut tab = self.new_tab(id, cwd);
            let tab_gen = self.work.gens.bump(tab.key);
            tab.generation = tab_gen;
            tab.scanning = true;
            let key = tab.key;
            let path = tab.cwd.clone();
            self.panes.push(Pane::new(id, tab));
            ids.push(id);
            self.scan_now(key, tab_gen, path);
        }
        ids.truncate(n);
        self.layout = LayoutNode::from_preset(preset, &ids);
        if !ids.contains(&self.active) {
            self.active = ids[0];
        }
        if !ids.contains(&self.target) || self.target == self.active {
            self.target = *ids.iter().find(|&&id| id != self.active).unwrap_or(&ids[0]);
        }
        self.cfg.layout = preset;
        self.save_config();
        self.invalidate_all();
    }

    // ------------------------------------------------------------ selection

    pub fn ensure_visible(&mut self, id: PaneId) {
        let Some(idx) = self.pane_idx(id) else { return };
        let lr = self.list_rect(id);
        if lr.h <= 0 {
            return;
        }
        let tab = &self.panes[idx].tab();
        if tab.len() == 0 {
            return;
        }
        let (cols, _, row_h) = self.cell_metrics(tab, lr);
        let view_h = self.content_view_h(tab, lr) as i64;
        let item = tab.sel.min(tab.len() - 1);
        let (row, _) = (item / cols.max(1), item % cols.max(1));
        let top = (row as i32 * row_h) as i64;
        let bottom = top + row_h as i64;
        let cur = tab.scroll;
        let mut target = cur;
        if top < cur {
            target = top;
        } else if bottom > cur + view_h {
            target = bottom - view_h;
        }
        if target != cur {
            let d = target - cur;
            self.scroll_by(id, d);
        }
    }

    pub fn scroll_by(&mut self, id: PaneId, d: i64) {
        let Some(idx) = self.pane_idx(id) else { return };
        let lr = self.list_rect(id);
        let tab = &self.panes[idx].tab();
        let (cols, _, row_h) = self.cell_metrics(tab, lr);
        let rows = tab.len().div_ceil(cols.max(1));
        let content = rows as i64 * row_h as i64;
        let header = if tab.mode == Mode::Detailed {
            theme::COLHDR_H
        } else {
            0
        };
        let view_h = (lr.h - header).max(1);
        let maxs = (content - view_h as i64).max(0);
        let old = tab.scroll;
        let new = (old + d).clamp(0, maxs);
        if new == old {
            return;
        }
        let delta = (new - old) as i32;
        self.panes[idx].tab_mut().scroll = new;
        // Abandon obsolete thumbnail work when the viewport moves far enough.
        if delta.abs() >= row_h * 2 {
            let key = self.panes[idx].tab().key;
            let tab_gen = self.work.gens.bump(key);
            let tab = self.panes[idx].tab_mut();
            tab.generation = tab_gen;
            for s in &mut tab.thumbs {
                if *s == ThumbState::Queued {
                    *s = ThumbState::None;
                }
            }
        }
        // Shift only the scrolling body. The column header must never move;
        // shifting the whole list rect was what made wheel scrolling appear to
        // jump and painted header labels over directory rows. The scrollbar is
        // repainted explicitly because it must not be copied with the content.
        let body_y = lr.y + header;
        let body_h = (lr.h - header).max(0);
        let shift = delta.abs().min(body_h);
        if shift < body_h && body_h > 0 {
            if delta > 0 {
                self.x.copy_area(
                    body_y + delta,
                    body_y,
                    lr.x,
                    lr.w as u32,
                    (body_h - delta) as u32,
                );
                self.dirty
                    .push(Rect::new(lr.x, body_y + body_h - delta, lr.w, delta));
            } else {
                self.x.copy_area(
                    body_y,
                    body_y - delta,
                    lr.x,
                    lr.w as u32,
                    (body_h + delta) as u32,
                );
                self.dirty.push(Rect::new(lr.x, body_y, lr.w, -delta));
            }
        } else {
            self.dirty.push(lr);
        }
        // The scrollbar overlays the body and would otherwise be shifted too.
        self.dirty.push(Rect::new(
            lr.right() - theme::SCROLLBAR_W - 4,
            body_y,
            theme::SCROLLBAR_W + 4,
            body_h,
        ));
    }

    pub fn move_cursor(&mut self, id: PaneId, delta: i32, extend: bool) {
        let Some(idx) = self.pane_idx(id) else { return };
        let tab = &self.panes[idx].tab();
        if tab.len() == 0 {
            return;
        }
        let old = tab.sel.min(tab.len() - 1);
        let new = (old as i32 + delta).clamp(0, tab.len() as i32 - 1) as usize;
        if new == old {
            return;
        }
        self.set_cursor(id, new, extend);
    }

    pub fn set_cursor(&mut self, id: PaneId, item: usize, extend: bool) {
        let Some(idx) = self.pane_idx(id) else { return };
        let tab = &self.panes[idx].tab();
        if tab.len() == 0 {
            return;
        }
        let item = item.min(tab.len() - 1);
        if item == tab.sel {
            return;
        }
        let anchor = tab.anchor.unwrap_or(tab.entry(tab.sel));
        let old = tab.sel;
        let tab = self.panes[idx].tab_mut();
        tab.sel = item;
        tab.last_sel = Instant::now();
        if extend {
            // Range between the anchor and the new cursor, in display order.
            let a = tab.view.iter().position(|&e| e == anchor).unwrap_or(old);
            let (lo, hi) = (a.min(item), a.max(item));
            tab.selected = tab.view[lo..=hi].iter().copied().collect();
        } else {
            let e = tab.entry(item);
            tab.selected.clear();
            tab.selected.insert(e);
            tab.anchor = Some(e);
        }
        tab.invalidate_selected_bytes();
        self.ensure_visible(id);
        self.dirty_rows(id, old);
        self.dirty_rows(id, item);
    }

    fn dirty_rows(&mut self, id: PaneId, item: usize) {
        let lr = self.list_rect(id);
        let Some(idx) = self.pane_idx(id) else { return };
        let tab = &self.panes[idx].tab();
        if lr.h <= 0 || tab.len() == 0 {
            return;
        }
        let (cols, _, row_h) = self.cell_metrics(tab, lr);
        let cols = cols.max(1);
        let header = if tab.mode == Mode::Detailed {
            theme::COLHDR_H
        } else {
            0
        };
        let body_y = lr.y + header;
        let view_h = (lr.h - header).max(1);
        let row = item / cols;
        let y = body_y + row as i32 * row_h - tab.scroll as i32;
        if y + row_h <= body_y || y >= body_y + view_h {
            return;
        }
        let y0 = y.max(body_y);
        let y1 = (y + row_h).min(body_y + view_h);
        self.dirty.push(Rect::new(lr.x, y0, lr.w, y1 - y0));
    }

    pub fn invalidate_all(&mut self) {
        self.dirty_all = true;
        self.dirty.clear();
    }

    // ------------------------------------------------------------ geometry

    pub fn rtl_layout(&self) -> bool {
        matches!(
            crate::i18n::normalize(&self.cfg.language),
            "ar" | "he" | "fa" | "ur"
        )
    }

    pub fn chrome(&self) -> Chrome {
        let w = self.x.w as i32;
        let h = self.x.h as i32;
        let fkey_h = if self.cfg.fkey_strip {
            theme::FKEY_H
        } else {
            0
        };
        let status_h = theme::STATUS_H;
        let sidebar_w = match self.cfg.sidebar {
            SidebarMode::Expanded => theme::SIDEBAR_W,
            SidebarMode::Rail => theme::SIDEBAR_RAIL_W,
            SidebarMode::Hidden => 0,
        };
        let bottom = h - fkey_h - status_h;
        let rtl = self.rtl_layout();
        let sidebar_x = if rtl { w - sidebar_w } else { 0 };
        let workspace_x = if rtl { 0 } else { sidebar_w };
        Chrome {
            toolbar: Rect::new(0, 0, w, theme::TOOLBAR_H),
            sidebar: Rect::new(
                sidebar_x,
                theme::TOOLBAR_H,
                sidebar_w,
                (bottom - theme::TOOLBAR_H).max(0),
            ),
            workspace: Rect::new(
                workspace_x,
                theme::TOOLBAR_H,
                (w - sidebar_w).max(0),
                (bottom - theme::TOOLBAR_H).max(0),
            ),
            status: Rect::new(0, h - fkey_h - status_h, w, status_h),
            fkeys: Rect::new(0, h - fkey_h, w, fkey_h),
        }
    }

    pub fn pane_rects(&self) -> PaneRects {
        let c = self.chrome();
        let mut panes = Vec::new();
        let mut divs = Vec::new();
        let mut path = Vec::new();
        let area = c.workspace.inset(theme::GAP / 2);
        if area.w > 0 && area.h > 0 {
            self.layout.arrange(area, &mut panes, &mut divs, &mut path);
            if self.rtl_layout() {
                for (_, r) in &mut panes {
                    r.x = area.x + area.w - (r.x - area.x) - r.w;
                }
                for (r, _) in &mut divs {
                    r.x = area.x + area.w - (r.x - area.x) - r.w;
                }
            }
        }
        (panes, divs)
    }

    pub fn pane_rect(&self, id: PaneId) -> Option<Rect> {
        self.pane_rects()
            .0
            .into_iter()
            .find(|(p, _)| *p == id)
            .map(|(_, r)| r)
    }

    /// Function-key buttons shared by painting and hit-testing.
    /// Resolve a function-key slot through the active profile rather than the
    /// registry's default binding. In the Linux Desktop profile F5 is Refresh,
    /// so the strip must show and run Refresh, not the default Copy.
    pub fn fkey_command(&self, num: u8) -> Option<Cmd> {
        // Slots are the canonical F1–F10 positions; the command occupying a
        // slot comes from the active profile, so F5 can be Copy or Refresh.
        commands::by_fkey(num)?;
        self.keymap.resolve(Chord::new(keymap::Key::F(num)))
    }

    pub fn shortcut_text(&self, cmd: Cmd) -> String {
        self.keymap
            .effective(cmd)
            .iter()
            .map(Chord::display)
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn fkey_rects(&self) -> Vec<(Rect, u8)> {
        let c = self.chrome();
        let r = c.fkeys;
        if !self.cfg.fkey_strip || r.h <= 0 {
            return Vec::new();
        }
        // All ten profile slots stay reachable at every width; compacting
        // changes the label, never the count.
        let n = 10;
        let gap = if r.w >= 900 { 4 } else { 2 };
        let bw = ((r.w - 16 - gap * (n - 1)) / n).max(24);
        (0..n)
            .map(|i| {
                (
                    Rect::new(r.x + 8 + i * (bw + gap), r.y + 6, bw, r.h - 12),
                    i as u8 + 1,
                )
            })
            .collect()
    }

    pub fn tab_strip_rect(&self, pr: Rect) -> Rect {
        Rect::new(pr.x, pr.y, pr.w, theme::TAB_H)
    }
    pub fn crumb_rect(&self, pr: Rect) -> Rect {
        Rect::new(pr.x, pr.y + theme::TAB_H, pr.w, theme::CRUMB_H)
    }
    pub fn footer_h(&self) -> i32 {
        theme::FOOTER_H
    }

    /// Per-pane list/grid selector inside the pane breadcrumb bar.
    /// Textual pane role and its hit rectangle. With three or four panes a
    /// non-destination pane exposes a restrained "SET TARGET" control; with two
    /// panes the other pane is implicit and no extra control is shown.
    pub fn pane_role(&self, id: PaneId, pr: Rect) -> Option<(&'static str, Rect)> {
        // 176 px cannot fit a legible role chip next to the tabs; drop the
        // textual role rather than letting it paint over the left pane.
        if pr.w < 176 {
            return None;
        }
        let active = id == self.active;
        let is_target = id == self.target && !active;
        let multi = self.visible_panes().len() > 2;
        let mut role = if active {
            "ACTIVE"
        } else if is_target {
            "TARGET →"
        } else if multi {
            "SET TARGET"
        } else {
            return None;
        };
        let width = if pr.w < 260 { 80 } else { 104 };
        if role == "SET TARGET" && pr.w < 220 {
            role = "TARGET";
        }
        let strip = self.tab_strip_rect(pr);
        Some((
            role,
            Rect::new(
                pr.right() - width - 10,
                strip.y + (strip.h - 20) / 2,
                width,
                20,
            ),
        ))
    }

    pub fn pane_view_buttons(&self, id: PaneId, crumb: Rect) -> (Rect, Rect) {
        let (refresh, _) = self.crumb_buttons(id, crumb);
        let size = 26;
        let y = crumb.y + (crumb.h - size) / 2;
        let grid = Rect::new(refresh.x - 8 - size, y, size, size);
        let list = Rect::new(grid.x - 4 - size, y, size, size);
        (list, grid)
    }

    /// Track of the per-pane thumbnail-size slider in the pane footer.
    pub fn thumb_slider_rect(&self, id: PaneId) -> Rect {
        let f = self.pane_footer_rect(id);
        let w = (f.w - 64).clamp(44, 108);
        Rect::new(f.right() - 12 - w, f.y + (f.h - 16) / 2, w, 16)
    }

    /// Vertical scrollbar track and thumb for a pane's content rectangle.
    pub fn scrollbar_parts(&self, id: PaneId, lr: Rect) -> Option<(Rect, Rect)> {
        let tab = self.pane(id)?.tab();
        let content_rows = self.total_rows(tab, lr);
        let (_, _, row_h) = self.cell_metrics(tab, lr);
        let content = content_rows as i64 * row_h as i64;
        let header = if tab.mode == Mode::Detailed {
            theme::COLHDR_H
        } else {
            0
        };
        let view_h = self.content_view_h(tab, lr);
        if content <= view_h as i64 {
            return None;
        }
        let track = Rect::new(
            lr.right() - theme::SCROLLBAR_W - 2,
            lr.y + header + 2,
            theme::SCROLLBAR_W,
            (view_h - 4).max(8),
        );
        let thumb_h =
            ((track.h as i64 * track.h as i64) / content).clamp(28, track.h as i64) as i32;
        let maxs = self.max_scroll(tab, lr).max(1);
        let pos = ((track.h - thumb_h) as i64 * tab.scroll / maxs) as i32;
        let thumb = Rect::new(track.x + 2, track.y + pos, track.w - 4, thumb_h);
        Some((track, thumb))
    }
    /// Content area: below tabs and breadcrumbs, above the pane footer.
    pub fn list_rect(&self, id: PaneId) -> Rect {
        let Some(pr) = self.pane_rect(id) else {
            return Rect::ZERO;
        };
        let top = theme::TAB_H + theme::CRUMB_H;
        let f = self.footer_h();
        let mut w = pr.w - 2;
        let preview =
            self.active == id && self.pane(id).is_some_and(|pane| pane.tab().preview_pane);
        if preview && w > 520 {
            w = (w * 66) / 100;
        }
        let mut x = pr.x + 1;
        if let Some(tab) = self.pane(id).map(|pane| pane.tab())
            && tab.mode == Mode::Column
            && w > 600
        {
            let n = tab.ancestors.len().max(1) as i32;
            let left = w / (n + 1);
            x += left + 1;
            w -= left + 1;
        }
        Rect::new(x, pr.y + top, w, pr.h - top - f - 1)
    }

    /// Persistent preview panel to the right of the active pane's list when
    /// the tab has it enabled. Zero-sized when disabled or too narrow.
    pub fn preview_pane_rect(&self, id: PaneId) -> Rect {
        let Some(tab) = self.pane(id).map(|p| p.tab()) else {
            return Rect::ZERO;
        };
        if !tab.preview_pane || self.active != id {
            return Rect::ZERO;
        }
        let Some(pr) = self.pane_rect(id) else {
            return Rect::ZERO;
        };
        let lr = self.list_rect(id);
        let x = lr.right() + 1;
        let w = pr.right() - 1 - x;
        if w < 160 {
            return Rect::ZERO;
        }
        Rect::new(x, lr.y, w, lr.h)
    }

    pub fn pane_footer_rect(&self, id: PaneId) -> Rect {
        let Some(pr) = self.pane_rect(id) else {
            return Rect::ZERO;
        };
        Rect::new(pr.x, pr.bottom() - self.footer_h(), pr.w, self.footer_h())
    }

    /// Visible content height below the detailed-list column header. Keeping
    /// this separate from `lr.h` prevents scroll limits from hiding the last
    /// row behind the header and keeps `ensure_visible` aligned with painting.
    pub fn content_view_h(&self, tab: &Tab, lr: Rect) -> i32 {
        let header = if tab.mode == Mode::Detailed {
            theme::COLHDR_H
        } else {
            0
        };
        (lr.h - header).max(1)
    }

    /// Columns, cell width and row height for the pane's current mode.
    pub fn cell_metrics(&self, tab: &Tab, lr: Rect) -> (usize, i32, i32) {
        match tab.mode {
            Mode::Detailed | Mode::Column | Mode::Tree => (1, lr.w.max(1), self.metrics.row_h),
            Mode::Thumbs => {
                let (base_w, base_h) = tab.thumb_cell();
                let cols = (lr.w / base_w).max(1) as usize;
                let cell_w = lr.w / cols as i32;
                (cols, cell_w, base_h)
            }
        }
    }

    /// Width of the name column in detailed mode. Fixed right-side columns keep
    /// their positions; dragging the name boundary adjusts this value.
    pub fn detail_name_w(&self, tab: &Tab, lr: Rect) -> i32 {
        let max = (lr.w - 320).max(160);
        tab.name_w.unwrap_or(max).clamp(160, max)
    }

    /// Column rectangles for the detailed listing: Name, Size, Type, Modified.
    /// Widths are user-adjustable per tab and shared by painting and hit-testing.
    pub fn detail_columns(&self, tab: &Tab, lr: Rect) -> [Rect; 4] {
        let (name_w, size_w, type_w, date_w) = fit_detail_columns(
            lr.w,
            self.detail_name_w(tab, lr),
            tab.col_w[0].unwrap_or(96),
            tab.col_w[1].unwrap_or(132),
            tab.col_w[2].unwrap_or(156),
        );
        let x0 = lr.x;
        let x1 = x0 + name_w;
        let x2 = x1 + size_w;
        let x3 = x2 + type_w;
        [
            Rect::new(x0, lr.y, name_w, lr.h),
            Rect::new(x1, lr.y, size_w, lr.h),
            Rect::new(x2, lr.y, type_w, lr.h),
            Rect::new(x3, lr.y, date_w, lr.h),
        ]
    }

    pub fn total_rows(&self, tab: &Tab, lr: Rect) -> usize {
        let (cols, _, _) = self.cell_metrics(tab, lr);
        (tab.len() + cols.max(1) - 1) / cols.max(1)
    }

    pub fn max_scroll(&self, tab: &Tab, lr: Rect) -> i64 {
        let (cols, _, row_h) = self.cell_metrics(tab, lr);
        if tab.mode == Mode::Thumbs && tab.group_by != crate::model::GroupBy::None {
            let (_, height) = self.grid_group_total(tab, cols, row_h);
            let view_h = self.content_view_h(tab, lr) as i64;
            return (height as i64 - view_h).max(0);
        }
        let rows = self.total_rows(tab, lr) as i64;
        let view_h = self.content_view_h(tab, lr) as i64;
        (rows * row_h as i64 - view_h).max(0)
    }

    /// Total rows and pixel height of a grouped gallery.
    pub fn grid_group_total(&self, tab: &Tab, cols: usize, cell_h: i32) -> (usize, i32) {
        let cols = cols.max(1);
        let mut rows = 0usize;
        let mut height = 0i32;
        for (_, _, len) in &tab.groups {
            let r = len.div_ceil(cols);
            rows += r + 1;
            height += 24 + (r as i32) * cell_h;
        }
        (rows, height)
    }

    /// Visible grouped-gallery cells and header positions for `lr`/`scroll`.
    pub fn grid_group_placements(
        &self,
        tab: &Tab,
        cols: usize,
        cell_h: i32,
        scroll: i64,
        lr: Rect,
    ) -> (Vec<GridPlacement>, Vec<GridHeader>) {
        let cols = cols.max(1);
        let mut cells = Vec::new();
        let mut headers = Vec::new();
        let mut y = lr.y - scroll as i32;
        for (label, start, len) in &tab.groups {
            headers.push((y, label.clone()));
            y += 24;
            let rows = len.div_ceil(cols);
            for r in 0..rows {
                let cy = y + (r as i32) * cell_h;
                if cy + cell_h <= lr.y || cy >= lr.bottom() {
                    continue;
                }
                for c in 0..cols {
                    let off = r * cols + c;
                    if off >= *len {
                        break;
                    }
                    cells.push((start + off, lr.x + (c as i32) * (lr.w / cols as i32), cy));
                }
            }
            y += (rows as i32) * cell_h;
        }
        (cells, headers)
    }

    /// Item under a grouped-gallery point, ignoring group header bands.
    pub fn grid_group_item_at(
        &self,
        tab: &Tab,
        scroll: i64,
        lr: Rect,
        point: (i32, i32),
    ) -> Option<usize> {
        let (cols, _, cell_h) = self.cell_metrics(tab, lr);
        let cols = cols.max(1);
        let (x, y) = point;
        let cell_w = (lr.w / cols as i32).max(1);
        let mut top = lr.y - scroll as i32;
        for (_, start, len) in &tab.groups {
            let header_bottom = top + 24;
            if y < header_bottom {
                return None;
            }
            let rows = len.div_ceil(cols);
            let bottom = header_bottom + (rows as i32) * cell_h;
            if y < bottom {
                let r = ((y - header_bottom) / cell_h.max(1)) as usize;
                let c = ((x - lr.x) / cell_w).clamp(0, cols as i32 - 1) as usize;
                let off = r * cols + c;
                if off < *len {
                    return Some(start + off);
                }
                return None;
            }
            top = bottom;
        }
        None
    }

    // ------------------------------------------------------------ events

    pub fn handle_event(&mut self, ev: PlatformEvent) {
        match ev {
            PlatformEvent::X11(ev) => self.handle_x11_event(ev),
            PlatformEvent::Wayland(ev) => self.handle_wayland_event(ev),
        }
    }

    /// Translate the native Wayland backend's events into the same application
    /// handlers the X11 path uses.
    fn handle_wayland_event(&mut self, ev: crate::wayland::Event) {
        use crate::wayland::Event as W;
        match ev {
            W::Configure { width, height } => {
                // The backend has already translated the surface configure and
                // the compositor scale into App logical coordinates. Never
                // re-derive it from the raw configure size: that ignored
                // `--ui-scale` and cropped `put_image` at fractional scales.
                if let Some((w, h)) = self.x.app_logical_size() {
                    self.x.w = w.max(1);
                    self.x.h = h.max(1);
                } else {
                    self.x.w = width.max(1);
                    self.x.h = height.max(1);
                }
                let pw = ((self.x.w as f32) * self.ui_scale).round() as i32;
                let ph = ((self.x.h as f32) * self.ui_scale).round() as i32;
                self.window_normal = Some(Rect::new(0, 0, pw.max(1), ph.max(1)));
                self.window_state = self.x.window_state();
                self.window_dirty = true;
                self.invalidate_all();
            }
            W::Close => self.running = false,
            W::Redraw => self.invalidate_all(),
            W::Key {
                keysym,
                mods,
                repeat,
            } => self.key(keysym, mods.shift, mods.ctrl, mods.alt, mods.logo, repeat),
            W::PointerPress {
                x,
                y,
                button,
                ctrl,
                shift,
                time,
            } => {
                if let Some(action) = self.settings_ui.mouse_capture {
                    self.capture_mouse_button(action, button);
                    return;
                }
                if self.overlay == Overlay::None
                    && self.edit.is_none()
                    && let Some(action) = mouse_navigation(
                        button,
                        self.cfg.mouse_back_button,
                        self.cfg.mouse_forward_button,
                    )
                {
                    match action {
                        MouseNav::Back => self.run_command(Cmd::Back),
                        MouseNav::Forward => self.run_command(Cmd::Forward),
                    }
                    return;
                }
                match button {
                    1 => self.click_at(x, y, ctrl, shift, Some(time)),
                    2 => self.middle_click(x, y),
                    3 => self.context_click(x, y),
                    _ => {}
                }
            }
            W::PointerRelease { x, y, shift, time } => self.end_drag(x, y, shift, time),
            W::Motion { x, y } => self.motion(x, y),
            W::Axis {
                x,
                y,
                vertical,
                ctrl,
            } => self.wheel(x, y, vertical, ctrl),
            W::DropUris { x, y, uris } => {
                let paths: Vec<PathBuf> = uris
                    .lines()
                    .filter(|l| !l.is_empty() && !l.starts_with('#'))
                    .filter_map(crate::x11::uri_to_path)
                    .collect();
                if paths.is_empty() {
                    self.set_msg("The drag source sent no usable file paths", true);
                    return;
                }
                let dest = self
                    .pane_drop_dir_at(x, y)
                    .or_else(|| self.active_tab().map(|t| t.cwd.clone()));
                let Some(dest) = dest else { return };
                let count = paths.len();
                self.request_confirm(
                    crate::ops::Plan::copy(paths, dest.clone()),
                    "Drop files here",
                    &format!("Copy {count} dropped item(s) into {}.", dest.display()),
                    "Copy",
                );
            }
            W::DragMove(paths) => {
                // The destination negotiated Move and already holds its copy.
                // Disposing of the originals is a real file operation, so it
                // goes through the same cancellable, trash-backed, worker-run
                // plan path as every other deletion — never an inline remove on
                // the UI thread, which could block on an unbounded tree and made
                // the loss unrecoverable.
                if paths.is_empty() {
                    return;
                }
                let (plan, title, detail, label) =
                    dnd_move_disposal(self.cfg.dnd_move_source, paths);
                self.request_confirm(plan, title, &detail, label);
            }
            W::DragFinished => {
                // A rejected/cancelled Wayland drag never delivers the button
                // release to us, so clear the grab state here as well.
                self.wayland_drag = false;
                self.drag = None;
                self.invalidate_all();
            }
            W::ClipboardUris(text) => {
                self.foreign_paste_pending = false;
                let paths: Vec<PathBuf> = text
                    .lines()
                    .filter(|l| !l.is_empty() && !l.starts_with('#'))
                    .filter_map(crate::x11::uri_to_path)
                    .collect();
                if paths.is_empty() {
                    self.set_msg("The system clipboard has no file URI list", true);
                    return;
                }
                self.clipboard_files = Some(ClipboardFiles {
                    paths: paths.clone(),
                    cut: false,
                });
                let Some(dest) = self.active_tab().map(|t| t.cwd.clone()) else {
                    return;
                };
                self.request_confirm(
                    crate::ops::Plan::copy(paths, dest.clone()),
                    "Paste here",
                    &format!("Copy the system clipboard files into {}.", dest.display()),
                    "Paste",
                );
            }
            W::ClipboardText(text) => {
                self.foreign_paste_pending = false;
                if self.text_paste_pending {
                    self.text_paste_pending = false;
                    if text.is_empty() {
                        self.set_msg("The system clipboard has no text to paste", true);
                    } else {
                        self.paste_into_edit(&text);
                    }
                } else if text.is_empty() {
                    self.set_msg("The system clipboard has no file list", true);
                } else {
                    self.clipboard = Some(text);
                    self.clipboard_files = None;
                }
            }
            W::ClipboardLost => {
                self.clipboard = None;
                self.clipboard_files = None;
                self.invalidate_all();
            }
            W::ScaleChanged(scale) => {
                if self.cfg.ui_scale.is_none() {
                    self.ui_scale = (scale as f32).clamp(1.0, 2.5);
                    self.x.set_scale(self.ui_scale);
                    // Keep the current surface size; resetting to the startup
                    // `--w/--h` arguments would fight the compositor resize.
                    if let Some((w, h)) = self.x.app_logical_size() {
                        self.x.w = w.max(1);
                        self.x.h = h.max(1);
                    }
                    self.brand = BrandMark::load((28.0 * self.ui_scale).round() as u32);
                    self.content.bump_generation();
                    self.invalidate_all();
                }
            }
        }
    }

    fn handle_x11_event(&mut self, ev: x11rb::protocol::Event) {
        use x11rb::protocol::Event;
        use x11rb::protocol::xproto::*;
        match ev {
            Event::Expose(_) => self.invalidate_all(),
            Event::ConfigureNotify(c) => {
                let lw = ((c.width as f32) / self.ui_scale).round().max(1.0) as u16;
                let lh = ((c.height as f32) / self.ui_scale).round().max(1.0) as u16;
                if lw != self.x.w || lh != self.x.h {
                    self.x.w = lw;
                    self.x.h = lh;
                    self.invalidate_all();
                }
                // Observe the window manager's result. Only a normal-state
                // configure may update the normal geometry; maximised and
                // fullscreen sizes are not the geometry to restore later.
                let observed = self
                    .x
                    .window_geometry()
                    .map(|(x, y, w, h)| Rect::new(x, y, w as i32, h as i32));
                let state = self.x.window_state();
                if state != self.window_state {
                    self.window_state = state;
                    self.window_dirty = true;
                }
                if state == crate::window::WindowState::Normal
                    && let Some(r) = observed
                    && self.window_normal != Some(r)
                {
                    self.window_normal = Some(r);
                    self.window_dirty = true;
                }
            }
            Event::ClientMessage(c) => {
                if c.type_ == self.x.atoms.wm_protocols
                    && c.data.as_data32()[0] == self.x.atoms.wm_delete
                {
                    self.running = false;
                } else {
                    self.handle_xdnd_message(&c);
                }
            }
            Event::SelectionNotify(ev) => {
                if ev.selection == self.x.xdnd.selection && self.xdnd_selection_notify(&ev) {
                    return;
                }
                if self.text_paste_pending {
                    self.text_paste_pending = false;
                    let text = if ev.property == x11rb::NONE {
                        String::new()
                    } else {
                        self.x.read_paste_property().unwrap_or_default()
                    };
                    if text.is_empty() {
                        self.set_msg("The system clipboard has no text to paste", true);
                    } else {
                        self.paste_into_edit(&text);
                    }
                    return;
                }
                if !self.foreign_paste_pending {
                    return;
                }
                self.foreign_paste_pending = false;
                if ev.property == x11rb::NONE {
                    self.set_msg("The system clipboard has no file list", true);
                    return;
                }
                let text = self.x.read_paste_property().unwrap_or_default();
                let paths: Vec<PathBuf> = text
                    .lines()
                    .filter(|l| !l.is_empty() && !l.starts_with('#'))
                    .filter_map(crate::x11::uri_to_path)
                    .collect();
                if paths.is_empty() {
                    self.set_msg("The system clipboard has no file URI list", true);
                    return;
                }
                self.clipboard_files = Some(ClipboardFiles {
                    paths: paths.clone(),
                    cut: false,
                });
                let Some(dest) = self.active_tab().map(|t| t.cwd.clone()) else {
                    return;
                };
                self.request_confirm(
                    crate::ops::Plan::copy(paths, dest.clone()),
                    "Paste here",
                    &format!("Copy the system clipboard files into {}.", dest.display()),
                    "Paste",
                );
            }
            Event::SelectionRequest(ev) => {
                if ev.selection == self.x.xdnd.selection {
                    // Only our current drop target's client may read the URI
                    // list; unrelated desktop clipboard monitors are refused.
                    // GTK (Firefox) requests from a child or another toplevel
                    // owned by the target client; Chromium requests from the
                    // target itself. Accept either.
                    let target = self.xdnd_out.as_ref().and_then(|s| {
                        self.x
                            .xdnd_requestor_is_allowed(ev.requestor, s.target)
                            .then(|| s.paths.clone())
                    });
                    match target {
                        Some(paths) => {
                            // Chromium fetches the URI list during XdndPosition,
                            // before the button is released. Serve it but keep
                            // the drag alive for XdndDrop and XdndFinished.
                            let uris: Vec<String> = paths
                                .iter()
                                .filter(|p| p.is_absolute())
                                .map(|p| crate::x11::path_to_uri(p))
                                .collect();
                            self.x.respond_xdnd_selection(&ev, &uris);
                        }
                        None => self.x.refuse_selection(&ev),
                    }
                    self.invalidate_all();
                    return;
                }
                let text = self.clipboard.clone();
                let files = self.clipboard_files.as_ref();
                self.x.respond_selection(
                    &ev,
                    text.as_deref(),
                    files.map(|f| f.paths.as_slice()),
                    files.map(|f| f.cut).unwrap_or(false),
                );
            }
            Event::SelectionClear(_) => {
                // Clipboard ownership moved to another application. Drop the
                // stale cut indicator and payload rather than pretending the
                // files are still on our clipboard.
                self.clipboard = None;
                self.clipboard_files = None;
                self.invalidate_all();
            }
            Event::KeyPress(k) => {
                let st = k.state;
                let shift = st.contains(KeyButMask::SHIFT);
                let ctrl = st.contains(KeyButMask::CONTROL);
                let alt = st.contains(KeyButMask::MOD1);
                let sup = st.contains(KeyButMask::MOD4);
                let repeat = !self.pressed_keys.insert(k.detail);
                self.update_drag_modifiers();
                if let Some(sym) = self.x.keysym(k.detail, shift) {
                    self.key(sym, shift, ctrl, alt, sup, repeat);
                }
            }
            Event::KeyRelease(k) => {
                self.pressed_keys.remove(&k.detail);
                self.update_drag_modifiers();
            }
            Event::FocusOut(_) => {
                // A release can be lost when focus moves to another window.
                // Clear the held-key set so a later press is not mistaken for
                // auto-repeat and silently ignored.
                self.pressed_keys.clear();
                self.update_drag_modifiers();
            }
            Event::ButtonPress(b) => {
                if let Some(action) = self.settings_ui.mouse_capture {
                    self.capture_mouse_button(action, b.detail);
                    return;
                }
                let (x, y) = self.logical_point(b.event_x as i32, b.event_y as i32);
                let ctrl = b.state.contains(KeyButMask::CONTROL);
                let shift = b.state.contains(KeyButMask::SHIFT);
                self.drag_shift = shift;
                self.drag_ctrl = ctrl;
                // Side-button history navigation. Unlike wheel buttons 4/5, the
                // defaults 8/9 do not overlap scrolling. A deliberate remap to
                // 4/5 takes precedence over wheel handling below.
                if self.overlay == Overlay::None
                    && self.edit.is_none()
                    && let Some(action) = mouse_navigation(
                        b.detail,
                        self.cfg.mouse_back_button,
                        self.cfg.mouse_forward_button,
                    )
                {
                    match action {
                        MouseNav::Back => self.run_command(Cmd::Back),
                        MouseNav::Forward => self.run_command(Cmd::Forward),
                    }
                    return;
                }
                match b.detail {
                    4 => self.wheel(x, y, -1, ctrl),
                    5 => self.wheel(x, y, 1, ctrl),
                    1 => self.click_at(x, y, ctrl, shift, Some(b.time)),
                    2 => self.middle_click(x, y),
                    3 => self.context_click(x, y),
                    _ => {}
                }
            }
            Event::ButtonRelease(b) => {
                let (lx, ly) = self.logical_point(b.event_x as i32, b.event_y as i32);
                self.end_drag(lx, ly, b.state.contains(KeyButMask::SHIFT), b.time);
            }
            Event::MotionNotify(m) => {
                let (x, y) = self.logical_point(m.event_x as i32, m.event_y as i32);
                self.drag_shift = m.state.contains(KeyButMask::SHIFT);
                self.drag_ctrl = m.state.contains(KeyButMask::CONTROL);
                self.motion(x, y);
            }
            _ => {}
        }
    }

    fn hover_uses_tooltip(h: Hover) -> bool {
        matches!(
            h,
            Hover::Tool(_)
                | Hover::Fkey(_)
                | Hover::PaneView(_, _)
                | Hover::ThumbSlider(_)
                | Hover::Refresh(_)
                | Hover::SortLabel(_)
                | Hover::SortDir(_)
                | Hover::Diagnostics
                | Hover::Sidebar(_)
                | Hover::Scrollbar(_)
                | Hover::TabClose(_, _)
                | Hover::NewTab(_)
        )
    }

    fn dirty_hover_item(&mut self, h: Hover) {
        let (key, item) = match h {
            Hover::Row(key, item) | Hover::Cell(key, item) => (key, item),
            _ => return,
        };
        if let Some(pane) = self.pane_of_tab(key) {
            self.dirty_rows(pane, item);
        }
    }

    fn hover_change(&mut self, h: Hover) {
        if self.hover == h {
            return;
        }
        let row_only = |v: Hover| matches!(v, Hover::None | Hover::Row(_, _) | Hover::Cell(_, _));
        if self.overlay == Overlay::None
            && self.edit.is_none()
            && !Self::hover_uses_tooltip(self.hover)
            && !Self::hover_uses_tooltip(h)
            && row_only(self.hover)
            && row_only(h)
        {
            let old = self.hover;
            self.hover = h;
            self.dirty_hover_item(old);
            self.dirty_hover_item(h);
        } else {
            self.hover = h;
            self.invalidate_all();
        }
    }

    fn motion(&mut self, x: i32, y: i32) {
        self.mouse = (x, y);
        if self.quick_drag && self.overlay == Overlay::Quick {
            if let Some(line) = self.quick_text_line_at(x, y)
                && let Some(q) = &mut self.quick
            {
                let anchor = q.sel.map(|(a, _)| a).unwrap_or(line);
                q.sel = Some((anchor, line));
                if line < q.scroll {
                    q.scroll = line;
                } else if line >= q.scroll + 40 {
                    q.scroll = line.saturating_sub(30);
                }
            }
            self.invalidate_all();
            return;
        }
        let row_or_bookmark = matches!(self.drag, Some(Drag::Rows { .. } | Drag::Bookmark { .. }));
        if row_or_bookmark {
            // A drag begins only once the pointer really moves. The X11 grab is
            // installed at that moment instead of on the press: an active grab
            // selected for ButtonRelease|PointerMotion does not report
            // ButtonPress, so grabbing a plain click could swallow the second
            // press of a fast double-click.
            let row_gesture = matches!(self.drag, Some(Drag::Rows { .. }));
            let started = {
                if let Some(Drag::Rows { start, moved, .. } | Drag::Bookmark { start, moved, .. }) =
                    &mut self.drag
                {
                    if !*moved && ((x - start.0).abs() > 6 || (y - start.1).abs() > 6) {
                        *moved = true;
                        row_gesture
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if started {
                // Keep motion and the release coming after the pointer leaves
                // the window; external XDND targets live outside it.
                self.x.grab_drag();
                self.invalidate_all();
            }
            let paths = match &self.drag {
                Some(Drag::Rows {
                    moved: true, paths, ..
                }) => Some(paths.clone()),
                _ => None,
            };
            if let Some(paths) = paths {
                if self.x.is_wayland() {
                    if !self.wayland_drag {
                        self.x.start_file_drag(&paths);
                        self.wayland_drag = true;
                    }
                } else {
                    self.external_drag_step(&paths);
                }
            }
            return;
        }
        if let Some(Drag::Column {
            tab_key,
            col,
            start_x,
            start_w,
        }) = self.drag
        {
            if let Some(pane_id) = self.pane_of_tab(tab_key) {
                let lr = self.list_rect(pane_id);
                let delta = x - start_x;
                if let Some(t) = self.tab_by_key_mut(tab_key) {
                    match col {
                        0 => {
                            let max = (lr.w - 300).max(160);
                            t.name_w = Some((start_w + delta).clamp(160, max));
                        }
                        1 => t.col_w[0] = Some((start_w + delta).clamp(72, 200)),
                        2 => t.col_w[1] = Some((start_w + delta).clamp(90, 260)),
                        _ => t.col_w[2] = Some((start_w + delta).clamp(110, 280)),
                    }
                }
                self.invalidate_all();
            }
            return;
        }
        if let Some(Drag::Scrollbar {
            pane,
            track,
            start_y,
            start_scroll,
        }) = self.drag
        {
            let lr = self.list_rect(pane);
            if let Some(tab) = self.pane(pane).map(|p| p.tab()) {
                let maxs = self.max_scroll(tab, lr);
                let thumb_h = self
                    .scrollbar_parts(pane, lr)
                    .map(|(_, t)| t.h)
                    .unwrap_or(28);
                let span = (track.h - thumb_h).max(1);
                let delta = (y - start_y) as i64 * maxs / span as i64;
                let target = (start_scroll + delta).clamp(0, maxs);
                if let Some(t) = self.pane_mut(pane).map(|p| p.tab_mut()) {
                    t.scroll = target;
                }
                self.invalidate_all();
            }
            return;
        }
        if let Some(Drag::ThumbSlider { pane, track }) = self.drag {
            let f = ((x - track.x) as f32 / track.w.max(1) as f32).clamp(0.0, 1.0);
            let h = crate::theme::THUMB_MIN
                + ((crate::theme::THUMB_MAX - crate::theme::THUMB_MIN) as f32 * f).round() as i32;
            let w = ((h as f32 * 4.0 / 3.0).round() as i32)
                .clamp(crate::theme::THUMB_MIN, crate::theme::THUMB_MAX);
            let preset = self.cfg.nearest_preset(w, h);
            if let Some(tab) = self.pane_mut(pane).map(|p| p.tab_mut()) {
                tab.set_thumb_box_preview(w, h, preset);
            }
            // Only the pane under the drag changes; no decodes are submitted
            // while the pointer is down.
            if let Some(pr) = self.pane_rect(pane) {
                self.dirty.push(pr);
            }
            return;
        }
        if let Some(Drag::Divider { path }) = &self.drag {
            let c = self.chrome();
            let path = path.clone();
            let area = c.workspace.inset(theme::GAP / 2);
            let mut x = x;
            if self.rtl_layout() {
                x = area.x * 2 + area.w - x;
            }
            self.layout.drag(&path, area, (x, y));
            self.invalidate_all();
            return;
        }
        let h = self.hit_test(x, y);
        self.hover_change(h);
    }

    fn hit_test(&mut self, x: i32, y: i32) -> Hover {
        if self.overlay != Overlay::None {
            return self.overlay_hover(x, y);
        }
        let c = self.chrome();
        if c.toolbar.contains(x, y) {
            if let Some(t) = self.toolbar_tool_at(x, y) {
                return Hover::Tool(t);
            }
            return Hover::None;
        }
        if c.fkeys.contains(x, y) && self.cfg.fkey_strip {
            for (r, num) in self.fkey_rects() {
                if r.contains(x, y) {
                    return Hover::Fkey(num);
                }
            }
            return Hover::None;
        }
        if c.status.contains(x, y) {
            return Hover::Diagnostics;
        }
        if c.sidebar.contains(x, y) && c.sidebar.w > 0 {
            for (i, (r, _)) in self.sidebar_layout().iter().enumerate() {
                if r.contains(x, y) {
                    return Hover::Sidebar(i);
                }
            }
            return Hover::None;
        }
        let (rects, divs) = self.pane_rects();
        for (i, (dr, _)) in divs.iter().enumerate() {
            if dr.inset(-theme::DIVIDER_HIT / 2).contains(x, y) {
                return Hover::Divider(i);
            }
        }
        for (id, pr) in rects {
            if !pr.contains(x, y) {
                continue;
            }
            // Validate the pane is visible.
            if self.pane(id).is_none() {
                continue;
            }
            let strip = self.tab_strip_rect(pr);
            if strip.contains(x, y) {
                let (tabs, plus) = self.tab_layout(id);
                for (i, (_, close)) in tabs.iter().enumerate() {
                    if close.contains(x, y) {
                        return Hover::TabClose(id, i);
                    }
                }
                if plus.contains(x, y) {
                    return Hover::NewTab(id);
                }
                for (i, (r, _)) in tabs.iter().enumerate() {
                    if r.contains(x, y) {
                        return Hover::Tab(id, i);
                    }
                }
                return Hover::None;
            }
            let crumb = self.crumb_rect(pr);
            if crumb.contains(x, y) {
                let (refresh, sort) = self.crumb_buttons(id, crumb);
                let dir = self.crumb_dir_button(id, crumb);
                let (view_list, view_grid) = self.pane_view_buttons(id, crumb);
                if view_list.contains(x, y) {
                    return Hover::PaneView(id, false);
                }
                if view_grid.contains(x, y) {
                    return Hover::PaneView(id, true);
                }
                if refresh.contains(x, y) {
                    return Hover::Refresh(id);
                }
                if sort.contains(x, y) {
                    return Hover::SortLabel(id);
                }
                if dir.contains(x, y) {
                    return Hover::SortDir(id);
                }
                for (i, r) in self.crumb_hit_rects(id, crumb) {
                    if r.contains(x, y) {
                        return Hover::Crumb(id, i);
                    }
                }
                return Hover::None;
            }
            let footer = self.pane_footer_rect(id);
            if footer.contains(x, y) && self.thumb_slider_rect(id).inset(-8).contains(x, y) {
                return Hover::ThumbSlider(id);
            }
            let lr = self.list_rect(id);
            if lr.contains(x, y) {
                if let Some((track, _)) = self.scrollbar_parts(id, lr)
                    && track.inset(-2).contains(x, y)
                {
                    return Hover::Scrollbar(id);
                }
                if let Some(item) = self.item_at(id, x, y) {
                    let tab = self.pane(id).map(|p| p.tab());
                    if let Some(t) = tab {
                        return match t.mode {
                            Mode::Detailed | Mode::Column | Mode::Tree => Hover::Row(t.key, item),
                            Mode::Thumbs => Hover::Cell(t.key, item),
                        };
                    }
                }
                // Column headers are clickable in detailed mode.
                let Some(tab) = self.pane(id).map(|p| p.tab()) else {
                    return Hover::None;
                };
                if tab.mode == Mode::Detailed && y < lr.y + theme::COLHDR_H {
                    return Hover::None;
                }
            }
            return Hover::None;
        }
        Hover::None
    }

    fn overlay_hover(&mut self, x: i32, y: i32) -> Hover {
        match self.overlay {
            Overlay::Palette => {
                let r = self.palette_rect();
                for (i, rr) in self.palette_row_rects(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        return Hover::PaletteRow(i);
                    }
                }
                Hover::None
            }
            Overlay::Settings => {
                let r = self.settings_rect();
                let (cats, rows, _) = self.settings_geometry(r);
                for (i, rr) in cats.iter().enumerate() {
                    if rr.contains(x, y) {
                        return Hover::SettingsCat(i);
                    }
                }
                for (i, rr) in rows.iter().enumerate() {
                    if rr.contains(x, y) {
                        return Hover::SettingsRow(i);
                    }
                }
                Hover::None
            }
            Overlay::About => {
                let l = self.about_layout();
                if self.point_in_close(x, y) {
                    return Hover::CloseDialog;
                }
                for (i, b) in l.buttons.iter().enumerate() {
                    if b.contains(x, y) {
                        return Hover::DialogButton(i as u8);
                    }
                }
                if l.close.contains(x, y) {
                    return Hover::DialogButton(3);
                }
                if l.toggle.contains(x, y) {
                    return Hover::AboutToggle;
                }
                if l.list.contains(x, y) {
                    if l.scrollbar_track().contains(x, y) {
                        return Hover::AboutScrollbar;
                    }
                    let cols = l.columns();
                    for i in 0..l.visible_rows() {
                        let row = l.row_rect(i);
                        if row.contains(x, y) {
                            let has = self
                                .about
                                .as_ref()
                                .and_then(|a| a.entries().get(a.scroll + i))
                                .is_some();
                            if !has {
                                break;
                            }
                            if x >= cols.link_x && x < cols.link_x + 16 {
                                return Hover::AboutLink(i);
                            }
                            return Hover::AboutRow(i);
                        }
                    }
                }
                Hover::None
            }
            Overlay::Menu => {
                let r = self.menu_rect();
                for (i, rr) in self.menu_rows(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        return Hover::MenuRow(i);
                    }
                }
                Hover::None
            }
            Overlay::Confirm => {
                let r = self.confirm_rect();
                for (i, rr) in self.confirm_buttons(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        return Hover::DialogButton(i as u8);
                    }
                }
                Hover::None
            }
            Overlay::Conflict => {
                let r = self.conflict_rect();
                for (i, rr) in self.conflict_buttons(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        return Hover::DialogButton(i as u8);
                    }
                }
                Hover::None
            }
            Overlay::Operation => {
                let r = self.operation_rect();
                if self.operation_cancel_rect(r).contains(x, y) {
                    return Hover::DialogButton(0);
                }
                if self.report.is_some() && self.operation_retry_rect(r).contains(x, y) {
                    return Hover::DialogButton(1);
                }
                Hover::None
            }
            Overlay::Trash => {
                let r = self.trash_rect();
                for (i, rr) in self.trash_rows(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        return Hover::TrashRow(i);
                    }
                }
                for (i, rr) in self.trash_buttons(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        return Hover::DialogButton(i as u8);
                    }
                }
                Hover::None
            }
            Overlay::ArchiveList => {
                let r = self.archive_list_rect();
                if r.contains(x, y) {
                    for (i, rr) in self.archive_list_rows(r).iter().enumerate() {
                        if rr.contains(x, y) {
                            let Some(a) = &self.archive_list else { break };
                            let idx = a.scroll + i;
                            if idx < a.children.len() {
                                return Hover::ArchiveRow(i);
                            }
                        }
                    }
                }
                Hover::None
            }
            Overlay::ActionPick => {
                let r = self.action_pick_rect();
                if r.contains(x, y) {
                    for (i, rr) in self.action_pick_rows(r).iter().enumerate() {
                        if rr.contains(x, y) {
                            return Hover::ArchiveRow(i);
                        }
                    }
                }
                Hover::None
            }
            Overlay::OpenWith => {
                let r = self.open_with_rect();
                for (i, rr) in self.open_with_rows(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        return Hover::PaletteRow(i);
                    }
                }
                Hover::None
            }
            Overlay::Discovery => {
                let r = self.discovery_rect();
                for (i, rr) in self.discovery_rows(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        return Hover::ArchiveRow(i);
                    }
                }
                Hover::None
            }
            _ => Hover::None,
        }
    }

    fn wheel(&mut self, x: i32, y: i32, dir: i32, ctrl: bool) {
        if self.overlay != Overlay::None {
            match self.overlay {
                Overlay::Palette => {
                    let n = self.palette.matches.len();
                    if n > 0 {
                        let cur = self.palette.sel as i32 + dir;
                        self.palette.sel = cur.clamp(0, n as i32 - 1) as usize;
                        self.palette_follow();
                        self.invalidate_all();
                    }
                }
                Overlay::Quick => {
                    let text = self.quick.as_ref().and_then(|q| q.doc.as_ref()).is_some();
                    if text {
                        let n = self.quick_active_line_count();
                        if let Some(q) = &mut self.quick {
                            q.scroll = q
                                .scroll
                                .saturating_add_signed(dir as isize * 3)
                                .min(n.saturating_sub(1));
                        }
                        self.invalidate_all();
                    } else {
                        self.quick_step(dir);
                    }
                }
                Overlay::About => {
                    let rows = self.about_layout().visible_rows();
                    if let Some(a) = &mut self.about {
                        let max = a.max_scroll(rows);
                        a.scroll = a.scroll.saturating_add_signed(dir as isize * 3).min(max);
                    }
                    self.invalidate_all();
                }
                Overlay::Help => {
                    self.help_scroll = self.help_scroll.saturating_add_signed(dir as isize);
                    self.invalidate_all();
                }
                Overlay::ArchiveList => self.archive_move(dir as isize * 3),
                Overlay::OpenWith => {
                    self.open_with_move(dir as isize * 2);
                }
                Overlay::Discovery => {
                    self.discovery_move(dir as isize * 2);
                }
                Overlay::Search => self.search_move(dir as isize * 3),
                Overlay::ActionPick => {
                    let n = self.action_pick_list().len();
                    if n > 0
                        && let Some(a) = &mut self.action_pick
                    {
                        a.sel = a
                            .sel
                            .saturating_add_signed(dir as isize)
                            .min(n.saturating_sub(1));
                        if a.sel >= a.scroll + 10 {
                            a.scroll = a.sel + 1 - 10;
                        }
                        if a.sel < a.scroll {
                            a.scroll = a.sel;
                        }
                        self.invalidate_all();
                    }
                }
                _ => {}
            }
            return;
        }
        // The sidebar scrolls independently before pane zoom/scroll handling.
        let c = self.chrome();
        if c.sidebar.w > 0 && c.sidebar.contains(x, y) {
            let max = (self.sidebar_content_height() - c.sidebar.h).max(0);
            self.sidebar_scroll = (self.sidebar_scroll + dir * 30).clamp(0, max);
            self.dirty.push(c.sidebar);
            return;
        }
        if ctrl {
            let (rects, _) = self.pane_rects();
            for (id, pr) in rects {
                if pr.contains(x, y) {
                    self.focus_pane(id);
                    if self.pane(id).map(|p| p.tab().mode) == Some(Mode::Thumbs) {
                        self.zoom_thumbs(dir.signum());
                    }
                    return;
                }
            }
            return;
        }
        let (rects, _) = self.pane_rects();
        for (id, pr) in rects {
            if pr.contains(x, y) {
                let lr = self.list_rect(id);
                let Some(idx) = self.pane_idx(id) else { return };
                let tab = &self.panes[idx].tab();
                let (cols, _, row_h) = self.cell_metrics(tab, lr);
                let _ = cols;
                self.scroll_by(id, dir as i64 * row_h as i64 * 2);
                break;
            }
        }
    }

    /// Handle a primary-button press without a backend timestamp (scripted
    /// input and unit tests). Real backends use [`App::click_at`].
    fn click(&mut self, x: i32, y: i32, ctrl: bool, shift: bool) {
        self.click_at(x, y, ctrl, shift, None);
    }

    fn click_at(&mut self, x: i32, y: i32, ctrl: bool, shift: bool, event_ms: Option<u32>) {
        // A. The shared modal prompt owns the pointer while it is open. A
        // click outside cancels it: committing here would execute the
        // operation the user just declined (rename, new folder, workspace
        // delete, …).
        if let Some(edit) = &self.edit
            && self.uses_modal_edit_prompt(edit.target)
        {
            let mr = self.edit_prompt_rect();
            if !mr.contains(x, y) {
                self.cancel_edit();
                return;
            }
            if let Some(e) = &mut self.edit {
                e.select_all = false;
            }
            self.invalidate_all();
            return;
        }
        // B. Overlay routing must happen before any inline-edit commit: the
        // palette, Open With and help overlays own their own focused fields,
        // and commit_edit on those targets launches or runs a row.
        if self.overlay != Overlay::None {
            self.overlay_click(x, y, ctrl);
            return;
        }
        // C. An inline toolbar edit (path, or a filter box wide enough to be
        // inline). Clicking its own field keeps editing; clicking elsewhere
        // commits first so the new control acts on the first click.
        if self.edit.is_some() {
            let toolbar = self.chrome().toolbar;
            if !toolbar.contains(x, y) {
                self.commit_edit();
                return;
            }
            let target = self.edit.as_ref().map(|e| e.target);
            let tr = self.toolbar_rects();
            let inside = match target {
                Some(EditTarget::Path) => tr.crumb.contains(x, y),
                Some(EditTarget::Filter) => tr.filter.is_some_and(|r| r.contains(x, y)),
                _ => false,
            };
            if inside {
                if target == Some(EditTarget::Filter)
                    && self.active_tab().is_some_and(|t| !t.filter.is_empty())
                    && let Some(fr) = tr.filter
                    && Rect::new(fr.right() - 26, fr.y + 8, 18, fr.h - 16).contains(x, y)
                {
                    if let Some(t) = self.active_tab_mut() {
                        t.filter.clear();
                        t.rebuild_view();
                    }
                    self.edit = None;
                    self.invalidate_all();
                    return;
                }
                if let Some(e) = &mut self.edit {
                    e.select_all = false;
                }
                self.invalidate_all();
                return;
            }
            self.commit_edit();
        }
        let c = self.chrome();
        if c.toolbar.contains(x, y) {
            if let Some(t) = self.toolbar_tool_at(x, y) {
                self.tool_action(t);
            }
            return;
        }
        if c.fkeys.contains(x, y) && self.cfg.fkey_strip {
            for (r, num) in self.fkey_rects() {
                if r.contains(x, y)
                    && let Some(cmd) = self.fkey_command(num)
                {
                    self.run_command(cmd);
                }
            }
            return;
        }
        if c.status.contains(x, y) {
            self.run_command(Cmd::ToggleDiagnostics);
            return;
        }
        if c.sidebar.contains(x, y) && c.sidebar.w > 0 {
            let items = self.sidebar_layout();
            for (r, item) in items {
                if !r.contains(x, y) || item.header {
                    continue;
                }
                if item.device.is_some() {
                    let mounted = item.device_mount.clone();
                    self.device_sel = Some(item);
                    if let Some(path) = mounted {
                        self.navigate(path);
                    } else {
                        self.set_msg(
                            "Device is not mounted; use Mount device from the command palette",
                            false,
                        );
                    }
                    break;
                }
                if let Some(cmd) = item.action {
                    self.run_command(cmd);
                } else if let Some(i) = item.network {
                    self.network_sel = Some(i);
                    self.navigate(item.path.clone());
                } else if let Some(i) = item.bookmark {
                    self.bookmark_sel = Some(i);
                    // Delay navigation to release so a drag can reorder the
                    // bookmark without also leaving the current directory.
                    self.drag = Some(Drag::Bookmark {
                        index: i,
                        start: (x, y),
                        moved: false,
                    });
                } else if item.reveal {
                    self.reveal_sidebar_path(item.path.clone());
                } else {
                    self.navigate(item.path.clone());
                }
                break;
            }
            return;
        }
        let (rects, divs) = self.pane_rects();
        for (dr, path) in &divs {
            if dr.contains(x, y) {
                self.drag = Some(Drag::Divider { path: path.clone() });
                return;
            }
        }
        for (id, pr) in rects {
            if !pr.contains(x, y) {
                continue;
            }
            // Designate a destination pane without stealing keyboard focus.
            if id != self.active
                && let Some((role, chip)) = self.pane_role(id, pr)
                && (role == "SET TARGET" || role == "TARGET")
                && chip.contains(x, y)
            {
                self.target = id;
                self.set_msg(
                    &format!(
                        "Destination pane: {}",
                        self.active_tab_for(id)
                            .map(|t| t.cwd.display().to_string())
                            .unwrap_or_default()
                    ),
                    false,
                );
                self.invalidate_all();
                return;
            }
            self.focus_pane(id);
            if self.tree_click(id, x, y) {
                return;
            }
            if self.column_parent_click(id, x, y) {
                return;
            }
            let strip = self.tab_strip_rect(pr);
            if strip.contains(x, y) {
                self.tab_click(id, x, y);
                return;
            }
            let footer = self.pane_footer_rect(id);
            if footer.contains(x, y) {
                let track = self.thumb_slider_rect(id);
                if track.inset(-10).contains(x, y) {
                    self.drag = Some(Drag::ThumbSlider { pane: id, track });
                    let f = ((x - track.x) as f32 / track.w.max(1) as f32).clamp(0.0, 1.0);
                    let h = crate::theme::THUMB_MIN
                        + ((crate::theme::THUMB_MAX - crate::theme::THUMB_MIN) as f32 * f).round()
                            as i32;
                    let w = ((h as f32 * 4.0 / 3.0).round() as i32)
                        .clamp(crate::theme::THUMB_MIN, crate::theme::THUMB_MAX);
                    let preset = self.cfg.nearest_preset(w, h);
                    if let Some(tab) = self.pane_mut(id).map(|p| p.tab_mut()) {
                        tab.set_thumb_box(w, h, preset);
                    }
                    self.invalidate_all();
                    return;
                }
            }
            let crumb = self.crumb_rect(pr);
            if crumb.contains(x, y) {
                self.crumb_click(id, crumb, x, y);
                return;
            }
            let lr = self.list_rect(id);
            if !lr.contains(x, y) {
                return;
            }
            if let Some((track, thumb)) = self.scrollbar_parts(id, lr)
                && track.inset(-2).contains(x, y)
            {
                if thumb.contains(x, y) {
                    let start_scroll = self.pane(id).map(|p| p.tab().scroll).unwrap_or(0);
                    self.drag = Some(Drag::Scrollbar {
                        pane: id,
                        track,
                        start_y: y,
                        start_scroll,
                    });
                } else {
                    let dir = if y < thumb.y { -1 } else { 1 };
                    let page = (lr.h - theme::COLHDR_H).max(32) as i64;
                    self.scroll_by(id, dir * page);
                }
                self.invalidate_all();
                return;
            }
            // Column header: resize the name column, otherwise sort.
            if let Some(tab) = self.pane(id).map(|p| p.tab())
                && tab.mode == Mode::Detailed
                && y < lr.y + theme::COLHDR_H
            {
                let bounds = self.detail_boundaries(tab, lr);
                let mut hit = None;
                for (i, bx) in bounds.iter().take(3).enumerate() {
                    // A hidden optional column collapses its boundary onto the
                    // previous one; do not expose a ghost resize handle.
                    if i > 0 && *bx == bounds[i - 1] {
                        continue;
                    }
                    if (x - bx).abs() <= 5 {
                        hit = Some((i as u8, *bx));
                        break;
                    }
                }
                if let Some((col, bx)) = hit {
                    let tab_key = tab.key;
                    let start_w = if col == 0 {
                        bx - lr.x
                    } else {
                        (bounds[col as usize] - bounds[col as usize - 1]).max(1)
                    };
                    self.drag = Some(Drag::Column {
                        tab_key,
                        col,
                        start_x: x,
                        start_w,
                    });
                    return;
                }
                let sort = self.detail_col_at(lr, x);
                match sort {
                    0 => self.sort_header(SortKey::Name),
                    1 => self.sort_header(SortKey::Size),
                    2 => self.sort_header(SortKey::Type),
                    3 => self.sort_header(SortKey::Mtime),
                    _ => {}
                }
                return;
            }
            let Some(item) = self.item_at(id, x, y) else {
                return;
            };
            let key = self.pane(id).map(|p| p.tab().key).unwrap_or(0);
            if ctrl {
                let Some(tab) = self.tab_by_key_mut(key) else {
                    return;
                };
                let e = tab.entry(item);
                if !tab.selected.remove(&e) {
                    tab.selected.insert(e);
                }
                tab.invalidate_selected_bytes();
                tab.sel = item;
                tab.anchor = Some(e);
                tab.last_sel = Instant::now();
                self.invalidate_all();
                return;
            }
            if shift {
                self.set_cursor(id, item, true);
                self.invalidate_all();
                return;
            }
            let Some(path) = self.tab_by_key(key).map(|t| t.path(item)) else {
                return;
            };
            // Identity, not screen position: the pointer usually moves a pixel
            // or two between the clicks of a real double-click, and the SPEC
            // forbids treating a UI position as item identity.
            let dbl = self
                .last_click
                .as_ref()
                .is_some_and(|prev| prev.pairs_with(id, key, &path, event_ms));
            self.set_cursor(id, item, false);
            if dbl {
                // Consume the gesture. A third click, or a click in the
                // directory that just opened, must start a fresh one instead of
                // pairing with the press that caused the navigation.
                self.last_click = None;
                self.activate_selection();
            } else {
                self.last_click = Some(LastClick {
                    at: Instant::now(),
                    event_ms,
                    pane: id,
                    tab: key,
                    path,
                });
                if !ctrl && !shift {
                    self.start_row_drag(id, item, x, y);
                }
            }
            self.invalidate_all();
        }
    }

    fn middle_click(&mut self, x: i32, y: i32) {
        if self.overlay != Overlay::None || self.edit.is_some() {
            return;
        }
        let c = self.chrome();
        if c.sidebar.contains(x, y) && c.sidebar.w > 0 {
            let items = self.sidebar_layout();
            for (r, item) in items {
                if r.contains(x, y) && !item.header {
                    if item.device.is_some() {
                        let mounted = item.device_mount.clone();
                        self.device_sel = Some(item);
                        if let Some(path) = mounted {
                            self.navigate(path);
                        }
                        return;
                    }
                    if let Some(i) = item.bookmark {
                        self.bookmark_sel = Some(i);
                        self.bookmark_open_new_tab();
                    } else if let Some(cmd) = item.action {
                        self.run_command(cmd);
                    } else if item.reveal {
                        self.reveal_sidebar_path(item.path.clone());
                    }
                    return;
                }
            }
        }
    }

    fn start_row_drag(&mut self, id: PaneId, item: usize, x: i32, y: i32) {
        let Some(t) = self.pane(id).map(|p| p.tab()) else {
            return;
        };
        // Virtual rows are not local paths; dragging one out would fabricate a
        // path or a file operation on a row that has only typed actions.
        if t.is_virtual() {
            return;
        }
        let mut entries: Vec<u32> = t.selected.iter().copied().collect();
        if entries.is_empty() {
            entries.push(t.entry(item));
        }
        let paths: Vec<PathBuf> = entries
            .into_iter()
            .filter(|&e| (e as usize) < t.table.ents.len())
            .map(|e| t.path_of_entry(e))
            .collect();
        if paths.is_empty() {
            return;
        }
        self.drag = Some(Drag::Rows {
            start: (x, y),
            moved: false,
            paths,
        });
        // The pointer is grabbed only once the pointer really moves (see
        // `motion`). Grabbing here, on every press, let an active X11 grab
        // whose mask excludes ButtonPress swallow the second press of a fast
        // double-click before the first release had been handled.
    }

    fn bookmark_drop_index(&self, x: i32, y: i32) -> Option<usize> {
        let c = self.chrome();
        if !c.sidebar.contains(x, y) || c.sidebar.w == 0 {
            return None;
        }
        let items = self.sidebar_layout();
        let header = items
            .iter()
            .position(|(_, item)| item.header && item.label == "BOOKMARKS")?;
        let first_y = items[header].0.y;
        if y < first_y.saturating_sub(8) {
            return None;
        }
        let mut index = 0usize;
        let mut seen_end = false;
        for (r, item) in items.iter().skip(header + 1) {
            if item.header {
                break;
            }
            if let Some(i) = item.bookmark {
                let _ = i;
                if y > r.y + r.h / 2 {
                    index += 1;
                }
            } else if item.action.is_some() {
                if y > r.y + r.h / 2 {
                    index += 1;
                }
                seen_end = true;
                break;
            }
        }
        let _ = seen_end;
        Some(index.min(self.cfg.bookmarks.len()))
    }

    fn script_log(&mut self, step: &str, ok: bool, detail: &str) {
        if let Some(f) = &mut self.script_log_file {
            let esc = |s: &str| {
                s.replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('\n', " ")
            };
            let t = self.script_start.elapsed().as_millis();
            let _ = writeln!(
                f,
                "{{\"t_ms\":{t},\"step\":\"{}\",\"ok\":{ok},\"detail\":\"{}\"}}",
                esc(step),
                esc(detail)
            );
            let _ = f.flush();
        }
    }

    fn script_assert(&mut self, ok: bool, step: &str, detail: &str) {
        self.script_log(step, ok, detail);
        if !ok {
            self.script_failed = true;
        }
    }

    /// Drive the scripted UI sequence. Steps call the same handlers as X11
    /// input, so an event-path test exercises production logic.
    fn run_script(&mut self) {
        if self.script_index >= self.args.script.len() || Instant::now() < self.script_wait_until {
            return;
        }
        let mut budget = 32;
        while budget > 0 && self.script_index < self.args.script.len() {
            let step = self.args.script[self.script_index].clone();
            self.script_index += 1;
            let label = format!("{step:?}");
            match step {
                ScriptStep::Wait(ms) => {
                    self.script_wait_until = Instant::now() + Duration::from_millis(ms);
                    self.script_log(&label, true, "waiting");
                    break;
                }
                ScriptStep::Key {
                    sym,
                    shift,
                    ctrl,
                    alt,
                } => {
                    self.key(sym, shift, ctrl, alt, false, false);
                    self.script_log(&label, true, "");
                }
                ScriptStep::Type(text) => {
                    if !text.is_ascii() {
                        self.script_assert(false, &label, "type supports ASCII only");
                        continue;
                    }
                    for ch in text.chars() {
                        let (sym, shift) = if ch.is_ascii_uppercase() {
                            (ch.to_ascii_lowercase() as u32, true)
                        } else {
                            (ch as u32, false)
                        };
                        self.key(sym, shift, false, false, false, false);
                    }
                    self.script_log(&label, true, "typed");
                }
                ScriptStep::Wheel(dir) => {
                    let (x, y) = (self.x.w as i32 / 2, self.x.h as i32 / 2);
                    self.wheel(x, y, dir, false);
                    self.script_log(&label, true, &format!("at={x},{y}"));
                }
                ScriptStep::Click(x, y) => {
                    self.click(x, y, false, false);
                    self.script_log(&label, true, "");
                }
                ScriptStep::ClickPhysical(px, py) => {
                    let (x, y) = self.logical_point(px, py);
                    self.click(x, y, false, false);
                    self.script_log(&label, true, &format!("logical={x},{y}"));
                }
                ScriptStep::AssertEntries(n) => {
                    let actual = self.active_tab().map(|t| t.len()).unwrap_or(0);
                    self.script_assert(actual == n, &label, &format!("entries={actual}"));
                }
                ScriptStep::AssertEdit(want) => {
                    let actual = self.edit.is_some();
                    self.script_assert(actual == want, &label, &format!("edit={actual}"));
                }
                ScriptStep::AssertSelected(name) => {
                    let actual = self
                        .active_tab()
                        .filter(|t| t.len() > 0)
                        .map(|t| t.display_name(t.sel.min(t.len() - 1)))
                        .unwrap_or_default();
                    self.script_assert(
                        actual == name,
                        &label,
                        &format!("selected={actual} expected={name}"),
                    );
                }
                ScriptStep::AssertOverlay(name) => {
                    let actual = overlay_name(self.overlay);
                    self.script_assert(
                        actual == name,
                        &label,
                        &format!("overlay={actual} expected={name}"),
                    );
                }
                ScriptStep::AssertMessage(needle) => {
                    let actual = self.msg.as_ref().map(|m| m.0.clone()).unwrap_or_default();
                    self.script_assert(
                        actual.contains(&needle),
                        &label,
                        &format!("message={actual:?} needle={needle:?}"),
                    );
                }
                ScriptStep::AssertOpenWithMin(n) => {
                    let actual = self.open_with.as_ref().map(|s| s.rows.len()).unwrap_or(0);
                    self.script_assert(actual >= n, &label, &format!("matches={actual}"));
                }
                ScriptStep::AssertSearchMin(n) => {
                    let actual = self.search.as_ref().map(|s| s.hits.len()).unwrap_or(0);
                    self.script_assert(actual >= n, &label, &format!("results={actual}"));
                }
                ScriptStep::AssertSearchContents(want) => {
                    let actual = self
                        .search
                        .as_ref()
                        .map(|s| s.simple_contents)
                        .unwrap_or(false);
                    self.script_assert(actual == want, &label, &format!("contents={actual}"));
                }
                ScriptStep::AssertDefault(id) => {
                    let actual = self
                        .open_with
                        .as_ref()
                        .and_then(|s| s.default_id.clone())
                        .unwrap_or_default();
                    self.script_assert(actual == id, &label, &format!("default={actual}"));
                }
                ScriptStep::AssertExists(path) => {
                    let ok = path.exists();
                    self.script_assert(ok, &label, &format!("exists={}", path.display()));
                }
                ScriptStep::Note(text) => self.script_log(&label, true, &text),
                ScriptStep::Quit => {
                    self.script_log(&label, true, "quit");
                    self.running = false;
                    return;
                }
            }
            budget -= 1;
        }
        if self.script_index >= self.args.script.len()
            && !self.script_done
            && Instant::now() >= self.script_wait_until
        {
            self.script_done = true;
            self.script_log(
                "script-end",
                !self.script_failed,
                if self.script_failed {
                    "one or more assertions failed"
                } else {
                    "complete"
                },
            );
            if self.script_failed {
                eprintln!("millscale: scripted UI checks failed");
            }
            self.running = false;
        }
    }

    /// XDND source harness: begin and immediately drop a drag of the selection
    /// to a known window. Production drags discover the target from the pointer.
    fn start_xdnd_to(&mut self, target: u32) {
        let paths = self.selected_paths();
        if paths.is_empty() {
            self.set_msg("XDND harness: nothing selected", true);
            return;
        }
        let types = [self.x.clipboard_atoms.uri_list];
        self.x.own_xdnd_selection();
        self.x.xdnd_enter(target, &types);
        self.x.xdnd_position(
            target,
            100,
            100,
            self.x.xdnd.action_copy,
            x11rb::CURRENT_TIME,
        );
        self.xdnd_out = Some(ExternalDrag {
            target,
            paths,
            accepted: false,
            requested_action: self.x.xdnd.action_copy,
            status_action: 0,
            last: (100, 100),
            dropped: false,
            deadline: None,
        });
        self.xdnd_end_drag(x11rb::CURRENT_TIME);
        self.set_msg("XDND harness: drop sent", false);
    }

    fn xdnd_proposed_action(&self) -> u32 {
        if self.drag_ctrl {
            self.x.xdnd.action_copy
        } else if self.drag_shift {
            self.x.xdnd.action_move
        } else {
            self.x.xdnd.action_copy
        }
    }

    /// Send a fresh XdndPosition when the user changes the modifier intent
    /// while still over the same target. The target can then renegotiate.
    fn refresh_external_drag_action(&mut self) {
        let action = self.xdnd_proposed_action();
        let Some(state) = self.xdnd_out.as_ref() else {
            return;
        };
        if state.dropped || state.requested_action == action {
            return;
        }
        let target = state.target;
        let (rx, ry) = state.last;
        if let Some(state) = self.xdnd_out.as_mut() {
            state.requested_action = action;
            state.status_action = 0;
        }
        self.x
            .xdnd_position(target, rx, ry, action, x11rb::CURRENT_TIME);
    }

    fn update_drag_modifiers(&mut self) {
        let mut shift = false;
        let mut ctrl = false;
        for &code in &self.pressed_keys {
            if let Some(sym) = self.x.keysym(code, false) {
                match sym {
                    0xffe1 | 0xffe2 => shift = true,
                    0xffe3 | 0xffe4 => ctrl = true,
                    _ => {}
                }
            }
        }
        if shift != self.drag_shift || ctrl != self.drag_ctrl {
            self.drag_shift = shift;
            self.drag_ctrl = ctrl;
            self.refresh_external_drag_action();
        }
    }

    /// Feed the pointer to the XDND source state machine. Only called after a
    /// row drag passes the movement threshold, so a plain click never probes
    /// other clients.
    fn external_drag_step(&mut self, paths: &[PathBuf]) {
        let Some((rx, ry)) = self.x.pointer_root() else {
            return;
        };
        let target = self.x.find_xdnd_target();
        let current = self.xdnd_out.as_ref().map(|d| d.target);
        let offers = [self.x.clipboard_atoms.uri_list];
        let action = self.xdnd_proposed_action();
        match (current, target) {
            (Some(old), Some(new)) if old == new => {
                let moved = self
                    .xdnd_out
                    .as_ref()
                    .map(|d| d.last != (rx, ry))
                    .unwrap_or(false);
                if moved
                    || self
                        .xdnd_out
                        .as_ref()
                        .is_some_and(|d| d.requested_action != action)
                {
                    if let Some(d) = &mut self.xdnd_out {
                        d.last = (rx, ry);
                        d.requested_action = action;
                        d.status_action = 0;
                    }
                    self.x
                        .xdnd_position(new, rx, ry, action, x11rb::CURRENT_TIME);
                }
            }
            (Some(old), Some(new)) => {
                self.x.xdnd_leave(old);
                self.x.own_xdnd_selection();
                self.x.xdnd_enter(new, &offers);
                self.x
                    .xdnd_position(new, rx, ry, action, x11rb::CURRENT_TIME);
                self.xdnd_out = Some(ExternalDrag {
                    target: new,
                    paths: paths.to_vec(),
                    accepted: false,
                    requested_action: action,
                    status_action: 0,
                    last: (rx, ry),
                    dropped: false,
                    deadline: None,
                });
                self.invalidate_all();
            }
            (Some(old), None) => {
                self.x.xdnd_leave(old);
                self.xdnd_out = None;
                self.invalidate_all();
            }
            (None, Some(new)) => {
                self.x.own_xdnd_selection();
                self.x.xdnd_enter(new, &offers);
                self.x
                    .xdnd_position(new, rx, ry, action, x11rb::CURRENT_TIME);
                self.xdnd_out = Some(ExternalDrag {
                    target: new,
                    paths: paths.to_vec(),
                    accepted: false,
                    requested_action: action,
                    status_action: 0,
                    last: (rx, ry),
                    dropped: false,
                    deadline: None,
                });
                self.invalidate_all();
            }
            (None, None) => {}
        }
    }

    /// Send XdndDrop for the in-flight external drag. Returns false when there
    /// is nothing to drop (so the caller can continue with the internal drop).
    fn xdnd_end_drag(&mut self, time: u32) -> bool {
        let Some(mut state) = self.xdnd_out.take() else {
            return false;
        };
        if state.paths.is_empty() {
            self.x.ungrab_drag();
            return false;
        }
        // The target asks the XdndSelection owner for the URI list after Drop;
        // claim it before the message is sent.
        self.x.own_xdnd_selection();
        self.x.xdnd_drop(state.target, time);
        state.dropped = true;
        state.deadline = Some(Instant::now() + Duration::from_secs(3));
        self.xdnd_out = Some(state);
        self.drag = None;
        self.x.ungrab_drag();
        self.invalidate_all();
        true
    }

    /// Expire a drop whose target never requested the selection.
    fn xdnd_tick(&mut self) {
        let expired = self
            .xdnd_out
            .as_ref()
            .and_then(|d| d.deadline)
            .map(|d| Instant::now() >= d)
            .unwrap_or(false);
        if expired {
            self.xdnd_out = None;
            self.set_msg("The drop target did not finish the drop", true);
            self.invalidate_all();
        }
    }

    fn pane_drop_dir_at(&self, lx: i32, ly: i32) -> Option<PathBuf> {
        let (rects, _) = self.pane_rects();
        for (id, r) in rects {
            if !r.contains(lx, ly) {
                continue;
            }
            let lr = self.list_rect(id);
            if lr.contains(lx, ly) {
                return self.pane(id).map(|p| p.tab().cwd.clone());
            }
        }
        None
    }

    /// Handle the XDND client-message handshake in both roles: drop target for
    /// external drags and source for drags that started in this window.
    fn handle_xdnd_message(&mut self, c: &x11rb::protocol::xproto::ClientMessageEvent) {
        let d = c.data.as_data32();
        if c.type_ == self.x.xdnd.enter {
            let source = d[0];
            let more = d[1] & 1 != 0;
            let offers = self
                .x
                .xdnd_offers_uri_list(source, more, [d[2], d[3], d[4]]);
            self.xdnd_in = Some(XdndIncoming {
                source,
                action: self.x.xdnd.action_copy,
                offers_uris: offers,
                dest: None,
                dropped: false,
                timestamp: 0,
            });
            self.invalidate_all();
            return;
        }
        if c.type_ == self.x.xdnd.position {
            let source = d[0];
            if self.xdnd_in.as_ref().map(|i| i.source) != Some(source) {
                return;
            }
            let rx = (d[2] >> 16) as u16 as i16;
            let ry = (d[2] & 0xffff) as u16 as i16;
            let dest = self
                .x
                .root_to_local(rx, ry)
                .map(|(lx, ly)| self.logical_point(lx, ly))
                .and_then(|(lx, ly)| self.pane_drop_dir_at(lx, ly));
            let offers = self
                .xdnd_in
                .as_ref()
                .map(|i| i.offers_uris)
                .unwrap_or(false);
            let accepted = offers && dest.is_some();
            if let Some(i) = &mut self.xdnd_in {
                i.dest = dest;
                i.action = d[4];
            }
            // Millscale always negotiates Copy: an external Move must not
            // delete the source behind the user's back.
            self.x
                .xdnd_status(source, accepted, self.x.xdnd.action_copy);
            self.invalidate_all();
            return;
        }
        if c.type_ == self.x.xdnd.drop {
            let source = d[0];
            let time = d[2];
            let Some(incoming) = &self.xdnd_in else {
                self.x.xdnd_finished(source, false, self.x.xdnd.action_copy);
                return;
            };
            if incoming.source != source {
                self.x.xdnd_finished(source, false, self.x.xdnd.action_copy);
                return;
            }
            let accepted = incoming.offers_uris && incoming.dest.is_some();
            let dest = incoming.dest.clone();
            let source_action = incoming.action;
            if accepted {
                if let Some(i) = &mut self.xdnd_in {
                    i.dropped = true;
                    i.timestamp = time;
                }
                self.x.request_xdnd_uris(time);
                if let Some(dest) = dest {
                    let note = if source_action == self.x.xdnd.action_move {
                        " (source requested move; copying instead)"
                    } else {
                        ""
                    };
                    self.set_msg(
                        &format!("Receiving dropped files into {}…{note}", dest.display()),
                        false,
                    );
                }
            } else {
                self.x.xdnd_finished(source, false, self.x.xdnd.action_copy);
                self.xdnd_in = None;
            }
            self.invalidate_all();
            return;
        }
        if c.type_ == self.x.xdnd.leave {
            self.xdnd_in = None;
            self.invalidate_all();
            return;
        }
        if c.type_ == self.x.xdnd.finished {
            // Only the current drop target may end the session. A source move
            // is committed only when the target reports success with Move;
            // Copy, failure, cancellation and timeout leave the originals
            // untouched (ADR-0015, ADR-0033).
            if self.xdnd_out.as_ref().map(|s| s.target) == Some(d[0]) {
                let state = self.xdnd_out.take();
                let success = d[1] & 1 != 0;
                let action = d[4];
                if success
                    && action == self.x.xdnd.action_move
                    && let Some(state) = state
                    && state.accepted
                    && state.dropped
                    && !state.paths.is_empty()
                {
                    let (plan, title, detail, label) =
                        dnd_move_disposal(self.cfg.dnd_move_source, state.paths);
                    self.request_confirm(plan, title, &detail, label);
                } else if !success {
                    self.set_msg(
                        "The drop target did not finish the move; source files were kept",
                        true,
                    );
                }
                self.invalidate_all();
            }
            return;
        }
        if c.type_ == self.x.xdnd.status
            && let Some(state) = &mut self.xdnd_out
        {
            state.accepted = d[1] & 1 != 0;
            state.status_action = d[4];
        }
    }

    /// A dropped URI list arrived. Parse it, finish the protocol, then route a
    /// non-destructive copy through the normal confirmation/conflict path.
    fn xdnd_selection_notify(
        &mut self,
        ev: &x11rb::protocol::xproto::SelectionNotifyEvent,
    ) -> bool {
        let Some(incoming) = self.xdnd_in.take() else {
            return false;
        };
        if !incoming.dropped {
            self.xdnd_in = Some(incoming);
            return false;
        }
        let failed = |app: &mut Self, source: u32| {
            app.x.xdnd_finished(source, false, app.x.xdnd.action_copy);
        };
        if ev.property == x11rb::NONE {
            failed(self, incoming.source);
            self.set_msg("The drag source did not provide a file list", true);
            return true;
        }
        let text = self.x.read_xdnd_property().unwrap_or_default();
        let paths: Vec<PathBuf> = text
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(crate::x11::uri_to_path)
            .collect();
        let Some(dest) = incoming.dest.clone() else {
            failed(self, incoming.source);
            return true;
        };
        if paths.is_empty() {
            failed(self, incoming.source);
            self.set_msg("The drag source sent no usable file paths", true);
            return true;
        }
        self.x
            .xdnd_finished(incoming.source, true, self.x.xdnd.action_copy);
        let count = paths.len();
        self.request_confirm(
            crate::ops::Plan::copy(paths, dest.clone()),
            "Drop files here",
            &format!("Copy {count} dropped item(s) into {}.", dest.display()),
            "Copy",
        );
        true
    }

    fn end_drag(&mut self, x: i32, y: i32, shift: bool, time: u32) {
        if self.quick_drag {
            self.quick_drag = false;
            self.invalidate_all();
            return;
        }
        if self.wayland_drag {
            self.wayland_drag = false;
            self.drag = None;
            self.x.ungrab_drag();
            self.invalidate_all();
            return;
        }
        if self.xdnd_out.is_some() && self.xdnd_end_drag(time) {
            return;
        }
        self.x.ungrab_drag();
        let Some(drag) = self.drag.take() else {
            return;
        };
        // The drag now has its settled geometry: allow the next scheduling pass
        // to requeue native-size decodes once.
        match &drag {
            Drag::ThumbSlider { pane, .. } => {
                if let Some(t) = self.pane_mut(*pane).map(|p| p.tab_mut()) {
                    t.last_thumb_w = 0;
                }
            }
            Drag::Divider { .. } => {
                for p in &mut self.panes {
                    for t in &mut p.tabs {
                        if t.mode == Mode::Thumbs {
                            t.last_thumb_w = 0;
                        }
                    }
                }
            }
            _ => {}
        }
        match drag {
            Drag::Rows { moved, paths, .. } => {
                if !moved {
                    self.invalidate_all();
                    return;
                }
                if let Some(index) = self.bookmark_drop_index(x, y) {
                    let mut at = index;
                    let mut added = 0usize;
                    for p in paths {
                        if p.is_dir() && self.add_bookmark_inner(p, None, Some(at), false) {
                            at += 1;
                            added += 1;
                        }
                    }
                    if added > 0 {
                        self.finish_bookmark_change();
                        self.set_msg(&format!("{added} folder(s) added to bookmarks"), false);
                    } else {
                        self.set_msg("Only directories can be bookmarked", false);
                    }
                } else {
                    let Some((id, _)) = self
                        .pane_rects()
                        .0
                        .into_iter()
                        .find(|(_, pr)| pr.contains(x, y))
                    else {
                        self.invalidate_all();
                        return;
                    };
                    let Some(dest) = self.pane(id).map(|p| p.tab().cwd.clone()) else {
                        return;
                    };
                    if paths.is_empty() {
                        return;
                    }
                    let plan = if shift {
                        crate::ops::Plan::move_to(paths, dest.clone())
                    } else {
                        crate::ops::Plan::copy(paths, dest.clone())
                    };
                    self.request_confirm(
                        plan,
                        if shift { "Move here" } else { "Copy here" },
                        &format!(
                            "{} dropped item(s) to {}.",
                            if shift { "Move" } else { "Copy" },
                            dest.display()
                        ),
                        if shift { "Move" } else { "Copy" },
                    );
                }
            }
            Drag::Bookmark { index, moved, .. } => {
                if moved {
                    if let Some(at) = self.bookmark_drop_index(x, y) {
                        self.move_bookmark_to(index, at);
                    }
                } else if let Some(b) = self.cfg.bookmarks.get(index) {
                    let path = b.path.clone();
                    self.navigate(path);
                }
            }
            _ => {}
        }
        self.invalidate_all();
    }

    fn move_bookmark_to(&mut self, from: usize, to: usize) {
        if from >= self.cfg.bookmarks.len() {
            return;
        }
        let original_len = self.cfg.bookmarks.len();
        if crate::config::bookmark_move(&mut self.cfg.bookmarks, from, to) {
            let at = if to > from { to - 1 } else { to }.min(original_len.saturating_sub(1));
            self.bookmark_sel = Some(at);
            self.finish_bookmark_change();
            self.set_msg("Bookmark order saved", false);
        }
    }

    fn context_click(&mut self, x: i32, y: i32) {
        if self.edit.is_some() {
            self.commit_edit();
            return;
        }
        if self.overlay != Overlay::None {
            return;
        }
        let c = self.chrome();
        if c.sidebar.contains(x, y) && c.sidebar.w > 0 {
            let items = self.sidebar_layout();
            for (r, item) in items {
                if !r.contains(x, y) {
                    continue;
                }
                if let Some(i) = item.bookmark {
                    self.bookmark_sel = Some(i);
                    self.overlay = Overlay::Menu;
                    self.menu = MenuState {
                        sel: 0,
                        kind: MenuKind::Bookmark(i),
                        anchor: (x + 4, y + 4),
                    };
                    self.invalidate_all();
                    return;
                }
                if let Some(cmd) = item.action {
                    self.overlay = Overlay::Menu;
                    self.menu = MenuState {
                        sel: 0,
                        kind: MenuKind::Context,
                        anchor: (x + 4, y + 4),
                    };
                    let _ = cmd;
                    self.invalidate_all();
                    return;
                }
            }
        }
        let (rects, _) = self.pane_rects();
        for (id, pr) in rects {
            if !pr.contains(x, y) {
                continue;
            }
            self.focus_pane(id);
            let lr = self.list_rect(id);
            if lr.contains(x, y)
                && let Some(item) = self.item_at(id, x, y)
            {
                self.set_cursor(id, item, false);
            }
            self.overlay = Overlay::Menu;
            self.menu = MenuState {
                sel: 0,
                kind: MenuKind::Context,
                anchor: (x + 4, y + 4),
            };
            self.invalidate_all();
            return;
        }
    }

    fn tab_click(&mut self, id: PaneId, x: i32, y: i32) {
        let (tabs, plus) = self.tab_layout(id);
        if plus.contains(x, y) {
            self.focus_pane(id);
            self.new_tab_here();
            return;
        }
        for (i, (r, close)) in tabs.iter().enumerate() {
            if close.contains(x, y) {
                let removed = {
                    let Some(p) = self.pane_mut(id) else { return };
                    if p.tabs.len() <= 1 {
                        self.set_msg("A pane always keeps one tab", false);
                        return;
                    }
                    let removed = p.tabs.remove(i);
                    if i < p.active {
                        p.active -= 1;
                    }
                    p.active = p.active.min(p.tabs.len() - 1);
                    removed.key
                };
                self.work.gens.remove(removed);
                self.content.bump_generation();
                self.focus_pane(id);
                self.invalidate_all();
                return;
            }
            if r.contains(x, y) {
                if let Some(p) = self.pane_mut(id) {
                    p.active = i;
                }
                self.focus_pane(id);
                self.invalidate_all();
                return;
            }
        }
    }

    fn crumb_click(&mut self, id: PaneId, crumb: Rect, x: i32, y: i32) {
        let (refresh, sort) = self.crumb_buttons(id, crumb);
        let (view_list, view_grid) = self.pane_view_buttons(id, crumb);
        let show_views = crumb.w >= 300;
        let show_sort = crumb.w >= 220;
        if show_views && (view_list.contains(x, y) || view_grid.contains(x, y)) {
            self.focus_pane(id);
            let wanted = if view_list.contains(x, y) {
                Mode::Detailed
            } else {
                Mode::Thumbs
            };
            if self
                .pane(id)
                .is_some_and(|p| p.tab().is_virtual() && wanted != Mode::Detailed)
            {
                self.set_msg("Virtual locations use the detailed list", false);
            } else if let Some(t) = self.pane_mut(id).map(|p| p.tab_mut()) {
                t.mode = wanted;
            }
            self.invalidate_all();
            return;
        }
        if refresh.contains(x, y) {
            self.focus_pane(id);
            self.refresh();
            return;
        }
        if show_sort && sort.contains(x, y) {
            self.focus_pane(id);
            self.menu = MenuState {
                sel: 0,
                kind: MenuKind::Sort,
                anchor: (sort.x, sort.bottom() + 4),
            };
            self.overlay = Overlay::Menu;
            self.edit = None;
            self.invalidate_all();
            return;
        }
        if self.crumb_dir_button(id, crumb).contains(x, y) {
            self.focus_pane(id);
            self.toggle_sort_direction();
            return;
        }
        for (i, r) in self.crumb_hit_rects(id, crumb) {
            if r.contains(x, y) {
                self.focus_pane(id);
                if let Some(p) = self.pane(id) {
                    let t = p.tab();
                    if t.is_virtual() {
                        return;
                    }
                    if i == usize::MAX {
                        self.start_edit(EditTarget::Path);
                    } else {
                        let segs = crumbs(t);
                        if let Some((_, path)) = segs.get(i) {
                            if i + 1 == segs.len() {
                                self.start_edit(EditTarget::Path);
                            } else {
                                let path = path.clone();
                                self.navigate(path);
                            }
                        }
                    }
                }
                return;
            }
        }
        // Empty tail: edit the path.
        self.focus_pane(id);
        self.start_edit(EditTarget::Path);
    }

    fn item_at(&mut self, id: PaneId, x: i32, y: i32) -> Option<usize> {
        let lr = self.list_rect(id);
        if !lr.contains(x, y) {
            return None;
        }
        let idx = self.pane_idx(id)?;
        let tab = &self.panes[idx].tab();
        if tab.len() == 0 {
            return None;
        }
        let (cols, cell_w, row_h) = self.cell_metrics(tab, lr);
        if tab.mode == Mode::Thumbs && tab.group_by != crate::model::GroupBy::None {
            return self.grid_group_item_at(tab, tab.scroll, lr, (x, y));
        }
        let mut y0 = lr.y;
        if tab.mode == Mode::Detailed {
            y0 += theme::COLHDR_H;
        }
        if y < y0 {
            return None;
        }
        let row = ((y - y0) as i64 + tab.scroll) / row_h.max(1) as i64;
        let col = ((x - lr.x) / cell_w.max(1)).clamp(0, cols.max(1) as i32 - 1);
        let item = row as usize * cols + col as usize;
        if item < tab.len() { Some(item) } else { None }
    }

    fn detail_col_at(&self, lr: Rect, x: i32) -> u8 {
        let Some(tab) = self.active_tab() else {
            return 0;
        };
        let cols = self.detail_columns(tab, lr);
        for i in (1..4).rev() {
            if cols[i].w > 0 && x >= cols[i].x {
                return i as u8;
            }
        }
        0
    }

    /// Boundary x positions for the resizable detailed columns.
    pub fn detail_boundaries(&self, tab: &Tab, lr: Rect) -> [i32; 4] {
        let c = self.detail_columns(tab, lr);
        [c[0].right(), c[1].right(), c[2].right(), c[3].right()]
    }

    // ------------------------------------------------------------ keyboard

    /// Route one key press. Text controls and modal dialogs own the event
    /// before the global shortcut table is consulted, so Ctrl+C in a path field
    /// copies text and F8 inside a dialog cannot reach the file listing.
    pub fn key(
        &mut self,
        sym: u32,
        shift: bool,
        ctrl: bool,
        alt: bool,
        super_: bool,
        repeat: bool,
    ) {
        if self.edit.is_some() {
            self.edit_key(sym, shift, ctrl);
            return;
        }
        if let Some(capture) = self.settings_ui.capture {
            self.capture_key(capture, sym, shift, ctrl, alt, super_);
            return;
        }
        if self.overlay != Overlay::None {
            self.overlay_key(sym, shift, ctrl);
            return;
        }
        let Some(chord) = keymap::from_x11(sym, shift, ctrl, alt, super_) else {
            return;
        };
        // The configured Delete-key policy changes the effective default only.
        // Shift+Delete continues to resolve to the permanent command.
        if !shift
            && !ctrl
            && !alt
            && !super_
            && chord.key == Some(keymap::Key::Delete)
            && self.cfg.delete_key_permanent
            && self.keymap.effective(Cmd::Trash).contains(&chord)
        {
            self.run_command(Cmd::PermanentDelete);
            return;
        }
        // Pure navigation keys stay physical: they move the cursor, extend a
        // selection or page the listing, and are deliberately not rebindable
        // in this iteration.
        if !chord.ctrl
            && !chord.alt
            && !chord.super_
            && self.active_tab().is_some_and(|t| t.mode == Mode::Tree)
        {
            let step = match chord.key {
                Some(keymap::Key::Up) => Some(-1),
                Some(keymap::Key::Down) => Some(1),
                Some(keymap::Key::PageUp) => {
                    Some(-((self.list_rect(self.active).h / self.metrics.row_h.max(1)).max(1)))
                }
                Some(keymap::Key::PageDown) => {
                    Some((self.list_rect(self.active).h / self.metrics.row_h.max(1)).max(1))
                }
                _ => None,
            };
            if let Some(step) = step {
                self.tree_move(step);
                return;
            }
        }
        if !chord.ctrl && !chord.alt && !chord.super_ {
            match chord.key {
                Some(keymap::Key::Up) => {
                    let (cols, _, _) = self.metrics_for_active();
                    let step = if self.active_tab().map(|t| t.mode) == Some(Mode::Thumbs) {
                        cols as i32
                    } else {
                        1
                    };
                    self.move_cursor(self.active, -step, shift);
                    return;
                }
                Some(keymap::Key::Down) => {
                    let (cols, _, _) = self.metrics_for_active();
                    let step = if self.active_tab().map(|t| t.mode) == Some(Mode::Thumbs) {
                        cols as i32
                    } else {
                        1
                    };
                    self.move_cursor(self.active, step, shift);
                    return;
                }
                Some(keymap::Key::Left) => {
                    self.move_cursor(self.active, -1, shift);
                    return;
                }
                Some(keymap::Key::Right) => {
                    self.move_cursor(self.active, 1, shift);
                    return;
                }
                Some(keymap::Key::PageUp) => {
                    let id = self.active;
                    let (cols, _, _) = self.metrics_for_active();
                    let rows = (self.list_rect(id).h / self.metrics.row_h.max(1)).max(1);
                    self.move_cursor(id, -(rows * cols as i32), shift);
                    return;
                }
                Some(keymap::Key::PageDown) => {
                    let id = self.active;
                    let (cols, _, _) = self.metrics_for_active();
                    let rows = (self.list_rect(id).h / self.metrics.row_h.max(1)).max(1);
                    self.move_cursor(id, rows * cols as i32, shift);
                    return;
                }
                Some(keymap::Key::Home) => {
                    self.set_cursor(self.active, 0, shift);
                    return;
                }
                Some(keymap::Key::End) => {
                    let n = self.active_tab().map(|t| t.len()).unwrap_or(0);
                    if n > 0 {
                        self.set_cursor(self.active, n - 1, shift);
                    }
                    return;
                }
                _ => {}
            }
        }
        if sym == KEY_BACKSPACE {
            self.up();
            return;
        }
        let Some(cmd) = self.keymap.resolve_in(Context::FileListing, chord) else {
            return;
        };
        // Key auto-repeat is useful for navigation but must never fire a
        // destructive or dialog-opening command more than once.
        let meta = commands::command(cmd);
        if repeat && (!meta.repeatable || meta.destructive) {
            return;
        }
        self.run_command(cmd);
    }

    /// Physical X11 coordinates to the logical coordinate space used by layout,
    /// rendering and hit testing.
    #[inline]
    fn logical_point(&self, x: i32, y: i32) -> (i32, i32) {
        (
            (x as f32 / self.ui_scale).round() as i32,
            (y as f32 / self.ui_scale).round() as i32,
        )
    }

    fn metrics_for_active(&self) -> (usize, i32, i32) {
        let Some(tab) = self.active_tab() else {
            return (1, 1, 1);
        };
        let lr = self.list_rect(self.active);
        self.cell_metrics(tab, lr)
    }

    fn edit_key(&mut self, sym: u32, shift: bool, ctrl: bool) {
        if sym == 0xffbe && self.overlay == Overlay::Help {
            self.overlay = Overlay::None;
            self.edit = None;
            self.invalidate_all();
            return;
        }
        let Some(mut edit) = self.edit.take() else {
            return;
        };
        let lower = char::from_u32(sym).map(|c| c.to_ascii_lowercase() as u32);
        if ctrl {
            match lower {
                Some(0x61) => {
                    // Ctrl+A selects the field text, never the file listing.
                    edit.select_all = true;
                    edit.cursor = edit.text.chars().count();
                    self.edit = Some(edit);
                    self.invalidate_all();
                    return;
                }
                Some(0x64)
                    if edit.target == EditTarget::OpenWithSearch
                        && self
                            .open_with
                            .as_ref()
                            .is_some_and(|s| matches!(s.page, OpenWithPage::Chooser)) =>
                {
                    self.edit = Some(edit);
                    self.open_with_make_default();
                    return;
                }
                Some(0x6e)
                    if edit.target == EditTarget::OpenWithSearch
                        && self
                            .open_with
                            .as_ref()
                            .is_some_and(|s| matches!(s.page, OpenWithPage::Chooser)) =>
                {
                    self.edit = Some(edit);
                    self.open_with_editor_add();
                    return;
                }
                Some(0x6d)
                    if edit.target == EditTarget::OpenWithSearch
                        && self
                            .open_with
                            .as_ref()
                            .is_some_and(|s| matches!(s.page, OpenWithPage::Chooser)) =>
                {
                    self.edit = Some(edit);
                    self.open_with_manage();
                    return;
                }
                Some(0x63) => {
                    self.clipboard = Some(edit.text.clone());
                    self.clipboard_files = None;
                    self.edit = Some(edit);
                    self.x.set_clipboard(self.clipboard.as_deref(), None, false);
                    self.set_msg("Text copied", false);
                    return;
                }
                Some(0x78) => {
                    self.clipboard = Some(edit.text.clone());
                    self.clipboard_files = None;
                    self.x.set_clipboard(self.clipboard.as_deref(), None, false);
                    edit.text.clear();
                    edit.cursor = 0;
                    edit.select_all = false;
                    self.edit = Some(edit);
                    self.invalidate_all();
                    return;
                }
                Some(0x76) => {
                    self.edit = Some(edit);
                    if let Some(paste) = self.clipboard.clone() {
                        // Millscale owns CLIPBOARD (or still holds the text it
                        // put there), so the reply needs no round trip.
                        self.paste_into_edit(&paste);
                    } else {
                        self.text_paste_pending = true;
                        self.x.request_clipboard_text();
                        self.set_msg("Reading the system clipboard…", false);
                    }
                    return;
                }
                _ => {}
            }
        }
        if matches!(
            edit.target,
            EditTarget::OpenWithName | EditTarget::OpenWithCommand
        ) {
            let field_target = edit.target;
            match sym {
                KEY_ESCAPE => {
                    self.edit = None;
                    self.open_with_editor_cancel();
                    return;
                }
                KEY_TAB => {
                    self.edit = Some(edit);
                    self.commit_edit();
                    let next = if matches!(field_target, EditTarget::OpenWithName) {
                        EditTarget::OpenWithCommand
                    } else {
                        EditTarget::OpenWithName
                    };
                    if next == EditTarget::OpenWithName
                        && !matches!(
                            self.open_with_editor().map(|e| e.source_kind),
                            Some(OpenWithEditorSource::Command)
                        )
                    {
                        self.edit = None;
                        self.invalidate_all();
                        return;
                    }
                    self.open_with_start_field(next);
                    return;
                }
                KEY_RETURN => {
                    self.edit = Some(edit);
                    self.commit_edit();
                    self.open_with_editor_save();
                    return;
                }
                _ if ctrl && matches!(lower, Some(0x31 | 0x32 | 0x6f | 0x73 | 0x74)) => {
                    self.edit = Some(edit);
                    match lower {
                        Some(0x31) => {
                            self.open_with_editor_set_source(OpenWithEditorSource::Application)
                        }
                        Some(0x32) => {
                            self.open_with_editor_set_source(OpenWithEditorSource::Command)
                        }
                        Some(0x6f) => self.open_with_open_app_picker(),
                        Some(0x73) => self.open_with_editor_save(),
                        Some(0x74) => self.open_with_editor_toggle_scope(),
                        _ => {}
                    }
                    return;
                }
                _ => {}
            }
        }
        // Batch rename keeps its fields inline: Tab commits the current value
        // and moves focus to the next control instead of closing the form.
        if self.overlay == Overlay::BatchRename && sym == KEY_TAB {
            self.edit = Some(edit);
            self.commit_edit();
            self.batch_focus_next(shift);
            return;
        }
        // The Search overlay owns Tab, arrows and Enter while a field is
        // focused. Everything else falls through to the shared text editor.
        if self.overlay == Overlay::Search {
            match sym {
                KEY_ESCAPE => {
                    self.edit = Some(edit);
                    self.close_search();
                    return;
                }
                KEY_RETURN => {
                    self.edit = None;
                    self.start_search();
                    return;
                }
                KEY_TAB => {
                    self.edit = Some(edit);
                    self.search_cycle(if shift { -1 } else { 1 });
                    return;
                }
                KEY_UP => {
                    self.edit = Some(edit);
                    self.search_move(-1);
                    return;
                }
                KEY_DOWN => {
                    self.edit = Some(edit);
                    self.search_move(1);
                    return;
                }
                KEY_PRIOR => {
                    let page = self.search_layout().result_rows.len().max(1) as isize;
                    self.edit = Some(edit);
                    self.search_move(-page);
                    return;
                }
                KEY_NEXT => {
                    let page = self.search_layout().result_rows.len().max(1) as isize;
                    self.edit = Some(edit);
                    self.search_move(page);
                    return;
                }
                _ => {}
            }
        }
        let mut changed = false;
        match sym {
            KEY_ESCAPE => {
                let target = edit.target;
                // The palette and Open With chooser own their whole overlay:
                // Escape dismisses the surface. Every other edit cancels just
                // the field and restores live-mutated search/filter state.
                if target == EditTarget::Palette || target == EditTarget::OpenWithSearch {
                    self.edit = None;
                    self.text_paste_pending = false;
                    if target == EditTarget::OpenWithSearch {
                        self.open_with_search_escape();
                    } else {
                        self.overlay = Overlay::None;
                    }
                    self.invalidate_all();
                    return;
                }
                self.edit = Some(edit);
                self.cancel_edit();
                return;
            }
            KEY_RETURN => {
                self.edit = Some(edit);
                self.commit_edit();
                return;
            }
            KEY_BACKSPACE => {
                if let Some(buf) = &mut self.multi_compose {
                    buf.pop();
                    changed = true;
                    if buf.is_empty() {
                        self.multi_compose = None;
                    }
                } else if edit.select_all {
                    edit.text.clear();
                    edit.cursor = 0;
                    edit.select_all = false;
                    changed = true;
                } else if edit.cursor > 0 {
                    let byte = char_to_byte(&edit.text, edit.cursor - 1);
                    edit.text.remove(byte);
                    edit.cursor -= 1;
                    changed = true;
                }
            }
            KEY_DELETE => {
                if edit.cursor < edit.text.chars().count() {
                    let byte = char_to_byte(&edit.text, edit.cursor);
                    edit.text.remove(byte);
                    changed = true;
                }
            }
            KEY_LEFT => {
                edit.cursor = edit.cursor.saturating_sub(1);
                edit.select_all = false;
            }
            KEY_RIGHT => {
                edit.cursor = (edit.cursor + 1).min(edit.text.chars().count());
                edit.select_all = false;
            }
            KEY_HOME => {
                edit.cursor = 0;
                edit.select_all = false;
            }
            KEY_END => {
                edit.cursor = edit.text.chars().count();
                edit.select_all = false;
            }
            KEY_UP if edit.target == EditTarget::HelpSearch => {
                self.help_scroll = self.help_scroll.saturating_sub(1);
                self.edit = Some(edit);
                self.invalidate_all();
                return;
            }
            KEY_DOWN if edit.target == EditTarget::HelpSearch => {
                self.help_scroll = self.help_scroll.saturating_add(1);
                self.edit = Some(edit);
                self.invalidate_all();
                return;
            }
            KEY_PRIOR if edit.target == EditTarget::HelpSearch => {
                self.help_scroll = self.help_scroll.saturating_sub(3);
                self.edit = Some(edit);
                self.invalidate_all();
                return;
            }
            KEY_NEXT if edit.target == EditTarget::HelpSearch => {
                self.help_scroll = self.help_scroll.saturating_add(3);
                self.edit = Some(edit);
                self.invalidate_all();
                return;
            }
            KEY_UP if edit.target == EditTarget::OpenWithSearch => {
                self.edit = Some(edit);
                self.open_with_move(-1);
                return;
            }
            KEY_DOWN if edit.target == EditTarget::OpenWithSearch => {
                self.edit = Some(edit);
                self.open_with_move(1);
                return;
            }
            KEY_UP if edit.target == EditTarget::Palette => {
                if self.palette.sel > 0 {
                    self.palette.sel -= 1;
                    self.palette_follow();
                    self.invalidate_all();
                }
            }
            KEY_DOWN if edit.target == EditTarget::Palette => {
                if self.palette.sel + 1 < self.palette.matches.len() {
                    self.palette.sel += 1;
                    self.palette_follow();
                    self.invalidate_all();
                }
            }
            _ => {
                if !ctrl {
                    if sym == 0xff20 {
                        self.multi_compose = Some(String::new());
                        self.set_msg("Compose: …", false);
                        changed = true;
                    } else if let Some(mut buf) = self.multi_compose.take() {
                        if let Some(base) = keysym_text_char(sym) {
                            buf.push(base);
                            if let Some(ch) = compose_multi(&buf) {
                                insert_edit_char(&mut edit, ch);
                                changed = true;
                            } else if multi_prefix(&buf) {
                                self.set_msg(&format!("Compose: {buf}"), false);
                                self.multi_compose = Some(buf);
                                changed = true;
                            } else {
                                self.set_msg(&format!("Compose cancelled: {buf}"), true);
                            }
                        } else {
                            self.multi_compose = Some(buf);
                        }
                    } else if let Some(combining) = dead_combining(sym) {
                        self.dead_compose = Some(combining);
                        self.set_msg(&format!("Compose: {}", accent_label(combining)), false);
                        changed = true;
                    } else if let Some(base) = keysym_text_char(sym) {
                        let ch = if let Some(combining) = self.dead_compose.take() {
                            compose_dead(base, combining).unwrap_or(base)
                        } else {
                            base
                        };
                        if insert_edit_char(&mut edit, ch) {
                            changed = true;
                        }
                    }
                }
            }
        }
        let target = edit.target;
        let text = edit.text.clone();
        self.edit = Some(edit);
        if changed {
            self.apply_edit_text(target, text);
        }
        self.invalidate_all();
    }

    /// Insert pasted text at the caret of the focused field. Shared by the
    /// in-process text clipboard and replies from the system clipboard owner,
    /// so both paths replace a selected value and re-run the same filtering.
    fn paste_into_edit(&mut self, pasted: &str) {
        let Some(mut edit) = self.edit.take() else {
            return;
        };
        if edit.select_all {
            edit.text.clear();
            edit.cursor = 0;
            edit.select_all = false;
        }
        let pasted = sanitize_edit_input(pasted);
        let room = MAX_EDIT_CHARS.saturating_sub(edit.text.chars().count());
        let insert: String = pasted.chars().take(room).collect();
        let byte = char_to_byte(&edit.text, edit.cursor);
        edit.text.insert_str(byte, &insert);
        edit.cursor += insert.chars().count();
        let target = edit.target;
        let text = edit.text.clone();
        self.edit = Some(edit);
        self.apply_edit_text(target, text);
        self.invalidate_all();
    }

    fn apply_edit_text(&mut self, target: EditTarget, text: String) {
        match target {
            EditTarget::Filter => {
                if let Some(t) = self.active_tab_mut() {
                    t.filter = text;
                    t.rebuild_view();
                }
            }
            EditTarget::Palette => self.refresh_palette(),
            EditTarget::Search(field) => {
                if let Some(st) = &mut self.search {
                    *st.field_mut(field) = text;
                    st.dirty = true;
                    st.error = None;
                }
            }
            EditTarget::OpenWithSearch => {
                if let Some(st) = &mut self.open_with {
                    st.sel = 0;
                    st.scroll = 0;
                    if matches!(st.page, OpenWithPage::Chooser) {
                        st.query = text;
                    }
                }
                if self
                    .open_with
                    .as_ref()
                    .is_some_and(|s| matches!(s.page, OpenWithPage::AppPicker(_)))
                {
                    self.refresh_open_with_app_picker();
                } else {
                    self.refresh_open_with();
                }
            }
            EditTarget::OpenWithName => {
                if let Some(editor) = self.open_with_editor_mut() {
                    editor.name = text;
                    editor.dirty = true;
                    editor.error = None;
                }
            }
            EditTarget::OpenWithCommand => {
                if let Some(editor) = self.open_with_editor_mut() {
                    editor.command = text;
                    editor.dirty = true;
                    editor.error = None;
                }
            }
            EditTarget::HelpSearch => {
                self.help_query = text;
                // A new query starts at the first section, never at a stale
                // scroll offset from the previous result set.
                self.help_scroll = 0;
            }
            EditTarget::KeyboardSearch => {
                self.settings_ui.kb_search = text;
                self.settings_ui.kb_sel = 0;
                self.settings_ui.kb_scroll = 0;
            }
            EditTarget::BatchPattern => {
                if let Some(b) = &mut self.batch_rename {
                    b.pattern = text;
                }
                self.batch_recompute();
            }
            EditTarget::BatchStart => {
                if let Some(b) = &mut self.batch_rename {
                    b.start = text;
                }
                self.batch_recompute();
            }
            EditTarget::AddNetwork
            | EditTarget::Path
            | EditTarget::BookmarkLabel(_)
            | EditTarget::ThumbPreset(_)
            | EditTarget::TerminalPath
            | EditTarget::Rename
            | EditTarget::NewFolder
            | EditTarget::NewFile
            | EditTarget::Symlink
            | EditTarget::Mode
            | EditTarget::SearchSave
            | EditTarget::CompressZip
            | EditTarget::CompressTarGz
            | EditTarget::CompressTarZst
            | EditTarget::ExtractName
            | EditTarget::ExtractSelectedName
            | EditTarget::TrashRestoreTo
            | EditTarget::WorkspaceSave
            | EditTarget::WorkspaceRestore
            | EditTarget::WorkspaceRename
            | EditTarget::WorkspaceDelete
            | EditTarget::AdminChmod
            | EditTarget::AdminChown
            | EditTarget::AdminRename
            | EditTarget::AdminAcl
            | EditTarget::AdminXattr => {}
        }
    }

    fn overlay_key(&mut self, sym: u32, shift: bool, ctrl: bool) {
        // A conflict card owns Escape and the resolution keys. Without this
        // guard the generic Escape arm would close Settings and lose context.
        if self.settings_ui.cat == KEYBOARD_CAT && self.settings_ui.conflict.is_some() {
            self.keyboard_settings_key(sym, shift, ctrl, false);
            return;
        }
        if self.overlay == Overlay::Settings
            && self.settings_ui.mouse_capture.is_some()
            && sym == KEY_ESCAPE
        {
            self.settings_ui.mouse_capture = None;
            self.set_msg("Mouse button capture cancelled", false);
            self.invalidate_all();
            return;
        }
        match self.overlay {
            Overlay::Palette => {
                if sym == KEY_ESCAPE {
                    self.overlay = Overlay::None;
                }
            }
            Overlay::Settings => match sym {
                KEY_ESCAPE => self.overlay = Overlay::None,
                KEY_TAB => {
                    let cats = settings_categories();
                    self.settings_ui.cat = if shift {
                        (self.settings_ui.cat + cats.len() - 1) % cats.len()
                    } else {
                        (self.settings_ui.cat + 1) % cats.len()
                    };
                    self.settings_ui.focus = 0;
                    self.settings_ui.scroll = 0;
                }
                _ if self.settings_ui.cat == KEYBOARD_CAT => {
                    self.keyboard_settings_key(sym, shift, ctrl, false);
                }
                KEY_UP => {
                    self.settings_ui.focus = self.settings_ui.focus.saturating_sub(1);
                    self.settings_scroll_into_view();
                }
                KEY_DOWN => {
                    let n = settings_rows(self.settings_ui.cat).len();
                    self.settings_ui.focus = (self.settings_ui.focus + 1).min(n.saturating_sub(1));
                    self.settings_scroll_into_view();
                }
                KEY_LEFT | KEY_RIGHT | KEY_RETURN | KEY_SPACE => {
                    let i = self.settings_ui.focus;
                    self.settings_adjust(self.settings_ui.cat, i, matches!(sym, KEY_LEFT));
                }
                _ => {}
            },
            Overlay::Quick => {
                let has_text = self.quick.as_ref().and_then(|q| q.doc.as_ref()).is_some();
                if has_text {
                    match sym {
                        KEY_ESCAPE => {
                            self.overlay = Overlay::None;
                            self.quick = None;
                            return;
                        }
                        KEY_UP | KEY_DOWN => {
                            if let Some(q) = &mut self.quick
                                && let Some(doc) = &q.doc
                            {
                                let n = doc.lines.len().saturating_sub(1);
                                let step: isize = if sym == KEY_UP { -1 } else { 1 };
                                let cur = q.sel.map(|(_, b)| b).unwrap_or(0);
                                let next = cur.saturating_add_signed(step).min(n);
                                q.sel = Some(match (shift, q.sel) {
                                    (true, Some((a, _))) => (a, next),
                                    _ => (next, next),
                                });
                                if next < q.scroll {
                                    q.scroll = next;
                                } else if next >= q.scroll + 40 {
                                    q.scroll = next.saturating_sub(30);
                                }
                            }
                            self.invalidate_all();
                        }
                        KEY_PRIOR => self.quick_scroll(-20),
                        KEY_NEXT => self.quick_scroll(20),
                        KEY_HOME => {
                            if let Some(q) = &mut self.quick {
                                q.scroll = 0;
                                q.sel = None;
                            }
                            self.invalidate_all();
                        }
                        KEY_END => {
                            if let Some(q) = &mut self.quick {
                                let n = q.doc.as_ref().map(|d| d.lines.len()).unwrap_or(0);
                                q.scroll = n.saturating_sub(1);
                            }
                            self.invalidate_all();
                        }
                        0x61 if ctrl => {
                            if let Some(q) = &mut self.quick
                                && let Some(doc) = &q.doc
                            {
                                q.sel = Some((0, doc.lines.len().saturating_sub(1)));
                            }
                            self.invalidate_all();
                        }
                        0x63 if ctrl => self.quick_copy(),
                        0x78 => self.toggle_hex(),
                        0x74 => {
                            if let Some(q) = &mut self.quick
                                && let Some(doc) = &q.doc
                                && doc.kind == crate::textview::Kind::Json
                            {
                                q.json_tree = !q.json_tree;
                                q.scroll = 0;
                                q.sel = None;
                            }
                            self.invalidate_all();
                        }
                        0x72 => {
                            if let Some(q) = &mut self.quick
                                && let Some(doc) = &q.doc
                                && doc.toggleable
                            {
                                q.raw = !q.raw;
                                q.scroll = 0;
                                q.sel = None;
                            }
                            self.invalidate_all();
                        }
                        KEY_LEFT => self.quick_step(-1),
                        KEY_RIGHT => self.quick_step(1),
                        KEY_RETURN => self.run_command(Cmd::OpenExternal),
                        _ => {}
                    }
                } else {
                    match sym {
                        KEY_ESCAPE | KEY_SPACE => {
                            self.overlay = Overlay::None;
                            self.quick = None;
                        }
                        KEY_LEFT if shift => {
                            if let Some(q) = &mut self.quick {
                                q.pan.0 -= 20;
                            }
                            self.invalidate_all();
                        }
                        KEY_RIGHT if shift => {
                            if let Some(q) = &mut self.quick {
                                q.pan.0 += 20;
                            }
                            self.invalidate_all();
                        }
                        KEY_UP if shift => {
                            if let Some(q) = &mut self.quick {
                                q.pan.1 -= 20;
                            }
                            self.invalidate_all();
                        }
                        KEY_DOWN if shift => {
                            if let Some(q) = &mut self.quick {
                                q.pan.1 += 20;
                            }
                            self.invalidate_all();
                        }
                        KEY_LEFT => self.quick_step(-1),
                        KEY_RIGHT => self.quick_step(1),
                        0x2b | 0x3d => {
                            if let Some(q) = &mut self.quick {
                                q.zoom = (q.zoom * 1.25).min(8.0);
                            }
                            self.invalidate_all();
                        }
                        0x2d => {
                            if let Some(q) = &mut self.quick {
                                q.zoom = (q.zoom / 1.25).max(0.1);
                            }
                            self.invalidate_all();
                        }
                        0x30 => {
                            if let Some(q) = &mut self.quick {
                                q.zoom = 1.0;
                                q.pan = (0, 0);
                            }
                            self.invalidate_all();
                        }
                        0x72 => self.rotate_quick(),
                        0x78 => self.toggle_hex(),
                        KEY_RETURN => self.run_command(Cmd::OpenExternal),
                        _ => {}
                    }
                }
            }
            Overlay::About => match sym {
                KEY_ESCAPE => self.close_about(),
                KEY_TAB => {
                    let next = self
                        .about
                        .as_ref()
                        .map(|a| a.focus)
                        .unwrap_or(AboutFocus::List);
                    let focus = if shift { next.prev() } else { next.next() };
                    if let Some(a) = &mut self.about {
                        a.focus = focus;
                    }
                    self.invalidate_all();
                }
                KEY_UP => {
                    if self
                        .about
                        .as_ref()
                        .is_some_and(|a| a.focus == AboutFocus::List)
                    {
                        self.about_move(-1);
                    }
                }
                KEY_DOWN => {
                    if self
                        .about
                        .as_ref()
                        .is_some_and(|a| a.focus == AboutFocus::List)
                    {
                        self.about_move(1);
                    }
                }
                KEY_PRIOR => self.about_page(-1),
                KEY_NEXT => self.about_page(1),
                KEY_HOME => {
                    let rows = self.about_layout().visible_rows();
                    if let Some(a) = &mut self.about {
                        a.home(rows);
                    }
                    self.invalidate_all();
                }
                KEY_END => {
                    let rows = self.about_layout().visible_rows();
                    if let Some(a) = &mut self.about {
                        a.end(rows);
                    }
                    self.invalidate_all();
                }
                KEY_RETURN | KEY_SPACE => self.about_activate(),
                0x63 if ctrl => self.about_copy_row(),
                _ => {}
            },
            Overlay::Props => {
                if sym == KEY_ESCAPE || sym == KEY_SPACE {
                    self.overlay = Overlay::None;
                    self.props = None;
                } else if sym == 0x63 {
                    self.compute_checksum();
                }
            }
            Overlay::Help | Overlay::Diagnostics => {
                if sym == KEY_ESCAPE || sym == KEY_SPACE {
                    self.overlay = Overlay::None;
                    self.props = None;
                }
            }
            Overlay::Confirm => match sym {
                KEY_ESCAPE => {
                    self.confirm = None;
                    self.overlay = Overlay::None;
                }
                KEY_RETURN => {
                    if let Some(c) = self.confirm.take() {
                        self.run_confirmed(c);
                    }
                }
                _ => {}
            },
            Overlay::Conflict => match sym {
                KEY_ESCAPE => self.answer_conflict(crate::ops::Policy::Cancel),
                _ => {
                    let ch = char::from_u32(sym).map(|c| c.to_ascii_lowercase());
                    match ch {
                        Some('r') => self.answer_conflict(if shift {
                            crate::ops::Policy::ReplaceAll
                        } else {
                            crate::ops::Policy::Replace
                        }),
                        Some('s') => self.answer_conflict(if shift {
                            crate::ops::Policy::SkipAll
                        } else {
                            crate::ops::Policy::Skip
                        }),
                        Some('k') => self.answer_conflict(if shift {
                            crate::ops::Policy::KeepBothAll
                        } else {
                            crate::ops::Policy::KeepBoth
                        }),
                        _ => {}
                    }
                }
            },
            Overlay::Operation => {
                if self.report.is_some() {
                    match sym {
                        KEY_ESCAPE => {
                            self.report = None;
                            self.overlay = Overlay::None;
                            self.start_next_queued();
                            self.invalidate_all();
                        }
                        KEY_UP => {
                            if let Some(report) = &mut self.report {
                                report.scroll = report.scroll.saturating_sub(1);
                            }
                            self.invalidate_all();
                        }
                        KEY_DOWN => {
                            if let Some(report) = &mut self.report {
                                report.scroll += 1;
                            }
                            self.invalidate_all();
                        }
                        0x72 => self.retry_failed(),
                        _ => {}
                    }
                } else if sym == KEY_ESCAPE
                    && let Some(p) = &self.progress
                {
                    p.handle
                        .cancel
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            Overlay::BatchRename => match sym {
                KEY_ESCAPE => self.batch_cancel(),
                KEY_TAB => self.batch_focus_next(shift),
                KEY_UP => self.batch_move(-1),
                KEY_DOWN => self.batch_move(1),
                KEY_RETURN => match self.batch_rename.as_ref().map(|b| b.focus) {
                    Some(BatchFocus::Pattern) => {
                        let pattern = self
                            .batch_rename
                            .as_ref()
                            .map(|b| b.pattern.clone())
                            .unwrap_or_default();
                        self.start_edit_with_text(EditTarget::BatchPattern, pattern);
                    }
                    Some(BatchFocus::Start) => {
                        let start = self
                            .batch_rename
                            .as_ref()
                            .map(|b| b.start.clone())
                            .unwrap_or_default();
                        self.start_edit_with_text(EditTarget::BatchStart, start);
                    }
                    Some(BatchFocus::Preserve) => self.batch_toggle_preserve(),
                    _ => self.batch_commit(),
                },
                KEY_SPACE
                    if self.batch_rename.as_ref().map(|b| b.focus)
                        == Some(BatchFocus::Preserve) =>
                {
                    self.batch_toggle_preserve()
                }
                _ => {}
            },
            Overlay::Trash => match sym {
                KEY_ESCAPE => {
                    self.overlay = Overlay::None;
                    self.trash = None;
                }
                KEY_UP => {
                    if let Some(t) = &mut self.trash {
                        t.sel = t.sel.saturating_sub(1);
                        if t.sel < t.scroll {
                            t.scroll = t.sel;
                        }
                    }
                }
                KEY_DOWN => {
                    if let Some(t) = &mut self.trash {
                        if t.sel + 1 < t.entries.len() {
                            t.sel += 1;
                        }
                        if t.sel >= t.scroll + 10 {
                            t.scroll = t.sel + 1 - 10;
                        }
                    }
                }
                KEY_RETURN => self.restore_trash_selected(),
                KEY_DELETE => self.confirm_delete_trash(),
                _ => {}
            },
            Overlay::Discovery => match sym {
                KEY_ESCAPE => self.close_discovery(),
                KEY_UP => self.discovery_move(-1),
                KEY_DOWN => self.discovery_move(1),
                KEY_RETURN => self.discovery_choose(),
                _ => {}
            },
            Overlay::Search if self.search.as_ref().is_some_and(|st| st.show_saved) => match sym {
                KEY_ESCAPE => {
                    if let Some(st) = &mut self.search {
                        st.show_saved = false;
                    }
                    self.invalidate_all();
                }
                KEY_UP => {
                    if let Some(st) = &mut self.search {
                        st.saved_sel = st.saved_sel.saturating_sub(1);
                    }
                    self.invalidate_all();
                }
                KEY_DOWN => {
                    if let Some(st) = &mut self.search {
                        st.saved_sel = (st.saved_sel + 1).min(st.saved.len().saturating_sub(1));
                    }
                    self.invalidate_all();
                }
                KEY_RETURN => self.apply_saved_search(),
                _ => {}
            },
            Overlay::Search => match sym {
                KEY_ESCAPE => self.close_search(),
                KEY_TAB => self.search_cycle(if shift { -1 } else { 1 }),
                KEY_UP => self.search_move(-1),
                KEY_DOWN => self.search_move(1),
                KEY_PRIOR => {
                    let page = self.search_layout().result_rows.len().max(1) as isize;
                    self.search_move(-page);
                }
                KEY_NEXT => {
                    let page = self.search_layout().result_rows.len().max(1) as isize;
                    self.search_move(page);
                }
                0x13 if ctrl => {
                    self.start_edit_with_text(EditTarget::SearchSave, String::new());
                }
                0x0f if ctrl => {
                    if let Some(st) = &mut self.search {
                        st.show_saved = !st.show_saved;
                        st.saved_sel = st.saved_sel.min(st.saved.len().saturating_sub(1));
                    }
                    self.invalidate_all();
                }
                KEY_RETURN => self.search_activate_focus(),
                KEY_SPACE => {
                    if self.search.as_ref().map(|s| s.focus) == Some(SearchFocus::Results) {
                        if let Some(st) = &mut self.search {
                            st.toggle_selected();
                        }
                        self.invalidate_all();
                    } else {
                        self.search_activate_focus();
                    }
                }
                0x01 if ctrl => {
                    if let Some(st) = &mut self.search {
                        st.select_all_results();
                    }
                    self.invalidate_all();
                }
                0x03 if ctrl => self.search_copy_selected(),
                KEY_DELETE => self.search_trash_selected(),
                // Typing while a checkbox, button or the result list has focus
                // must not be swallowed: return to the primary query field and
                // feed the same key through the shared editor.
                sym if !ctrl && ((0x20..0x7f).contains(&sym) || sym == KEY_BACKSPACE) => {
                    let field = if self.search.as_ref().map(|s| s.mode) == Some(SearchMode::Simple)
                    {
                        SearchFocus::SimpleQuery
                    } else {
                        SearchFocus::AdvName
                    };
                    self.focus_search(field);
                    self.key(sym, shift, ctrl, false, false, false);
                }
                _ => {}
            },
            Overlay::OpenWith => self.open_with_key(sym, shift, ctrl),
            Overlay::ActionPick => match sym {
                KEY_ESCAPE => {
                    self.action_pick = None;
                    self.overlay = Overlay::None;
                }
                KEY_UP => {
                    if let Some(a) = &mut self.action_pick {
                        a.sel = a.sel.saturating_sub(1);
                        a.scroll = a.scroll.min(a.sel);
                    }
                }
                KEY_DOWN => {
                    let n = self.action_pick_list().len();
                    if let Some(a) = &mut self.action_pick {
                        a.sel = (a.sel + 1).min(n.saturating_sub(1));
                        if a.sel >= a.scroll + 10 {
                            a.scroll = a.sel + 1 - 10;
                        }
                    }
                }
                KEY_RETURN => {
                    if let Some(a) = self.action_pick.take() {
                        self.choose_action(a.sel);
                    }
                }
                _ => {}
            },
            Overlay::ArchiveList => match sym {
                KEY_ESCAPE => self.close_archive(),
                KEY_UP => self.archive_move(-1),
                KEY_DOWN => self.archive_move(1),
                KEY_PRIOR => self.archive_move(-10),
                KEY_NEXT => self.archive_move(10),
                KEY_HOME => {
                    if let Some(a) = self.archive_list.as_mut() {
                        a.sel = 0;
                        a.scroll = 0;
                    }
                    self.archive_request_preview();
                    self.invalidate_all();
                }
                KEY_END => {
                    if let Some(a) = self.archive_list.as_mut() {
                        a.sel = a.children.len().saturating_sub(1);
                        a.scroll = a.sel.saturating_sub(9);
                    }
                    self.archive_request_preview();
                    self.invalidate_all();
                }
                KEY_RETURN => self.archive_enter(),
                KEY_BACKSPACE | KEY_LEFT => self.archive_up(),
                0x65 => self.archive_extract_selected(),
                KEY_SPACE => self.archive_request_preview(),
                _ => {}
            },
            Overlay::Menu => match sym {
                KEY_ESCAPE | KEY_F10 => self.overlay = Overlay::None,
                KEY_UP => self.menu.sel = self.menu.sel.saturating_sub(1),
                KEY_DOWN => {
                    self.menu.sel = (self.menu.sel + 1).min(self.menu_entries().len() - 1);
                }
                KEY_RETURN => {
                    let entries = self.menu_entries();
                    let cmd = entries[self.menu.sel.min(entries.len() - 1)].0;
                    self.overlay = Overlay::None;
                    self.run_command(cmd);
                }
                _ => {}
            },
            Overlay::None => {
                let _ = (shift, ctrl);
            }
        }
        self.invalidate_all();
    }

    // ------------------------------------------------- keyboard settings

    pub fn keyboard_visible_cmds(&self) -> Vec<Cmd> {
        let q = self.settings_ui.kb_search.to_lowercase();
        commands::COMMANDS
            .iter()
            .filter(|c| {
                let chords = self.keymap.effective(c.id);
                let assigned = !chords.is_empty();
                let keep = match self.settings_ui.kb_show {
                    KeyboardFilter::All => true,
                    KeyboardFilter::Assigned => assigned,
                    KeyboardFilter::Unassigned => !assigned,
                    KeyboardFilter::Modified => self.keymap.is_customized(c.id),
                };
                if !keep {
                    return false;
                }
                if let Some(cat) = self.settings_ui.kb_category
                    && c.category != cat
                {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                let shortcuts = chords
                    .iter()
                    .map(|c| c.display())
                    .collect::<Vec<_>>()
                    .join(" ");
                let haystack = format!(
                    "{} {} {} {} {}",
                    c.label,
                    c.desc,
                    c.category.label(),
                    c.key,
                    shortcuts
                )
                .to_lowercase();
                haystack.contains(&q)
            })
            .map(|c| c.id)
            .collect()
    }

    pub fn keyboard_profile_rects(&self, body: Rect) -> Vec<(Profile, Rect)> {
        let gap = 8;
        let w = (body.w - gap * 3) / 4;
        Profile::ALL
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                (
                    p,
                    Rect::new(body.x + i as i32 * (w + gap), body.y + 60, w, 50),
                )
            })
            .collect()
    }

    pub fn keyboard_search_rect(&self, body: Rect) -> Rect {
        Rect::new(body.x, body.y + 122, body.w, 34)
    }

    pub fn keyboard_filter_rects(&self, body: Rect) -> Vec<(KeyboardFilter, Rect)> {
        let all = [
            KeyboardFilter::All,
            KeyboardFilter::Assigned,
            KeyboardFilter::Unassigned,
            KeyboardFilter::Modified,
        ];
        let mut x = body.x;
        all.iter()
            .map(|&f| {
                let label = f.label();
                let w = (label.len() as i32 * 8 + 30).max(74);
                let r = Rect::new(x, body.y + 164, w, 26);
                x += w + 6;
                (f, r)
            })
            .collect()
    }

    pub fn keyboard_category_rect(&self, body: Rect) -> Rect {
        let filters = self.keyboard_filter_rects(body);
        let x = filters
            .last()
            .map(|(_, r)| r.right() + 12)
            .unwrap_or(body.x);
        Rect::new(x, body.y + 164, 190, 26)
    }

    pub fn keyboard_list_geometry(&self, body: Rect) -> (usize, Vec<Rect>) {
        let top = body.y + 202;
        let bottom = body.bottom() - 100;
        let cap = (((bottom - top) / 36).max(1)) as usize;
        let total = self.keyboard_visible_cmds().len();
        let start = self.settings_ui.kb_scroll.min(total.saturating_sub(cap));
        let rects = (0..(total - start).min(cap))
            .map(|i| Rect::new(body.x, top + i as i32 * 36, body.w, 34))
            .collect();
        (start, rects)
    }

    pub fn keyboard_action_rects(&self, body: Rect) -> [Rect; 4] {
        let y = body.bottom() - 72;
        let w = (body.w - 112 - 18) / 4;
        [
            Rect::new(body.x, y, w, 28),
            Rect::new(body.x + (w + 6), y, w, 28),
            Rect::new(body.x + (w + 6) * 2, y, w, 28),
            Rect::new(body.x + (w + 6) * 3, y, w, 28),
        ]
    }

    pub fn keyboard_capture_rect(&self, body: Rect) -> Rect {
        let w = 460.min(body.w - 20);
        Rect::new(body.x + (body.w - w) / 2, body.y + 120, w, 190)
    }

    pub fn keyboard_conflict_rect(&self, body: Rect) -> Rect {
        let w = 500.min(body.w - 20);
        Rect::new(body.x + (body.w - w) / 2, body.y + 130, w, 184)
    }

    fn keyboard_current_cmd(&self) -> Option<Cmd> {
        let cmds = self.keyboard_visible_cmds();
        cmds.get(self.settings_ui.kb_sel.min(cmds.len().saturating_sub(1)))
            .copied()
    }

    fn keyboard_settings_key(&mut self, sym: u32, shift: bool, ctrl: bool, alt: bool) {
        if let Some(conflict) = self.settings_ui.conflict {
            match char::from_u32(sym).map(|c| c.to_ascii_lowercase()) {
                Some('r') | Some('\r') => self.keyboard_replace_conflict(),
                Some('c') => {
                    self.settings_ui.conflict = None;
                    self.keyboard_capture_start(KeyboardCapture::Replace(
                        conflict.cmd,
                        conflict.slot.unwrap_or(usize::MAX),
                    ));
                }
                Some('\u{1b}') => self.settings_ui.conflict = None,
                _ => {}
            }
            self.invalidate_all();
            return;
        }
        if let Some(cap) = self.settings_ui.capture {
            // Handled before this method by `key`; kept for direct callers.
            let _ = cap;
            return;
        }
        let n = self.keyboard_visible_cmds().len();
        match sym {
            KEY_ESCAPE => {
                self.overlay = Overlay::None;
                return;
            }
            KEY_UP => {
                self.settings_ui.kb_sel = self.settings_ui.kb_sel.saturating_sub(1);
            }
            KEY_DOWN => {
                if n > 0 {
                    self.settings_ui.kb_sel = (self.settings_ui.kb_sel + 1).min(n - 1);
                }
            }
            KEY_LEFT => {
                self.settings_ui.kb_shortcut = self.settings_ui.kb_shortcut.saturating_sub(1);
            }
            KEY_RIGHT => {
                if let Some(cmd) = self.keyboard_current_cmd() {
                    let len = self.keymap.effective(cmd).len();
                    if len > 0 {
                        self.settings_ui.kb_shortcut =
                            (self.settings_ui.kb_shortcut + 1).min(len - 1);
                    }
                }
            }
            KEY_RETURN => {
                if let Some(cmd) = self.keyboard_current_cmd() {
                    let slot = self.settings_ui.kb_shortcut;
                    self.keyboard_capture_start(KeyboardCapture::Replace(cmd, slot));
                }
            }
            _ => {
                let Some(ch) = char::from_u32(sym) else {
                    return;
                };
                if ctrl {
                    return;
                }
                match ch {
                    '/' => {
                        self.start_edit(EditTarget::KeyboardSearch);
                    }
                    'a' => {
                        if let Some(cmd) = self.keyboard_current_cmd() {
                            self.keyboard_capture_start(KeyboardCapture::Add(cmd));
                        }
                    }
                    'd' => self.keyboard_remove_selected(),
                    'r' if !shift => self.keyboard_reset_command(),
                    'R' | 'r' => self.keyboard_reset_all(),
                    'p' => {
                        let i = Profile::ALL
                            .iter()
                            .position(|&p| p == self.keymap.profile)
                            .unwrap_or(0);
                        let next = Profile::ALL[(i + 1) % Profile::ALL.len()];
                        self.keymap.set_profile(next);
                        self.save_keymap();
                    }
                    'f' => {
                        self.settings_ui.kb_show = self.settings_ui.kb_show.next();
                        self.settings_ui.kb_sel = 0;
                    }
                    'c' => {
                        self.settings_ui.kb_category = match self.settings_ui.kb_category {
                            None => Some(commands::Category::ORDER[0]),
                            Some(cat) => {
                                let i = commands::Category::ORDER
                                    .iter()
                                    .position(|&c| c == cat)
                                    .unwrap_or(0);
                                commands::Category::ORDER.get(i + 1).copied()
                            }
                        };
                        self.settings_ui.kb_sel = 0;
                        self.settings_ui.kb_scroll = 0;
                    }
                    'x' => self.keyboard_export(),
                    'i' => self.keyboard_import(),
                    _ => {}
                }
            }
        }
        let n = self.keyboard_visible_cmds().len();
        if n > 0 {
            self.settings_ui.kb_sel = self.settings_ui.kb_sel.min(n - 1);
        }
        let r = self.settings_rect();
        let (_, _, body) = self.settings_geometry(r);
        let (start, rects) = self.keyboard_list_geometry(body);
        let cap = rects.len().max(1);
        if self.settings_ui.kb_sel < start {
            self.settings_ui.kb_scroll = self.settings_ui.kb_sel;
        } else if self.settings_ui.kb_sel >= start + cap {
            self.settings_ui.kb_scroll = self.settings_ui.kb_sel + 1 - cap;
        }
        let _ = alt;
        self.invalidate_all();
    }

    fn keyboard_capture_start(&mut self, capture: KeyboardCapture) {
        self.settings_ui.capture = Some(capture);
        self.settings_ui.conflict = None;
        self.edit = None;
        self.invalidate_all();
    }

    fn capture_key(
        &mut self,
        capture: KeyboardCapture,
        sym: u32,
        shift: bool,
        ctrl: bool,
        alt: bool,
        super_: bool,
    ) {
        // Pure modifiers cannot be a shortcut. Escape is an intentional cancel
        // in the capture field; the screen offers a separate "Assign Escape"
        // control so Escape itself is still assignable.
        const MODIFIERS: [u32; 12] = [
            0xffe1, 0xffe2, 0xffe3, 0xffe4, 0xffe7, 0xffe8, 0xffe9, 0xffea, 0xffeb, 0xffec, 0xffed,
            0xffee,
        ];
        if MODIFIERS.contains(&sym) {
            return;
        }
        if sym == KEY_ESCAPE {
            self.settings_ui.capture = None;
            self.invalidate_all();
            return;
        }
        let Some(chord) = keymap::from_x11(sym, shift, ctrl, alt, super_) else {
            return;
        };
        if chord.is_modifier_only() {
            return;
        }
        self.keyboard_apply_capture(capture, chord);
    }

    fn keyboard_assign_escape(&mut self) {
        if let Some(capture) = self.settings_ui.capture {
            self.keyboard_apply_capture(capture, Chord::new(keymap::Key::Escape));
        }
    }

    fn keyboard_apply_capture(&mut self, capture: KeyboardCapture, chord: Chord) {
        let (cmd, slot) = match capture {
            KeyboardCapture::Replace(cmd, slot) => (cmd, Some(slot)),
            KeyboardCapture::Add(cmd) => (cmd, None),
        };
        if let Some(other) = self.keymap.conflict(cmd, chord) {
            self.settings_ui.conflict = Some(KeyboardConflict {
                cmd,
                chord,
                other,
                slot,
            });
            self.settings_ui.capture = None;
            self.invalidate_all();
            return;
        }
        let mut chords = self.keymap.effective(cmd).to_vec();
        match slot {
            Some(i) if i < chords.len() => chords[i] = chord,
            _ => {
                if !chords.contains(&chord) {
                    chords.push(chord);
                }
            }
        }
        self.keymap.set_override(cmd, chords);
        self.settings_ui.capture = None;
        self.settings_ui.conflict = None;
        self.save_keymap();
        self.set_msg(
            &format!(
                "{}: {}",
                commands::command(cmd).label,
                self.keymap
                    .effective(cmd)
                    .iter()
                    .map(Chord::display)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            false,
        );
        self.invalidate_all();
    }

    fn keyboard_replace_conflict(&mut self) {
        let Some(conflict) = self.settings_ui.conflict.take() else {
            return;
        };
        // Remove the chord from the previous owner first, then assign it. This
        // never silently leaves two commands sharing the same listing shortcut.
        let mut other = self.keymap.effective(conflict.other).to_vec();
        other.retain(|c| *c != conflict.chord);
        self.keymap.set_override(conflict.other, other);
        self.keyboard_apply_capture(
            KeyboardCapture::Replace(conflict.cmd, conflict.slot.unwrap_or(usize::MAX)),
            conflict.chord,
        );
        self.save_keymap();
        self.invalidate_all();
    }

    fn keyboard_remove_selected(&mut self) {
        let Some(cmd) = self.keyboard_current_cmd() else {
            return;
        };
        let mut chords = self.keymap.effective(cmd).to_vec();
        if chords.is_empty() {
            return;
        }
        let i = self.settings_ui.kb_shortcut.min(chords.len() - 1);
        chords.remove(i);
        self.keymap.set_override(cmd, chords);
        self.settings_ui.kb_shortcut = self.settings_ui.kb_shortcut.saturating_sub(1);
        self.save_keymap();
        self.set_msg(
            &format!("{} unassigned", commands::command(cmd).label),
            false,
        );
        self.invalidate_all();
    }

    fn keyboard_reset_command(&mut self) {
        let Some(cmd) = self.keyboard_current_cmd() else {
            return;
        };
        self.keymap.clear_override(cmd);
        self.settings_ui.kb_shortcut = 0;
        self.save_keymap();
        self.set_msg(
            &format!("{} reset to profile defaults", commands::command(cmd).label),
            false,
        );
        self.invalidate_all();
    }

    fn keyboard_reset_all(&mut self) {
        // Two presses within three seconds: a lightweight, keyboard-accessible
        // confirmation for a potentially destructive configuration change.
        let now = Instant::now();
        if let Some(at) = self.settings_ui.reset_arm
            && at.elapsed() < Duration::from_secs(3)
        {
            self.keymap.reset_all();
            self.settings_ui.reset_arm = None;
            self.save_keymap();
            self.set_msg("All shortcuts reset to profile defaults", false);
        } else {
            self.settings_ui.reset_arm = Some(now);
            self.set_msg("Press R again to reset all shortcuts", false);
        }
        self.invalidate_all();
    }

    fn keyboard_export(&mut self) {
        let path = crate::config::config_dir().join("keyboard-shortcuts");
        match crate::config::atomic_write(&path, self.keymap.export().as_bytes()) {
            Ok(()) => self.set_msg(&format!("Shortcuts exported to {}", path.display()), false),
            Err(e) => self.set_msg(&format!("cannot export shortcuts: {e}"), true),
        }
    }

    fn keyboard_import(&mut self) {
        let path = crate::config::config_dir().join("keyboard-shortcuts");
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                self.set_msg(&format!("cannot read {}: {e}", path.display()), true);
                return;
            }
        };
        match Keymap::import(&text) {
            Ok((profile, base, overrides)) => {
                // Validate the imported map before touching the live one.
                let candidate = Keymap::new(profile, base, overrides.clone());
                let conflicts = candidate.ambiguities();
                if !conflicts.is_empty() {
                    let (chord, a, b) = &conflicts[0];
                    self.set_msg(
                        &format!(
                            "import rejected: {} is assigned to {} and {}",
                            chord.display(),
                            commands::command(*a).label,
                            commands::command(*b).label
                        ),
                        true,
                    );
                    return;
                }
                self.keymap = candidate;
                self.save_keymap();
                self.set_msg("Shortcuts imported", false);
            }
            Err(e) => self.set_msg(&format!("import rejected: {e}"), true),
        }
        self.invalidate_all();
    }

    fn save_keymap(&mut self) {
        self.cfg.set_keymap(&self.keymap);
        self.save_config();
        self.invalidate_all();
    }

    fn quick_step(&mut self, d: i32) {
        let Some(q) = &self.quick else { return };
        let key = q.tab_key;
        let Some(tab) = self.tab_by_key(key) else {
            return;
        };
        if tab.len() == 0 {
            return;
        }
        let cur = tab
            .view
            .iter()
            .position(|&e| e == q.entry)
            .unwrap_or(tab.sel);
        let next = (cur as i32 + d).clamp(0, tab.len() as i32 - 1) as usize;
        let entry = tab.entry(next);
        if let Some(pane_id) = self.pane_of_tab(key) {
            self.focus_pane(pane_id);
            self.set_cursor(pane_id, next, false);
        }
        let text_nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        if let Some(q) = &mut self.quick {
            q.entry = entry;
            q.text = None;
            q.text_nonce = text_nonce;
            q.zoom = 1.0;
            q.pan = (0, 0);
            q.rotation = 0;
            q.rotated = None;
            q.hex = false;
        }
        self.request_quick_text();
        self.invalidate_all();
    }

    fn request_quick_text(&mut self) {
        let Some(q) = &self.quick else { return };
        let key = q.tab_key;
        let entry = q.entry;
        let nonce = q.text_nonce;
        let Some(tab) = self.tab_by_key(key) else {
            return;
        };
        if tab.len() == 0 {
            return;
        }
        let pos = tab.view.iter().position(|&e| e == entry).unwrap_or(tab.sel);
        let ext = tab.ext(pos).to_ascii_lowercase();
        if is_image_ext(&ext)
            || is_video_ext(&ext)
            || tab.is_dir(pos)
            || tab.dtype(pos) == millscale_io::DT_LNK
        {
            return;
        }
        let Some(path) = tab.source_path(pos) else {
            return;
        };
        let tab_gen = tab.generation;
        let ok = self.work.text(TextReq {
            key,
            generation: tab_gen,
            nonce,
            path,
            max_bytes: 512 * 1024,
            hex: false,
        });
        if !ok
            && let Some(q) = &mut self.quick
            && q.text_nonce == nonce
        {
            q.text = Some(Err("text preview queue is busy".into()));
        }
    }

    fn request_hex(&mut self) {
        let Some(q) = &self.quick else { return };
        let key = q.tab_key;
        let entry = q.entry;
        let nonce = q.text_nonce;
        let Some(tab) = self.tab_by_key(key) else {
            return;
        };
        if tab.len() == 0 {
            return;
        }
        let pos = tab.view.iter().position(|&e| e == entry).unwrap_or(tab.sel);
        if tab.is_dir(pos) {
            return;
        }
        let Some(path) = tab.source_path(pos) else {
            return;
        };
        let tab_gen = tab.generation;
        let ok = self.work.text(TextReq {
            key,
            generation: tab_gen,
            nonce,
            path,
            max_bytes: 64 * 1024,
            hex: true,
        });
        if !ok
            && let Some(q) = &mut self.quick
            && q.text_nonce == nonce
        {
            q.text = Some(Err("hex preview queue is busy".into()));
        }
    }

    fn toggle_hex(&mut self) {
        let Some(q) = &mut self.quick else { return };
        let nonce = q.text_nonce.wrapping_add(1).max(1);
        q.text_nonce = nonce;
        q.text = None;
        q.doc = None;
        q.scroll = 0;
        q.sel = None;
        let hex = !q.hex;
        q.hex = hex;
        if hex {
            self.request_hex();
        } else {
            self.request_quick_text();
        }
        self.invalidate_all();
    }

    fn rotate_quick(&mut self) {
        let Some(q) = &self.quick else { return };
        let key = q.tab_key;
        let entry = q.entry;
        let Some(tab) = self.tab_by_key(key) else {
            return;
        };
        let pos = tab.view.iter().position(|&e| e == entry).unwrap_or(tab.sel);
        let _pos = pos;
        let source = if tab.preview_entry == Some(entry as usize) {
            tab.preview_img.as_ref()
        } else {
            tab.thumb_px(entry as usize)
        };
        let Some((px, w, h)) = source else { return };
        let (src, sw, sh) = if let Some((buf, bw, bh)) = &q.rotated {
            (buf.clone(), *bw, *bh)
        } else {
            (px.to_vec(), *w, *h)
        };
        let (buf, bw, bh) = rotate_pixels(&src, sw, sh, 1);
        if let Some(q) = &mut self.quick {
            q.rotation = (q.rotation + 1) % 4;
            q.rotated = Some((buf, bw, bh));
        }
        self.invalidate_all();
    }

    fn overlay_click(&mut self, x: i32, y: i32, _ctrl: bool) {
        match self.overlay {
            Overlay::Palette => {
                let r = self.palette_rect();
                if self.point_in_close(x, y) || !r.contains(x, y) {
                    self.overlay = Overlay::None;
                    self.edit = None;
                    self.invalidate_all();
                    return;
                }
                for (i, rr) in self.palette_row_rects(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        self.palette.sel = self.palette.scroll + i;
                        self.edit = None;
                        self.run_palette_selection();
                        self.invalidate_all();
                        return;
                    }
                }
                // Clicking the query box keeps the palette's own inline editor
                // focused instead of letting the click fall through.
                let query = self.palette_query_rect(r);
                if query.contains(x, y) {
                    if let Some(e) = &mut self.edit
                        && e.target == EditTarget::Palette
                    {
                        e.select_all = false;
                    }
                    self.invalidate_all();
                }
            }
            Overlay::Settings => self.settings_click(x, y),
            Overlay::Quick => self.quick_click(x, y),
            Overlay::About => self.about_click(x, y),
            Overlay::Help => {
                let r = self.help_rect();
                if self.point_in_close(x, y) || !r.contains(x, y) {
                    self.overlay = Overlay::None;
                    self.edit = None;
                    self.invalidate_all();
                    return;
                }
                let search = self.help_search_rect(r);
                if !self.help_query.is_empty()
                    && Rect::new(search.right() - 32, search.y, 32, search.h).contains(x, y)
                {
                    self.help_query.clear();
                    self.help_scroll = 0;
                    if let Some(e) = &mut self.edit
                        && e.target == EditTarget::HelpSearch
                    {
                        e.text.clear();
                        e.cursor = 0;
                        e.saved.clear();
                        e.select_all = false;
                    }
                    self.invalidate_all();
                    return;
                }
                if search.contains(x, y) {
                    self.edit = Some(Edit {
                        target: EditTarget::HelpSearch,
                        text: self.help_query.clone(),
                        cursor: self.help_query.chars().count(),
                        saved: self.help_query.clone(),
                        select_all: false,
                    });
                    self.invalidate_all();
                    return;
                }
                let customize = self.help_customize_rect(r);
                if customize.contains(x, y) {
                    self.overlay = Overlay::Settings;
                    self.settings_ui = SettingsUi::default();
                    self.settings_ui.cat = KEYBOARD_CAT;
                    self.edit = None;
                    self.invalidate_all();
                }
            }
            Overlay::Props | Overlay::Diagnostics => {
                let r = if self.overlay == Overlay::Props {
                    self.props_rect()
                } else {
                    self.diagnostics_rect()
                };
                if self.point_in_close(x, y) || !r.contains(x, y) {
                    self.overlay = Overlay::None;
                    self.props = None;
                    self.show_metrics = false;
                    self.invalidate_all();
                }
            }
            Overlay::Confirm => {
                let r = self.confirm_rect();
                let buttons = self.confirm_buttons(r);
                if buttons[0].contains(x, y) || buttons[1].contains(x, y) {
                    if buttons[1].contains(x, y) {
                        if let Some(c) = self.confirm.take() {
                            self.run_confirmed(c);
                        }
                    } else {
                        self.confirm = None;
                        self.overlay = Overlay::None;
                    }
                    self.invalidate_all();
                }
            }
            Overlay::Conflict => {
                let r = self.conflict_rect();
                let buttons = self.conflict_buttons(r);
                let choice = [
                    crate::ops::Policy::Replace,
                    crate::ops::Policy::Skip,
                    crate::ops::Policy::KeepBoth,
                    crate::ops::Policy::Cancel,
                ];
                for (i, rr) in buttons.iter().enumerate() {
                    if rr.contains(x, y) {
                        self.answer_conflict(choice[i]);
                        return;
                    }
                }
            }
            Overlay::Operation => {
                let r = self.operation_rect();
                if self.operation_cancel_rect(r).contains(x, y) {
                    if self.report.is_some() {
                        self.report = None;
                        self.overlay = Overlay::None;
                        self.start_next_queued();
                    } else if let Some(p) = &self.progress {
                        p.handle
                            .cancel
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    self.invalidate_all();
                } else if self.report.is_some() && self.operation_retry_rect(r).contains(x, y) {
                    self.retry_failed();
                }
            }
            Overlay::BatchRename => {
                let r = self.batch_rename_rect();
                if self.point_in_close(x, y) || !r.contains(x, y) {
                    self.batch_cancel();
                    return;
                }
                if self.batch_pattern_rect(r).contains(x, y) {
                    let pattern = self
                        .batch_rename
                        .as_ref()
                        .map(|b| b.pattern.clone())
                        .unwrap_or_default();
                    if let Some(state) = self.batch_rename.as_mut() {
                        state.focus = BatchFocus::Pattern;
                    }
                    self.start_edit_with_text(EditTarget::BatchPattern, pattern);
                    return;
                }
                if self.batch_start_rect(r).contains(x, y) {
                    let start = self
                        .batch_rename
                        .as_ref()
                        .map(|b| b.start.clone())
                        .unwrap_or_default();
                    if let Some(state) = self.batch_rename.as_mut() {
                        state.focus = BatchFocus::Start;
                    }
                    self.start_edit_with_text(EditTarget::BatchStart, start);
                    return;
                }
                if self.batch_preserve_rect(r).contains(x, y) {
                    if let Some(state) = self.batch_rename.as_mut() {
                        state.focus = BatchFocus::Preserve;
                    }
                    self.batch_toggle_preserve();
                    return;
                }
                let [rename, cancel] = self.batch_rename_buttons(r);
                if rename.contains(x, y) {
                    self.batch_commit();
                    return;
                }
                if cancel.contains(x, y) {
                    self.batch_cancel();
                    return;
                }
                for row in self.batch_rename_rows(r).iter() {
                    if row.contains(x, y) {
                        if let Some(state) = self.batch_rename.as_mut() {
                            state.focus = BatchFocus::List;
                        }
                        self.invalidate_all();
                        return;
                    }
                }
            }
            Overlay::Trash => {
                if self.point_in_close(x, y) {
                    self.overlay = Overlay::None;
                    self.trash = None;
                    self.invalidate_all();
                    return;
                }
                let r = self.trash_rect();
                for (i, rr) in self.trash_rows(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        if let Some(t) = &mut self.trash {
                            let idx = t.scroll + i;
                            if idx < t.entries.len() {
                                t.sel = idx;
                            }
                        }
                        self.invalidate_all();
                        return;
                    }
                }
                let b = self.trash_buttons(r);
                for (i, rr) in b.iter().enumerate() {
                    if rr.contains(x, y) {
                        match i {
                            0 => self.restore_trash_selected(),
                            1 => self.prompt_restore_to(),
                            2 => self.confirm_delete_trash(),
                            3 => self.empty_trash(),
                            _ => {
                                self.overlay = Overlay::None;
                                self.trash = None;
                            }
                        }
                        self.invalidate_all();
                        return;
                    }
                }
                if !r.contains(x, y) {
                    self.overlay = Overlay::None;
                    self.trash = None;
                    self.invalidate_all();
                }
            }
            Overlay::ArchiveList => {
                if self.point_in_close(x, y) || !self.archive_list_rect().contains(x, y) {
                    self.close_archive();
                    return;
                }
                let r = self.archive_list_rect();
                if self.archive_extract_button(r).contains(x, y) {
                    self.archive_extract_selected();
                    return;
                }
                if self.archive_close_button(r).contains(x, y) {
                    self.close_archive();
                    return;
                }
                for (i, rr) in self.archive_list_rows(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        if let Some(a) = &mut self.archive_list {
                            let idx = a.scroll + i;
                            if idx < a.children.len() {
                                a.sel = idx;
                            }
                        }
                        self.archive_request_preview();
                        self.invalidate_all();
                        return;
                    }
                }
            }
            Overlay::ActionPick => {
                if self.point_in_close(x, y) {
                    self.action_pick = None;
                    self.overlay = Overlay::None;
                    self.invalidate_all();
                    return;
                }
                let r = self.action_pick_rect();
                for (i, rr) in self.action_pick_rows(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        if let Some(scroll) = self.action_pick.as_ref().map(|a| a.scroll) {
                            self.choose_action(scroll + i);
                        }
                        return;
                    }
                }
                if !r.contains(x, y) {
                    self.action_pick = None;
                    self.overlay = Overlay::None;
                    self.invalidate_all();
                }
            }
            Overlay::Search => self.search_click(x, y),
            Overlay::Discovery => {
                if self.point_in_close(x, y) {
                    self.close_discovery();
                    return;
                }
                let r = self.discovery_rect();
                for (i, rr) in self.discovery_rows(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        let scroll = self.discovery.as_ref().map(|s| s.scroll).unwrap_or(0);
                        if let Some(st) = &mut self.discovery {
                            st.sel = scroll + i;
                        }
                        self.discovery_choose();
                        return;
                    }
                }
                if !r.contains(x, y) {
                    self.close_discovery();
                }
            }
            Overlay::OpenWith => self.open_with_click(x, y),
            Overlay::Menu => {
                let r = self.menu_rect();
                let entries = self.menu_entries();
                for (i, rr) in self.menu_rows(r).iter().enumerate() {
                    if rr.contains(x, y) {
                        let cmd = entries[i].0;
                        self.overlay = Overlay::None;
                        self.run_command(cmd);
                        self.invalidate_all();
                        return;
                    }
                }
                if !r.contains(x, y) {
                    self.overlay = Overlay::None;
                    self.invalidate_all();
                }
            }
            Overlay::None => {}
        }
    }

    fn point_in_close(&self, x: i32, y: i32) -> bool {
        let r = match self.overlay {
            Overlay::Palette => self.palette_rect(),
            Overlay::Settings => self.settings_rect(),
            Overlay::Quick => self.quick_rect(),
            Overlay::Props => self.props_rect(),
            Overlay::About => self.about_rect(),
            Overlay::Help => self.help_rect(),
            Overlay::Diagnostics => self.diagnostics_rect(),
            Overlay::Confirm => self.confirm_rect(),
            Overlay::Conflict => self.conflict_rect(),
            Overlay::Operation => self.operation_rect(),
            Overlay::Trash => self.trash_rect(),
            Overlay::BatchRename => self.batch_rename_rect(),
            Overlay::ArchiveList => self.archive_list_rect(),
            Overlay::ActionPick => self.action_pick_rect(),
            Overlay::OpenWith => self.open_with_rect(),
            Overlay::Discovery => self.discovery_rect(),
            Overlay::Search => self.search_rect(),
            Overlay::Menu => return false,
            Overlay::None => return false,
        };
        let close = self.dialog_close_rect(r);
        close.contains(x, y)
    }

    /// Line height shared by Quick Look / Viewer drawing and drag-selection
    /// hit-testing, so selection always matches the rendered lines.
    pub fn quick_line_h(&self) -> i32 {
        ((self.metrics.type_.small * 1.42).round() as i32).max(16)
    }

    /// Number of lines in whichever document view is active (raw source, JSON
    /// tree, formatted document, or a plain-text preview).
    fn quick_active_line_count(&self) -> usize {
        let Some(q) = &self.quick else { return 0 };
        if let Some(d) = &q.doc {
            return if q.raw {
                d.raw.lines().count()
            } else if d.kind == crate::textview::Kind::Json && q.json_tree {
                d.tree.len()
            } else {
                d.lines.len()
            };
        }
        q.text
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map(|(t, _)| t.lines().count())
            .unwrap_or(0)
    }

    fn quick_scroll(&mut self, delta: isize) {
        let n = self.quick_active_line_count();
        if let Some(q) = &mut self.quick {
            q.scroll = q
                .scroll
                .saturating_add_signed(delta)
                .min(n.saturating_sub(1));
        }
        self.invalidate_all();
    }

    fn quick_copy(&mut self) {
        let Some(q) = &self.quick else { return };
        let Some(doc) = &q.doc else { return };
        // Copy the lines the user is actually looking at: raw source, JSON
        // tree or the formatted document. The raw document is still used for
        // an unselected "copy everything".
        let active: Vec<&str> = if q.raw {
            doc.raw.lines().collect()
        } else if doc.kind == crate::textview::Kind::Json && q.json_tree {
            doc.tree.iter().map(|l| l.text.as_str()).collect()
        } else {
            doc.lines.iter().map(|l| l.text.as_str()).collect()
        };
        let text = match q.sel {
            Some((a, b)) => {
                let (a, b) = (a.min(b), a.max(b));
                if a == 0 && b + 1 >= active.len() {
                    doc.raw.clone()
                } else {
                    active
                        .iter()
                        .skip(a)
                        .take(b.saturating_sub(a) + 1)
                        .copied()
                        .collect::<Vec<_>>()
                        .join("\n")
                }
            }
            None => doc.raw.clone(),
        };
        if text.is_empty() {
            self.set_msg("Nothing to copy", false);
            return;
        }
        self.clipboard = Some(text.clone());
        self.clipboard_files = None;
        self.x.set_clipboard(Some(&text), None, false);
        self.set_msg(
            &if q.sel.is_some() {
                "Copied selected source lines".to_string()
            } else {
                "Copied document source".to_string()
            },
            false,
        );
    }

    fn quick_text_line_at(&self, x: i32, y: i32) -> Option<usize> {
        let q = self.quick.as_ref()?;
        let r = self.quick_rect();
        let footer = self.quick_footer_rect(r);
        let body = Rect::new(r.x + 16, r.y + 56, r.w - 32, footer.y - r.y - 68);
        let split = if q.viewer {
            body.w
        } else {
            (body.w * 68 / 100).max(280)
        };
        let area = Self::quick_image_area_rect(body, split);
        if x < area.x || x >= area.right() || y < area.y || y >= area.bottom() {
            return None;
        }
        let line = q.scroll + ((y - area.y - 8).max(0) / self.quick_line_h()) as usize;
        Some(line.min(self.quick_active_line_count().saturating_sub(1)))
    }

    fn quick_click(&mut self, x: i32, y: i32) {
        if self.point_in_close(x, y) {
            self.overlay = Overlay::None;
            self.quick = None;
            self.invalidate_all();
            return;
        }
        let r = self.quick_rect();
        let footer = self.quick_footer_rect(r);
        let bw = (footer.w - 24) / 4;
        let buttons = [
            (Rect::new(footer.x, footer.y, bw, footer.h), 0u8),
            (Rect::new(footer.x + bw + 8, footer.y, bw, footer.h), 1),
            (
                Rect::new(footer.x + 2 * (bw + 8), footer.y, bw, footer.h),
                2,
            ),
            (
                Rect::new(footer.x + 3 * (bw + 8), footer.y, bw, footer.h),
                3,
            ),
        ];
        for (rr, id) in buttons {
            if rr.contains(x, y) {
                match id {
                    0 => self.quick_step(-1),
                    1 => self.quick_step(1),
                    2 => self.run_command(Cmd::OpenExternal),
                    _ => {
                        self.overlay = Overlay::None;
                        self.quick = None;
                    }
                }
                self.invalidate_all();
                return;
            }
        }
        if let Some(q) = &mut self.quick
            && let Some(doc) = &q.doc
        {
            let body = Rect::new(r.x + 16, r.y + 56, r.w - 32, footer.y - r.y - 68);
            let split = if q.viewer {
                body.w
            } else {
                (body.w * 68 / 100).max(280)
            };
            let area = Self::quick_image_area_rect(body, split);
            if area.contains(x, y) {
                let line = q.scroll + ((y - area.y - 8).max(0) / 16) as usize;
                let line = line.min(doc.lines.len().saturating_sub(1));
                q.sel = Some((line, line));
                self.quick_drag = true;
                self.invalidate_all();
            }
        }
    }

    fn toolbar_tool_at(&mut self, x: i32, y: i32) -> Option<Tool> {
        let r = self.toolbar_rects();
        for (tool, rr) in [
            (Tool::Back, r.back),
            (Tool::Forward, r.fwd),
            (Tool::Up, r.up),
            (Tool::Home, r.home),
            (Tool::Filter, r.filter),
            (Tool::Search, r.search),
            (Tool::ViewList, r.view_list),
            (Tool::ViewGrid, r.view_grid),
            (Tool::Layout, r.layout),
            (Tool::Palette, r.palette),
            (Tool::Settings, r.settings),
            (Tool::Menu, r.menu),
            (Tool::Path, Some(r.crumb)),
        ] {
            if let Some(rr) = rr
                && rr.contains(x, y)
            {
                return Some(tool);
            }
        }
        None
    }

    fn tool_action(&mut self, t: Tool) {
        match t {
            Tool::Back => self.history_step(-1),
            Tool::Forward => self.history_step(1),
            Tool::Up => self.up(),
            Tool::Home => {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("/"));
                self.navigate(home);
            }
            Tool::Filter => self.start_edit(EditTarget::Filter),
            Tool::Search => self.run_command(Cmd::FindFiles),
            Tool::ViewList => self.set_mode(Mode::Detailed),
            Tool::ViewGrid => self.set_mode(Mode::Thumbs),
            Tool::Layout => {
                self.overlay = Overlay::Menu;
                self.menu = MenuState::default();
                self.invalidate_all();
            }
            Tool::Palette => self.run_command(Cmd::Palette),
            Tool::Settings => self.run_command(Cmd::Settings),
            Tool::Menu => self.run_command(Cmd::Menu),
            Tool::Path => self.start_edit(EditTarget::Path),
        }
    }

    // ------------------------------------------------------------ toolbar geometry

    #[allow(clippy::field_reassign_with_default)]
    pub fn toolbar_rects(&self) -> ToolbarRects {
        let w = self.x.w as i32;
        let h = theme::CONTROL_H;
        let y = (theme::TOOLBAR_H - h) / 2;
        let bs = h;
        let mut r = ToolbarRects::default();

        // Left cluster: brand, then the navigation group.
        let mut x = 172;
        r.back = Some(Rect::new(x, y, bs, h));
        x += bs + 4;
        r.fwd = Some(Rect::new(x, y, bs, h));
        x += bs + 4;
        r.up = Some(Rect::new(x, y, bs, h));
        x += bs + 4;
        r.home = Some(Rect::new(x, y, bs, h));
        x += bs + 16;

        // Right cluster, laid out from the outer edge inwards so controls can
        // never overlap. Lower-priority controls disappear first on narrow
        // windows; the path chip always keeps a usable width.
        let mut rx = w - 12;
        r.menu = Some(Rect::new(rx - bs, y, bs, h));
        rx -= bs + 4;
        r.settings = Some(Rect::new(rx - bs, y, bs, h));
        rx -= bs + 4;
        let palette_w = if w >= 1180 { 114 } else { bs };
        r.palette = Some(Rect::new(rx - palette_w, y, palette_w, h));
        rx -= palette_w + 12;
        if w >= 900 {
            r.layout = Some(Rect::new(rx - bs, y, bs, h));
            rx -= bs + 4;
        }
        if w >= 760 {
            r.view_grid = Some(Rect::new(rx - bs, y, bs, h));
            rx -= bs + 4;
            r.view_list = Some(Rect::new(rx - bs, y, bs, h));
            rx -= bs + 12;
        }
        let filter_w = if w >= 1280 {
            220
        } else if w >= 1080 {
            184
        } else {
            0
        };
        if filter_w > 0 {
            r.filter = Some(Rect::new(rx - filter_w, y, filter_w, h));
            rx -= filter_w + 12;
        } else if w >= 560 {
            // Compact icon-sized filter button; its edit opens the modal
            // prompt instead of an invisible inline field.
            r.filter = Some(Rect::new(rx - bs, y, bs, h));
            rx -= bs + 4;
        }
        if w >= 900 {
            r.search = Some(Rect::new(rx - bs, y, bs, h));
            rx -= bs + 4;
        }
        r.crumb = Rect::new(x, y, (rx - x).max(96), h);
        if self.rtl_layout() {
            let mirror = |rect: Rect| Rect::new(w - rect.x - rect.w, rect.y, rect.w, rect.h);
            r.back = r.back.map(mirror);
            r.fwd = r.fwd.map(mirror);
            r.up = r.up.map(mirror);
            r.home = r.home.map(mirror);
            r.filter = r.filter.map(mirror);
            r.search = r.search.map(mirror);
            r.view_list = r.view_list.map(mirror);
            r.view_grid = r.view_grid.map(mirror);
            r.layout = r.layout.map(mirror);
            r.palette = r.palette.map(mirror);
            r.settings = r.settings.map(mirror);
            r.menu = r.menu.map(mirror);
            r.crumb = mirror(r.crumb);
        }
        r
    }

    pub fn tab_layout(&mut self, id: PaneId) -> (Vec<(Rect, Rect)>, Rect) {
        let mut fonts = self.fonts.take().expect("fonts");
        let r = self.tab_layout_with(id, &mut fonts);
        self.fonts = Some(fonts);
        r
    }

    pub fn tab_layout_with(&self, id: PaneId, fonts: &mut Fonts) -> (Vec<(Rect, Rect)>, Rect) {
        let Some(pr) = self.pane_rect(id) else {
            return (Vec::new(), Rect::ZERO);
        };
        let strip = self.tab_strip_rect(pr);
        let Some(p) = self.pane(id) else {
            return (Vec::new(), Rect::ZERO);
        };
        let mut x = strip.x + 6;
        let mut out = Vec::new();
        // Stop before the role chip so tabs and `+` never paint over it.
        let right_limit = self
            .pane_role(id, pr)
            .map(|(_, r)| r.x - 8)
            .unwrap_or(strip.right() - 8);
        let avail = (right_limit - (strip.x + 6) - 34).max(40);
        let max_w = (avail / p.tabs.len().max(1) as i32).clamp(1, 240);
        // A narrow logical window (high display scale) can leave less than the
        // normal tab width; keep drawing without an inverted clamp.
        let min_w = 148.min(max_w).max(1);
        for t in &p.tabs {
            let title = tab_title(t);
            let tw = fonts.width(self.metrics.type_.body, &title) as i32 + 48;
            let w = tw.clamp(min_w, max_w.max(min_w));
            if x + w + 2 + 26 > right_limit {
                break;
            }
            let r = Rect::new(x, strip.y + 4, w, strip.h - 4);
            let close = Rect::new(r.right() - 24, r.y + 8, 16, 16);
            out.push((r, close));
            x += w + 2;
        }
        let plus = Rect::new(x + 2, strip.y + 6, 26, strip.h - 8);
        (out.into_iter().take(p.tabs.len()).collect(), plus)
    }

    pub fn crumb_buttons(&self, _id: PaneId, crumb: Rect) -> (Rect, Rect) {
        let dir = self.crumb_dir_button(_id, crumb);
        let sort = Rect::new(dir.x - 6 - 74, crumb.y + 6, 74, crumb.h - 12);
        // The sort label only appears when the bar is at least 220 px wide;
        // below that refresh anchors next to the direction toggle.
        let refresh = if crumb.w >= 220 {
            Rect::new(sort.x - 40, crumb.y + 6, 34, crumb.h - 12)
        } else {
            Rect::new(dir.x - 6 - 34, crumb.y + 6, 34, crumb.h - 12)
        };
        (refresh, sort)
    }

    /// Adjacent ascending/descending toggle. It is separate from the field
    /// menu so the two controls are independently selectable.
    pub fn crumb_dir_button(&self, _id: PaneId, crumb: Rect) -> Rect {
        Rect::new(crumb.right() - 32, crumb.y + 7, 26, crumb.h - 14)
    }

    pub fn crumb_hit_rects(&mut self, id: PaneId, crumb: Rect) -> Vec<(usize, Rect)> {
        let mut fonts = self.fonts.take().expect("fonts");
        let plan = self.crumb_plan_with(id, crumb, &mut fonts);
        self.fonts = Some(fonts);
        plan.items
    }

    /// Breadcrumb layout shared by drawing and hit-testing. Overflowing leading
    /// segments collapse into a single "…" control (`usize::MAX`) that opens the
    /// path editor.
    pub fn crumb_plan_with(&self, id: PaneId, crumb: Rect, fonts: &mut Fonts) -> CrumbPlan {
        let Some(tab) = self.pane(id).map(|p| p.tab()) else {
            return CrumbPlan {
                segs: Vec::new(),
                items: Vec::new(),
            };
        };
        let segs = crumbs(tab);
        // Match the controls actually drawn at this width (draw_crumbs).
        let max_right = if crumb.w >= 300 {
            self.pane_view_buttons(id, crumb).0.x - 8
        } else if crumb.w >= 220 {
            self.crumb_buttons(id, crumb).1.x - 8
        } else {
            self.crumb_buttons(id, crumb).0.x - 8
        };
        let sizes: Vec<i32> = segs
            .iter()
            .map(|(s, _)| fonts.width(self.metrics.type_.small, s) as i32 + 16)
            .collect();
        let total: i32 = sizes.iter().map(|w| w + 14).sum::<i32>() + 48;
        let avail = max_right - (crumb.x + 8);
        let mut items = Vec::new();
        let mut x = crumb.x + 36;
        if total > avail {
            items.push((usize::MAX, Rect::new(x, crumb.y + 6, 30, crumb.h - 12)));
            x += 34;
            let mut start = segs.len();
            let mut used = 0i32;
            while start > 0 {
                let w = sizes[start - 1] + 14;
                if x + used + w > max_right {
                    break;
                }
                used += w;
                start -= 1;
            }
            for (off, &w) in sizes[start..].iter().enumerate() {
                let i = start + off;
                items.push((i, Rect::new(x, crumb.y + 6, w, crumb.h - 12)));
                x += w + 14;
            }
        } else {
            for (i, &w) in sizes.iter().enumerate() {
                items.push((i, Rect::new(x, crumb.y + 6, w, crumb.h - 12)));
                x += w + 14;
            }
        }
        CrumbPlan { segs, items }
    }

    // ------------------------------------------------------------ overlays geometry

    pub fn dialog_rect(&self, wf: f32, hf: f32) -> Rect {
        let avail_w = (self.x.w as i32 - 40).max(1);
        let avail_h = (self.x.h as i32 - 40).max(1);
        let min_w = 420.min(avail_w);
        let min_h = 280.min(avail_h);
        let w = ((self.x.w as f32 * wf) as i32).clamp(min_w, avail_w.max(min_w));
        let h = ((self.x.h as f32 * hf) as i32).clamp(min_h, avail_h.max(min_h));
        Rect::new((self.x.w as i32 - w) / 2, (self.x.h as i32 - h) / 2, w, h)
    }

    pub fn palette_query_rect(&self, r: Rect) -> Rect {
        Rect::new(r.x + 16, r.y + 60, r.w - 32, 40)
    }

    pub fn help_search_rect(&self, r: Rect) -> Rect {
        Rect::new(r.x + 20, r.y + 58, r.w - 40, 34)
    }

    pub fn settings_close_rect(&self, r: Rect) -> Rect {
        Rect::new(r.right() - 108, r.bottom() - 39, 92, 28)
    }

    pub fn palette_rect(&self) -> Rect {
        self.dialog_rect(0.46, 0.66)
    }

    pub fn settings_rect(&self) -> Rect {
        self.dialog_rect(0.68, 0.8)
    }

    pub fn props_rect(&self) -> Rect {
        self.dialog_rect(0.4, 0.52)
    }

    /// Preferred 560x640 logical dialog, clamped to the window with a 12 px
    /// margin. The internal layout shrinks its logo and spacing instead of
    /// overflowing the screen.
    pub fn about_rect(&self) -> Rect {
        let avail_w = (self.x.w as i32 - 24).max(1);
        let avail_h = (self.x.h as i32 - 24).max(1);
        let w = crate::about::ABOUT_W.min(avail_w);
        let h = crate::about::ABOUT_H.min(avail_h);
        Rect::new((self.x.w as i32 - w) / 2, (self.x.h as i32 - h) / 2, w, h)
    }

    pub fn about_layout(&self) -> AboutLayout {
        AboutLayout::new(self.about_rect())
    }

    pub fn help_rect(&self) -> Rect {
        self.dialog_rect(0.78, 0.84)
    }

    pub fn diagnostics_rect(&self) -> Rect {
        self.dialog_rect(0.42, 0.5)
    }

    pub fn confirm_rect(&self) -> Rect {
        self.dialog_rect(0.46, 0.36)
    }

    pub fn conflict_rect(&self) -> Rect {
        self.dialog_rect(0.52, 0.42)
    }

    pub fn operation_rect(&self) -> Rect {
        self.dialog_rect(0.4, 0.3)
    }

    pub fn confirm_buttons(&self, r: Rect) -> [Rect; 2] {
        let w = (r.w - 56) / 2;
        [
            Rect::new(r.x + 20, r.bottom() - 48, w, 30),
            Rect::new(r.x + 36 + w, r.bottom() - 48, w, 30),
        ]
    }

    pub fn conflict_buttons(&self, r: Rect) -> [Rect; 4] {
        let w = (r.w - 64) / 4;
        [
            Rect::new(r.x + 16, r.bottom() - 48, w, 30),
            Rect::new(r.x + 24 + w, r.bottom() - 48, w, 30),
            Rect::new(r.x + 32 + w * 2, r.bottom() - 48, w, 30),
            Rect::new(r.x + 40 + w * 3, r.bottom() - 48, w, 30),
        ]
    }

    pub fn operation_cancel_rect(&self, r: Rect) -> Rect {
        Rect::new(r.right() - 132, r.bottom() - 48, 112, 30)
    }

    pub fn operation_retry_rect(&self, r: Rect) -> Rect {
        Rect::new(r.right() - 272, r.bottom() - 48, 132, 30)
    }

    pub fn trash_rect(&self) -> Rect {
        self.dialog_rect(0.72, 0.74)
    }

    pub fn trash_rows(&self, r: Rect) -> Vec<Rect> {
        let top = r.y + 92;
        (0..10)
            .map(|i| Rect::new(r.x + 16, top + i * 30, r.w - 32, 28))
            .collect()
    }

    pub fn archive_list_rect(&self) -> Rect {
        self.dialog_rect(0.88, 0.78)
    }

    pub fn archive_visible_rows(&self, r: Rect) -> usize {
        (((r.bottom() - 70 - (r.y + 116)) / 26).clamp(1, 10)) as usize
    }

    pub fn archive_list_rows(&self, r: Rect) -> Vec<Rect> {
        let top = r.y + 116;
        let w = self.archive_list_width(r);
        (0..self.archive_visible_rows(r))
            .map(|i| Rect::new(r.x + 16, top + i as i32 * 26, w - 32, 24))
            .collect()
    }

    pub fn archive_list_width(&self, r: Rect) -> i32 {
        ((r.w as f32 * 0.56) as i32).max(180)
    }

    pub fn archive_preview_rect(&self, r: Rect) -> Rect {
        let left = self.archive_list_width(r);
        Rect::new(
            r.x + left + 8,
            r.y + 96,
            (r.w - left - 24).max(80),
            r.h - 158,
        )
    }

    pub fn archive_extract_button(&self, r: Rect) -> Rect {
        Rect::new(r.right() - 148, r.bottom() - 46, 128, 30)
    }

    pub fn archive_close_button(&self, r: Rect) -> Rect {
        Rect::new(r.right() - 288, r.bottom() - 46, 128, 30)
    }

    pub fn batch_rename_rect(&self) -> Rect {
        self.dialog_rect(0.78, 0.72)
    }

    pub fn batch_pattern_rect(&self, r: Rect) -> Rect {
        Rect::new(r.x + 16, r.y + 86, r.w - 148, 30)
    }

    pub fn batch_start_rect(&self, r: Rect) -> Rect {
        Rect::new(r.right() - 124, r.y + 86, 108, 30)
    }

    pub fn batch_preserve_rect(&self, r: Rect) -> Rect {
        Rect::new(r.x + 16, r.y + 130, r.w - 32, 26)
    }

    pub fn batch_visible_rows(&self, r: Rect) -> usize {
        (((r.bottom() - 52 - (r.y + 188)) / 26).clamp(1, 10)) as usize
    }

    pub fn batch_rename_rows(&self, r: Rect) -> Vec<Rect> {
        let top = r.y + 188;
        (0..self.batch_visible_rows(r))
            .map(|i| Rect::new(r.x + 16, top + i as i32 * 26, r.w - 32, 24))
            .collect()
    }

    pub fn batch_rename_buttons(&self, r: Rect) -> [Rect; 2] {
        let w = 128;
        [
            Rect::new(r.right() - 148, r.bottom() - 46, w, 30),
            Rect::new(r.right() - 288, r.bottom() - 46, w, 30),
        ]
    }

    pub fn trash_buttons(&self, r: Rect) -> [Rect; 5] {
        let w = (r.w - 80) / 5;
        [
            Rect::new(r.x + 16, r.bottom() - 48, w, 30),
            Rect::new(r.x + 24 + w, r.bottom() - 48, w, 30),
            Rect::new(r.x + 32 + w * 2, r.bottom() - 48, w, 30),
            Rect::new(r.x + 40 + w * 3, r.bottom() - 48, w, 30),
            Rect::new(r.x + 48 + w * 4, r.bottom() - 48, w, 30),
        ]
    }

    pub fn dialog_close_rect(&self, r: Rect) -> Rect {
        Rect::new(r.right() - 40, r.y + 8, 28, 28)
    }

    pub fn help_customize_rect(&self, r: Rect) -> Rect {
        Rect::new(r.right() - 224, r.bottom() - 46, 204, 32)
    }

    pub fn keyboard_capture_escape_rect(&self, r: Rect) -> Rect {
        Rect::new(r.x + 20, r.bottom() - 44, 160, 28)
    }

    pub fn quick_image_area_rect(body: Rect, split: i32) -> Rect {
        Rect::new(body.x, body.y, split, body.h)
    }

    pub fn quick_footer_rect(&self, r: Rect) -> Rect {
        Rect::new(r.x + 16, r.bottom() - 52, r.w - 32, 36)
    }

    pub fn quick_body_rect(&self, r: Rect) -> Rect {
        let footer = self.quick_footer_rect(r);
        Rect::new(r.x + 16, r.y + 56, r.w - 32, footer.y - r.y - 68)
    }

    pub fn quick_rect(&self) -> Rect {
        if self.quick.as_ref().map(|q| q.viewer).unwrap_or(false) {
            self.dialog_rect(0.94, 0.9)
        } else {
            self.dialog_rect(0.74, 0.82)
        }
    }

    pub fn palette_row_rects(&self, r: Rect) -> Vec<Rect> {
        let top = r.y + 112;
        let row_h = 56;
        let max_rows = ((r.bottom() - 16 - top) / row_h).max(1) as usize;
        let total = self.palette.matches.len();
        let start = self.palette.scroll.min(total.saturating_sub(max_rows));
        (0..(total - start).min(max_rows))
            .map(|i| Rect::new(r.x + 12, top + i as i32 * row_h, r.w - 24, row_h - 2))
            .collect()
    }

    pub fn menu_entries(&self) -> Vec<(Cmd, String)> {
        let label = |cmd: Cmd| commands::command(cmd).label.to_string();
        let mut out: Vec<(Cmd, String)> = match self.menu.kind {
            MenuKind::Application => menu_items()
                .iter()
                .map(|&(cmd, _)| (cmd, label(cmd)))
                .collect(),
            MenuKind::Context => vec![
                (Cmd::QuickLook, "Quick Look".into()),
                (Cmd::Viewer, "Open in viewer".into()),
                (Cmd::OpenWith, "Open with…".into()),
                (Cmd::Properties, "Properties".into()),
                (Cmd::CopyFiles, "Copy".into()),
                (Cmd::CutFiles, "Cut".into()),
                (Cmd::PasteFiles, "Paste".into()),
                (Cmd::FindFiles, "Find files…".into()),
                (Cmd::CopyPath, "Copy full path".into()),
                (Cmd::CopyFilename, "Copy filename".into()),
                (Cmd::CopyParent, "Copy parent path".into()),
                (Cmd::CopyDirectory, "Copy current directory".into()),
                (
                    Cmd::BookmarkSelection,
                    "Add selected folders to bookmarks".into(),
                ),
                (Cmd::Terminal, "Open in Terminal".into()),
                (Cmd::Refresh, "Refresh".into()),
                (Cmd::AddNetworkLocation, "Add network location…".into()),
                (Cmd::RemoveNetworkLocation, "Remove network location".into()),
                (Cmd::SwapPanes, "Swap with destination pane".into()),
                (Cmd::SyncDir, "Synchronize destination directory".into()),
                (Cmd::Rename, "Rename…".into()),
                (Cmd::BatchRename, "Batch rename…".into()),
                (Cmd::Copy, "Copy to pane".into()),
                (Cmd::Move, "Move to pane".into()),
                (Cmd::Trash, "Move to Trash".into()),
                (Cmd::PermanentDelete, "Delete permanently…".into()),
                (Cmd::CompressZip, "Compress to ZIP…".into()),
                (Cmd::ExtractArchive, "Extract archive…".into()),
                (Cmd::ListArchive, "Inspect archive…".into()),
                (Cmd::RunCustomAction, "Run custom action…".into()),
            ],
            MenuKind::Sort => {
                let Some(t) = self.active_tab() else {
                    return Vec::new();
                };
                vec![
                    (Cmd::SortName, key_menu_label(SortKey::Name).into()),
                    (Cmd::SortSize, key_menu_label(SortKey::Size).into()),
                    (Cmd::SortType, key_menu_label(SortKey::Type).into()),
                    (Cmd::SortDate, key_menu_label(SortKey::Mtime).into()),
                    (
                        Cmd::ToggleSortDirection,
                        if t.desc {
                            "Descending ↓"
                        } else {
                            "Ascending ↑"
                        }
                        .into(),
                    ),
                    (Cmd::ToggleFoldersFirst, "Folders first".into()),
                ]
            }
            MenuKind::Bookmark(i) => {
                let name = self
                    .cfg
                    .bookmarks
                    .get(i)
                    .map(|b| b.display_label())
                    .unwrap_or_else(|| "Bookmark".into());
                vec![
                    (Cmd::BookmarkOpenTab, "Open in new tab".into()),
                    (Cmd::BookmarkRename, "Rename label…".into()),
                    (Cmd::BookmarkMoveUp, "Move up".into()),
                    (Cmd::BookmarkMoveDown, "Move down".into()),
                    (Cmd::BookmarkRemove, format!("Remove “{name}”")),
                    (Cmd::AddBookmark, "Add current folder".into()),
                    (Cmd::BookmarkImport, "Import GTK/Nemo bookmarks".into()),
                ]
            }
        };
        if out.is_empty() {
            out.push((Cmd::Refresh, "Refresh".into()));
        }
        out
    }

    /// Checked state for menu rows. The dynamic label supplies the visible
    /// check mark for sort fields; this method covers controls whose state is
    /// a toggle rather than a label.
    pub fn menu_checked(&self, cmd: Cmd) -> bool {
        let Some(t) = self.active_tab() else {
            return false;
        };
        match cmd {
            Cmd::SortName => t.sort == SortKey::Name,
            Cmd::SortSize => t.sort == SortKey::Size,
            Cmd::SortType => t.sort == SortKey::Type,
            Cmd::SortDate => t.sort == SortKey::Mtime,
            Cmd::ToggleFoldersFirst => t.folders_first,
            _ => false,
        }
    }

    pub fn menu_rect(&self) -> Rect {
        let w = 320;
        let h = 26
            + self.menu_entries().len() as i32 * 34
            + if self.menu.kind != MenuKind::Application {
                22
            } else {
                10
            };
        if self.menu.kind != MenuKind::Application {
            let (ax, ay) = self.menu.anchor;
            let max_x = (self.x.w as i32 - w - 8).max(8);
            let max_y = (self.x.h as i32 - h - 8).max(8);
            Rect::new(ax.min(max_x).max(8), ay.min(max_y).max(8), w, h)
        } else {
            let tb = self.chrome().toolbar;
            Rect::new(tb.right() - w - 8, tb.bottom() + 6, w, h)
        }
    }

    pub fn menu_rows(&self, r: Rect) -> Vec<Rect> {
        self.menu_entries()
            .iter()
            .enumerate()
            .map(|(i, _)| Rect::new(r.x + 6, r.y + 8 + i as i32 * 34, r.w - 12, 32))
            .collect()
    }

    // ------------------------------------------------------------ sidebar

    pub fn sidebar_layout(&self) -> Vec<(Rect, SidebarItem)> {
        let c = self.chrome();
        if c.sidebar.w == 0 {
            return Vec::new();
        }
        let mut out = self.sidebar_layout_at(self.sidebar_scroll);
        out.retain(|(r, _)| r.bottom() > c.sidebar.y && r.y < c.sidebar.bottom());
        out
    }

    /// Total height of all sidebar sections, independent of the viewport.
    pub fn sidebar_content_height(&self) -> i32 {
        let c = self.chrome();
        if c.sidebar.w == 0 {
            return 0;
        }
        self.sidebar_layout_at(0)
            .iter()
            .map(|(r, _)| r.bottom())
            .max()
            .unwrap_or(c.sidebar.y)
            - c.sidebar.y
            + 8
    }

    fn sidebar_layout_at(&self, scroll: i32) -> Vec<(Rect, SidebarItem)> {
        let c = self.chrome();
        let mut out = Vec::new();
        if c.sidebar.w == 0 {
            return out;
        }
        let rail = c.sidebar.w <= theme::SIDEBAR_RAIL_W + 8;
        let mut y = c.sidebar.y + 8 - scroll;
        let row = if rail { 44 } else { 30 };
        let mut push = |item: SidebarItem, y: &mut i32| {
            let h = if item.header { 28 } else { row };
            let inset = 8;
            out.push((
                Rect::new(
                    c.sidebar.x + inset,
                    *y + if item.header { 4 } else { 0 },
                    c.sidebar.w - inset * 2,
                    if item.header { 20 } else { h },
                ),
                item,
            ));
            *y += h;
        };
        if rail {
            let bookmarks = self
                .cfg
                .bookmarks
                .iter()
                .enumerate()
                .map(|(i, b)| SidebarItem {
                    label: String::new(),
                    path: b.path.clone(),
                    icon: Icon::Bookmark,
                    header: false,
                    exists: self
                        .bookmark_avail
                        .get(i)
                        .copied()
                        .flatten()
                        .unwrap_or(true),
                    bookmark: Some(i),
                    action: None,
                    network: None,
                    reveal: false,
                    device: None,
                    device_mount: None,
                    device_eject: false,
                });
            for item in self
                .places
                .iter()
                .cloned()
                .chain(bookmarks)
                .chain(self.devices.iter().cloned())
                .take(10)
            {
                let mut it = item;
                it.label.clear();
                push(it, &mut y);
            }
            return out;
        }
        if !self.places.is_empty() {
            push(SidebarItem::header("PLACES", Icon::Folder), &mut y);
            for item in self.places.clone() {
                push(item, &mut y);
            }
        }
        // Bookmarks are always visible: the section is the discoverable add
        // surface, even when the collection is empty.
        push(SidebarItem::header("BOOKMARKS", Icon::Bookmark), &mut y);
        for (i, b) in self.cfg.bookmarks.iter().enumerate() {
            push(
                SidebarItem {
                    label: b.display_label(),
                    path: b.path.clone(),
                    icon: Icon::Bookmark,
                    header: false,
                    exists: self
                        .bookmark_avail
                        .get(i)
                        .copied()
                        .flatten()
                        .unwrap_or(true),
                    bookmark: Some(i),
                    action: None,
                    network: None,
                    reveal: false,
                    device: None,
                    device_mount: None,
                    device_eject: false,
                },
                &mut y,
            );
        }
        push(
            SidebarItem {
                label: "Add current folder".into(),
                path: PathBuf::new(),
                icon: Icon::Plus,
                header: false,
                exists: true,
                bookmark: None,
                action: Some(Cmd::AddBookmark),
                network: None,
                reveal: false,
                device: None,
                device_mount: None,
                device_eject: false,
            },
            &mut y,
        );
        if self.cfg.trash_visible {
            push(
                SidebarItem {
                    label: "Trash".into(),
                    path: PathBuf::new(),
                    icon: Icon::Trash,
                    header: false,
                    exists: true,
                    bookmark: None,
                    action: Some(Cmd::OpenTrash),
                    network: None,
                    reveal: false,
                    device: None,
                    device_mount: None,
                    device_eject: false,
                },
                &mut y,
            );
        }
        if !self.devices.is_empty() {
            push(SidebarItem::header("DEVICES", Icon::Drive), &mut y);
            for d in self.devices.clone() {
                push(d, &mut y);
            }
        }
        if self.cfg.network_visible && !self.networks.is_empty() {
            push(SidebarItem::header("NETWORK", Icon::Drive), &mut y);
            for n in self.networks.clone() {
                push(n, &mut y);
            }
        }
        out
    }

    // ------------------------------------------------------------ scheduling

    /// Earliest time at which an armed timer or unsent scheduling tick needs
    /// the event loop. `None` means nothing is pending and the loop may block
    /// indefinitely on input or a worker wake.
    fn has_unsent_schedule_work(&self, now: Instant) -> Option<Instant> {
        let mut min: Option<Instant> = None;
        for p in &self.panes {
            for t in &p.tabs {
                if matches!(t.sort, SortKey::Size | SortKey::Mtime)
                    && !t.full_meta
                    && !t.scanning
                    && t.len() > 0
                {
                    let at = t.last_meta_tick + Duration::from_millis(12);
                    min = Some(min.map_or(at, |m: Instant| m.min(at)));
                }
            }
        }
        if self.content.queue_len() >= 160 {
            let at = now + Duration::from_millis(16);
            min = Some(min.map_or(at, |m: Instant| m.min(at)));
        }
        if let Some(q) = &self.quick
            && let Some(tab) = self.tab_by_key(q.tab_key)
        {
            let pos = tab.view.iter().position(|&e| e == q.entry);
            let fresh = tab.preview_entry != Some(q.entry as usize) && q.text.is_none();
            let is_media = pos
                .map(|p| media_kind(&tab.ext(p).to_ascii_lowercase()).is_some())
                .unwrap_or(false);
            if fresh && is_media {
                let at = tab.last_sel + Duration::from_millis(60);
                min = Some(min.map_or(at, |m: Instant| m.min(at)));
            }
        }
        min
    }

    /// Timeout for `poll(2)`/calloop: `-1` when genuinely idle, otherwise the
    /// nearest deadline in milliseconds (at least 1).
    pub fn next_wait_ms(&self, now: Instant) -> i32 {
        let mut min: Option<Instant> = None;
        let mut consider = |at: Instant| {
            min = Some(min.map_or(at, |m: Instant| m.min(at)));
        };

        // Harness modes that drive the application without user input.
        if self.scroll_start.is_some() {
            consider(now + Duration::from_millis(10));
        }
        if self.args.endurance.is_some() {
            consider(now + Duration::from_millis(35));
        }
        if let Some(ms) = self.args.rescan_every {
            consider(self.last_rescan + Duration::from_millis(ms.max(1)));
        }
        if !self.args.script.is_empty() {
            consider(self.script_wait_until);
        }
        if let Some(secs) = self.args.exit_after {
            consider(self.script_start + Duration::from_secs_f64(secs.max(0.0)));
        }

        if let Some(at) = self.has_unsent_schedule_work(now) {
            consider(at);
        }
        if let Some(earliest) = self.fs_dirty.values().copied().min() {
            // The earliest marked directory drives the debounced rescan.
            consider(earliest + Duration::from_millis(crate::watch::REFRESH_DEBOUNCE_MS));
        }
        if self.window_dirty {
            consider(self.window_last_save + Duration::from_secs(1));
        }
        if let Some(d) = &self.xdnd_out
            && let Some(at) = d.deadline
        {
            consider(at);
        }
        if let Some((_, at, _)) = &self.msg {
            consider(*at + Duration::from_secs(8));
        }
        if let Some(q) = &self.quick
            && let Some(g) = &q.gif
            && let Some(at) = g.next_at()
        {
            consider(at);
        }
        if let Some((_, at)) = self.about.as_ref().and_then(|a| a.flash.as_ref()) {
            consider(*at + Duration::from_millis(1800));
        }
        if self.show_metrics || self.overlay == Overlay::Diagnostics {
            consider(self.tel_tick + Duration::from_millis(400));
        }
        // Explicit retry times for visible gallery thumbnails.
        for id in self.visible_panes() {
            let Some(tab) = self.pane(id).map(|p| p.tab()) else {
                continue;
            };
            if tab.mode != Mode::Thumbs {
                continue;
            }
            let mut vis = Vec::new();
            self.visible_items(id, &mut vis);
            for item in vis {
                let e = tab.entry(item) as usize;
                if tab.thumbs.get(e) == Some(&ThumbState::None)
                    && let Some(at) = tab.media(e).and_then(|m| m.retry_at)
                {
                    consider(at);
                }
            }
        }
        // In-flight operations and overlays that poll their own channels by
        // design (file operations, Open With, network discovery) get a short
        // bounded poll rather than an infinite sleep.
        if self.progress.is_some()
            || self.trash_loading
            || self.open_with.is_some()
            || self.discovery.is_some()
            || self.search.as_ref().is_some_and(|s| s.running)
        {
            consider(now + Duration::from_millis(30));
        }
        // The scoped watcher set is replaced at most once per second; if the
        // visible directories changed inside that window, arm the next send.
        if let Some(sent) = &self.watch_sent {
            let mut dirs: Vec<PathBuf> = Vec::new();
            for id in self.visible_panes() {
                if let Some(t) = self.pane(id).map(|p| p.tab())
                    && !dirs.contains(&t.cwd)
                {
                    dirs.push(t.cwd.clone());
                }
            }
            if sent != &dirs {
                consider(self.watch_last_send.unwrap_or(now) + Duration::from_secs(1));
            }
        }

        match min {
            Some(at) => at
                .saturating_duration_since(now)
                .as_millis()
                .clamp(1, i32::MAX as u128) as i32,
            None => -1,
        }
    }

    pub fn schedule_work(&mut self) -> bool {
        let mut did = false;
        let now = Instant::now();
        let cgen = self.content.generation();
        let leaves = self.visible_panes();
        // Only pause gallery work while Quick Look is actually decoding its
        // preview. Once the image (or text) is ready, background photo panes
        // resume, and a later preview request jumps the priority queue.
        let preview_busy = self.overlay == Overlay::Quick
            && self
                .quick
                .as_ref()
                .is_some_and(|q| self.pending_preview.contains_key(&q.tab_key));
        let mut active_tabs: Vec<TabId> = Vec::new();
        for id in &leaves {
            if let Some(p) = self.pane(*id) {
                active_tabs.push(p.tab().key);
            }
        }

        // ---- metadata for visible rows; full pass for size/date sorting.
        for id in &leaves {
            let mut vis = Vec::new();
            self.visible_items(*id, &mut vis);
            let Some(idx) = self.pane_idx(*id) else {
                continue;
            };
            let request = {
                let t = self.panes[idx].tab_mut();
                if t.scanning
                    || t.len() == 0
                    || t.last_meta_tick.elapsed() < Duration::from_millis(12)
                {
                    None
                } else if matches!(t.sort, SortKey::Size | SortKey::Mtime) && !t.full_meta {
                    // Walk every entry exactly once. The cursor makes repeated
                    // scheduling ticks O(1) instead of rescanning from zero.
                    let mut batch: Vec<(u32, Box<[u8]>)> = Vec::new();
                    while t.meta_cursor < t.table.ents.len() && batch.len() < 4096 {
                        let e = t.meta_cursor;
                        t.meta_cursor += 1;
                        if !t.meta[e].loaded {
                            let name = t.table.ents[e].name(&t.table);
                            let mut b = name.to_vec();
                            b.push(0);
                            batch.push((e as u32, b.into_boxed_slice()));
                        }
                    }
                    if batch.is_empty() {
                        if t.meta_cursor >= t.table.ents.len() {
                            t.full_meta = true;
                        }
                        None
                    } else {
                        t.last_meta_tick = now;
                        Some((t.key, t.generation, Arc::new(t.cwd.clone()), batch))
                    }
                } else {
                    let mut batch: Vec<(u32, Box<[u8]>)> = Vec::new();
                    for &item in &vis {
                        let e = t.entry(item) as usize;
                        if !t.meta[e].loaded {
                            let name = t.table.ents[e].name(&t.table);
                            let mut b = name.to_vec();
                            b.push(0);
                            batch.push((e as u32, b.into_boxed_slice()));
                            if batch.len() >= 128 {
                                break;
                            }
                        }
                    }
                    if batch.is_empty() {
                        None
                    } else {
                        t.last_meta_tick = now;
                        Some((t.key, t.generation, Arc::new(t.cwd.clone()), batch))
                    }
                }
            };
            if let Some((key, generation, dir, items)) = request
                && self.work.meta(MetaReq {
                    key,
                    generation,
                    dir,
                    items,
                })
            {
                did = true;
            }
        }

        // Requeue gallery thumbnails when the cell size changes (window resize,
        // divider drag, or thumbnail-size setting). The old image stays visible
        // until its replacement arrives. While the user is dragging a slider or
        // divider, defer the requeue until the settled geometry is known.
        let resizing = matches!(
            self.drag,
            Some(Drag::ThumbSlider { .. } | Drag::Divider { .. })
        );
        let mut width_changed = false;
        if !resizing {
            for id in &leaves {
                let lr = self.list_rect(*id);
                let Some(idx) = self.pane_idx(*id) else {
                    continue;
                };
                let (_, cell_w, _) = self.cell_metrics(self.panes[idx].tab(), lr);
                let tw = (cell_w - 16).max(32);
                let t = self.panes[idx].tab_mut();
                if t.mode == Mode::Thumbs && t.last_thumb_w != tw {
                    t.last_thumb_w = tw;
                    for st in &mut t.thumbs {
                        // Every settled or in-flight state is requeued; a
                        // future terminal state must not survive a size change.
                        if *st != ThumbState::None {
                            *st = ThumbState::None;
                        }
                    }
                    for m in t.media.values_mut() {
                        m.attempts = 0;
                        m.retry_at = None;
                    }
                    width_changed = true;
                }
            }
        }
        if width_changed {
            // Abandon superseded native-size jobs before they reach the disk.
            self.content.bump_generation();
        }

        // ---- declare wanted ids before submitting (workers filter on them).
        let mut wanted: Vec<u64> = Vec::with_capacity(1024);
        let mut windows: HashMap<TabId, Vec<usize>> = HashMap::new();
        for id in &leaves {
            let Some(idx) = self.pane_idx(*id) else {
                continue;
            };
            let t = &self.panes[idx].tab();
            if t.scanning || t.len() == 0 {
                continue;
            }
            if preview_busy {
                continue;
            }
            match t.mode {
                Mode::Detailed | Mode::Column | Mode::Tree => {}
                Mode::Thumbs => {
                    let mut v = Vec::new();
                    self.window_items(*id, &mut v);
                    for &item in &v {
                        let e = t.entry(item);
                        wanted.push(content_id(t.key, e as u64, false));
                    }
                    windows.insert(t.key, v);
                }
            }
        }
        if let Some(q) = &self.quick
            && let Some(tab) = self.tab_by_key(q.tab_key)
            && let Some(pos) = tab.view.iter().position(|&e| e == q.entry)
            && media_kind(&tab.ext(pos).to_ascii_lowercase()).is_some()
        {
            wanted.push(content_id(q.tab_key, q.entry as u64, true));
        }
        if let Some(ps) = self.props {
            wanted.push(content_id(ps.tab_key, ps.entry as u64, false));
        }
        self.content.set_wanted(wanted);

        // ---- submit thumbnail work for the viewport and bounded prefetch.
        // A Quick Look / viewer request takes priority: pause gallery work so the
        // preview is not queued behind dozens of thumbnails.
        let mut requests: Vec<(TabId, usize, ContentRequest)> = Vec::new();
        for id in leaves.iter().filter(|_| !preview_busy) {
            let lr = self.list_rect(*id);
            let Some(idx) = self.pane_idx(*id) else {
                continue;
            };
            let t = &self.panes[idx].tab();
            if t.mode != Mode::Thumbs || t.scanning {
                continue;
            }
            let Some(items) = windows.get(&t.key) else {
                continue;
            };
            let (_, cell_w, _) = self.cell_metrics(t, lr);
            let (tw, th) = physical_thumbnail_request(
                (cell_w - 16).max(32),
                (t.thumb_h - 8).max(24),
                self.ui_scale,
            );
            let visible = self.visible_items_len(*id);
            for (pos, &item) in items.iter().enumerate() {
                if requests.len() >= 40 || self.content.queue_len() > 160 {
                    break;
                }
                let e = t.entry(item) as usize;
                if matches!(
                    t.table.ents[e].dtype,
                    millscale_io::DT_DIR | millscale_io::DT_LNK
                ) {
                    continue;
                }
                let ext = t.ext(item).to_ascii_lowercase();
                let Some(kind) = media_kind(&ext) else {
                    continue;
                };
                if (kind == 0 && !self.cfg.images) || (kind == 1 && !self.cfg.videos) {
                    continue;
                }
                if !t.meta[e].loaded || t.thumbs[e] != ThumbState::None {
                    continue;
                }
                if let Some(at) = t.media(e).and_then(|m| m.retry_at)
                    && at > now
                {
                    continue;
                }
                let Some(path) = t.source_path(item) else {
                    continue;
                };
                requests.push((
                    t.key,
                    e,
                    ContentRequest {
                        id: content_id(t.key, e as u64, false),
                        generation: cgen,
                        path,
                        src_size: t.meta[e].size,
                        src_mtime: t.meta[e].mtime,
                        src_dev: t.meta[e].dev,
                        src_ino: t.meta[e].ino,
                        tw,
                        th,
                        quality: Quality::Thumb,
                        priority: if pos < visible { 0 } else { 1 },
                        frame_pct: if kind == 1 { self.cfg.frame_pct } else { 0 },
                    },
                ));
            }
        }
        for (key, e, req) in requests {
            if let Some(t) = self.tab_by_key_mut(key)
                && t.thumbs.get(e) == Some(&ThumbState::None)
            {
                t.thumbs[e] = ThumbState::Queued;
            }
            if self.content.submit(req) {
                did = true;
            } else if let Some(t) = self.tab_by_key_mut(key)
                && t.thumbs.get(e) == Some(&ThumbState::Queued)
            {
                t.thumbs[e] = ThumbState::None;
            }
        }

        // ---- preview (Quick Look / viewer) through the same scheduler.
        if let Some(q) = &self.quick {
            let key = q.tab_key;
            let entry = q.entry;
            if let Some(tab) = self.tab_by_key(key) {
                let fresh = tab.preview_entry != Some(entry as usize) && q.text.is_none();
                let debounce = tab.last_sel.elapsed() >= Duration::from_millis(60);
                let is_media = tab
                    .view
                    .iter()
                    .position(|&e| e == entry)
                    .map(|pos| media_kind(&tab.ext(pos).to_ascii_lowercase()).is_some())
                    .unwrap_or(false);
                if fresh && debounce && is_media {
                    let size = self.quick_image_size();
                    let id = content_id(key, entry as u64, true);
                    if tab.last_preview != id || tab.preview_entry != Some(entry as usize) {
                        let pos = tab.view.iter().position(|&e| e == entry);
                        if let Some(pos) = pos {
                            let Some(path) = tab.source_path(pos) else {
                                return did;
                            };
                            let src_size =
                                tab.meta.get(entry as usize).map(|m| m.size).unwrap_or(0);
                            let src_mtime =
                                tab.meta.get(entry as usize).map(|m| m.mtime).unwrap_or(0);
                            let src_dev = tab.meta.get(entry as usize).map(|m| m.dev).unwrap_or(0);
                            let src_ino = tab.meta.get(entry as usize).map(|m| m.ino).unwrap_or(0);
                            let frame_pct = if tab.kind(entry as usize) == 1 {
                                self.cfg.frame_pct
                            } else {
                                0
                            };
                            if tab
                                .meta
                                .get(entry as usize)
                                .map(|m| m.loaded)
                                .unwrap_or(false)
                            {
                                if let Some(t) = self.tab_by_key_mut(key) {
                                    t.last_preview = id;
                                    t.preview_entry = Some(entry as usize);
                                    t.preview_img = None;
                                }
                                self.pending_preview.insert(key, id);
                                let submitted = self.content.submit(ContentRequest {
                                    id,
                                    generation: cgen,
                                    path,
                                    src_size,
                                    src_mtime,
                                    src_dev,
                                    src_ino,
                                    tw: size.0,
                                    th: size.1,
                                    quality: Quality::Preview,
                                    priority: 0,
                                    frame_pct,
                                });
                                if submitted {
                                    did = true;
                                } else {
                                    // The bounded queue refused the request; clear
                                    // the "requested" marker so the next tick retries.
                                    self.pending_preview.remove(&key);
                                    if let Some(t) = self.tab_by_key_mut(key)
                                        && t.preview_entry == Some(entry as usize)
                                    {
                                        t.preview_entry = None;
                                        t.last_preview = 0;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        // The sidebar is built on the aux pool; a dead mount delays only the
        // section contents, never the window.
        if self.sidebar_refresh
            && self
                .work
                .build_sidebar(self.sidebar_gen, self.cfg.network_paths.clone())
        {
            self.sidebar_refresh = false;
            did = true;
        }
        // Bookmark availability is a cached, bounded probe. It runs here so a
        // dead network mount occupies a worker instead of the UI thread.
        if self.bookmark_refresh && !self.cfg.bookmarks.is_empty() {
            let paths: Vec<PathBuf> = self.cfg.bookmarks.iter().map(|b| b.path.clone()).collect();
            let probe_gen = if self.bookmark_gen == 0 {
                self.bookmark_gen = 1;
                self.bookmark_gen
            } else {
                self.bookmark_gen
            };
            if self.work.probe_bookmarks(probe_gen, paths) {
                self.bookmark_refresh = false;
                did = true;
            }
        } else if self.cfg.bookmarks.is_empty() {
            self.bookmark_refresh = false;
        }
        did
    }

    fn visible_items_len(&self, id: PaneId) -> usize {
        let lr = self.list_rect(id);
        let Some(tab) = self.pane(id).map(|p| p.tab()) else {
            return 0;
        };
        let (cols, _, row_h) = self.cell_metrics(tab, lr);
        let rows = (self.content_view_h(tab, lr) / row_h.max(1)).max(1) as usize;
        rows * cols.max(1)
    }

    fn visible_items(&self, id: PaneId, out: &mut Vec<usize>) {
        out.clear();
        let lr = self.list_rect(id);
        let Some(tab) = self.pane(id).map(|p| p.tab()) else {
            return;
        };
        if tab.len() == 0 {
            return;
        }
        let (cols, _, row_h) = self.cell_metrics(tab, lr);
        let view_h = self.content_view_h(tab, lr);
        let first = (tab.scroll / row_h.max(1) as i64).max(0) as usize;
        let rows = (view_h / row_h.max(1)).max(1) as usize + 1;
        let start = first * cols;
        let end = ((first + rows) * cols).min(tab.len());
        out.extend(start..end);
    }

    fn window_items(&self, id: PaneId, out: &mut Vec<usize>) {
        out.clear();
        let lr = self.list_rect(id);
        let Some(tab) = self.pane(id).map(|p| p.tab()) else {
            return;
        };
        if tab.len() == 0 {
            return;
        }
        let (cols, _, row_h) = self.cell_metrics(tab, lr);
        let view_h = self.content_view_h(tab, lr);
        let prefetch = self.cfg.prefetch_rows as usize;
        let first = (tab.scroll / row_h.max(1) as i64).max(0) as usize;
        let rows = (view_h / row_h.max(1)).max(1) as usize + prefetch + 1;
        let start = first.saturating_sub(prefetch) * cols;
        let end = ((first + rows) * cols).min(tab.len());
        out.extend(start..end);
    }

    fn quick_image_size(&self) -> (u32, u32) {
        let r = self.quick_rect();
        let (viewer, _) = self
            .quick
            .as_ref()
            .map(|q| (q.viewer, ()))
            .unwrap_or((false, ()));
        if viewer {
            ((r.w - 60).max(320) as u32, (r.h - 170).max(200) as u32)
        } else {
            (
                (r.w * 68 / 100 - 40).max(240) as u32,
                (r.h - 180).max(160) as u32,
            )
        }
    }

    // ------------------------------------------------------------ messages

    pub fn handle_msg(&mut self, m: Msg) {
        match m {
            Msg::Scanned {
                key,
                generation,
                table,
                order,
                enum_ms,
                err,
            } => {
                if !self.work.gens.is_current(key, generation) {
                    return;
                }
                self.tel.enum_ms.push(enum_ms);
                self.tel.enum_last_ms = enum_ms;
                // Geometry for translating the saved/restored pixel scroll
                // into the first visible row. Read it before borrowing the tab
                // mutably; the layout does not change during this message.
                let reveal = self.pending_reveal.clone();
                let grid = self
                    .pane_of_tab(key)
                    .and_then(|pane| {
                        let tab = self.pane(pane)?.tab();
                        let lr = self.list_rect(pane);
                        let (cols, _, row_h) = self.cell_metrics(tab, lr);
                        Some((cols.max(1), row_h.max(1)))
                    })
                    .unwrap_or((1, 1));
                let Some(tab) = self.tab_by_key_mut(key) else {
                    return;
                };
                tab.install(table, order);
                // Apply this tab's full sort state before the first paint. The
                // worker only returns a name-ordered index, so relying on it
                // shows a brief unsorted/folder-mixed frame on every load.
                tab.apply_scan_sort();
                // Size and modified-time ordering cannot be correct until the
                // stat pass has completed; hold the rows behind an explicit
                // sorting state instead of painting a name-ordered frame and
                // reordering a moment later.
                tab.sort_pending = tab.len() > 0
                    && matches!(tab.sort, SortKey::Size | SortKey::Mtime)
                    && !tab.meta.iter().all(|m| m.loaded);
                tab.err = err;
                tab.scanning = false;
                if tab.fresh_load {
                    // First result for a newly loaded directory: select the
                    // first row of the sorted/filtered view, not whatever the
                    // worker's name-only order happened to put first before
                    // folders-first was applied. A restored session keeps its
                    // saved pixel scroll, so use the first *visible* row rather
                    // than an off-screen row 0.
                    tab.fresh_load = false;
                    let first = ((tab.scroll.max(0) as usize / grid.1.max(1) as usize) * grid.0)
                        .min(tab.len().saturating_sub(1));
                    tab.selected.clear();
                    tab.sel = first;
                    tab.anchor = None;
                    if tab.len() > 0 {
                        tab.select_cursor();
                    }
                } else {
                    // A watcher rescan keeps the multi-selection `install`
                    // restored by raw name. Calling `select_cursor` here used
                    // to collapse it to the cursor.
                    tab.sel = tab.sel.min(tab.len().saturating_sub(1));
                }
                // A search result asked to reveal a file. Its parent was
                // loaded first, so select the raw name after sorting/filtering.
                let mut revealed = None;
                if let Some((rk, dir, name)) = &reveal
                    && *rk == key
                    && tab.cwd == *dir
                {
                    let find =
                        |tab: &Tab| (0..tab.len()).find(|&i| tab.raw_name(i) == name.as_slice());
                    let mut pos = find(tab);
                    if pos.is_none() && !tab.filter.is_empty() {
                        // A live pane filter must not hide a file the user
                        // explicitly asked to reveal.
                        tab.filter.clear();
                        tab.rebuild_view();
                        pos = find(tab);
                    }
                    if let Some(pos) = pos {
                        tab.fresh_load = false;
                        tab.selected.clear();
                        tab.sel = pos;
                        tab.anchor = None;
                        tab.select_cursor();
                        let row = pos / grid.0.max(1);
                        tab.scroll = row as i64 * grid.1 as i64;
                        revealed = Some(true);
                    } else {
                        revealed = Some(false);
                    }
                }
                if revealed.is_some() {
                    self.pending_reveal = None;
                }
                if revealed == Some(true) && self.pending_props == Some(key) {
                    self.pending_props = None;
                    self.open_props();
                }
                self.invalidate_all();
                if let Some(found) = revealed {
                    let name = reveal
                        .as_ref()
                        .map(|(_, _, n)| crate::search::escape_bytes(n))
                        .unwrap_or_default();
                    if found {
                        self.set_msg(&format!("Selected {name}"), false);
                    } else {
                        self.set_msg(&format!("{name} is no longer in this folder"), true);
                    }
                }
                if let Some(p) = self.pane_of_tab(key)
                    && let Some(idx) = self.pane_idx(p)
                {
                    self.tel.content_paint_ms[idx.min(1)] = None;
                }
            }
            Msg::Meta {
                key,
                generation,
                items,
                meta_ms,
            } => {
                if !self.work.gens.is_current(key, generation) {
                    return;
                }
                if !items.is_empty() {
                    self.tel.meta_ms.push(meta_ms);
                    self.tel
                        .meta_per_entry_us
                        .push(meta_ms * 1000.0 / items.len() as f64);
                }
                let pane_id = self.pane_of_tab(key);
                let Some(tab) = self.tab_by_key_mut(key) else {
                    return;
                };
                for (idx, size, mtime, mode, uid, gid, ok, dev, ino) in items {
                    if let Some(m) = tab.meta.get_mut(idx as usize) {
                        if !m.loaded {
                            tab.loaded_meta_count += 1;
                        }
                        m.size = size;
                        m.mtime = mtime;
                        m.mode = mode;
                        m.uid = uid;
                        m.gid = gid;
                        m.dev = dev;
                        m.ino = ino;
                        m.loaded = true;
                        m.err = !ok;
                    }
                }
                tab.invalidate_selected_bytes();
                // O(1) completion check; never scan a million metadata rows.
                let all_loaded = tab.loaded_meta_count >= tab.meta.len();
                let mut footer_dirty = false;
                if tab.sort_pending {
                    if all_loaded {
                        tab.sort_pending = false;
                        tab.full_meta = true;
                        tab.resort();
                        self.invalidate_all();
                    } else if tab.last_meta_resort.elapsed() >= Duration::from_millis(200) {
                        // Keep the progress label live without sorting 1M rows
                        // once per 4096-entry batch.
                        tab.last_meta_resort = Instant::now();
                        footer_dirty = true;
                    }
                } else if matches!(tab.sort, SortKey::Size | SortKey::Mtime) {
                    if all_loaded || tab.last_meta_resort.elapsed() >= Duration::from_millis(250) {
                        tab.last_meta_resort = Instant::now();
                        tab.resort();
                        self.invalidate_all();
                    }
                } else {
                    // Name and Type sorting never depend on statx metadata.
                    self.dirty_list_for(key);
                }
                if footer_dirty {
                    if let Some(p) = pane_id {
                        self.dirty.push(self.pane_footer_rect(p));
                    }
                    self.dirty.push(self.chrome().status);
                    // The percentage label is centred in the list body, so it
                    // must be repainted with the throttled progress update.
                    self.dirty_list_for(key);
                }
            }
            Msg::Ancestors { key, nonce, rows } => {
                if let Some(tab) = self.tab_by_key_mut(key)
                    && tab.parent_nonce == nonce
                {
                    tab.ancestors = tab
                        .cwd
                        .ancestors()
                        .skip(1)
                        .take(rows.len())
                        .map(|p| p.to_path_buf())
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .zip(rows)
                        .collect();
                }
                self.invalidate_all();
            }
            Msg::Children {
                key,
                nonce,
                path,
                result,
            } => {
                let _ = nonce;
                if let Some(tab) = self.tab_by_key_mut(key)
                    && let Ok(rows) = result
                {
                    tab.tree_children.insert(path, rows);
                    tab.rebuild_tree();
                }
                self.invalidate_all();
            }
            Msg::Gif {
                key,
                nonce,
                path,
                result,
            } => {
                if let Some(q) = &mut self.quick
                    && q.tab_key == key
                    && q.gif_nonce == nonce
                {
                    q.gif = result.ok();
                }
                let _ = path;
                self.invalidate_all();
            }
            Msg::Text {
                key,
                generation,
                nonce,
                path,
                result,
            } => {
                if !self.work.gens.is_current(key, generation) {
                    return;
                }
                let qe = self
                    .quick
                    .as_ref()
                    .filter(|q| q.tab_key == key && q.text_nonce == nonce)
                    .map(|q| q.entry);
                if let Some(entry) = qe {
                    let ok = {
                        let Some(tab) = self.tab_by_key(key) else {
                            return;
                        };
                        if tab.len() == 0 {
                            false
                        } else {
                            let pos = tab.view.iter().position(|&e| e == entry).unwrap_or(tab.sel);
                            tab.path(pos) == path
                        }
                    };
                    if ok {
                        if let Some(q) = &mut self.quick {
                            if let Ok((text, _)) = &result {
                                let name = if q.hex {
                                    "hex.txt".to_string()
                                } else {
                                    path.to_string_lossy().to_string()
                                };
                                q.doc = Some(crate::textview::build(&name, text));
                            }
                            q.text = Some(result);
                            q.scroll = 0;
                            q.sel = None;
                            q.raw = false;
                            q.json_tree = true;
                        }
                        self.invalidate_all();
                    }
                }
            }
            Msg::Bookmarks { generation, items } => {
                self.work.mark_probe_done();
                if generation == self.bookmark_gen {
                    self.bookmark_avail = vec![None; self.cfg.bookmarks.len()];
                    for (i, exists) in items {
                        if let Some(slot) = self.bookmark_avail.get_mut(i) {
                            *slot = Some(exists);
                        }
                    }
                    self.invalidate_all();
                }
            }
            Msg::BookmarkImport { generation, result } => {
                if generation != self.bookmark_import_gen {
                    return;
                }
                match result {
                    Ok(found) => {
                        let total = found.len();
                        let mut added = 0usize;
                        for b in found {
                            if self.cfg.bookmarks.iter().any(|x| x.path == b.path) {
                                continue;
                            }
                            if self.cfg.bookmarks.len() >= 64 {
                                break;
                            }
                            self.cfg.bookmarks.push(b);
                            added += 1;
                        }
                        if total == 0 {
                            self.set_msg(
                                "No GTK or Nemo bookmarks were found; nothing was changed",
                                false,
                            );
                        } else {
                            let msg =
                                format!("{added} bookmark(s) imported from {total} candidate(s)");
                            self.finish_bookmark_change();
                            self.set_msg(&msg, false);
                        }
                    }
                    Err(e) => self.set_msg(&format!("bookmark import failed: {e}"), true),
                }
            }
            Msg::Terminal { result } => match result {
                Ok(l) => self.set_msg(
                    &format!("Opened {} in {}", l.program.display(), l.dir.display()),
                    false,
                ),
                Err(e) => self.set_msg(&e, true),
            },
            Msg::FsEvents { paths, error } => {
                if let Some(e) = error {
                    self.set_msg(&format!("live change notifications unavailable: {e}"), true);
                    return;
                }
                for p in paths {
                    // Keep the earliest unhandled instant so a burst rescans
                    // once, after the debounce window, not once per event.
                    self.fs_dirty.entry(p).or_insert_with(Instant::now);
                }
            }
            Msg::Admin { id, label, result } => {
                if self.admin_pending.as_ref().map(|p| p.0) != Some(id) {
                    return;
                }
                self.admin_pending = None;
                self.admin_busy = false;
                match result {
                    Ok(outcome) => {
                        let undo = outcome.inverse.or_else(|| self.admin_undo.take());
                        if let Some(undo) = undo {
                            self.record_journal(crate::ops::Journal {
                                label: label.clone(),
                                undo: vec![undo],
                                redo: Vec::new(),
                            });
                        }
                        self.admin_undo = None;
                        self.refresh_all();
                        let suffix = if outcome.detail.is_empty() {
                            String::new()
                        } else {
                            format!(": {}", outcome.detail)
                        };
                        self.set_msg(&format!("{label}{suffix}"), false);
                    }
                    Err(e) => {
                        self.admin_undo = None;
                        self.set_msg(&format!("{label}: {e}"), true);
                    }
                }
            }
            Msg::Device { id, op, result } => {
                if self.device_pending.as_ref().map(|p| p.0) != Some(id) {
                    return;
                }
                let old_mount = self.device_pending.as_ref().and_then(|p| p.3.clone());
                self.device_pending = None;
                self.device_busy = false;
                match result {
                    Ok(out) => {
                        self.sidebar_refresh = true;
                        self.sidebar_gen = self.sidebar_gen.wrapping_add(1);
                        match op {
                            crate::devices::Op::Mount => {
                                if let Some(path) = out.mount_point {
                                    self.navigate(path);
                                }
                                self.set_msg(&format!("Mounted {}", out.device), false);
                            }
                            crate::devices::Op::Unmount | crate::devices::Op::Eject => {
                                let cwd = self.active_tab().map(|t| t.cwd.clone());
                                if let (Some(old), Some(cwd)) = (old_mount, cwd)
                                    && cwd.starts_with(&old)
                                {
                                    let home = std::env::var_os("HOME")
                                        .map(PathBuf::from)
                                        .unwrap_or_else(|| PathBuf::from("/"));
                                    self.navigate(home);
                                }
                                let verb = if op == crate::devices::Op::Eject {
                                    "Ejected"
                                } else {
                                    "Unmounted"
                                };
                                self.set_msg(&format!("{verb} {}", out.device), false);
                            }
                        }
                    }
                    Err(e) => self.set_msg(&e, true),
                }
                self.reload_active_virtual();
            }
            Msg::Gvfs { id, op, result } => {
                if self.gvfs_pending.as_ref().map(|p| p.0) != Some(id) {
                    return;
                }
                self.gvfs_pending = None;
                self.gvfs_busy = false;
                match result {
                    Ok(out) => {
                        self.sidebar_refresh = true;
                        self.sidebar_gen = self.sidebar_gen.wrapping_add(1);
                        match op {
                            crate::gvfs::Op::Mount => {
                                if let Some(path) = out.path {
                                    self.navigate(path);
                                } else if let Some(root) = crate::gvfs::root() {
                                    self.navigate(root);
                                }
                                self.set_msg(&format!("Connected to {}", out.uri), false);
                            }
                            crate::gvfs::Op::Unmount => {
                                let cwd = self.active_tab().map(|t| t.cwd.clone());
                                if let (Some(root), Some(cwd)) = (crate::gvfs::root(), cwd)
                                    && cwd.starts_with(root)
                                {
                                    let home = std::env::var_os("HOME")
                                        .map(PathBuf::from)
                                        .unwrap_or_else(|| PathBuf::from("/"));
                                    self.navigate(home);
                                }
                                self.set_msg(&format!("Disconnected from {}", out.uri), false);
                            }
                        }
                    }
                    Err(e) => self.set_msg(&e, true),
                }
                self.reload_active_virtual();
            }
            Msg::Sidebar {
                generation,
                places,
                devices,
                networks,
            } => {
                self.work.mark_sidebar_done();
                if generation == self.sidebar_gen {
                    self.places = places;
                    self.devices = devices;
                    self.networks = networks;
                    self.invalidate_all();
                }
            }
            Msg::VirtualList {
                key,
                generation,
                kind,
                rows,
                error,
            } => {
                let mut message = None;
                let mut handled = false;
                if let Some(tab) = self.tab_by_key_mut(key) {
                    if tab.generation != generation || tab.virtual_kind.as_ref() != Some(&kind) {
                        return;
                    }
                    if rows.is_empty() && error.is_some() {
                        tab.scanning = false;
                        tab.err = error;
                    } else {
                        message = error;
                        tab.install_virtual(kind, rows);
                    }
                    handled = true;
                }
                if let Some(message) = message {
                    self.set_msg(&message, true);
                }
                if handled {
                    self.invalidate_all();
                }
            }
            Msg::VirtualRemote {
                key,
                generation,
                result,
            } => {
                if let Some(tab) = self.tab_by_key_mut(key) {
                    if tab.generation != generation {
                        return;
                    }
                } else {
                    return;
                }
                match result {
                    Ok(path) => self.load_tab(key, path, false),
                    Err(e) => {
                        if let Some(tab) = self.tab_by_key_mut(key) {
                            tab.scanning = false;
                            tab.err = Some(e);
                        }
                        self.invalidate_all();
                    }
                }
            }
            Msg::WorkerFailed { pool, detail } => {
                self.set_msg(&format!("Background {pool} worker failed: {detail}"), true);
            }
            Msg::WorkerStalled { pool, seconds } => {
                self.set_msg(
                    &format!(
                        "Background {pool} worker has been busy for {seconds}s; press Ctrl+R to retry or restart Millscale"
                    ),
                    true,
                );
            }
            Msg::Action { result } => match result {
                crate::actions::ActionOutcome::Exited {
                    code: Some(0),
                    summary,
                } => {
                    self.set_msg(&format!("custom action: {summary}"), false);
                }
                crate::actions::ActionOutcome::Exited {
                    code: None,
                    summary,
                } => {
                    self.set_msg(&format!("custom action: {summary}"), true);
                }
                crate::actions::ActionOutcome::Exited { summary, .. } => {
                    self.set_msg(&format!("custom action: {summary}"), true);
                }
                crate::actions::ActionOutcome::Err(e) => {
                    self.set_msg(&format!("custom action failed: {e}"), true);
                }
            },
        }
    }

    fn dirty_list_for(&mut self, key: TabId) {
        if let Some(p) = self.pane_of_tab(key)
            && let Some(r) = self.list_rect_checked(p)
        {
            self.dirty.push(r);
        }
    }

    fn list_rect_checked(&self, id: PaneId) -> Option<Rect> {
        let r = self.list_rect(id);
        if r.is_empty() { None } else { Some(r) }
    }

    pub fn handle_content(&mut self, m: millscale_content::Msg) {
        if m.generation != self.content.generation() {
            return;
        }
        let key = m.id >> 33;
        let is_preview = (m.id >> 32) & 1 == 1;
        let entry = (m.id & 0xFFFF_FFFF) as usize;
        match m.outcome {
            Outcome::Ready {
                w,
                h,
                px,
                path,
                from_cache,
                decode_ms,
                total_ms,
                src_w,
                src_h,
                kind,
                duration_ms,
                codec,
                ..
            } => {
                self.tel.decode_ms.push(decode_ms);
                if !from_cache {
                    self.tel.probe_ms.push((total_ms - decode_ms).max(0.0));
                }
                let first = self.first_thumb_ms.is_none();
                let src_dims = if src_w > 0 && src_h > 0 {
                    Some((src_w, src_h))
                } else {
                    None
                };
                if let Some(tab) = self.tab_by_key_mut(key)
                    && entry < tab.thumbs.len()
                {
                    {
                        if is_preview {
                            let m = tab.media_mut(entry);
                            m.thumb = Some((px.clone(), w, h));
                            m.decode_path = path.label();
                            m.kind = kind;
                            m.duration_ms = duration_ms;
                            m.codec = codec.clone();
                            m.reason = 0;
                            if let Some(d) = src_dims {
                                m.src_dims = d;
                            }
                            tab.preview_img = Some((px, w, h));
                            tab.preview_entry = Some(entry);
                        } else {
                            {
                                let m = tab.media_mut(entry);
                                m.thumb = Some((px, w, h));
                                m.decode_path = path.label();
                                m.attempts = 0;
                                m.retry_at = None;
                                m.kind = kind;
                                m.duration_ms = duration_ms;
                                m.codec = codec;
                                m.reason = 0;
                                if let Some(d) = src_dims {
                                    m.src_dims = d;
                                }
                            }
                            tab.thumbs[entry] = ThumbState::Ready;
                        }
                    }
                }
                if first && let Some(t0) = self.nav_t0 {
                    self.first_thumb_ms = Some(t0.elapsed().as_secs_f64() * 1e3);
                }
                if is_preview {
                    self.pending_preview.remove(&key);
                }
                self.content_damage(key, entry, is_preview);
            }
            Outcome::Retry {
                reason,
                after,
                attempts_hint,
            } => {
                let rid = self.intern_reason(&reason);
                let mut delay = after;
                let mut terminal = false;
                if let Some(tab) = self.tab_by_key_mut(key) {
                    if entry < tab.thumbs.len() {
                        let attempts = {
                            let m = tab.media_mut(entry);
                            m.reason = rid;
                            m.attempts = m.attempts.saturating_add(attempts_hint.max(1));
                            m.attempts
                        };
                        if attempts >= MAX_THUMB_ATTEMPTS {
                            // Bounded backoff: a repeatedly failing transient
                            // decode becomes terminal instead of retrying forever.
                            tab.media_mut(entry).retry_at = None;
                            tab.thumbs[entry] = ThumbState::Failed;
                            terminal = true;
                        } else {
                            tab.thumbs[entry] = ThumbState::None;
                            let mult = 1u32 << (attempts.min(4) as u32);
                            delay = after.mul_f32(mult as f32);
                            tab.media_mut(entry).retry_at = Some(Instant::now() + delay);
                        }
                    }
                    if is_preview {
                        tab.preview_img = None;
                        tab.preview_entry = None;
                    }
                }
                self.pending_preview.remove(&key);
                self.last_failure = Some((
                    reason,
                    if terminal {
                        Instant::now()
                    } else {
                        Instant::now() + delay
                    },
                ));
                self.content_damage(key, entry, is_preview);
            }
            Outcome::Failed { reason } => {
                let rid = self.intern_reason(&reason);
                if let Some(tab) = self.tab_by_key_mut(key) {
                    if entry < tab.thumbs.len() {
                        tab.media_mut(entry).reason = rid;
                        tab.media_mut(entry).retry_at = None;
                        tab.thumbs[entry] = ThumbState::Failed;
                    }
                    if is_preview {
                        tab.preview_img = None;
                        tab.preview_entry = None;
                    }
                }
                self.pending_preview.remove(&key);
                self.last_failure = Some((reason, Instant::now()));
                self.content_damage(key, entry, is_preview);
            }
        }
    }

    /// Repaint only what a content result affects, unless a surface that shows
    /// the preview is open.
    fn content_damage(&mut self, key: TabId, entry: usize, is_preview: bool) {
        if is_preview
            || matches!(
                self.overlay,
                Overlay::Quick | Overlay::Props | Overlay::Diagnostics | Overlay::Settings
            )
        {
            self.invalidate_all();
        } else {
            self.dirty_tab_entry(key, entry);
            if let Some(p) = self.pane_of_tab(key) {
                self.dirty.push(self.pane_footer_rect(p));
            }
            self.dirty.push(self.chrome().status);
        }
    }

    /// Dirty the visible cell for one entry. Inspects only the viewport, so a
    /// completed thumbnail in a million-entry listing stays O(visible).
    fn dirty_tab_entry(&mut self, key: TabId, entry: usize) {
        let Some(pane_id) = self.pane_of_tab(key) else {
            return;
        };
        if self.pane(pane_id).map(|p| p.tab().key) != Some(key) {
            return;
        }
        let mut vis = Vec::new();
        self.visible_items(pane_id, &mut vis);
        let found = self.pane(pane_id).map(|p| p.tab()).and_then(|tab| {
            vis.into_iter()
                .find(|&item| tab.entry(item) as usize == entry)
        });
        if let Some(item) = found {
            self.dirty_rows(pane_id, item);
        }
    }

    fn intern_reason(&mut self, s: &str) -> u16 {
        let key: String = s.chars().take(72).collect();
        if let Some(i) = self.reasons.iter().position(|r| *r == key) {
            return i as u16;
        }
        self.reasons.push(key);
        (self.reasons.len() - 1) as u16
    }

    pub fn reason_text(&self, idx: u16) -> &str {
        self.reasons
            .get(idx as usize)
            .map(|s| s.as_str())
            .unwrap_or("")
    }

    // ------------------------------------------------------------ tick

    pub fn present_pending(&mut self) {
        let t0 = Instant::now();
        // Snapshot the palette once for this frame; every primitive and glyph
        // maps through the same copy instead of taking the global read lock.
        self.canvas.palette = theme::current();
        let mut rects: Vec<Rect> = Vec::new();
        if self.dirty_all || self.dirty.len() > 12 {
            rects.push(Rect::new(0, 0, self.x.w as i32, self.x.h as i32));
        } else {
            for r in self.dirty.drain(..) {
                if !r.is_empty() {
                    rects.push(r);
                }
            }
        }
        self.dirty.clear();
        self.dirty_all = false;
        if rects.is_empty() {
            return;
        }
        // Coalesce overlapping damage before painting. Partial repaints often
        // accumulate the same row or footer more than once per frame.
        let mut merged: Vec<Rect> = Vec::with_capacity(rects.len());
        for mut r in rects {
            let mut i = 0;
            while i < merged.len() {
                let m = merged[i];
                if !r.intersect(m).is_empty() {
                    let x0 = r.x.min(m.x);
                    let y0 = r.y.min(m.y);
                    let x1 = r.right().max(m.right());
                    let y1 = r.bottom().max(m.bottom());
                    r = Rect::new(x0, y0, x1 - x0, y1 - y0);
                    merged.swap_remove(i);
                    i = 0;
                } else {
                    i += 1;
                }
            }
            merged.push(r);
        }
        for r in merged {
            let r = r.intersect(Rect::new(0, 0, self.x.w as i32, self.x.h as i32));
            if r.is_empty() {
                continue;
            }
            let scale = self.ui_scale;
            let pw = ((r.w as f32) * scale).round().max(1.0) as u32;
            let ph = ((r.h as f32) * scale).round().max(1.0) as u32;
            let ox = ((r.x as f32) * scale).round() as i32;
            let oy = ((r.y as f32) * scale).round() as i32;
            self.canvas.resize(pw, ph);
            self.canvas.fill(theme::WINDOW);
            self.draw_at(ox, oy);
            let px = std::mem::take(&mut self.canvas.px);
            self.x.put_image(r.x, r.y, r.w as u32, r.h as u32, &px);
            self.canvas.px = px;
        }
        self.x.flush();
        let app_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let interval = self.last_present.elapsed().as_secs_f64() * 1000.0;
        self.last_present = Instant::now();
        self.tel.frame(app_ms, interval);
        self.tel.paints += 1;
        if self.scroll_start.is_some() {
            self.tel.scroll_frames += 1;
            self.tel.scroll_frame_ms_sum += app_ms;
        }
        if !self.startup_painted {
            self.startup_painted = true;
            self.tel.first_paint_ms = Some(self.startup.elapsed().as_secs_f64() * 1000.0);
        }
        if self.tel.listing_paint_ms.is_none()
            && let Some(t0) = self.nav_t0
            && self
                .active_tab()
                .map(|t| t.len() > 0 && t.err.is_none())
                .unwrap_or(false)
        {
            self.tel.listing_paint_ms = Some(t0.elapsed().as_secs_f64() * 1000.0);
        }
        if let (Some(t), true) = (self.nav_t0, self.viewport_done_ms.is_none()) {
            let all_ready = self.all_visible_thumbs_ready();
            if all_ready {
                self.viewport_done_ms = Some(t.elapsed().as_secs_f64() * 1e3);
            }
        }
    }

    fn all_visible_thumbs_ready(&self) -> bool {
        let mut any = false;
        for id in self.visible_panes() {
            let Some(p) = self.pane(id) else { continue };
            let t = p.tab();
            if t.mode != Mode::Thumbs || t.len() == 0 || t.scanning {
                continue;
            }
            let mut v = Vec::new();
            self.visible_items(id, &mut v);
            for item in v {
                let e = t.entry(item) as usize;
                if matches!(
                    t.table.ents[e].dtype,
                    millscale_io::DT_DIR | millscale_io::DT_LNK
                ) {
                    continue;
                }
                let ext = t.ext(item).to_ascii_lowercase();
                if media_kind(&ext).is_none() {
                    continue;
                }
                any = true;
                if !matches!(
                    t.thumbs.get(e),
                    Some(ThumbState::Ready) | Some(ThumbState::Failed)
                ) {
                    return false;
                }
            }
        }
        any
    }

    fn draw_at(&mut self, ox: i32, oy: i32) {
        let mut fonts = self.fonts.take().expect("fonts");
        let mut cv = std::mem::take(&mut self.canvas);
        {
            let mut pen = crate::render::Pen {
                cv: &mut cv,
                f: &mut fonts,
                ox,
                oy,
                scale: self.ui_scale,
                m: self.metrics,
            };
            crate::render::scene(self, &mut pen);
        }
        self.canvas = cv;
        self.fonts = Some(fonts);
    }

    /// Deliver debounced directory-change rescans and keep the scoped watch
    /// set in sync (at most one request per second). The watched set is exactly
    /// what the user is browsing — never a recursive subtree — and rescans are
    /// coalesced per directory over a 350 ms window.
    fn tick_fs_watches(&mut self) {
        let now = Instant::now();
        if self
            .watch_last_send
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1))
        {
            let mut dirs: Vec<PathBuf> = Vec::new();
            for id in self.visible_panes() {
                if let Some(t) = self.pane(id).map(|p| p.tab())
                    && !dirs.contains(&t.cwd)
                {
                    dirs.push(t.cwd.clone());
                }
            }
            if self.watch_sent.as_ref() != Some(&dirs) {
                self.watch.set(dirs.clone());
                self.watch_sent = Some(dirs);
                self.watch_last_send = Some(now);
            }
        }
        let debounce = Duration::from_millis(crate::watch::REFRESH_DEBOUNCE_MS);
        let due: Vec<PathBuf> = self
            .fs_dirty
            .iter()
            .filter(|(_, t)| now.duration_since(**t) >= debounce)
            .map(|(p, _)| p.clone())
            .collect();
        for dir in due {
            self.fs_dirty.remove(&dir);
            let mut reqs: Vec<(TabId, u64, PathBuf)> = Vec::new();
            self.content.bump_generation();
            for pane in &mut self.panes {
                for tab in &mut pane.tabs {
                    if tab.cwd == dir {
                        let generation = self.work.gens.bump(tab.key);
                        tab.generation = generation;
                        tab.scanning = true;
                        reqs.push((tab.key, generation, dir.clone()));
                    }
                }
            }
            for (key, generation, path) in reqs {
                self.scan_now(key, generation, path);
            }
        }
    }

    pub fn tick(&mut self) {
        self.tick_fs_watches();
        if self.open_with.is_some() {
            self.poll_open_with();
        }
        self.poll_open_with_custom();
        if self.xdnd_out.is_some() {
            self.xdnd_tick();
        }
        if self.discovery.is_some() {
            self.poll_discovery();
        }
        if self.search.is_some() {
            self.poll_search();
        }
        if self.window_dirty && self.window_last_save.elapsed() >= Duration::from_secs(1) {
            self.save_window_record();
        }
        if self.overlay == Overlay::None
            && let Some(o) = self.pending_overlay.clone()
            && self.active_tab().map(|t| t.len() > 0).unwrap_or(false)
        {
            match o.as_str() {
                "quick" => self.open_quick(false),
                "viewer" => self.open_quick(true),
                "props" => self.open_props(),
                "about" => self.open_about(),
                "openwith" => self.open_open_with(),
                "discovery" => self.open_discovery(),
                "search" => self.open_search(),
                _ => {}
            }
            self.pending_overlay = None;
            self.invalidate_all();
        }
        if self.overlay == Overlay::Props {
            self.request_props_preview();
        }
        if self.overlay == Overlay::About && self.about.is_some() {
            let layout = self.about_layout();
            self.ensure_about_logo(layout.logo.w);
            let expired = self
                .about
                .as_ref()
                .and_then(|a| a.flash.as_ref())
                .is_some_and(|(_, at)| at.elapsed().as_secs_f32() >= 1.8);
            if expired {
                if let Some(a) = &mut self.about {
                    a.flash = None;
                }
                self.invalidate_all();
            }
        }
        if self.args.copy_path
            && !self.copied_once
            && self.active_tab().map(|t| t.len() > 0).unwrap_or(false)
        {
            self.copied_once = true;
            self.run_command(Cmd::CopyPath);
        }
        if !self.scripted_done
            && self.active_tab().map(|t| t.len() > 0).unwrap_or(false)
            && !self.active_tab().map(|t| t.scanning).unwrap_or(true)
        {
            self.scripted_done = true;
            if self.args.select_all_once {
                self.run_command(Cmd::SelectAll);
            }
            if let Some((w, h)) = self.args.thumb_box {
                let preset = self.cfg.nearest_preset(w, h);
                if let Some(t) = self.active_tab_mut() {
                    t.set_thumb_box(w, h, preset);
                }
                self.content.bump_generation();
            }
            if let Some(f) = self.args.folders_first
                && let Some(t) = self.active_tab_mut()
            {
                t.folders_first = f;
                t.resort();
            }
            if let Some(kind) = self.args.copy_kind {
                self.copy_paths_text(kind);
            }
            if self.args.open_terminal_once {
                self.open_terminal();
            }
            if self.args.bookmark_add {
                self.add_current_bookmark();
            }
            if let Some((i, label)) = self.args.bookmark_rename.clone() {
                self.bookmark_sel = Some(i);
                self.bookmark_rename_prompt();
                if let Some(edit) = &mut self.edit {
                    edit.text = label;
                    edit.cursor = edit.text.chars().count();
                }
                self.commit_edit();
            }
            if let Some(i) = self.args.bookmark_remove {
                self.remove_bookmark(i);
            }
            if let Some((from, to)) = self.args.bookmark_move {
                self.move_bookmark_to(from, to);
            }
            if let Some(i) = self.args.bookmark_open_tab {
                self.bookmark_sel = Some(i);
                self.bookmark_open_new_tab();
            }
            if let Some(target) = self.args.xdnd_drag {
                self.start_xdnd_to(target);
            }
            if let Some(name) = self.args.workspace_save.clone() {
                self.start_edit_with_text(EditTarget::WorkspaceSave, name);
                self.commit_edit();
            }
            if let Some(name) = self.args.workspace_restore.clone() {
                self.start_edit_with_text(EditTarget::WorkspaceRestore, name);
                self.commit_edit();
            }
            if let Some((from, to)) = self.args.workspace_rename.clone() {
                self.start_edit_with_text(EditTarget::WorkspaceRename, format!("{from}={to}"));
                self.commit_edit();
            }
            if let Some(name) = self.args.workspace_delete.clone() {
                self.start_edit_with_text(EditTarget::WorkspaceDelete, name);
                self.commit_edit();
            }
            if self.args.open_trash_once {
                self.open_trash();
            }
            if self.args.import_bookmarks_once {
                self.import_bookmarks();
            }
            if self.args.overlay.as_deref() == Some("sort") {
                let anchor = self
                    .pane_rect(self.active)
                    .map(|pr| {
                        let crumb = self.crumb_rect(pr);
                        let (_, sort) = self.crumb_buttons(self.active, crumb);
                        (sort.x, sort.bottom() + 4)
                    })
                    .unwrap_or((100, 100));
                self.menu = MenuState {
                    sel: 0,
                    kind: MenuKind::Sort,
                    anchor,
                };
                self.overlay = Overlay::Menu;
                self.edit = None;
                self.invalidate_all();
            }
        }
        // Expire a transient status message even when nothing else happens.
        if let Some((_, at, _)) = &self.msg
            && at.elapsed() >= Duration::from_secs(8)
        {
            self.msg = None;
            self.dirty.push(self.chrome().status);
        }
        if self.tel_tick.elapsed().as_millis() >= 400 {
            self.tel_tick = Instant::now();
            // /proc sampling is only needed for the diagnostics panel, scripted
            // telemetry dumps and scroll benchmarks. Idle browsing does not read
            // /proc every tick.
            let sample_proc =
                self.show_metrics || self.args.dump.is_some() || self.args.scroll_bench.is_some();
            if sample_proc {
                self.tel.sample_system();
            }
            if let Some(c) = &self.cache {
                let st = c.stats();
                self.cache_snap = st;
                self.tel.thumb_count = st.entries;
                self.tel.thumb_bytes = st.bytes;
                let t = st.hits + st.misses;
                self.tel.thumb_hit_rate = if t > 0 {
                    st.hits as f64 / t as f64
                } else {
                    0.0
                };
            }
            self.content_snap = self.content.snapshot();
            self.tel.pending = self.content.queue_len();
            self.tel.set_content(
                self.content_snap,
                self.cache_snap,
                self.first_thumb_ms,
                self.viewport_done_ms,
            );
            // Do not repaint an idle status bar every tick. Only live diagnostics
            // or the diagnostics overlay need periodic updates.
            if self.show_metrics {
                self.dirty.push(self.chrome().status);
            }
            if self.overlay == Overlay::Diagnostics {
                self.dirty_all = true;
            }
        }
    }

    pub fn autopilot(&mut self) {
        self.run_script();
        if let Some(t0) = self.scroll_start {
            if let Some(d) = self.args.scroll_bench
                && t0.elapsed().as_secs_f64() >= d
            {
                self.running = false;
                return;
            }
            if self.scroll_tick.elapsed().as_millis() >= 10 {
                self.scroll_tick = Instant::now();
                let id = self.active;
                let lr = self.list_rect(id);
                let (row_h, maxs, scroll) = {
                    let Some(tab) = self.active_tab() else { return };
                    let (_, _, row_h) = self.cell_metrics(tab, lr);
                    let maxs = self.max_scroll(tab, lr);
                    (row_h, maxs, tab.scroll)
                };
                if scroll >= maxs {
                    self.scroll_dir = false;
                }
                if scroll <= 0 {
                    self.scroll_dir = true;
                }
                let d = if self.scroll_dir {
                    row_h as i64
                } else {
                    -(row_h as i64)
                };
                self.scroll_by(id, d);
            }
        }
        if let Some(ms) = self.args.rescan_every
            && self.last_rescan.elapsed().as_millis() as u64 >= ms
        {
            self.last_rescan = Instant::now();
            let id = self.active;
            if let Some(p) = self.pane(id) {
                let key = p.tab().key;
                let path = p.tab().cwd.clone();
                self.load_tab(key, path, false);
            }
        }
        if let Some(secs) = self.args.endurance {
            if self.startup.elapsed().as_secs_f64() >= secs {
                self.running = false;
                return;
            }
            // Continuous scroll, reversing at the ends, keeps the scheduler,
            // stale-request abandonment and cache under realistic pressure.
            if self.endurance_scroll_tick.elapsed() >= Duration::from_millis(35) {
                self.endurance_scroll_tick = Instant::now();
                let id = self.active;
                let lr = self.list_rect(id);
                let step = self
                    .active_tab()
                    .map(|t| self.cell_metrics(t, lr).2.max(24) as i64)
                    .unwrap_or(24);
                let (scroll, maxs) = self
                    .active_tab()
                    .map(|t| (t.scroll, self.max_scroll(t, lr)))
                    .unwrap_or((0, 0));
                if scroll >= maxs {
                    self.endurance_scroll_up = true;
                }
                if scroll <= 0 {
                    self.endurance_scroll_up = false;
                }
                let d = if self.endurance_scroll_up {
                    -step
                } else {
                    step
                };
                self.scroll_by(id, d);
            }
            if self.endurance_next.elapsed() >= Duration::from_secs(4) {
                self.endurance_next = Instant::now();
                let dirs = self.args.endurance_dirs.clone();
                let dir = |i: usize| -> Option<PathBuf> {
                    (!dirs.is_empty()).then(|| dirs[i % dirs.len()].clone())
                };
                match self.endurance_phase % 10 {
                    0 => {
                        if let Some(p) = dir(self.endurance_phase / 10 + 1) {
                            self.navigate(p);
                        }
                    }
                    1 => self.set_mode(Mode::Thumbs),
                    2 => {
                        let preset = self.cfg.thumb_size.next();
                        let (w, h) = self.cfg.preset_box(preset);
                        if let Some(t) = self.active_tab_mut() {
                            t.set_thumb_box(w, h, preset);
                        }
                        self.invalidate_all();
                    }
                    3 => self.set_mode(Mode::Detailed),
                    4 => {
                        self.cfg.density = self.cfg.density.next();
                        self.apply_live_settings();
                    }
                    5 => self.cycle_pane(true),
                    6 => {
                        if let Some(p) = dir(self.endurance_phase / 10 + 3) {
                            self.navigate_to_pane(self.target, p);
                        }
                    }
                    7 => self.refresh(),
                    8 => {
                        self.cfg.frame_pct = if self.cfg.frame_pct >= 60 {
                            15
                        } else {
                            self.cfg.frame_pct + 15
                        };
                        self.invalidate_video_thumbs();
                        self.content.bump_generation();
                        self.schedule_work();
                    }
                    _ => self.toggle_hidden(),
                }
                self.endurance_phase += 1;
            }
        }
        if let Some(d) = self.args.exit_after
            && self.startup.elapsed().as_secs_f64() >= d
        {
            self.running = false;
        }
    }

    fn save_window_record(&mut self) {
        if std::env::var_os("MILLSCALE_NO_CONFIG").is_some() {
            return;
        }
        let state = self.x.window_state();
        let geom = self
            .x
            .window_geometry()
            .map(|(x, y, w, h)| Rect::new(x, y, w as i32, h as i32));
        let normal = if state == crate::window::WindowState::Normal {
            geom.or(self.window_normal)
        } else {
            self.window_normal.or(geom)
        };
        let Some(normal) = normal else {
            return;
        };
        let cx = normal.x + normal.w / 2;
        let cy = normal.y + normal.h / 2;
        let monitor = self
            .x
            .monitors
            .iter()
            .find(|m| m.contains(cx, cy))
            .or_else(|| self.x.monitors.iter().find(|m| m.primary))
            .map(|m| m.name.clone())
            .filter(|n| !n.is_empty());
        let rec = crate::window::WindowRecord::new(
            normal.x,
            normal.y,
            normal.w,
            normal.h,
            state,
            Some(normal),
            monitor,
        );
        if let Err(e) = rec.save() {
            eprintln!("millscale: window placement not saved: {e}");
        }
        self.window_state = state;
        self.window_normal = Some(normal);
        self.window_dirty = false;
        self.window_last_save = Instant::now();
    }

    pub fn shutdown(&mut self) {
        if self.no_persist {
            return;
        }
        self.save_window_record();
        self.save_session();
        if std::env::var_os("MILLSCALE_NO_CONFIG").is_none()
            && let Err(e) = self.cfg.save()
        {
            eprintln!("millscale: settings not saved: {e}");
        }
        self.tel.sample_system();
        self.content_snap = self.content.snapshot();
        if let Some(c) = &self.cache {
            self.cache_snap = c.stats();
        }
        self.tel.set_content(
            self.content_snap,
            self.cache_snap,
            self.first_thumb_ms,
            self.viewport_done_ms,
        );
        if let Some(path) = &self.args.dump {
            let _ = self.tel.dump_json(path);
            eprintln!("telemetry written to {path}");
        }
    }

    fn open_with_accessible_detail(&self) -> String {
        let Some(st) = &self.open_with else {
            return String::new();
        };
        match &st.page {
            OpenWithPage::Chooser => {
                if st.loading {
                    return "Loading applications and custom items".into();
                }
                let selected = st.rows.get(st.sel).map(|row| match row {
                    OpenWithRow::App { app, .. } => st
                        .apps
                        .get(*app)
                        .map(|a| a.name.clone())
                        .unwrap_or_default(),
                    OpenWithRow::Command { item } => st
                        .custom
                        .iter()
                        .find(|i| i.id == *item)
                        .map(|i| i.label(&st.apps))
                        .unwrap_or_default(),
                });
                format!(
                    "{} choices. {}",
                    st.rows.len(),
                    selected
                        .map(|name| format!("Selected {name}"))
                        .unwrap_or_default()
                )
            }
            OpenWithPage::Manager(manager) => {
                let mut detail = format!("{} custom items", st.custom.len());
                if let Some(error) = &manager.error {
                    detail.push_str(". ");
                    detail.push_str(error);
                } else if !st.custom_diagnostics.is_empty() {
                    detail.push_str(". Read-only: ");
                    detail.push_str(&st.custom_diagnostics.join("; "));
                }
                if manager.confirm_remove {
                    detail.push_str(". Confirm removal");
                }
                detail
            }
            OpenWithPage::Editor(editor) => {
                let mut detail = match editor.source_kind {
                    OpenWithEditorSource::Application => "Application source",
                    OpenWithEditorSource::Command => "Command source",
                }
                .to_string();
                detail.push_str(". ");
                detail.push_str(&editor.scope.label());
                if let Some(error) = &editor.error {
                    detail.push_str(". ");
                    detail.push_str(error);
                } else if editor.confirm_leave {
                    detail.push_str(". Discard this unfinished item?");
                } else if editor.pending {
                    detail.push_str(". Saving");
                }
                detail
            }
            OpenWithPage::AppPicker(picker) => {
                let selected = picker
                    .matches
                    .get(picker.sel)
                    .and_then(|idx| st.apps.get(*idx))
                    .map(|a| a.name.clone());
                format!(
                    "{} applications. {}",
                    picker.matches.len(),
                    selected
                        .map(|name| format!("Selected {name}"))
                        .unwrap_or_default()
                )
            }
        }
    }

    /// Project the visible interface into an AccessKit tree. Called from the
    /// UI thread at a bounded rate; the tree itself caps published rows.
    fn accessibility_snapshot(&self) -> crate::accessibility::Snapshot {
        let leaves = self.visible_panes();
        let active_index = leaves.iter().position(|&id| id == self.active).unwrap_or(0);
        let panes = leaves
            .iter()
            .filter_map(|id| self.pane(*id))
            .map(|pane| {
                let tab = pane.tab();
                let (rows, selected) = if tab.mode == Mode::Tree {
                    (
                        tab.tree_rows
                            .iter()
                            .take(crate::accessibility::MAX_ROWS)
                            .enumerate()
                            .map(|(i, row)| crate::accessibility::RowSnapshot {
                                name: row.name.clone(),
                                selected: i == tab.tree_sel,
                            })
                            .collect(),
                        tab.tree_sel,
                    )
                } else {
                    (
                        (0..tab.len())
                            .take(crate::accessibility::MAX_ROWS)
                            .map(|i| crate::accessibility::RowSnapshot {
                                name: String::from_utf8_lossy(tab.raw_name(i)).into_owned(),
                                selected: tab.selected.contains(&tab.entry(i)),
                            })
                            .collect(),
                        tab.sel,
                    )
                };
                crate::accessibility::PaneSnapshot {
                    label: format!("Pane: {}", tab.cwd.display()),
                    rows,
                    selected,
                }
            })
            .collect();
        let mut side_lists = Vec::new();
        if let Some(tab) = self.active_tab() {
            if tab.mode == Mode::Column {
                for (path, rows) in &tab.ancestors {
                    side_lists.push(crate::accessibility::PaneSnapshot {
                        label: format!("Ancestor: {}", path.display()),
                        rows: rows
                            .iter()
                            .take(crate::accessibility::MAX_ROWS)
                            .map(|(name, _)| crate::accessibility::RowSnapshot {
                                name: name.clone(),
                                selected: false,
                            })
                            .collect(),
                        selected: 0,
                    });
                }
            }
            if tab.group_by != crate::model::GroupBy::None {
                side_lists.push(crate::accessibility::PaneSnapshot {
                    label: "Groups".into(),
                    rows: tab
                        .groups
                        .iter()
                        .take(crate::accessibility::MAX_ROWS)
                        .map(|(label, _, _)| crate::accessibility::RowSnapshot {
                            name: label.clone(),
                            selected: false,
                        })
                        .collect(),
                    selected: 0,
                });
            }
        }
        let sidebar = self
            .sidebar_layout()
            .into_iter()
            .filter(|(_, item)| !item.header && !item.label.is_empty())
            .take(64)
            .map(|(_, item)| item.label)
            .collect();
        let dialog =
            (self.overlay != Overlay::None).then(|| crate::accessibility::DialogSnapshot {
                title: if self.overlay == Overlay::OpenWith {
                    match self.open_with.as_ref().map(|s| &s.page) {
                        Some(OpenWithPage::Chooser) => "Open With".into(),
                        Some(OpenWithPage::Manager(_)) => "Custom Open With items".into(),
                        Some(OpenWithPage::Editor(e)) if e.id.is_some() => {
                            "Edit custom Open With item".into()
                        }
                        Some(OpenWithPage::Editor(_)) => "Add custom Open With item".into(),
                        Some(OpenWithPage::AppPicker(_)) => {
                            "Choose an installed application".into()
                        }
                        None => "Open With".into(),
                    }
                } else {
                    format!("{:?}", self.overlay)
                },
                detail: if self.overlay == Overlay::OpenWith {
                    self.open_with_accessible_detail()
                } else {
                    self.msg
                        .as_ref()
                        .map(|(text, _, _)| text.clone())
                        .unwrap_or_default()
                },
            });
        let status = self
            .msg
            .as_ref()
            .map(|(text, _, _)| text.clone())
            .unwrap_or_else(|| {
                self.active_tab()
                    .map(|t| format!("{} items", t.len()))
                    .unwrap_or_default()
            });
        crate::accessibility::Snapshot {
            title: "Millscale".into(),
            status,
            sidebar,
            panes,
            active_pane: active_index,
            side_lists,
            dialog,
        }
    }

    fn apply_accessibility_action(&mut self, action: crate::accessibility::Request) {
        use crate::accessibility::Request;
        let leaves = self.visible_panes();
        match action {
            Request::FocusPane(p) => {
                if let Some(&id) = leaves.get(p) {
                    self.active = id;
                    self.invalidate_all();
                }
            }
            Request::FocusRow(p, r) | Request::ClickRow(p, r) => {
                let Some(&id) = leaves.get(p) else { return };
                self.active = id;
                let click = matches!(action, Request::ClickRow(..));
                let mut tree = false;
                if let Some(tab) = self.active_tab_mut()
                    && tab.len() > 0
                {
                    if tab.mode == Mode::Tree {
                        tree = true;
                        tab.tree_sel = r.min(tab.tree_rows.len().saturating_sub(1));
                    } else {
                        tab.sel = r.min(tab.len() - 1);
                        tab.select_cursor();
                    }
                }
                self.invalidate_all();
                if click {
                    if tree {
                        self.tree_activate();
                    } else {
                        self.activate_selection();
                    }
                }
            }
        }
    }

    fn advance_gif(&mut self) {
        let changed = self
            .quick
            .as_mut()
            .and_then(|q| q.gif.as_mut())
            .is_some_and(|g| g.advance(Instant::now()));
        if changed {
            self.invalidate_all();
        }
    }

    fn update_accessibility(&mut self) {
        let actions: Vec<_> = self
            .a11y_actions
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for action in actions {
            self.apply_accessibility_action(action);
        }
        if self.a11y_tick.elapsed() < Duration::from_millis(250) {
            return;
        }
        self.a11y_tick = Instant::now();
        let snapshot = self.accessibility_snapshot();
        if let Some(a11y) = &mut self.a11y {
            a11y.update(&snapshot);
            a11y.set_bounds(self.x.w, self.x.h);
        }
    }

    fn tree_move(&mut self, delta: i32) {
        let row_h = self.metrics.row_h.max(1) as i64;
        let lr = self.list_rect(self.active);
        let visible = (lr.h as i64 / row_h).max(1);
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        if tab.tree_rows.is_empty() {
            return;
        }
        let max = tab.tree_rows.len() - 1;
        tab.tree_sel = (tab.tree_sel as i32 + delta).clamp(0, max as i32) as usize;
        let sel = tab.tree_sel as i64;
        if sel * row_h < tab.scroll {
            tab.scroll = sel * row_h;
        } else if sel >= tab.scroll / row_h + visible {
            tab.scroll = (sel - visible + 1) * row_h;
        }
    }

    fn tree_toggle(&mut self, index: usize) {
        let Some(tab) = self.active_tab() else { return };
        let Some(row) = tab.tree_rows.get(index).cloned() else {
            return;
        };
        if row.dtype != millscale_io::DT_DIR {
            return;
        }
        let key = tab.key;
        let expanded = tab.tree_expanded.contains(&row.path);
        let has_children = tab.tree_children.contains_key(&row.path);
        if let Some(tab) = self.active_tab_mut() {
            if expanded {
                tab.tree_expanded.remove(&row.path);
            } else {
                tab.tree_expanded.insert(row.path.clone());
            }
            tab.rebuild_tree();
        }
        if !expanded && !has_children {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1);
            let _ = self.work.children(key, nonce, row.path);
        }
        self.invalidate_all();
    }

    fn tree_activate(&mut self) {
        let Some(tab) = self.active_tab() else { return };
        let Some(row) = tab.tree_rows.get(tab.tree_sel).cloned() else {
            return;
        };
        if row.dtype == millscale_io::DT_DIR {
            let index = tab.tree_sel;
            self.tree_toggle(index);
        } else {
            self.set_msg(
                "Tree view selects files; use Quick Look to preview them",
                false,
            );
        }
    }

    fn tree_click(&mut self, id: PaneId, x: i32, y: i32) -> bool {
        let Some(tab) = self.pane(id).map(|p| p.tab()) else {
            return false;
        };
        if tab.mode != Mode::Tree {
            return false;
        }
        let lr = self.list_rect(id);
        if !lr.contains(x, y) {
            return false;
        }
        let row_h = self.metrics.row_h.max(1) as i64;
        let first = (tab.scroll / row_h).max(0) as usize;
        let index = first + ((y - lr.y) / row_h as i32) as usize;
        if index >= tab.tree_rows.len() {
            return false;
        }
        let depth = tab.tree_rows[index].depth as i32;
        let chevron_x = lr.x + 8 + depth * 18;
        let on_chevron = x >= chevron_x && x < chevron_x + 18;
        if let Some(tab) = self.active_tab_mut() {
            tab.tree_sel = index;
            tab.select_cursor();
        }
        if on_chevron {
            self.tree_toggle(index);
        }
        self.invalidate_all();
        true
    }

    fn request_parent_for_active(&mut self) {
        let Some(key) = self.active_tab().map(|t| t.key) else {
            return;
        };
        self.request_parent(key);
    }

    fn request_parent(&mut self, key: TabId) {
        let Some(tab) = self.tab_by_key(key) else {
            return;
        };
        if tab.mode != Mode::Column {
            return;
        }
        let paths: Vec<PathBuf> = tab
            .cwd
            .ancestors()
            .skip(1)
            .take(3)
            .map(|p| p.to_path_buf())
            .collect();
        if paths.is_empty() {
            return;
        }
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        if let Some(tab) = self.tab_by_key_mut(key) {
            tab.parent_nonce = nonce;
            tab.parent_rows = None;
            tab.ancestors.clear();
        }
        let _ = self.work.ancestors(key, nonce, paths);
    }

    fn column_parent_click(&mut self, id: PaneId, x: i32, y: i32) -> bool {
        let Some(tab) = self.pane(id).map(|p| p.tab()) else {
            return false;
        };
        if tab.mode != Mode::Column {
            return false;
        }
        let full = self.full_list_rect(id);
        let right = self.list_rect(id);
        if x < full.x || x >= right.x || y < full.y + 28 || y >= full.bottom() {
            return false;
        }
        let n = tab.ancestors.len().max(1) as i32;
        let col_w = (full.w / (n + 1)).max(1);
        let col = ((x - full.x) / col_w).clamp(0, n - 1) as usize;
        let row = ((y - (full.y + 28)) / 23) as usize;
        let (base, rows) = if let Some((path, rows)) = tab.ancestors.get(col) {
            (path.clone(), rows)
        } else if let Some(rows) = tab.parent_rows.as_ref() {
            let Some(parent) = tab.cwd.parent() else {
                return false;
            };
            (parent.to_path_buf(), rows)
        } else {
            return false;
        };
        let Some((name, dtype)) = rows.get(row).cloned() else {
            return false;
        };
        if dtype != 1 {
            return false;
        }
        self.navigate_to_pane(id, base.join(name));
        true
    }

    pub fn full_list_rect(&self, id: PaneId) -> Rect {
        let Some(pr) = self.pane_rect(id) else {
            return Rect::ZERO;
        };
        let top = theme::TAB_H + theme::CRUMB_H;
        let f = self.footer_h();
        Rect::new(pr.x + 1, pr.y + top, pr.w - 2, pr.h - top - f - 1)
    }

    fn current_session(&self) -> Session {
        let leaves = self.visible_panes();
        let mut panes = Vec::new();
        for id in &leaves {
            let Some(p) = self.pane(*id) else { continue };
            let mut tabs = Vec::new();
            let mut active_tab = 0;
            for (idx, t) in p.tabs.iter().enumerate() {
                // Desktop-opened tabs are ephemeral; saving one would let an
                // external "open folder" overwrite the user's layout. Virtual
                // locations are typed state and have no durable local path.
                if t.external || t.is_virtual() {
                    continue;
                }
                if idx == p.active {
                    active_tab = tabs.len();
                }
                tabs.push(SessionTab {
                    path: t.cwd.clone(),
                    history: t.history.entries.clone(),
                    hist_pos: t.history.pos,
                    sort: t.sort.as_u8(),
                    desc: t.desc,
                    mode: t.mode.as_u8(),
                    filter: t.filter.clone(),
                    group_by: t.group_by.as_u8(),
                    preview_pane: t.preview_pane,
                    scroll: t.scroll,
                    thumb: t.thumb.as_u8(),
                    thumb_box: Some((t.thumb_w, t.thumb_h)),
                    folders_first: t.folders_first,
                    name_w: t.name_w.unwrap_or(0),
                    col_w: [
                        t.col_w[0].unwrap_or(0),
                        t.col_w[1].unwrap_or(0),
                        t.col_w[2].unwrap_or(0),
                    ],
                });
            }
            if tabs.is_empty() {
                // Every tab in this pane was ephemeral. Keep the session
                // shape valid with a neutral home tab rather than an empty
                // pane that the loader cannot restore.
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("/"));
                tabs.push(SessionTab {
                    path: home.clone(),
                    history: vec![home],
                    hist_pos: 0,
                    sort: SortKey::Name.as_u8(),
                    desc: false,
                    mode: Mode::Detailed.as_u8(),
                    filter: String::new(),
                    group_by: 0,
                    preview_pane: false,
                    scroll: 0,
                    thumb: self.cfg.thumb_size.as_u8(),
                    thumb_box: None,
                    folders_first: self.cfg.folders_first,
                    name_w: 0,
                    col_w: [0; 3],
                });
                active_tab = 0;
            }
            let active_tab = active_tab.min(tabs.len().saturating_sub(1));
            panes.push(SessionPane { tabs, active_tab });
        }
        let mut ratios = Vec::new();
        self.layout.collect_ratios(&mut ratios);
        Session {
            preset: self.preset,
            ratios,
            active: leaves.iter().position(|&id| id == self.active).unwrap_or(0),
            target: leaves.iter().position(|&id| id == self.target).unwrap_or(0),
            panes,
        }
    }

    fn save_session(&mut self) {
        if self.args.no_session
            || std::env::var_os("MILLSCALE_NO_CONFIG").is_some()
            || !self.cfg.restore_session
        {
            return;
        }
        let s = self.current_session();
        if let Err(e) = s.save()
            && !self.session_warned
        {
            self.session_warned = true;
            eprintln!("millscale: session not saved: {e}");
        }
    }

    /// Apply a pending handler-launch activation, forwarding the launcher's
    /// startup token to the platform raise operation.
    fn activate_window(&mut self) {
        if !self.pending_activate {
            return;
        }
        self.pending_activate = false;
        let startup_id = self.pending_startup_id.take();
        self.x.raise(startup_id.as_deref());
    }

    pub fn run(mut self) {
        while self.running {
            self.activate_window();
            self.update_accessibility();
            let launches: Vec<ipc::Launch> = self
                .ipc
                .as_ref()
                .map(|ipc| ipc.rx.try_iter().collect())
                .unwrap_or_default();
            for launch in launches {
                self.apply_running_launch(launch);
            }
            let mut busy = false;
            while let Some(ev) = self.x.poll_event() {
                self.handle_event(ev);
                busy = true;
            }
            let mut n = 0;
            while let Ok(m) = self.content_rx.try_recv() {
                self.handle_content(m);
                busy = true;
                n += 1;
                if n > 2000 {
                    break;
                }
            }
            let mut n = 0;
            while let Ok(m) = self.rx.try_recv() {
                self.handle_msg(m);
                busy = true;
                n += 1;
                if n > 2000 {
                    break;
                }
            }
            let mut n = 0;
            while let Ok(m) = self.op_rx.try_recv() {
                self.handle_op_msg(m);
                busy = true;
                n += 1;
                if n > 200 {
                    break;
                }
            }
            if self.schedule_work() {
                busy = true;
            }
            self.tick();
            self.advance_gif();
            if self.dirty_all || !self.dirty.is_empty() {
                self.present_pending();
                busy = true;
            }
            self.autopilot();
            if !self.running {
                break;
            }
            if !busy {
                // Worker channels wake the poll/calloop through the self-pipe,
                // so only genuinely armed timers shorten the sleep. A settled
                // gallery or Quick Look sleeps with timeout -1.
                let timeout = self.next_wait_ms(Instant::now());
                self.x.wait(timeout);
            }
        }
        self.shutdown();
    }
}

fn insert_edit_char(edit: &mut Edit, ch: char) -> bool {
    if edit.select_all {
        edit.text.clear();
        edit.cursor = 0;
        edit.select_all = false;
    }
    if edit.text.chars().count() >= MAX_EDIT_CHARS {
        return false;
    }
    let byte = char_to_byte(&edit.text, edit.cursor);
    edit.text.insert(byte, ch);
    edit.cursor += 1;
    true
}

fn compose_multi(seq: &str) -> Option<char> {
    Some(match seq {
        "ae" => 'æ',
        "AE" => 'Æ',
        "oe" => 'œ',
        "OE" => 'Œ',
        "ss" => 'ß',
        "!!" => '¡',
        "??" => '¿',
        "<<" => '«',
        ">>" => '»',
        "//" => '÷',
        "/O" => 'Ø',
        "/o" => 'ø',
        "c," => 'ç',
        "C," => 'Ç',
        "n~" => 'ñ',
        "N~" => 'Ñ',
        "e'" => 'é',
        "E'" => 'É',
        "a`" => 'à',
        "a^" => 'â',
        "a\"" => 'ä',
        "o^" => 'ô',
        "u\"" => 'ü',
        "i^" => 'î',
        "''" => '’',
        "<3" => '♥',
        "tm" => '™',
        "(c)" => '©',
        "(r)" => '®',
        "--" => '–',
        "---" => '—',
        "..." => '…',
        _ => return None,
    })
}

fn multi_prefix(seq: &str) -> bool {
    const KEYS: &[&str] = &[
        "ae", "AE", "oe", "OE", "ss", "!!", "??", "<<", ">>", "//", "/O", "/o", "c,", "C,", "n~",
        "N~", "e'", "E'", "a`", "a^", "a\"", "o^", "u\"", "i^", "''", "<3", "tm", "(c)", "(r)",
        "--", "---", "...",
    ];
    KEYS.iter().any(|k| k.starts_with(seq))
}

/// Printable character for a keysym. X11/Wayland encode non-Latin-1 Unicode as
/// `0x01000000 | codepoint`; smaller keysyms use the legacy encoding, where
/// character blocks end before the function/modifier range at 0xfd00. Rejecting
/// that raw range matters because the values are valid Unicode scalars: Shift_L
/// is 0xffe1 (U+FFE1) and previously typed a character that looked like a space.
/// Control characters are rejected so they cannot enter a single-line field.
fn keysym_text_char(sym: u32) -> Option<char> {
    let cp = if sym & 0xff00_0000 == 0x0100_0000 {
        sym & 0x00ff_ffff
    } else if sym < 0xfd00 {
        sym
    } else {
        return None;
    };
    char::from_u32(cp).filter(|c| !c.is_control())
}

/// Combining mark for an X11/Wayland dead-key keysym.
fn dead_combining(sym: u32) -> Option<char> {
    Some(match sym {
        0xfe50 => '\u{0300}', // grave
        0xfe51 => '\u{0301}', // acute
        0xfe52 => '\u{0302}', // circumflex
        0xfe53 => '\u{0303}', // tilde
        0xfe54 => '\u{0304}', // macron
        0xfe55 => '\u{0306}', // breve
        0xfe56 => '\u{0307}', // abovedot
        0xfe57 => '\u{0308}', // diaeresis
        0xfe58 => '\u{030a}', // abovering
        0xfe59 => '\u{030b}', // doubleacute
        0xfe5a => '\u{030c}', // caron
        0xfe5b => '\u{0327}', // cedilla
        0xfe5c => '\u{0328}', // ogonek
        _ => return None,
    })
}

fn accent_label(mark: char) -> &'static str {
    match mark {
        '\u{0300}' => "`",
        '\u{0301}' => "´",
        '\u{0302}' => "^",
        '\u{0303}' => "~",
        '\u{0304}' => "¯",
        '\u{0306}' => "˘",
        '\u{0307}' => "˙",
        '\u{0308}' => "¨",
        '\u{030a}' => "˚",
        '\u{030b}' => "˝",
        '\u{030c}' => "ˇ",
        '\u{0327}' => "¸",
        '\u{0328}' => "˛",
        _ => "?",
    }
}

fn compose_dead(base: char, combining: char) -> Option<char> {
    use unicode_normalization::UnicodeNormalization;
    if base == ' ' {
        return Some(match combining {
            '\u{0300}' => '`',
            '\u{0301}' => '´',
            '\u{0302}' => '^',
            '\u{0303}' => '~',
            '\u{0308}' => '¨',
            '\u{0327}' => '¸',
            _ => return None,
        });
    }
    let composed: String = format!("{base}{combining}").nfc().collect();
    let mut chars = composed.chars();
    let c = chars.next()?;
    if chars.next().is_none() {
        Some(c)
    } else {
        None
    }
}

/// Text representation for the clipboard. Valid UTF-8 is literal; invalid
/// bytes become `\xNN` rather than a replacement character. Embedded newlines
/// stay literal (and remain ambiguous in a multi-path list, as documented).
fn bytes_text(raw: &[u8]) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while !rest.is_empty() {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                break;
            }
            Err(e) => {
                let (valid, bad) = rest.split_at(e.valid_up_to());
                out.push_str(std::str::from_utf8(valid).unwrap_or(""));
                let n = e.error_len().unwrap_or(bad.len()).min(bad.len()).max(1);
                for b in &bad[..n] {
                    out.push_str(&format!("\\x{b:02x}"));
                }
                rest = &bad[n..];
            }
        }
    }
    out
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1 << 30 {
        format!("{:.1} GiB", bytes as f64 / (1u64 << 30) as f64)
    } else if bytes >= 1 << 20 {
        format!("{:.1} MiB", bytes as f64 / (1u64 << 20) as f64)
    } else if bytes >= 1 << 10 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn preset_text((w, h): (i32, i32)) -> String {
    format!("{w}×{h}")
}

fn parse_preset_box(text: &str) -> Option<(i32, i32)> {
    let (w, h) = if let Some((w, h)) = text.split_once(['x', '×']) {
        (w.trim().parse::<i32>().ok()?, h.trim().parse::<i32>().ok()?)
    } else {
        let h = text.trim().parse::<i32>().ok()?;
        (h * 4 / 3, h)
    };
    if (crate::theme::THUMB_MIN..=crate::theme::THUMB_MAX).contains(&w)
        && (crate::theme::THUMB_MIN..=crate::theme::THUMB_MAX).contains(&h)
    {
        Some((w, h))
    } else {
        None
    }
}

/// Convert a logical image slot to the physical decode request. The worker
/// enforces the same bounds; keeping the conversion in one function makes the
/// scale behaviour testable without a display.
/// Fit the four detailed-listing columns into the pane width.
///
/// Fixed preferred widths are honoured when there is room. On a narrow logical
/// pane (a high display scale or a narrow window) the optional columns shrink
/// proportionally instead of drawing over each other, and the name column keeps
/// at least half the width when the pane is very small.
fn fit_detail_columns(
    lr_w: i32,
    requested_name: i32,
    size_req: i32,
    type_req: i32,
    date_req: i32,
) -> (i32, i32, i32, i32) {
    let lr_w = lr_w.max(1);
    let size_req = size_req.clamp(72, 200);
    let type_req = type_req.clamp(90, 260);
    let date_req = date_req.clamp(110, 280);
    let requested = requested_name.clamp(1, lr_w);
    let available = (lr_w - requested).max(0);
    if available >= size_req + type_req + date_req {
        return (requested, size_req, type_req, date_req);
    }
    // Optional columns disappear in priority order (Type, then Modified)
    // rather than being crushed into illegible slivers. Whenever a column is
    // shown it keeps a legible minimum, and the name column always fills the
    // remaining width exactly.
    let name_floor = 160.min(lr_w * 55 / 100).max(1);
    let avail = (lr_w - name_floor).max(0);
    let (size_w, type_w, date_w) = if avail >= 72 + 72 + 116 {
        let size_w = 76;
        let type_w = 72;
        let date_w = (avail - 148).min(date_req);
        (size_w, type_w, date_w)
    } else if avail >= 72 + 116 {
        let size_w = 72;
        let date_w = (avail - 72).min(date_req);
        (size_w, 0, date_w)
    } else if avail >= 72 {
        (avail.min(size_req), 0, 0)
    } else {
        return (lr_w, 0, 0, 0);
    };
    let name_w = (lr_w - size_w - type_w - date_w).max(1);
    (name_w, size_w, type_w, date_w)
}

pub fn physical_thumbnail_request(w: i32, h: i32, scale: f32) -> (u32, u32) {
    let scale = scale.clamp(1.0, 2.0);
    let w = ((w.max(1) as f32) * scale).round().clamp(1.0, 8192.0) as u32;
    let h = ((h.max(1) as f32) * scale).round().clamp(1.0, 8192.0) as u32;
    (w, h)
}

fn path_text(p: &Path) -> String {
    bytes_text(p.as_os_str().as_bytes())
}

/// Whether the desktop or an explicit environment override asks for a
/// high-contrast presentation. GTK exposes the theme name; a forced-colours
/// desktop without that name can set `MILLSCALE_HIGH_CONTRAST=1`.
fn desktop_high_contrast() -> bool {
    let forced = std::env::var_os("MILLSCALE_HIGH_CONTRAST")
        .map(|v| {
            let v = v.to_string_lossy().to_ascii_lowercase();
            !v.is_empty() && v != "0" && v != "false" && v != "no"
        })
        .unwrap_or(false);
    desktop_high_contrast_from(std::env::var("GTK_THEME").ok().as_deref(), forced)
}

fn desktop_high_contrast_from(gtk_theme: Option<&str>, forced: bool) -> bool {
    forced
        || gtk_theme
            .map(|v| v.to_ascii_lowercase().contains("highcontrast"))
            .unwrap_or(false)
}

fn app_show_metrics(cfg: &Config) -> bool {
    cfg.diagnostics
}

/// Resolve the content worker pool: the persisted setting is the normal source,
/// and an explicit `--content-workers` value overrides it for scripted runs.
fn content_worker_count(args: &Args, cfg: &Config) -> usize {
    let requested = args.content_workers.unwrap_or(cfg.workers as usize);
    crate::config::clamp_workers(u32::try_from(requested).unwrap_or(u32::MAX)) as usize
}

/// Rotate a packed `Px` buffer clockwise by `turns` quarter-turns.
fn rotate_pixels(
    src: &[crate::gfx::Px],
    w: u32,
    h: u32,
    turns: u8,
) -> (Vec<crate::gfx::Px>, u32, u32) {
    let turns = turns % 4;
    if turns == 0 || w == 0 || h == 0 {
        return (src.to_vec(), w, h);
    }
    let (nw, nh) = (h, w);
    let mut out = vec![0; src.len()];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = match turns {
                1 => (h - 1 - y, x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (y, w - 1 - x),
            };
            out[(dy * nw + dx) as usize] = src[(y * w + x) as usize];
        }
    }
    (out, nw, nh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    #[test]
    fn find_files_shortcut_resolves_and_single_letter_f_scripts_are_text() {
        let km = Config::default().keymap();
        let chord = crate::keymap::parse_chord("Ctrl+Shift+F").expect("chord");
        assert_eq!(km.resolve(chord), Some(Cmd::FindFiles));
        // The script parser used to treat a lone `f` as an F-key and reject it,
        // which made `key ctrl+shift+f` untestable.
        let steps = parse_script("key f\nkey f5\n").expect("script");
        assert!(matches!(
            steps[0],
            ScriptStep::Key {
                sym: 0x66,
                ctrl: false,
                ..
            }
        ));
        assert!(
            parse_script("type café\n").is_err(),
            "non-ASCII typing must be rejected, not silently dropped"
        );
        assert!(matches!(
            steps[1],
            ScriptStep::Key {
                sym: 0xffc2,
                ctrl: false,
                ..
            }
        ));
    }

    #[test]
    fn search_click_toggles_the_content_option_and_starts_with_it() {
        let mut app = test_app(1600, 1000);
        app.run_command(Cmd::FindFiles);
        app.search.as_mut().unwrap().simple = "needle".into();
        let layout = app.search_layout();
        let (focus, rect) = layout
            .options
            .iter()
            .find(|(f, _)| *f == SearchFocus::SimpleContents)
            .copied()
            .expect("content option");
        app.search_click(rect.x + 5, rect.y + 5);
        let st = app.search.as_ref().unwrap();
        assert_eq!(st.focus, focus);
        assert!(st.simple_contents, "click must toggle the content option");
        assert_eq!(st.simple, "needle");
        app.search_click(layout.run.x + 5, layout.run.y + 5);
        assert!(app.search.as_ref().unwrap().running);
        assert_eq!(app.search.as_ref().unwrap().query().content, "needle");
        app.close_search();
    }

    #[test]
    fn find_files_command_opens_search_over_the_active_directory() {
        let mut app = test_app(1600, 1000);
        let cwd = app.active_tab().unwrap().cwd.clone();
        app.run_command(Cmd::FindFiles);
        assert_eq!(app.overlay, Overlay::Search);
        let st = app.search.as_ref().expect("search state");
        assert_eq!(st.root, cwd);
        assert!(matches!(
            app.edit.as_ref().map(|e| e.target),
            Some(EditTarget::Search(SearchField::Simple))
        ));
    }

    #[test]
    fn search_typing_tab_toggle_and_escape_route_through_the_shared_editor() {
        let mut app = test_app(1600, 1000);
        app.run_command(Cmd::FindFiles);
        for ch in "needle".chars() {
            app.key(ch as u32, false, false, false, false, false);
        }
        assert_eq!(app.search.as_ref().unwrap().simple, "needle");
        app.key(KEY_TAB, false, false, false, false, false);
        assert!(app.edit.is_none(), "a checkbox must not own a text edit");
        assert_eq!(
            app.search.as_ref().unwrap().focus,
            SearchFocus::SimpleRecursive
        );
        assert!(app.search.as_ref().unwrap().recursive);
        app.key(KEY_SPACE, false, false, false, false, false);
        assert!(!app.search.as_ref().unwrap().recursive);
        assert!(app.search.as_ref().unwrap().dirty);
        // Tab from Subfolders reaches "Search inside files"; Space toggles it.
        app.key(KEY_TAB, false, false, false, false, false);
        assert_eq!(
            app.search.as_ref().unwrap().focus,
            SearchFocus::SimpleContents
        );
        app.key(KEY_SPACE, false, false, false, false, false);
        assert!(
            app.search.as_ref().unwrap().simple_contents,
            "Space on the content checkbox must enable content search"
        );
        app.key(KEY_ESCAPE, false, false, false, false, false);
        assert_eq!(app.overlay, Overlay::None);
        assert!(app.search.is_none());
    }

    #[test]
    fn search_batches_and_done_update_the_result_list_and_telemetry() {
        let mut app = test_app(1600, 1000);
        app.run_command(Cmd::FindFiles);
        let dir = app.active_tab().unwrap().cwd.clone();
        let (tx, rx) = mpsc::sync_channel(4);
        {
            let st = app.search.as_mut().unwrap();
            st.rx = Some(rx);
            st.running = true;
        }
        let progress = crate::search::Progress {
            visited: 7,
            ..Default::default()
        };
        let hit = crate::search::Hit {
            path: dir.join("found.txt"),
            is_dir: false,
            size: 3,
            mtime: 0,
            name_match: true,
            path_match: false,
            content: None,
        };
        tx.send(crate::search::Event::Batch {
            hits: vec![hit],
            progress,
        })
        .unwrap();
        tx.send(crate::search::Event::Done(crate::search::Summary {
            hits: 1,
            progress,
            cancelled: false,
            truncated: false,
            limit: None,
            elapsed_ms: 4.0,
            error: None,
        }))
        .unwrap();
        app.poll_search();
        let st = app.search.as_ref().unwrap();
        assert_eq!(st.hits.len(), 1);
        assert!(!st.running);
        assert_eq!(st.progress.visited, 7);
        assert_eq!(st.summary.as_ref().unwrap().hits, 1);
        assert_eq!(app.tel.search_hits, 1);
        assert_eq!(app.tel.search_visited, 7);
        assert!(!app.tel.search_running);
    }

    #[test]
    fn search_reveal_selects_the_raw_name_in_the_active_tab() {
        let mut app = test_app(1200, 800);
        install_test_entries(&mut app, &["a.txt", "b.txt"]);
        let dir = app.active_tab().unwrap().cwd.clone();
        app.run_command(Cmd::FindFiles);
        {
            let st = app.search.as_mut().unwrap();
            st.hits.push(crate::search::Hit {
                path: dir.join("b.txt"),
                is_dir: false,
                size: 1,
                mtime: 0,
                name_match: true,
                path_match: false,
                content: None,
            });
            st.sel = 0;
        }
        app.search_choose();
        assert_eq!(app.overlay, Overlay::None);
        let tab = app.active_tab().unwrap();
        assert_eq!(tab.display_name(tab.sel), "b.txt");
        assert_eq!(tab.selected.len(), 1);
    }

    #[test]
    fn search_close_sets_the_worker_cancel_flag() {
        let mut app = test_app(1200, 800);
        app.run_command(Cmd::FindFiles);
        let cancel = {
            let st = app.search.as_mut().unwrap();
            st.running = true;
            st.cancel.clone()
        };
        app.close_search();
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
        assert!(app.search.is_none());
        assert_eq!(app.overlay, Overlay::None);
    }

    #[test]
    fn search_layout_fits_advanced_form_and_results_at_the_minimum_window() {
        let mut app = test_app(900, 600);
        app.run_command(Cmd::FindFiles);
        app.search_set_mode(SearchMode::Advanced);
        let layout = app.search_layout();
        for rect in [
            layout.dialog,
            layout.simple_tab,
            layout.advanced_tab,
            layout.name.unwrap(),
            layout.content.unwrap(),
            layout.types.unwrap(),
            layout.min.unwrap(),
            layout.max.unwrap(),
            layout.results,
            layout.run,
            layout.close,
        ] {
            assert!(
                rect.x >= layout.dialog.x && rect.right() <= layout.dialog.right(),
                "control escapes the dialog: {rect:?}"
            );
        }
        assert!(!layout.options.is_empty());
        assert!(layout.results.h >= 44);
        assert!(!layout.result_rows.is_empty());
    }

    #[test]
    fn content_worker_count_uses_setting_unless_cli_overrides() {
        let cfg = Config {
            workers: 7,
            ..Config::default()
        };
        let mut args = Args::default();
        assert_eq!(content_worker_count(&args, &cfg), 7);
        args.content_workers = Some(2);
        assert_eq!(content_worker_count(&args, &cfg), 2);
        args.content_workers = Some(0);
        assert_eq!(content_worker_count(&args, &cfg), 1);
        args.content_workers = Some(5_000);
        assert_eq!(content_worker_count(&args, &cfg), 8);

        assert_eq!(crate::config::clamp_cache_mb(0), 16);
        assert_eq!(crate::config::clamp_cache_mb(u32::MAX), 4096);
        assert_eq!(crate::config::clamp_worker_mem_mb(0), 128);
        assert_eq!(crate::config::clamp_worker_mem_mb(u32::MAX), 8192);
        assert_eq!(crate::config::clamp_content_mem_mb(0), 16);
        assert_eq!(crate::config::clamp_queue(0), 8);
        assert_eq!(crate::config::clamp_queue(u32::MAX), 4096);
    }

    #[test]
    fn clipboard_text_preserves_invalid_bytes_and_newlines() {
        let raw = b"a b\n\xff.md";
        assert_eq!(bytes_text(raw), "a b\n\\xff.md");
        let p = PathBuf::from(std::ffi::OsString::from_vec(raw.to_vec()));
        assert_eq!(path_text(&p), "a b\n\\xff.md");
    }

    #[test]
    fn preset_dimension_parser_accepts_box_or_single_height() {
        assert_eq!(parse_preset_box("240x180"), Some((240, 180)));
        assert_eq!(parse_preset_box("240×180"), Some((240, 180)));
        assert_eq!(parse_preset_box("180"), Some((240, 180)));
        assert_eq!(parse_preset_box("10x10"), None);
        assert_eq!(parse_preset_box("nope"), None);
        assert_eq!(parse_preset_box("999x100"), None);
    }

    #[test]
    fn operation_confirmation_is_a_general_setting() {
        let rows = settings_rows(0);
        assert!(
            rows.iter().any(|r| r.key == SettingKey::ConfirmOperations),
            "the opt-in operation confirmation must be reachable in Settings → General"
        );
        assert!(
            setting_is_toggle(SettingKey::ConfirmOperations),
            "a boolean setting must render as a switch"
        );
        assert!(
            rows.iter()
                .any(|r| r.key == SettingKey::ConfirmOperationClose),
            "the completed-report close preference must be reachable in Settings → General"
        );
        assert!(setting_is_toggle(SettingKey::ConfirmOperationClose));
        assert!(!Config::default().confirm_operation_close);
        assert!(!Config::default().confirm_operations);
    }

    /// The irreversible disposal is only safe if it is discoverable and visible;
    /// an invisible default would make the destructive path undocumented.
    #[test]
    fn drag_move_source_is_a_desktop_setting_showing_its_policy() {
        let rows = settings_rows(4);
        let row = rows
            .iter()
            .find(|r| r.key == SettingKey::DndMoveSource)
            .expect("drag-move disposal must be reachable in Settings \u{2192} Desktop");
        assert!(
            row.desc.contains("move"),
            "the row must explain what it governs: {}",
            row.desc
        );
        assert!(
            !setting_is_toggle(SettingKey::DndMoveSource),
            "a two-valued policy renders as a readable chip, not a bare switch"
        );
    }

    #[test]
    fn mouse_buttons_map_to_history_navigation() {
        assert_eq!(mouse_navigation(8, 8, 9), Some(MouseNav::Back));
        assert_eq!(mouse_navigation(9, 8, 9), Some(MouseNav::Forward));
        assert_eq!(mouse_navigation(4, 8, 9), None); // wheel stays a wheel
        assert_eq!(mouse_navigation(5, 8, 9), None);
        assert_eq!(mouse_navigation(6, 6, 7), Some(MouseNav::Back));
        assert_eq!(mouse_navigation(7, 6, 7), Some(MouseNav::Forward));
        assert_eq!(mouse_navigation(1, 8, 9), None);
        assert_eq!(mouse_navigation(3, 8, 9), None);
    }

    #[test]
    fn detail_columns_fit_without_overlap_at_every_width() {
        let mut prev = None;
        for w in 1..=2000 {
            let (n, s, t, d) = fit_detail_columns(w, w - 320, 96, 132, 156);
            assert_eq!(n + s + t + d, w, "columns must fill exactly at width {w}");
            assert!(
                n > 0 && s >= 0 && t >= 0 && d >= 0,
                "width {w}: {n},{s},{t},{d}"
            );
            if let Some((pn, ps, pt, pd)) = prev {
                let _ = (pn, ps, pt, pd);
            }
            prev = Some((n, s, t, d));
        }
        // A narrow logical pane (for example 250% scaling on a 1600px window)
        // still reserves visible size/type/modified columns instead of letting
        // the name column overrun them.
        let (n, s, t, d) = fit_detail_columns(427, 160, 96, 132, 156);
        assert!(n >= 160 && s >= 60 && t >= 50 && d >= 60, "{n},{s},{t},{d}");
    }

    #[test]
    fn fkey_strip_keeps_all_ten_slots_at_narrow_widths() {
        for w in [1600u16, 914, 640] {
            let app = test_app(w, 900);
            let rects = app.fkey_rects();
            assert_eq!(rects.len(), 10, "width {w}: all F1..F10 must stay");
            assert!(
                rects.iter().any(|(_, n)| *n == 10),
                "width {w}: F10 must be present"
            );
            let mut sorted = rects.clone();
            sorted.sort_by_key(|(r, _)| r.x);
            for pair in sorted.windows(2) {
                assert!(
                    pair[0].0.right() <= pair[1].0.x,
                    "width {w}: {:?} overlaps {:?}",
                    pair[0].0,
                    pair[1].0
                );
            }
            assert!(
                rects.iter().all(|(r, _)| r.w >= 24),
                "width {w}: slots must stay clickable"
            );
        }
    }

    #[test]
    fn detail_columns_hide_cleanly_instead_of_truncating_below_minimums() {
        for lr_w in 80..=1600 {
            let (n, s, t, d) = fit_detail_columns(lr_w, lr_w - 320, 96, 132, 156);
            assert!(
                s == 0 || s >= 72,
                "width {lr_w}: size column is a sliver ({s})"
            );
            assert!(
                t == 0 || t >= 72,
                "width {lr_w}: type column is a sliver ({t})"
            );
            assert!(
                d == 0 || d >= 110,
                "width {lr_w}: date column is a sliver ({d})"
            );
            assert_eq!(
                n + s + t + d,
                lr_w,
                "width {lr_w}: columns must fill exactly"
            );
            assert!(n > 0, "width {lr_w}: the name column must survive");
        }
    }

    /// Install `names` into the active tab as files of increasing size.
    fn install_test_entries(app: &mut App, names: &[&str]) {
        use millscale_io::dirent::Ent;
        let mut table = millscale_io::NameTable::with_capacity(names.len());
        let mut off = 0u32;
        for (i, name) in names.iter().enumerate() {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: millscale_io::DT_REG,
            });
            off += name.len() as u32 + 1;
            let _ = i;
        }
        let order: Vec<u32> = (0..names.len() as u32).collect();
        let id = app.active;
        let tab = app.pane_mut(id).unwrap().tab_mut();
        tab.install(table, order);
        for (i, m) in tab.meta.iter_mut().enumerate() {
            m.loaded = true;
            m.size = (i as u64 + 1) * 100;
        }
        tab.invalidate_selected_bytes();
        tab.mode = Mode::Detailed;
    }

    #[test]
    fn thumbnail_completion_dirties_cell_without_full_window_invalidation() {
        let mut app = test_app(900, 700);
        install_test_entries(&mut app, &["a.jpg", "b.jpg", "c.jpg"]);
        let key = app.active_tab().unwrap().key;
        let entry = 1usize;
        app.dirty.clear();
        app.dirty_all = false;
        app.handle_content(millscale_content::Msg {
            id: (key << 33) | entry as u64,
            generation: app.content.generation(),
            outcome: Outcome::Ready {
                w: 1,
                h: 1,
                src_w: 1,
                src_h: 1,
                kind: 0,
                duration_ms: 0,
                codec: String::new(),
                px: Arc::new(vec![0xff00_0000]),
                path: millscale_content::DecodePath::Full,
                from_cache: false,
                probe_us: 0.0,
                decode_ms: 0.1,
                total_ms: 0.2,
                src_bytes: 1,
            },
        });
        assert!(
            !app.dirty_all,
            "a thumbnail must not repaint the whole window"
        );
        assert!(!app.dirty.is_empty(), "the completed cell must be dirtied");
        assert_eq!(
            app.active_tab().map(|t| t.thumbs[entry]),
            Some(ThumbState::Ready)
        );
    }

    #[test]
    fn row_hover_motion_dirties_only_affected_rows() {
        let mut app = test_app(900, 700);
        install_test_entries(&mut app, &["a", "b", "c"]);
        let key = app.active_tab().unwrap().key;
        app.hover = Hover::Row(key, 0);
        app.dirty.clear();
        app.dirty_all = false;
        app.hover_change(Hover::Row(key, 1));
        assert!(!app.dirty_all, "row hover must not force a full repaint");
        assert_eq!(app.dirty.len(), 2, "old and new rows are dirtied");
    }

    #[test]
    fn selected_bytes_cache_stays_exact_across_selection_and_meta_updates() {
        let mut app = test_app(900, 700);
        install_test_entries(&mut app, &["a", "b", "c"]);
        app.select_all();
        let all = app.active_tab().map(|t| t.selected_bytes()).unwrap();
        assert_eq!(all, 600, "100 + 200 + 300");
        // A cached read must not re-scan; invalidate then re-read after a meta
        // update and observe the new exact total.
        {
            let id = app.active;
            let tab = app.pane_mut(id).unwrap().tab_mut();
            tab.meta[0].size = 1_000;
            tab.invalidate_selected_bytes();
        }
        assert_eq!(app.active_tab().map(|t| t.selected_bytes()), Some(1500));
        app.invert_selection();
        // Only the cursor item remains selected after inverting an empty
        // complement; the total is exact for that selection.
        assert_eq!(app.active_tab().map(|t| t.selected_bytes()), Some(1_000));
        app.toggle_selection();
        assert_eq!(app.active_tab().map(|t| t.selected_bytes()), Some(1_000));
    }

    fn content_message(
        app: &App,
        key: TabId,
        entry: usize,
        outcome: Outcome,
    ) -> millscale_content::Msg {
        millscale_content::Msg {
            id: (key << 33) | entry as u64,
            generation: app.content.generation(),
            outcome,
        }
    }

    #[test]
    fn terminal_thumbnail_failure_marks_cell_unavailable_without_retry() {
        let mut app = test_app(900, 700);
        install_test_entries(&mut app, &["broken.jpg"]);
        let key = app.active_tab().unwrap().key;
        app.dirty_all = false;
        app.dirty.clear();
        app.handle_content(content_message(
            &app,
            key,
            0,
            Outcome::Failed {
                reason: "unsupported format".into(),
            },
        ));
        let tab = app.active_tab().unwrap();
        assert_eq!(tab.thumbs[0], ThumbState::Failed);
        assert!(tab.media(0).and_then(|m| m.retry_at).is_none());
        assert_eq!(app.reason_text(tab.reason(0)), "unsupported format");
        assert!(
            !app.dirty_all,
            "a terminal cell failure must not repaint the window"
        );
    }

    #[test]
    fn transient_thumbnail_failures_become_terminal_after_the_attempt_cap() {
        let mut app = test_app(900, 700);
        install_test_entries(&mut app, &["flaky.jpg"]);
        let key = app.active_tab().unwrap().key;
        for _ in 0..MAX_THUMB_ATTEMPTS {
            app.handle_content(content_message(
                &app,
                key,
                0,
                Outcome::Retry {
                    reason: "io: temporary".into(),
                    after: Duration::from_millis(1),
                    attempts_hint: 1,
                },
            ));
        }
        let tab = app.active_tab().unwrap();
        assert_eq!(
            tab.thumbs[0],
            ThumbState::Failed,
            "the attempt cap must end the retry loop"
        );
        assert!(tab.media(0).and_then(|m| m.retry_at).is_none());
    }

    fn install_named_entries(app: &mut App, names: &[&str]) {
        use millscale_io::dirent::Ent;
        let mut table = millscale_io::NameTable::with_capacity(names.len());
        let mut off = 0u32;
        for name in names {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: millscale_io::DT_REG,
            });
            off += name.len() as u32 + 1;
        }
        let id = app.active;
        let tab = app.pane_mut(id).unwrap().tab_mut();
        tab.install(table, (0..names.len() as u32).collect());
    }

    fn install_mixed_entries(app: &mut App, n: usize) {
        use millscale_io::dirent::Ent;
        let mut table = millscale_io::NameTable::with_capacity(n);
        let mut off = 0u32;
        let exts = ["txt", "png", "mp3", "zip"];
        for i in 0..n {
            let name = format!("file{i:06}.{}", exts[i % exts.len()]);
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: millscale_io::DT_REG,
            });
            off += name.len() as u32 + 1;
        }
        let id = app.active;
        let tab = app.pane_mut(id).unwrap().tab_mut();
        tab.install(table, (0..n as u32).collect());
    }

    fn install_many_entries(app: &mut App, n: usize) {
        use millscale_io::dirent::Ent;
        let mut table = millscale_io::NameTable::with_capacity(n);
        let mut off = 0u32;
        for i in 0..n {
            let name = format!("file{i:05}.txt");
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: millscale_io::DT_REG,
            });
            off += name.len() as u32 + 1;
        }
        let id = app.active;
        let tab = app.pane_mut(id).unwrap().tab_mut();
        tab.install(table, (0..n as u32).collect());
    }

    fn meta_batch(start: usize, count: usize) -> Vec<crate::work::StatRow> {
        (start..start + count)
            .map(|i| {
                (
                    i as u32,
                    (10_000 - i) as u64, // reverse order forces a real sort
                    0,
                    0o100_644,
                    0,
                    0,
                    true,
                    0,
                    0,
                )
            })
            .collect()
    }

    #[test]
    fn streaming_meta_batches_under_sort_pending_resort_exactly_once() {
        let mut app = test_app(900, 700);
        install_many_entries(&mut app, 10_000);
        let key = app.active_tab().unwrap().key;
        let generation = app.work.gens.current(key);
        {
            let id = app.active;
            let tab = app.pane_mut(id).unwrap().tab_mut();
            tab.sort = SortKey::Size;
            tab.folders_first = false;
            tab.sort_pending = true;
            tab.resort_count = 0;
        }
        for (start, count) in [(0usize, 4096usize), (4096, 4096), (8192, 1808)] {
            app.handle_msg(Msg::Meta {
                key,
                generation,
                items: meta_batch(start, count),
                meta_ms: 1.0,
            });
            let tab = app.active_tab().unwrap();
            let expected_resorts = usize::from(start == 8192);
            assert_eq!(
                tab.resort_count as usize, expected_resorts,
                "batch at {start} must not resort early"
            );
        }
        let tab = app.active_tab().unwrap();
        assert!(!tab.sort_pending);
        assert!(tab.full_meta);
        assert_eq!(tab.resort_count, 1);
        let sizes: Vec<u64> = tab
            .view
            .iter()
            .map(|&e| tab.meta[e as usize].size)
            .collect();
        assert!(
            sizes.windows(2).all(|w| w[0] <= w[1]),
            "the final view must be globally sorted by size"
        );
    }

    #[test]
    fn type_sort_never_resorts_on_metadata_arrival() {
        let mut app = test_app(900, 700);
        install_test_entries(&mut app, &["a.txt", "b.jpg", "c"]);
        let key = app.active_tab().unwrap().key;
        let generation = app.work.gens.current(key);
        {
            let id = app.active;
            let tab = app.pane_mut(id).unwrap().tab_mut();
            tab.sort = SortKey::Type;
            tab.resort();
            tab.resort_count = 0;
        }
        app.handle_msg(Msg::Meta {
            key,
            generation,
            items: meta_batch(0, 3),
            meta_ms: 1.0,
        });
        assert_eq!(
            app.active_tab().unwrap().resort_count,
            0,
            "Type sorting depends on filename extension, not statx"
        );
    }

    #[test]
    fn rotate_pixels_quarter_turns_clockwise() {
        let src = [1u32, 2, 3, 4];
        let (out, w, h) = rotate_pixels(&src, 2, 2, 1);
        assert_eq!((w, h), (2, 2));
        assert_eq!(out, vec![3, 1, 4, 2]);
        let (out, _, _) = rotate_pixels(&src, 2, 2, 4);
        assert_eq!(out, src);
    }

    #[test]
    fn high_contrast_is_detected_from_the_desktop_or_an_override() {
        assert!(desktop_high_contrast_from(Some("HighContrast"), false));
        assert!(desktop_high_contrast_from(Some("Adwaita:dark"), true));
        assert!(!desktop_high_contrast_from(Some("Adwaita:dark"), false));
        assert!(!desktop_high_contrast_from(None, false));
    }

    #[test]
    fn worker_failure_and_stall_are_reported_without_panicking() {
        let mut app = test_app(1200, 800);
        app.handle_msg(crate::work::Msg::WorkerFailed {
            pool: "scan",
            detail: "boom".into(),
        });
        let (text, error) = app.status_text().expect("failure status");
        assert!(text.contains("scan") && text.contains("boom"), "{text}");
        assert!(error);

        app.handle_msg(crate::work::Msg::WorkerStalled {
            pool: "metadata",
            seconds: 301,
        });
        let (text, error) = app.status_text().expect("stall status");
        assert!(text.contains("metadata") && text.contains("301"), "{text}");
        assert!(error);
    }

    #[test]
    fn editor_resolution_is_absolute_and_argv_safe() {
        assert_eq!(
            App::choose_editor(Some(Path::new("/bin/sh")), None, None).unwrap(),
            Some(PathBuf::from("/bin/sh"))
        );
        assert!(
            App::choose_editor(Some(Path::new("vim")), None, None).is_err(),
            "a configured editor must be absolute"
        );
        assert!(
            App::choose_editor(None, Some(std::ffi::OsStr::new("/bin/sh")), None)
                .unwrap()
                .is_some()
        );
        assert_eq!(App::choose_editor(None, None, None).unwrap(), None);
    }

    #[test]
    fn settings_overlay_paints_headlessly() {
        let mut app = test_app(900, 700);
        app.overlay = Overlay::Settings;
        app.settings_ui = SettingsUi::default();
        assert!(painted_pixels(&mut app) > 1_000);
    }

    #[test]
    fn recorded_wayland_events_drive_overlay_and_paint() {
        use crate::platform::Event as PlatformEvent;
        use crate::wayland::{Event as W, Mods};

        let mut app = test_app(900, 700);
        app.handle_event(PlatformEvent::Wayland(W::Key {
            keysym: 0x6b, // k
            mods: Mods {
                ctrl: true,
                ..Mods::default()
            },
            repeat: false,
        }));
        assert!(matches!(app.overlay, Overlay::Palette));

        let mut canvas = crate::gfx::Canvas::new();
        canvas.resize(app.x.w as u32, app.x.h as u32);
        let background = *canvas.px.first().expect("canvas pixel");
        let mut fonts = crate::gfx::Fonts::load().expect("test font");
        {
            let mut pen = crate::render::Pen {
                cv: &mut canvas,
                f: &mut fonts,
                ox: 0,
                oy: 0,
                scale: 1.0,
                m: app.metrics,
            };
            crate::render::scene(&app, &mut pen);
        }
        assert!(
            canvas.px.iter().filter(|px| **px != background).count() > 1_000,
            "the palette overlay must paint"
        );
    }

    #[test]
    fn default_scene_paints_headlessly_without_a_display() {
        let mut app = test_app(800, 600);
        let mut canvas = crate::gfx::Canvas::new();
        canvas.resize(app.x.w as u32, app.x.h as u32);
        let background = *canvas.px.first().expect("canvas pixel");
        let mut fonts = crate::gfx::Fonts::load().expect("test font");
        {
            let mut pen = crate::render::Pen {
                cv: &mut canvas,
                f: &mut fonts,
                ox: 0,
                oy: 0,
                scale: 1.0,
                m: app.metrics,
            };
            crate::render::scene(&app, &mut pen);
        }
        let painted = canvas.px.iter().filter(|px| **px != background).count();
        assert!(
            painted > 1_000,
            "the default scene must paint a frame, painted {painted} pixels"
        );
        let _ = &mut app;
    }

    fn launch_temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ms-launch-{}-{}-{}",
            std::process::id(),
            tag,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn cold_handler_launch_opens_the_directory_in_an_ephemeral_tab() {
        let mut app = test_app(800, 600);
        let dir = launch_temp_dir("cold-dir");
        app.apply_cold_launch(Launch {
            entries: vec![LaunchEntry::Dir(dir.clone())],
            startup_id: String::new(),
        });
        let tab = app.active_tab().expect("active tab");
        assert_eq!(tab.cwd, dir);
        assert!(tab.external);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cold_file_launch_loads_the_parent_and_requests_the_entry() {
        let mut app = test_app(800, 600);
        let dir = launch_temp_dir("cold-file");
        let file = dir.join("one two.txt");
        std::fs::write(&file, b"x").unwrap();
        app.apply_cold_launch(Launch {
            entries: vec![LaunchEntry::File(file.clone())],
            startup_id: String::new(),
        });
        let tab = app.active_tab().expect("active tab");
        assert_eq!(tab.cwd, dir);
        let (key, parent, name) = app.pending_reveal.clone().expect("reveal request");
        assert_eq!(key, tab.key);
        assert_eq!(parent, tab.cwd);
        assert_eq!(name, b"one two.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn forwarded_launch_adds_an_ephemeral_tab() {
        let mut app = test_app(800, 600);
        let dir = launch_temp_dir("forwarded");
        let before = app.pane(1).map(|p| p.tabs.len()).unwrap_or(0);
        app.apply_running_launch(Launch {
            entries: vec![LaunchEntry::Dir(dir.clone())],
            startup_id: "startup-1".into(),
        });
        let pane = app.pane(1).expect("pane");
        assert_eq!(pane.tabs.len(), before + 1);
        assert!(pane.tab().external);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn device_item(device: &str, mount: Option<&str>, eject: bool) -> SidebarItem {
        let mut item = SidebarItem::header("USB stick", Icon::Drive);
        item.header = false;
        item.device = Some(device.into());
        item.device_mount = mount.map(PathBuf::from);
        item.device_eject = eject;
        item
    }

    #[test]
    fn tree_view_switches_mode_and_exposes_rows() {
        let mut app = test_app(900, 600);
        install_many_entries(&mut app, 3);
        app.run_command(Cmd::ViewTree);
        let tab = app.active_tab().unwrap();
        assert_eq!(tab.mode, Mode::Tree);
        assert_eq!(tab.tree_rows.len(), 3);
        let snap = app.accessibility_snapshot();
        assert_eq!(snap.panes[0].rows.len(), 3);
        assert!(snap.panes[0].rows[0].selected);
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(crate::accessibility::Request::FocusRow(0, 2))
            .unwrap();
        app.a11y_actions = Some(rx);
        app.update_accessibility();
        assert_eq!(app.active_tab().unwrap().tree_sel, 2);
        app.run_command(Cmd::ViewList);
        assert_eq!(app.active_tab().unwrap().mode, Mode::Detailed);
    }

    #[test]
    fn column_view_reserves_a_parent_column() {
        let mut app = test_app(900, 600);
        install_many_entries(&mut app, 2);
        app.run_command(Cmd::ViewColumns);
        assert_eq!(app.active_tab().unwrap().mode, Mode::Column);
        let full = app.full_list_rect(app.active);
        let right = app.list_rect(app.active);
        assert!(right.x > full.x, "current listing starts right of parent");
        assert!(right.w < full.w);
        if let Some(tab) = app.active_tab_mut() {
            tab.ancestors
                .push((std::path::PathBuf::from("/"), vec![("etc".into(), 1)]));
        }
        let snap = app.accessibility_snapshot();
        assert!(
            snap.side_lists
                .iter()
                .any(|s| s.label.starts_with("Ancestor:"))
        );
        // Back to detailed for the rest of the test environment.
        app.run_command(Cmd::ViewList);
        assert_eq!(app.active_tab().unwrap().mode, Mode::Detailed);
    }

    #[test]
    fn hundred_thousand_entry_grouped_gallery_paints_bounded() {
        use std::time::Instant;
        let mut app = test_app(900, 600);
        install_mixed_entries(&mut app, 100_000);
        app.run_command(Cmd::ViewGrid);
        app.run_command(Cmd::CycleGroupBy);
        let start = Instant::now();
        let painted = painted_pixels(&mut app);
        let elapsed = start.elapsed();
        assert!(painted > 1000, "only {painted} pixels painted");
        assert!(
            elapsed.as_secs_f64() < 15.0,
            "grouped 100k paint took {elapsed:?}"
        );
    }

    #[test]
    fn unicode_keysyms_are_accepted_as_text() {
        assert_eq!(keysym_text_char('e' as u32), Some('e'));
        assert_eq!(keysym_text_char(0x0100_0000 | '中' as u32), Some('中'));
        assert_eq!(keysym_text_char(0x0100_0000 | 'م' as u32), Some('م'));
        // A legacy currency keysym is still a character.
        assert_eq!(keysym_text_char(0x20ac), Some('€'));
        // The X11 Unicode form is a character even where the raw keysym value
        // is reserved for a function key.
        assert_eq!(keysym_text_char(0x0100_0000 | 0xffe1), Some('\u{ffe1}'));
        assert_eq!(keysym_text_char(0x0a), None);
    }

    #[test]
    fn modifier_and_function_keysyms_are_not_text() {
        // Pressing Shift/Control/Alt must not insert their keysym value. Before
        // the filter, 0xffe1 became the printable U+FFE1 and rendered like a
        // space, so an F2 rename of "Upper Name" became "\u{ffe1}Upper \u{ffe1}Name".
        for sym in [
            0xffe1,   // Shift_L
            0xffe2,   // Shift_R
            0xffe3,   // Control_L
            0xffe9,   // Alt_L
            0xffe7,   // Meta_L
            0xffe8,   // Meta_R
            0xffee,   // Super_R
            0xfe50,   // dead_grave
            0xffbe,   // F1
            0xff51,   // Left
            0xffb1,   // KP_1
            0xffffff, // VoidSymbol
        ] {
            assert_eq!(keysym_text_char(sym), None, "keysym {sym:#x}");
        }
    }

    #[test]
    fn shift_does_not_corrupt_typed_uppercase_text() {
        let mut app = test_app(800, 600);
        install_many_entries(&mut app, 1);
        app.run_command(Cmd::Rename);
        let edit = app.edit.as_ref().expect("rename prompt");
        assert!(edit.select_all);
        // What the backends deliver for "Upper Name" on a US layout: Shift
        // press/release keysyms surround the capital letters.
        let typed = [
            (0xffe1, true),      // Shift down
            ('U' as u32, true),  // U
            ('p' as u32, false), // p
            ('p' as u32, false),
            ('e' as u32, false),
            ('r' as u32, false),
            (0xffe1, false),     // Shift up (a release, but defensively routed)
            (0x20, false),       // Space
            (0xffe1, true),      // Shift down
            ('N' as u32, true),  // N
            ('a' as u32, false), // a
            ('m' as u32, false), // m
            ('e' as u32, false), // e
            (0xffe1, false),     // Shift up
        ];
        for (sym, shift) in typed {
            app.key(sym, shift, false, false, false, false);
        }
        let edit = app.edit.as_ref().expect("rename prompt still open");
        assert_eq!(edit.text, "Upper Name");
        assert_eq!(edit.cursor, "Upper Name".chars().count());
    }

    #[test]
    fn language_command_cycles_and_labels_settings() {
        let mut app = test_app(800, 600);
        assert_eq!(app.cfg.language, "en");
        app.run_command(Cmd::CycleLanguage);
        assert_eq!(app.cfg.language, "de");
        assert_eq!(crate::i18n::tr(&app.cfg.language, "General"), "Allgemein");
        app.run_command(Cmd::CycleLanguage);
        assert_eq!(app.cfg.language, "qps");
        app.run_command(Cmd::CycleLanguage);
        assert_eq!(app.cfg.language, "ar");
        assert!(app.rtl_layout());
        app.run_command(Cmd::CycleLanguage);
        assert_eq!(app.cfg.language, "he");
        app.run_command(Cmd::CycleLanguage);
        assert_eq!(app.cfg.language, "en");
    }

    #[test]
    fn multi_key_sequences_compose_ligatures_and_punctuation() {
        assert_eq!(compose_multi("ae"), Some('æ'));
        assert_eq!(compose_multi("oe"), Some('œ'));
        assert_eq!(compose_multi("ss"), Some('ß'));
        assert_eq!(compose_multi("<<"), Some('«'));
        assert!(!multi_prefix("zz"));
        assert!(multi_prefix("a"));
    }

    #[test]
    fn dead_keys_compose_latin_accents() {
        assert_eq!(dead_combining(0xfe51), Some('\u{0301}'));
        assert_eq!(compose_dead('e', '\u{0301}'), Some('é'));
        assert_eq!(compose_dead('a', '\u{0308}'), Some('ä'));
        assert_eq!(compose_dead(' ', '\u{0301}'), Some('´'));
        assert_eq!(dead_combining(b'x' as u32), None);
    }

    #[test]
    fn rtl_locale_mirrors_the_sidebar() {
        let mut app = test_app(1000, 700);
        app.cfg.sidebar = SidebarMode::Expanded;
        let ltr = app.chrome();
        assert_eq!(ltr.sidebar.x, 0);
        app.cfg.language = "ar".into();
        let rtl = app.chrome();
        assert_eq!(rtl.sidebar.right(), 1000);
        assert_eq!(rtl.workspace.x, 0);
        assert_eq!(rtl.workspace.w, ltr.workspace.w);
        assert!(app.rtl_layout());
        app.set_preset(LayoutPreset::DualH);
        let (rects, _) = app.pane_rects();
        let rtl_toolbar = app.toolbar_rects();
        assert!(
            rtl_toolbar.menu.unwrap().x < 100,
            "RTL toolbar controls should mirror to the left"
        );
        assert!(rects.len() >= 2);
        assert!(
            rects[0].1.x > rects[1].1.x,
            "RTL should place the first pane on the right"
        );
        app.cfg.language = "en".into();
        assert!(!app.rtl_layout());
    }

    #[test]
    fn rtl_scene_paints_without_a_display() {
        let mut app = test_app(800, 600);
        app.cfg.language = "ar".into();
        let mut canvas = crate::gfx::Canvas::new();
        canvas.resize(app.x.w as u32, app.x.h as u32);
        let mut fonts = crate::gfx::Fonts::load().expect("test font");
        let mut pen = crate::render::Pen {
            cv: &mut canvas,
            f: &mut fonts,
            ox: 0,
            oy: 0,
            scale: 1.0,
            m: app.metrics,
        };
        crate::render::scene(&app, &mut pen);
        assert!(canvas.px.iter().any(|px| *px != canvas.px[0]));
    }

    #[test]
    fn test_app_never_persists_to_the_operator_config() {
        assert!(test_app(800, 600).no_persist);
    }

    #[test]
    fn settings_rows_stay_above_the_footer() {
        for (w, h) in [(800, 600), (1708, 961)] {
            let mut app = test_app(w, h);
            app.settings_ui.cat = 0;
            app.settings_ui.scroll = i32::MAX / 2;
            let r = app.settings_rect();
            let (_, rows, body) = app.settings_geometry(r);
            assert!(!rows.is_empty());
            for row in &rows {
                assert!(
                    row.bottom() <= body.bottom(),
                    "row {:?} overflows body {:?} at {w}x{h}",
                    row,
                    body
                );
            }
            assert!(body.bottom() <= r.bottom() - 56, "footer strip reserved");
            assert!(rows.last().unwrap().bottom() <= body.bottom());
        }
    }

    #[test]
    fn gallery_grouping_places_headers_and_hit_tests() {
        let mut app = test_app(900, 600);
        install_named_entries(&mut app, &["a.txt", "b.png", "c.mp3", "d.zip"]);
        app.run_command(Cmd::ViewGrid);
        app.run_command(Cmd::CycleGroupBy);
        let tab = app.active_tab().unwrap();
        assert_eq!(tab.mode, Mode::Thumbs);
        assert_eq!(tab.group_by, crate::model::GroupBy::Type);
        let lr = app.list_rect(app.active);
        let (cols, _, cell_h) = app.cell_metrics(tab, lr);
        let (cells, headers) = app.grid_group_placements(tab, cols, cell_h, 0, lr);
        assert_eq!(headers.len(), tab.groups.len());
        assert!(!cells.is_empty());
        let (item, x, y) = cells[0];
        assert_eq!(
            app.grid_group_item_at(tab, 0, lr, (x + 8, y + 8)),
            Some(item)
        );
        assert_eq!(
            app.grid_group_item_at(tab, 0, lr, (x + 8, headers[0].0 + 4)),
            None,
            "header band is not a cell"
        );
    }

    #[test]
    fn group_by_cycles_type_date_size_and_sections() {
        let mut app = test_app(800, 600);
        install_named_entries(&mut app, &["a.txt", "b.png", "c.mp3", "d.zip"]);
        app.run_command(Cmd::CycleGroupBy);
        let tab = app.active_tab().unwrap();
        assert_eq!(tab.group_by, crate::model::GroupBy::Type);
        assert_eq!(tab.groups.len(), 4, "{:?}", tab.groups);
        assert_eq!(tab.groups[0].0, "Images");
        assert_eq!(tab.group_at(tab.groups[0].1), Some("Images"));
        app.run_command(Cmd::CycleGroupBy);
        assert_eq!(
            app.active_tab().unwrap().group_by,
            crate::model::GroupBy::Date
        );
        app.run_command(Cmd::CycleGroupBy);
        assert_eq!(
            app.active_tab().unwrap().group_by,
            crate::model::GroupBy::Size
        );
        app.run_command(Cmd::CycleGroupBy);
        assert_eq!(
            app.active_tab().unwrap().group_by,
            crate::model::GroupBy::None
        );
        assert!(app.active_tab().unwrap().groups.is_empty());
    }

    #[test]
    fn preview_pane_toggles_and_reserves_layout() {
        let mut app = test_app(800, 600);
        install_many_entries(&mut app, 2);
        assert_eq!(app.preview_pane_rect(app.active), Rect::ZERO);
        app.run_command(Cmd::TogglePreviewPane);
        assert!(app.active_tab().unwrap().preview_pane);
        let r = app.preview_pane_rect(app.active);
        assert!(r.w >= 160 && r.h > 0, "{r:?}");
        assert!(app.list_rect(app.active).right() < r.x);
        app.run_command(Cmd::TogglePreviewPane);
        assert!(!app.active_tab().unwrap().preview_pane);
        assert_eq!(app.preview_pane_rect(app.active), Rect::ZERO);
    }

    #[test]
    fn accessibility_focus_action_moves_the_selection() {
        let mut app = test_app(800, 600);
        install_many_entries(&mut app, 3);
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(crate::accessibility::Request::FocusRow(0, 2))
            .unwrap();
        app.a11y_actions = Some(rx);
        app.update_accessibility();
        assert_eq!(app.active_tab().unwrap().sel, 2);
    }

    #[test]
    fn accessibility_snapshot_projects_the_active_listing() {
        let mut app = test_app(800, 600);
        install_many_entries(&mut app, 3);
        let snap = app.accessibility_snapshot();
        assert_eq!(snap.title, "Millscale");
        assert_eq!(snap.panes.len(), 1);
        assert_eq!(snap.panes[0].rows.len(), 3);
        assert!(snap.panes[0].rows[0].selected);
        assert_eq!(snap.active_pane, 0);
        app.overlay = Overlay::Settings;
        let snap = app.accessibility_snapshot();
        assert!(snap.dialog.is_some());
    }

    #[test]
    fn admin_mode_command_prefills_and_requires_one_selection() {
        let mut app = test_app(800, 600);
        assert!(
            app.command_reason(Cmd::AdminChmod)
                .is_some_and(|r| r.contains("exactly one"))
        );
        install_many_entries(&mut app, 1);
        app.run_command(Cmd::AdminChmod);
        let edit = app.edit.take().expect("mode prompt");
        assert_eq!(edit.target, EditTarget::AdminChmod);
        assert_eq!(edit.text, "644");
    }

    #[test]
    fn admin_acl_and_xattr_prompts_require_one_selection() {
        let mut app = test_app(800, 600);
        assert!(
            app.command_reason(Cmd::AdminAcl)
                .is_some_and(|r| r.contains("exactly one"))
        );
        install_many_entries(&mut app, 1);
        app.run_command(Cmd::AdminAcl);
        let edit = app.edit.take().expect("ACL prompt");
        assert_eq!(edit.target, EditTarget::AdminAcl);
        app.run_command(Cmd::AdminXattr);
        let edit = app.edit.take().expect("xattr prompt");
        assert_eq!(edit.target, EditTarget::AdminXattr);
    }

    #[test]
    fn admin_delete_always_opens_a_permanent_confirmation() {
        let mut app = test_app(800, 600);
        install_many_entries(&mut app, 1);
        app.run_command(Cmd::AdminDelete);
        let confirm = app.confirm.expect("admin confirmation");
        assert!(confirm.admin_delete.is_some());
        assert!(confirm.detail.contains("cannot be undone"));
        assert!(!confirm.detail.contains("Trash is used"));
    }

    #[test]
    fn admin_rename_prompts_with_the_current_raw_name() {
        let mut app = test_app(800, 600);
        install_many_entries(&mut app, 1);
        app.run_command(Cmd::AdminRename);
        let edit = app.edit.take().expect("rename prompt");
        assert_eq!(edit.target, EditTarget::AdminRename);
        assert_eq!(edit.text, "file00000.txt");
    }

    #[test]
    fn admin_operation_is_rejected_while_another_runs() {
        let mut app = test_app(800, 600);
        app.admin_busy = true;
        app.start_admin(
            crate::admin::chmod(std::path::Path::new("/tmp/x"), "600").unwrap(),
            None,
        );
        let (text, _, error) = app.msg.expect("status message");
        assert!(error);
        assert!(text.contains("already running"), "{text}");
        assert!(app.admin_pending.is_none());
    }

    #[test]
    fn device_commands_track_the_selected_sidebar_device() {
        let mut app = test_app(800, 600);
        assert!(
            app.command_reason(Cmd::MountDevice)
                .is_some_and(|r| r.contains("Select"))
        );
        app.device_sel = Some(device_item("/dev/sdb1", None, true));
        assert!(app.command_reason(Cmd::MountDevice).is_none());
        assert!(
            app.command_reason(Cmd::UnmountDevice)
                .is_some_and(|r| r.contains("mounted"))
        );
        app.device_sel = Some(device_item("/dev/sdb1", Some("/run/media/u/USB"), true));
        assert!(app.command_reason(Cmd::UnmountDevice).is_none());
        assert!(app.command_reason(Cmd::EjectDevice).is_none());
        app.device_sel = Some(device_item("/dev/sdb1", None, false));
        assert!(app.command_reason(Cmd::EjectDevice).is_some());
    }

    #[test]
    fn a_device_operation_is_rejected_while_another_is_running() {
        let mut app = test_app(800, 600);
        app.device_sel = Some(device_item("/dev/sdb1", None, true));
        app.device_busy = true;
        app.device_op(crate::devices::Op::Mount);
        let (text, _, error) = app.msg.expect("status message");
        assert!(error);
        assert!(text.contains("already running"), "{text}");
        assert!(app.device_pending.is_none());
    }

    #[test]
    fn connect_command_prefills_the_path_editor() {
        let mut app = test_app(800, 600);
        app.run_command(Cmd::ConnectServer);
        let edit = app.edit.expect("path editor");
        assert_eq!(edit.target, EditTarget::Path);
        assert_eq!(edit.text, "smb://");
        assert!(edit.select_all);
    }

    #[test]
    fn disconnect_without_a_gvfs_folder_reports_an_actionable_message() {
        let mut app = test_app(800, 600);
        app.disconnect_server();
        let (text, _, error) = app.msg.expect("status message");
        assert!(error);
        assert!(text.contains("GVFS network folder"), "{text}");
    }

    #[test]
    fn a_second_connection_attempt_is_rejected_while_one_is_running() {
        let mut app = test_app(800, 600);
        app.gvfs_busy = true;
        app.connect_server("smb://server/share");
        let (text, _, error) = app.msg.expect("status message");
        assert!(error);
        assert!(text.contains("already running"), "{text}");
        assert!(app.gvfs_pending.is_none());
    }

    #[test]
    fn recent_file_reveal_opens_the_parent_and_selects_the_entry() {
        let mut app = test_app(800, 600);
        let dir = launch_temp_dir("recent-reveal");
        let file = dir.join("recent.txt");
        std::fs::write(&file, b"x").unwrap();
        app.reveal_sidebar_path(file.clone());
        let tab = app.active_tab().expect("active tab");
        assert_eq!(tab.cwd, dir);
        let (key, parent, name) = app.pending_reveal.clone().expect("reveal request");
        assert_eq!(key, tab.key);
        assert_eq!(parent, dir);
        assert_eq!(name, b"recent.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_session_does_not_include_ephemeral_tabs() {
        let mut app = test_app(800, 600);
        let dir = launch_temp_dir("session-filter");
        app.push_tab_before_scan(dir.clone(), None);
        let session = app.current_session();
        assert_eq!(session.panes[0].tabs.len(), 1);
        assert!(!session.panes[0].tabs[0].path.starts_with(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn launch_argument_keeps_paths_and_uris_distinct() {
        assert_eq!(
            IpcArg::from_text("/tmp/x"),
            IpcArg::Path(PathBuf::from("/tmp/x"))
        );
        assert_eq!(
            IpcArg::from_text("file:///tmp/x"),
            IpcArg::Uri("file:///tmp/x".into())
        );
        assert_eq!(
            IpcArg::from_text("trash://"),
            IpcArg::Uri("trash://".into())
        );
    }

    #[test]
    fn saved_search_record_round_trips_query_fields() {
        let mut st = SearchState::new(PathBuf::from("/tmp"), false);
        st.simple = "needle".into();
        st.simple_contents = true;
        st.recursive = false;
        st.case_sensitive = true;
        let record = st.saved_record("My search".into());
        let mut other = SearchState::new(PathBuf::from("/tmp"), true);
        other.apply_saved(&record);
        assert_eq!(other.simple, "needle");
        assert!(other.simple_contents);
        assert!(!other.recursive);
        assert!(other.case_sensitive);
    }

    #[test]
    fn operation_queue_is_bounded_while_an_operation_runs() {
        let mut app = test_app(1200, 800);
        app.progress = Some(OpProgress {
            done: 0,
            total: 1,
            current: "working".into(),
            handle: crate::ops::Handle {
                cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            },
        });
        for _ in 0..9 {
            app.start_plan(crate::ops::Plan::copy(Vec::new(), PathBuf::from("/tmp")));
        }
        assert_eq!(app.op_queue.len(), 8);
        let (text, error) = app.status_text().expect("queue full status");
        assert!(text.contains("queue is full"), "{text}");
        assert!(error);
    }

    fn finish_test_operation(app: &mut App, plan: crate::ops::Plan, summary: crate::ops::Summary) {
        app.op_plan = Some(plan);
        app.handle_op_msg(crate::ops::Msg::Done {
            summary,
            journal: crate::ops::Journal::default(),
        });
    }

    #[test]
    fn successful_copy_and_move_reports_close_unless_confirmation_is_enabled() {
        for plan in [
            crate::ops::Plan::copy(vec![PathBuf::from("/tmp/ms-done")], PathBuf::from("/tmp")),
            crate::ops::Plan::move_to(vec![PathBuf::from("/tmp/ms-done")], PathBuf::from("/tmp")),
        ] {
            let mut app = test_app(1200, 800);
            app.op_items = vec![(
                PathBuf::from("/tmp/ms-done"),
                crate::ops::ItemOutcome::Done,
                None,
            )];
            finish_test_operation(
                &mut app,
                plan,
                crate::ops::Summary {
                    completed: 1,
                    bytes: 4,
                    ..crate::ops::Summary::default()
                },
            );
            assert!(
                app.report.is_none(),
                "a clean success must not leave a modal report"
            );
            assert_ne!(app.overlay, Overlay::Operation);
            assert!(
                app.op_plan.is_none(),
                "a closed report must release its plan"
            );
            assert!(
                app.msg
                    .as_ref()
                    .is_some_and(|m| m.0.contains("Completed 1 item(s)"))
            );
        }

        let mut app = test_app(1200, 800);
        app.cfg.confirm_operation_close = true;
        app.op_items = vec![(
            PathBuf::from("/tmp/ms-done"),
            crate::ops::ItemOutcome::Done,
            None,
        )];
        finish_test_operation(
            &mut app,
            crate::ops::Plan::copy(vec![PathBuf::from("/tmp/ms-done")], PathBuf::from("/tmp")),
            crate::ops::Summary {
                completed: 1,
                bytes: 4,
                ..crate::ops::Summary::default()
            },
        );
        assert!(app.report.is_some());
        assert_eq!(app.overlay, Overlay::Operation);
        app.overlay_key(KEY_ESCAPE, false, false);
        assert!(app.report.is_none());
        assert_eq!(app.overlay, Overlay::None);
    }

    #[test]
    fn operation_reports_remain_for_skips_failures_and_other_operations() {
        for (outcome, summary) in [
            (
                crate::ops::ItemOutcome::Skipped,
                crate::ops::Summary {
                    skipped: 1,
                    ..crate::ops::Summary::default()
                },
            ),
            (
                crate::ops::ItemOutcome::Failed,
                crate::ops::Summary {
                    failed: 1,
                    ..crate::ops::Summary::default()
                },
            ),
        ] {
            let mut app = test_app(1200, 800);
            app.op_items = vec![(PathBuf::from("/tmp/ms-one"), outcome, None)];
            finish_test_operation(
                &mut app,
                crate::ops::Plan::copy(vec![PathBuf::from("/tmp/ms-one")], PathBuf::from("/tmp")),
                summary,
            );
            assert!(app.report.is_some(), "{outcome:?} must stay visible");
            assert_eq!(app.overlay, Overlay::Operation);
        }

        let mut app = test_app(1200, 800);
        app.op_items = vec![(
            PathBuf::from("/tmp/ms-folder"),
            crate::ops::ItemOutcome::Done,
            None,
        )];
        finish_test_operation(
            &mut app,
            crate::ops::Plan::new_folder(PathBuf::from("/tmp"), "ms-folder".into()),
            crate::ops::Summary {
                completed: 1,
                ..crate::ops::Summary::default()
            },
        );
        assert!(
            app.report.is_some(),
            "only successful copies and moves auto-close"
        );
    }

    #[test]
    fn operation_report_keeps_failed_items_for_retry() {
        let mut app = test_app(1200, 800);
        let failed = PathBuf::from("/tmp/ms-missing");
        app.op_items = vec![
            (
                failed.clone(),
                crate::ops::ItemOutcome::Failed,
                Some("gone".into()),
            ),
            (
                PathBuf::from("/tmp/ms-ok"),
                crate::ops::ItemOutcome::Done,
                None,
            ),
        ];
        app.op_plan = Some(crate::ops::Plan::copy(
            vec![failed.clone()],
            PathBuf::from("/tmp"),
        ));
        app.handle_op_msg(crate::ops::Msg::Done {
            summary: crate::ops::Summary {
                completed: 1,
                skipped: 0,
                failed: 1,
                bytes: 4,
                ..crate::ops::Summary::default()
            },
            journal: crate::ops::Journal::default(),
        });
        assert!(matches!(app.overlay, Overlay::Operation));
        let report = app.report.as_ref().expect("report");
        assert_eq!(report.failed, vec![failed]);
        assert!(report.plan.is_some());
        assert_eq!(report.items.len(), 2);
    }

    #[test]
    fn temp_candidates_open_a_permanent_delete_confirmation() {
        let mut app = test_app(1200, 800);
        app.handle_op_msg(crate::ops::Msg::TempCandidates {
            dir: PathBuf::from("/tmp"),
            files: vec![(PathBuf::from("/tmp/.a.millscale-1-0.tmp"), 12)],
            error: None,
        });
        assert!(matches!(app.overlay, Overlay::Confirm));
        let confirm = app.confirm.as_ref().expect("confirmation state");
        assert_eq!(confirm.confirm_label, "Delete");
        assert!(confirm.detail.contains("12 bytes"), "{}", confirm.detail);
        assert!(confirm.plan.is_some());
    }

    #[test]
    fn sidebar_message_populates_sections_and_ignores_stale_generations() {
        let mut app = test_app(1200, 800);
        let item = SidebarItem::header("Test", Icon::Folder);
        let generation = app.sidebar_gen;
        app.handle_msg(Msg::Sidebar {
            generation,
            places: vec![item],
            devices: Vec::new(),
            networks: Vec::new(),
        });
        assert_eq!(app.places.len(), 1);
        assert!(app.places[0].header);

        app.handle_msg(Msg::Sidebar {
            generation: generation.wrapping_sub(1),
            places: Vec::new(),
            devices: Vec::new(),
            networks: Vec::new(),
        });
        assert_eq!(
            app.places.len(),
            1,
            "a stale build must not clear the sidebar"
        );
    }

    #[test]
    fn settled_thumbs_and_quick_look_compute_infinite_wait_timeout() {
        let mut app = test_app(900, 700);
        install_test_entries(&mut app, &["a.jpg", "b.jpg"]);
        let key = app.active_tab().unwrap().key;
        {
            let id = app.active;
            let tab = app.pane_mut(id).unwrap().tab_mut();
            tab.mode = Mode::Thumbs;
            tab.thumbs.iter_mut().for_each(|s| *s = ThumbState::Ready);
            tab.preview_entry = Some(0);
            tab.last_preview = 0;
        }
        assert_eq!(
            app.next_wait_ms(Instant::now()),
            -1,
            "settled gallery must sleep until input or a worker wake"
        );

        app.overlay = Overlay::Quick;
        app.quick = Some(QuickState {
            tab_key: key,
            entry: 0,
            viewer: false,
            text: Some(Ok(("plain text".into(), false))),
            text_nonce: 1,
            gif: None,
            gif_nonce: 1,
            doc: None,
            scroll: 0,
            sel: None,
            raw: false,
            json_tree: false,
            zoom: 1.0,
            pan: (0, 0),
            rotation: 0,
            rotated: None,
            hex: false,
        });
        assert_eq!(
            app.next_wait_ms(Instant::now()),
            -1,
            "a ready Quick Look preview must not keep a polling timer"
        );
    }

    #[test]
    fn physical_thumbnail_requests_follow_display_scale() {
        assert_eq!(physical_thumbnail_request(160, 120, 1.0), (160, 120));
        assert_eq!(physical_thumbnail_request(160, 120, 1.25), (200, 150));
        assert_eq!(physical_thumbnail_request(160, 120, 2.0), (320, 240));
        // Scale is bounded and requests are never zero-sized.
        assert_eq!(physical_thumbnail_request(0, 0, 0.1), (1, 1));
        assert_eq!(physical_thumbnail_request(100_000, 2, 2.0), (8192, 4));
    }

    #[test]
    fn thumbnail_cell_geometry_is_clamped_and_independent_of_text_scale() {
        let (w, h) = crate::theme::ThumbSize::cell_for(10_000, 1);
        assert_eq!(w, crate::theme::THUMB_MAX + 32);
        assert_eq!(h, crate::theme::THUMB_MIN + 48);
        let m1 = Metrics::new(theme::Density::Compact, theme::TextScale::Small);
        let m2 = Metrics::new(theme::Density::Comfortable, theme::TextScale::Large);
        assert_ne!(m1.row_h, m2.row_h);
        assert_eq!(
            crate::theme::ThumbSize::cell_for(150, 112),
            crate::theme::ThumbSize::cell_for(150, 112)
        );
    }

    /// The outgoing-drag move disposition must be recoverable unless the user
    /// opted out, and it must never drop a path on the way to the plan.
    #[test]
    fn drag_move_disposal_is_recoverable_unless_permanent_is_configured() {
        let paths: Vec<PathBuf> = ["/tmp/a.mkv", "/tmp/with space", "/tmp/tree"]
            .iter()
            .map(PathBuf::from)
            .collect();

        let (plan, title, detail, label) =
            dnd_move_disposal(crate::config::DndMoveSource::default(), paths.clone());
        assert_eq!(
            plan.kind,
            crate::ops::Kind::Trash,
            "the default must route through the Trash engine"
        );
        assert_eq!(title, "Finish drag as move");
        assert_eq!(label, "Move to Trash");
        assert!(
            detail.contains("recoverable"),
            "the recoverable choice must say so: {detail}"
        );
        assert!(!detail.contains("cannot be undone"), "{detail}");

        let (plan, _, detail, label) =
            dnd_move_disposal(crate::config::DndMoveSource::Permanent, paths.clone());
        assert_eq!(plan.kind, crate::ops::Kind::Delete);
        assert_eq!(label, "Delete permanently");
        assert!(
            detail.contains("cannot be undone"),
            "the irreversible choice must say so: {detail}"
        );

        assert_eq!(plan.sources, paths, "every source reaches the plan");
    }

    #[test]
    fn drag_move_disposal_reports_the_real_item_count() {
        let one = vec![PathBuf::from("/tmp/one")];
        let many: Vec<PathBuf> = (0..7).map(|i| PathBuf::from(format!("/tmp/{i}"))).collect();
        let (p1, _, d1, _) = dnd_move_disposal(crate::config::DndMoveSource::Trash, one);
        let (p7, _, d7, _) = dnd_move_disposal(crate::config::DndMoveSource::Trash, many);
        assert_eq!(p1.sources.len(), 1);
        assert_eq!(p7.sources.len(), 7);
        assert!(d1.contains("1 item(s)"), "{d1}");
        assert!(d7.contains("7 item(s)"), "{d7}");
    }

    fn xdnd_test_atoms(app: &mut App) -> (u32, u32, u32, u32) {
        let copy = 1001;
        let move_ = 1002;
        let status = 1003;
        let finished = 1004;
        app.x.xdnd.enter = 1000;
        app.x.xdnd.position = 1005;
        app.x.xdnd.drop = 1006;
        app.x.xdnd.leave = 1007;
        app.x.xdnd.action_copy = copy;
        app.x.xdnd.action_move = move_;
        app.x.xdnd.status = status;
        app.x.xdnd.finished = finished;
        (copy, move_, status, finished)
    }

    fn xdnd_message(atom: u32, data: [u32; 5]) -> x11rb::protocol::xproto::ClientMessageEvent {
        x11rb::protocol::xproto::ClientMessageEvent {
            response_type: x11rb::protocol::xproto::CLIENT_MESSAGE_EVENT,
            format: 32,
            sequence: 0,
            window: 0,
            type_: atom,
            data: data.into(),
        }
    }

    fn arm_source_drag(
        app: &mut App,
        target: u32,
        paths: Vec<PathBuf>,
        action: u32,
        accepted: bool,
        dropped: bool,
    ) {
        app.xdnd_out = Some(ExternalDrag {
            target,
            paths,
            accepted,
            requested_action: action,
            status_action: 0,
            last: (1, 2),
            dropped,
            deadline: None,
        });
    }

    #[test]
    fn x11_source_move_finished_requires_success_and_a_sent_drop() {
        let root = virtual_temp_dir("xdnd-move");
        let a = root.join("a.txt");
        let b = root.join("b.txt");
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        let mut app = test_app(800, 600);
        app.cfg.confirm_operations = true;
        let (copy, move_, status, finished) = xdnd_test_atoms(&mut app);
        let target = 77;

        // A target that accepted and finished Copy must never dispose.
        arm_source_drag(
            &mut app,
            target,
            vec![a.clone(), b.clone()],
            copy,
            true,
            true,
        );
        app.handle_xdnd_message(&xdnd_message(status, [target, 1, 0, 0, copy]));
        assert_eq!(app.xdnd_out.as_ref().unwrap().status_action, copy);
        app.handle_xdnd_message(&xdnd_message(finished, [target, 1, 0, 0, copy]));
        assert!(app.xdnd_out.is_none());
        assert!(app.confirm.is_none(), "Copy must not queue a deletion plan");
        assert!(a.exists() && b.exists());

        // A successful Move with the default policy is recoverable Trash.
        arm_source_drag(
            &mut app,
            target,
            vec![a.clone(), b.clone()],
            move_,
            true,
            true,
        );
        app.handle_xdnd_message(&xdnd_message(status, [target, 1, 0, 0, move_]));
        app.handle_xdnd_message(&xdnd_message(finished, [target, 1, 0, 0, move_]));
        let confirm = app.confirm.take().expect("Move must queue a disposal plan");
        let plan = confirm.plan.as_ref().unwrap();
        assert_eq!(plan.kind, crate::ops::Kind::Trash);
        assert_eq!(plan.sources, vec![a.clone(), b.clone()]);
        assert!(
            a.exists() && b.exists(),
            "nothing runs while the dialog is pending"
        );
        app.overlay = Overlay::None;

        // A failed Move must leave the originals alone.
        arm_source_drag(
            &mut app,
            target,
            vec![a.clone(), b.clone()],
            move_,
            true,
            true,
        );
        app.handle_xdnd_message(&xdnd_message(status, [target, 1, 0, 0, move_]));
        app.handle_xdnd_message(&xdnd_message(finished, [target, 0, 0, 0, move_]));
        assert!(app.xdnd_out.is_none());
        assert!(
            app.confirm.is_none(),
            "a failed drop must not queue disposal"
        );
        assert!(a.exists() && b.exists());

        // A source that never sent the drop must ignore a stray finished Move.
        arm_source_drag(
            &mut app,
            target,
            vec![a.clone(), b.clone()],
            move_,
            true,
            false,
        );
        app.handle_xdnd_message(&xdnd_message(status, [target, 1, 0, 0, move_]));
        app.handle_xdnd_message(&xdnd_message(finished, [target, 1, 0, 0, move_]));
        assert!(app.xdnd_out.is_none());
        assert!(app.confirm.is_none(), "no sent drop means no disposal");
        assert!(a.exists() && b.exists());

        // No drop or no finished message must not queue disposal either.
        arm_source_drag(
            &mut app,
            target,
            vec![a.clone(), b.clone()],
            move_,
            true,
            true,
        );
        app.handle_xdnd_message(&xdnd_message(status, [target, 1, 0, 0, move_]));
        app.xdnd_out.as_mut().unwrap().deadline =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
        app.xdnd_tick();
        assert!(app.xdnd_out.is_none());
        assert!(app.confirm.is_none(), "a timeout must not queue disposal");
        assert!(a.exists() && b.exists());

        // The explicit permanent policy is a separate, authorized plan.
        app.cfg.dnd_move_source = crate::config::DndMoveSource::Permanent;
        arm_source_drag(
            &mut app,
            target,
            vec![a.clone(), b.clone()],
            move_,
            true,
            true,
        );
        app.handle_xdnd_message(&xdnd_message(status, [target, 1, 0, 0, move_]));
        app.handle_xdnd_message(&xdnd_message(finished, [target, 1, 0, 0, move_]));
        let confirm = app
            .confirm
            .take()
            .expect("Move with permanent opt-in must queue a plan");
        assert_eq!(
            confirm.plan.as_ref().unwrap().kind,
            crate::ops::Kind::Delete
        );
        assert!(a.exists() && b.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn x11_outgoing_drag_uses_modifier_action_and_renegotiates() {
        let mut app = test_app(800, 600);
        let (copy, move_, _status, _finished) = xdnd_test_atoms(&mut app);
        app.xdnd_out = Some(ExternalDrag {
            target: 77,
            paths: Vec::new(),
            accepted: false,
            requested_action: copy,
            status_action: 0,
            last: (1, 2),
            dropped: false,
            deadline: None,
        });
        assert_eq!(app.xdnd_proposed_action(), copy);
        app.drag_shift = true;
        assert_eq!(app.xdnd_proposed_action(), move_);
        app.refresh_external_drag_action();
        assert_eq!(app.x.xdnd_positions.borrow().last(), Some(&move_));
        app.drag_shift = false;
        app.drag_ctrl = true;
        assert_eq!(app.xdnd_proposed_action(), copy);
        app.refresh_external_drag_action();
        assert_eq!(app.x.xdnd_positions.borrow().last(), Some(&copy));
        app.xdnd_out.as_mut().unwrap().dropped = true;
        app.drag_shift = true;
        app.drag_ctrl = false;
        let before = app.x.xdnd_positions.borrow().len();
        app.refresh_external_drag_action();
        assert_eq!(
            app.x.xdnd_positions.borrow().len(),
            before,
            "a dropped drag must not renegotiate"
        );
    }

    #[test]
    fn incoming_x11_drag_reply_stays_copy_even_when_the_source_requests_move() {
        let mut app = test_app(800, 600);
        let (copy, move_, _status, _finished) = xdnd_test_atoms(&mut app);
        let source = 55;
        app.handle_xdnd_message(&xdnd_message(app.x.xdnd.enter, [source, 0, 0, 0, 0]));
        assert_eq!(app.xdnd_in.as_ref().unwrap().action, copy);
        app.handle_xdnd_message(&xdnd_message(app.x.xdnd.position, [source, 0, 0, 0, move_]));
        assert_eq!(app.xdnd_in.as_ref().unwrap().action, move_);
        assert_eq!(
            app.x.xdnd_statuses.borrow().last(),
            Some(&(false, copy)),
            "the target must answer Copy when the source requested Move"
        );
    }

    /// Minimal App state for headless routing tests: a display-free window,
    /// real worker channels (idle), and one pane whose tab is not scanned.
    /// Nothing reads or writes the operator's config, cache or home directory.
    fn painted_pixels(app: &mut App) -> usize {
        let mut canvas = crate::gfx::Canvas::new();
        canvas.resize(app.x.w as u32, app.x.h as u32);
        let background = *canvas.px.first().expect("canvas pixel");
        let mut fonts = crate::gfx::Fonts::load().expect("test font");
        {
            let mut pen = crate::render::Pen {
                cv: &mut canvas,
                f: &mut fonts,
                ox: 0,
                oy: 0,
                scale: 1.0,
                m: app.metrics,
            };
            crate::render::scene(app, &mut pen);
        }
        canvas.px.iter().filter(|px| **px != background).count()
    }

    fn test_app(w: u16, h: u16) -> App {
        use std::sync::atomic::{AtomicU32, Ordering};
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let cfg = Config::default();
        let metrics = Metrics::new(cfg.density, cfg.text_scale);
        let keymap = cfg.keymap();
        let (work, rx) = Work::spawn(1, 1, 1);
        let watch = crate::watch::Watcher::start(work.msg_tx());
        let (content, content_rx) = Engine::new(
            Limits {
                workers: 1,
                queue_max: 8,
                mem_max: 1 << 20,
                ..Default::default()
            },
            None,
        );
        let (op_tx, op_rx) = mpsc::channel();
        let (custom_open_with_tx, custom_open_with_rx) = mpsc::channel();
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ms-app-unit-{}-{n}", std::process::id()));
        let tab = Tab::new(1, dir, false, cfg.thumb_size);
        App {
            x: crate::platform::Window::headless(w, h),
            fonts: Some(Fonts::load().unwrap()),
            canvas: Canvas::new(),
            brand: None,
            cfg,
            no_persist: true,
            metrics,
            panes: vec![Pane::new(1, tab)],
            layout: LayoutNode::Leaf(1),
            preset: LayoutPreset::Single,
            active: 1,
            target: 1,
            next_pane: 2,
            next_tab: 2,
            work,
            rx,
            watch,
            watch_sent: None,
            watch_last_send: None,
            fs_dirty: HashMap::new(),
            content,
            content_rx,
            cache: None,
            content_snap: Default::default(),
            cache_snap: Default::default(),
            tel: Telemetry::new(),
            reasons: vec![String::new()],
            last_failure: None,
            overlay: Overlay::None,
            edit: None,
            dead_compose: None,
            multi_compose: None,
            palette: PaletteState::default(),
            settings_ui: SettingsUi::default(),
            quick: None,
            props: None,
            props_size: None,
            props_size_entry: None,
            props_size_handle: None,
            props_identity: None,
            props_identity_entry: None,
            props_identity_handle: None,
            props_checksum: None,
            props_checksum_entry: None,
            props_checksum_handle: None,
            about: None,
            about_logo: None,
            about_logo_px: 0,
            menu: MenuState::default(),
            confirm: None,
            conflict: None,
            progress: None,
            op_items: Vec::new(),
            report: None,
            op_plan: None,
            op_started: Instant::now(),
            op_queue: std::collections::VecDeque::new(),
            trash: None,
            trash_loading: false,
            archive_list: None,
            archive_list_handle: None,
            archive_preview_handle: None,
            archive_token: 0,
            pending_archive_extract: None,
            batch_rename: None,
            action_pick: None,
            open_with: None,
            custom_open_with_tx,
            custom_open_with_rx,
            discovery: None,
            search: None,
            pending_reveal: None,
            pending_props: None,
            pending_activate: false,
            pending_startup_id: None,
            ipc: None,
            a11y: None,
            a11y_actions: None,
            a11y_tick: Instant::now(),
            gvfs_busy: false,
            gvfs_id: 0,
            gvfs_pending: None,
            device_sel: None,
            device_busy: false,
            device_id: 0,
            device_pending: None,
            admin_busy: false,
            admin_id: 0,
            admin_pending: None,
            admin_undo: None,
            foreign_paste_pending: false,
            text_paste_pending: false,
            op_tx,
            op_rx,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            journal_pending: None,
            hover: Hover::None,
            clipboard: None,
            clipboard_files: None,
            keymap,
            help_query: String::new(),
            help_scroll: 0,
            closed_tabs: Vec::new(),
            pressed_keys: HashSet::new(),
            mouse: (0, 0),
            drag: None,
            xdnd_out: None,
            xdnd_in: None,
            drag_shift: false,
            drag_ctrl: false,
            wayland_drag: false,
            quick_drag: false,
            msg: None,
            last_click: None,
            dirty: Vec::new(),
            dirty_all: true,
            running: true,
            show_metrics: false,
            devices: Vec::new(),
            networks: Vec::new(),
            places: Vec::new(),
            sidebar_gen: 1,
            sidebar_refresh: false,
            bookmark_avail: Vec::new(),
            workspaces: crate::workspaces::WorkspaceStore::default(),
            bookmark_sel: None,
            network_sel: None,
            sidebar_scroll: 0,
            bookmark_gen: 0,
            bookmark_import_gen: 0,
            bookmark_refresh: false,
            ui_scale: 1.0,
            window_state: crate::window::WindowState::Normal,
            window_normal: None,
            window_dirty: false,
            window_last_save: Instant::now(),
            session_warned: false,
            startup: Instant::now(),
            startup_painted: false,
            nav_t0: None,
            first_thumb_ms: None,
            viewport_done_ms: None,
            pending_preview: HashMap::new(),
            tel_tick: Instant::now(),
            last_present: Instant::now(),
            scroll_start: None,
            scroll_tick: Instant::now(),
            scroll_dir: true,
            last_rescan: Instant::now(),
            endurance_phase: 0,
            endurance_next: Instant::now(),
            endurance_scroll_tick: Instant::now(),
            endurance_scroll_up: false,
            args: Args::default(),
            script_index: 0,
            script_wait_until: Instant::now(),
            script_start: Instant::now(),
            script_log_file: None,
            script_failed: false,
            script_done: false,
            pending_overlay: None,
            copied_once: false,
            scripted_done: false,
        }
    }

    fn open_edit(app: &mut App, target: EditTarget, text: &str) {
        app.edit = Some(Edit {
            target,
            text: text.to_string(),
            cursor: text.chars().count(),
            saved: text.to_string(),
            select_all: false,
        });
    }

    #[test]
    fn refused_operation_keeps_the_selection_and_does_not_rescan() {
        let mut app = test_app(1200, 800);
        let tab = app.active_tab_mut().unwrap();
        tab.selected.insert(0);
        tab.selected.insert(1);
        tab.generation = 7;
        tab.scanning = false;
        app.overlay = Overlay::Operation;
        app.progress = Some(OpProgress {
            done: 0,
            total: 1,
            current: "Trashing…".into(),
            handle: crate::ops::Handle {
                cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            },
        });
        app.dirty_all = false;
        app.handle_op_msg(crate::ops::Msg::Refused {
            error: "read-only mount /mnt/share: no files were moved".into(),
            journal: Default::default(),
        });
        assert!(app.progress.is_none());
        assert_eq!(app.overlay, Overlay::None);
        let tab = app.active_tab().unwrap();
        assert_eq!(tab.generation, 7, "a refusal must not rescan");
        assert!(!tab.scanning);
        assert!(
            tab.selected.contains(&0) && tab.selected.contains(&1),
            "a refusal must keep the multi-selection: {:?}",
            tab.selected
        );
        let (text, error) = app.status_text().expect("refusal is reported");
        assert!(text.contains("refused"), "{text}");
        assert!(text.contains("read-only mount"), "{text}");
        assert!(error, "a refusal is an error status");
        assert!(app.dirty_all, "the status/overlay change must repaint");
    }

    #[test]
    fn fresh_load_selects_the_first_sorted_entry() {
        use millscale_io::dirent::Ent;
        let mut table = millscale_io::NameTable::with_capacity(2);
        let mut off = 0u32;
        for (name, dtype) in [("a.txt", millscale_io::DT_REG), ("B", millscale_io::DT_DIR)] {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype,
            });
            off += name.len() as u32 + 1;
        }
        let mut app = test_app(1200, 800);
        let key = app.active_tab().unwrap().key;
        app.active_tab_mut().unwrap().fresh_load = true;
        app.handle_msg(Msg::Scanned {
            key,
            generation: 0,
            table,
            order: vec![0, 1],
            enum_ms: 0.0,
            err: None,
        });
        let tab = app.active_tab().unwrap();
        assert_eq!(tab.display_name(0), "B", "folders-first first row");
        assert_eq!(tab.display_name(tab.sel), "B");
        let names: Vec<String> = tab
            .selected
            .iter()
            .map(|&e| String::from_utf8_lossy(tab.name_of_entry(e)).to_string())
            .collect();
        assert_eq!(names, vec!["B".to_string()]);
    }

    #[test]
    fn fresh_load_with_a_restored_scroll_selects_the_first_visible_row() {
        use millscale_io::dirent::Ent;
        let names = ["d1", "d2", "d3", "d4", "d5"];
        let mut table = millscale_io::NameTable::with_capacity(names.len());
        let mut off = 0u32;
        for name in names {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: millscale_io::DT_DIR,
            });
            off += name.len() as u32 + 1;
        }
        let mut app = test_app(1200, 800);
        let row_h = app.metrics.row_h;
        let key = app.active_tab().unwrap().key;
        {
            let tab = app.active_tab_mut().unwrap();
            tab.fresh_load = true;
            tab.scroll = (row_h * 2) as i64;
        }
        app.handle_msg(Msg::Scanned {
            key,
            generation: 0,
            table,
            order: (0..names.len() as u32).collect(),
            enum_ms: 0.0,
            err: None,
        });
        let tab = app.active_tab().unwrap();
        assert_eq!(tab.sel, 2, "the first visible row must be selected");
        assert_eq!(tab.display_name(tab.sel), "d3");
        assert_eq!(tab.selected.len(), 1);
    }

    /// Install a synthetic listing into the active tab and return the centre of
    /// row 0, so pointer tests can click a real entry at real coordinates.
    fn install_rows(app: &mut App, entries: &[(&str, u8)]) -> (i32, i32) {
        use millscale_io::dirent::Ent;
        let mut table = millscale_io::NameTable::with_capacity(entries.len());
        let mut off = 0u32;
        for (name, dtype) in entries {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: *dtype,
            });
            off += name.len() as u32 + 1;
        }
        let (key, generation) = {
            let tab = app.active_tab().unwrap();
            (tab.key, tab.generation)
        };
        app.handle_msg(Msg::Scanned {
            key,
            generation,
            table,
            order: (0..entries.len() as u32).collect(),
            enum_ms: 0.0,
            err: None,
        });
        let lr = app.list_rect(app.active);
        (lr.x + 24, lr.y + theme::COLHDR_H + app.metrics.row_h / 2)
    }

    fn row_centre(app: &App, row: usize) -> (i32, i32) {
        let lr = app.list_rect(app.active);
        let row_h = app.metrics.row_h;
        (
            lr.x + 24,
            lr.y + theme::COLHDR_H + row_h / 2 + row as i32 * row_h,
        )
    }

    #[test]
    fn double_click_opens_a_directory_despite_pointer_jitter() {
        let mut app = test_app(1200, 800);
        let root = app.active_tab().unwrap().cwd.clone();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let (x, y) = install_rows(
            &mut app,
            &[
                ("sub", millscale_io::DT_DIR),
                ("a.txt", millscale_io::DT_REG),
            ],
        );
        app.click_at(x, y, false, false, Some(1_000));
        // A real pointer commonly moves a pixel or two between presses. The
        // two clicks hit the same entry, so the gesture must still open it.
        app.click_at(x + 2, y + 1, false, false, Some(1_120));
        assert_eq!(
            app.active_tab().unwrap().cwd,
            root.join("sub"),
            "a 2 px jitter must not defeat the double-click"
        );
    }

    #[test]
    fn double_click_interval_uses_the_backend_event_time() {
        let mut app = test_app(1200, 800);
        let root = app.active_tab().unwrap().cwd.clone();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let (x, y) = install_rows(
            &mut app,
            &[
                ("sub", millscale_io::DT_DIR),
                ("a.txt", millscale_io::DT_REG),
            ],
        );
        // Both handlers run back to back here, but the presses are 500 ms apart
        // on the backend clock: two deliberate clicks, not a double-click.
        app.click_at(x, y, false, false, Some(5_000));
        app.click_at(x, y, false, false, Some(5_500));
        assert_eq!(app.active_tab().unwrap().cwd, root);
        // A 300 ms event gap is a double-click even though the first press's
        // local arrival time is long past; event time must win.
        app.click_at(x, y, false, false, Some(9_000));
        app.click_at(x, y, false, false, Some(9_300));
        assert_eq!(app.active_tab().unwrap().cwd, root.join("sub"));
    }

    #[test]
    fn double_click_requires_the_same_entry() {
        let mut app = test_app(1200, 800);
        let root = app.active_tab().unwrap().cwd.clone();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let (x, y) = install_rows(
            &mut app,
            &[
                ("sub", millscale_io::DT_DIR),
                ("a.txt", millscale_io::DT_REG),
            ],
        );
        let (_, row1_y) = row_centre(&app, 1);
        app.click_at(x, y, false, false, Some(1_000));
        app.click_at(x, row1_y, false, false, Some(1_100));
        assert_eq!(
            app.active_tab().unwrap().cwd,
            root,
            "two different entries are two clicks"
        );
    }

    #[test]
    fn navigation_ends_the_pointer_gesture() {
        let mut app = test_app(1200, 800);
        let root = app.active_tab().unwrap().cwd.clone();
        std::fs::create_dir_all(root.join("sub").join("child")).unwrap();
        let (x, y) = install_rows(
            &mut app,
            &[
                ("sub", millscale_io::DT_DIR),
                ("a.txt", millscale_io::DT_REG),
            ],
        );
        app.click_at(x, y, false, false, Some(1_000));
        app.click_at(x, y, false, false, Some(1_100));
        assert_eq!(app.active_tab().unwrap().cwd, root.join("sub"));
        // The new listing arrives; a third click lands where the folder used to
        // be. It must select, never open the entry under the cursor.
        install_rows(
            &mut app,
            &[
                ("child", millscale_io::DT_DIR),
                ("b.txt", millscale_io::DT_REG),
            ],
        );
        app.click_at(x, y, false, false, Some(1_200));
        assert_eq!(
            app.active_tab().unwrap().cwd,
            root.join("sub"),
            "a click after navigation must not pair with the press that navigated"
        );
    }

    #[test]
    fn last_click_compares_identity_not_screen_position() {
        let path = PathBuf::from("/tmp/entry");
        let now = Instant::now();
        let click = LastClick {
            at: now,
            event_ms: None,
            pane: 1,
            tab: 2,
            path: path.clone(),
        };
        assert!(click.pairs_with(1, 2, &path, None));
        assert!(!click.pairs_with(2, 2, &path, None), "pane is identity");
        assert!(!click.pairs_with(1, 3, &path, None), "tab is identity");
        assert!(
            !click.pairs_with(1, 2, Path::new("/tmp/other"), None),
            "path is identity"
        );
        let stale = LastClick {
            at: now - Duration::from_millis(500),
            ..click.clone()
        };
        assert!(
            !stale.pairs_with(1, 2, &path, None),
            "the arrival-time fallback enforces the window"
        );
        let timed = LastClick {
            at: now - Duration::from_secs(30),
            event_ms: Some(1_000),
            ..click.clone()
        };
        assert!(
            timed.pairs_with(1, 2, &path, Some(1_300)),
            "event time ignores a busy UI thread"
        );
        assert!(!timed.pairs_with(1, 2, &path, Some(1_500)));
    }

    #[test]
    fn row_drag_starts_only_after_the_pointer_moves() {
        let mut app = test_app(1200, 800);
        let (x, y) = install_rows(&mut app, &[("sub", millscale_io::DT_DIR)]);
        app.click_at(x, y, false, false, Some(1_000));
        assert!(matches!(app.drag, Some(Drag::Rows { moved: false, .. })));
        app.motion(x + 2, y + 1);
        assert!(
            matches!(app.drag, Some(Drag::Rows { moved: false, .. })),
            "a couple of pixels is still a click"
        );
        app.motion(x + 12, y + 1);
        assert!(
            matches!(app.drag, Some(Drag::Rows { moved: true, .. })),
            "past the threshold the gesture becomes a row drag"
        );
    }

    #[test]
    fn watcher_rescan_keeps_a_multi_selection() {
        use millscale_io::dirent::Ent;
        let scan = |names: &[&str]| {
            let mut table = millscale_io::NameTable::with_capacity(names.len());
            let mut off = 0u32;
            for name in names {
                table.names.extend_from_slice(name.as_bytes());
                table.names.push(0);
                table.ents.push(Ent {
                    off,
                    len: name.len() as u32,
                    dtype: millscale_io::DT_DIR,
                });
                off += name.len() as u32 + 1;
            }
            (table, (0..names.len() as u32).collect::<Vec<u32>>())
        };
        let mut app = test_app(1200, 800);
        let key = app.active_tab().unwrap().key;
        let (table, order) = scan(&["alpha", "beta", "gamma"]);
        app.handle_msg(Msg::Scanned {
            key,
            generation: 0,
            table,
            order,
            enum_ms: 0.0,
            err: None,
        });
        {
            let tab = app.active_tab_mut().unwrap();
            tab.selected.clear();
            tab.selected.insert(0); // alpha
            tab.selected.insert(1); // beta
            tab.sel = 1;
            tab.anchor = Some(0);
        }
        // A rescan with a different physical entry order is what the watcher
        // delivers after a change. `install` preserves selection by raw name;
        // the handler must not collapse it back to the cursor.
        let (table, order) = scan(&["gamma", "alpha", "beta"]);
        app.handle_msg(Msg::Scanned {
            key,
            generation: 0,
            table,
            order,
            enum_ms: 0.0,
            err: None,
        });
        let tab = app.active_tab().unwrap();
        let mut names: Vec<String> = tab
            .selected
            .iter()
            .map(|&e| String::from_utf8_lossy(tab.name_of_entry(e)).to_string())
            .collect();
        names.sort();
        assert_eq!(names, vec!["alpha".to_string(), "beta".to_string()]);
        assert_eq!(tab.display_name(tab.sel), "beta");
    }

    #[test]
    fn palette_row_click_executes_clicked_row_and_backdrop_dismisses() {
        let mut app = test_app(1400, 900);
        let idx = |cmd: Cmd| {
            commands::COMMANDS
                .iter()
                .position(|m| m.id == cmd)
                .expect("command registry entry")
        };
        // Row 0 switches to the gallery; row 2 quits, an unmistakable effect.
        app.palette.matches = vec![idx(Cmd::ViewGrid), idx(Cmd::ViewList), idx(Cmd::Quit)];
        app.active_tab_mut().unwrap().mode = Mode::Detailed;
        app.overlay = Overlay::Palette;
        open_edit(&mut app, EditTarget::Palette, "");
        let r = app.palette_rect();
        let rows = app.palette_row_rects(r);
        let row2 = rows[2];
        app.click(row2.x + 10, row2.y + 10, false, false);
        assert_eq!(app.palette.sel, 2, "the clicked row must be selected");
        assert!(!app.running, "row 2 (Quit) must run, not row 0");
        assert_eq!(
            app.active_tab().map(|t| t.mode),
            Some(Mode::Detailed),
            "row 0 must not run"
        );
        assert_eq!(app.overlay, Overlay::None);
        assert!(app.edit.is_none());

        // Backdrop dismisses without running anything.
        app.running = true;
        app.active_tab_mut().unwrap().mode = Mode::Detailed;
        app.overlay = Overlay::Palette;
        open_edit(&mut app, EditTarget::Palette, "");
        app.click(4, 4, false, false);
        assert_eq!(app.overlay, Overlay::None);
        assert!(app.edit.is_none());
        assert!(app.running, "dismissing the palette must not execute a row");
        assert_eq!(app.active_tab().map(|t| t.mode), Some(Mode::Detailed));

        // The drawn × button closes it.
        app.overlay = Overlay::Palette;
        open_edit(&mut app, EditTarget::Palette, "");
        let r = app.palette_rect();
        app.click(r.right() - 26, r.y + 20, false, false);
        assert_eq!(app.overlay, Overlay::None);
        assert!(app.edit.is_none());
        assert!(app.running);
    }

    fn open_with_test_app(id: &str, name: &str, mimes: &[&str]) -> crate::openwith::DesktopApp {
        crate::openwith::DesktopApp {
            id: id.into(),
            name: name.into(),
            generic_name: Some("Test application".into()),
            exec: format!("{name} %f"),
            mime_types: mimes.iter().map(|m| (*m).into()).collect(),
            terminal: false,
            icon: None,
            path: PathBuf::from(format!("/apps/{id}")),
            no_display: false,
        }
    }

    fn custom_test_item(
        id: u64,
        source: crate::openwith_custom::Source,
        scope: crate::openwith_custom::Scope,
    ) -> crate::openwith_custom::CustomItem {
        crate::openwith_custom::CustomItem { id, source, scope }
    }

    fn install_open_with_state(
        app: &mut App,
        page: OpenWithPage,
        apps: Vec<crate::openwith::DesktopApp>,
        custom: Vec<crate::openwith_custom::CustomItem>,
        mime: &str,
        default_id: Option<&str>,
    ) {
        let (tx, rx) = mpsc::channel();
        let mut st = OpenWithState {
            paths: vec![PathBuf::from("/tmp/example.txt")],
            mime: mime.into(),
            apps,
            rows: Vec::new(),
            custom,
            custom_diagnostics: Vec::new(),
            custom_writable: true,
            query: String::new(),
            page,
            default_id: default_id.map(str::to_string),
            sel: 0,
            scroll: 0,
            loading: false,
            error: None,
            tx,
            rx,
        };
        App::open_with_rebuild_rows(&mut st, "");
        app.open_with = Some(st);
        app.overlay = Overlay::OpenWith;
    }

    #[test]
    fn custom_open_with_rows_preserve_default_and_suppress_duplicate_pins() {
        use crate::openwith_custom::{Scope, Source};
        let mut app = test_app(1400, 900);
        let mut hidden = open_with_test_app("hidden.desktop", "Hidden", &["image/png"]);
        hidden.no_display = true;
        install_open_with_state(
            &mut app,
            OpenWithPage::Chooser,
            vec![
                open_with_test_app("viewer.desktop", "Viewer", &["text/plain"]),
                open_with_test_app("image.desktop", "Image", &["text/plain"]),
                open_with_test_app("other.desktop", "Other", &[]),
                open_with_test_app("z.desktop", "Zulu", &[]),
                hidden,
            ],
            vec![
                custom_test_item(
                    1,
                    Source::Command {
                        name: "Slideshow".into(),
                        command: "viewer --slide %F".into(),
                    },
                    Scope::Any,
                ),
                custom_test_item(
                    2,
                    Source::Application {
                        desktop_id: "viewer.desktop".into(),
                    },
                    Scope::Mime("text/plain".into()),
                ),
                custom_test_item(
                    3,
                    Source::Application {
                        desktop_id: "image.desktop".into(),
                    },
                    Scope::Mime("text/plain".into()),
                ),
                custom_test_item(
                    4,
                    Source::Application {
                        desktop_id: "hidden.desktop".into(),
                    },
                    Scope::Mime("image/png".into()),
                ),
                custom_test_item(
                    5,
                    Source::Application {
                        desktop_id: "other.desktop".into(),
                    },
                    Scope::Any,
                ),
            ],
            "text/plain",
            Some("viewer.desktop"),
        );
        let rows = app.open_with.as_ref().unwrap().rows.clone();
        assert_eq!(
            rows,
            vec![
                OpenWithRow::App {
                    app: 0,
                    pin: Some(2)
                },
                OpenWithRow::Command { item: 1 },
                OpenWithRow::App {
                    app: 1,
                    pin: Some(3)
                },
                OpenWithRow::App {
                    app: 2,
                    pin: Some(5)
                },
                OpenWithRow::App { app: 3, pin: None },
            ],
            "the default stays first, pins replace their matching ordinary row, and hidden entries need a pin"
        );
        App::open_with_rebuild_rows(app.open_with.as_mut().unwrap(), "slide");
        assert_eq!(
            app.open_with.as_ref().unwrap().rows,
            vec![OpenWithRow::Command { item: 1 }]
        );
        // A command row is never eligible to become the system default.
        app.open_with.as_mut().unwrap().rows = vec![OpenWithRow::Command { item: 1 }];
        app.open_with.as_mut().unwrap().sel = 0;
        app.open_with_make_default();
        assert!(
            app.msg
                .as_ref()
                .is_some_and(|m| m.0.contains("cannot be a system default"))
        );
    }

    #[test]
    fn custom_editor_validates_before_saving_and_confirms_discard() {
        let mut app = test_app(1400, 900);
        install_open_with_state(
            &mut app,
            OpenWithPage::Chooser,
            vec![open_with_test_app(
                "viewer.desktop",
                "Viewer",
                &["text/plain"],
            )],
            Vec::new(),
            "text/plain",
            None,
        );
        app.open_with.as_mut().unwrap().query = "view".into();
        open_edit(&mut app, EditTarget::OpenWithSearch, "view");
        app.refresh_open_with();
        let r = app.open_with_rect();
        let add = app.open_with_footer_buttons(r, 2)[0];
        app.click(add.x + 4, add.y + 4, false, false);
        assert!(matches!(
            app.open_with.as_ref().map(|s| &s.page),
            Some(OpenWithPage::Editor(_))
        ));
        let scope = app.open_with_scope_buttons(r);
        app.click(scope[0].x + 4, scope[0].y + 4, false, false);
        assert_eq!(
            app.open_with_editor().map(|e| &e.scope),
            Some(&crate::openwith_custom::Scope::Any)
        );
        app.click(scope[1].x + 4, scope[1].y + 4, false, false);
        assert_eq!(
            app.open_with_editor().map(|e| &e.scope),
            Some(&crate::openwith_custom::Scope::Mime("text/plain".into()))
        );
        let save = app.open_with_footer_buttons(r, 2)[0];
        app.click(save.x + 4, save.y + 4, false, false);
        assert!(
            app.open_with_editor()
                .and_then(|e| e.error.as_deref())
                .is_some_and(|e| e.contains("Choose an installed application"))
        );
        // Switch to a command, edit both fields, and fail validation locally;
        // no worker and therefore no configuration write is started.
        let command = app.open_with_source_buttons(r)[1];
        app.click(command.x + 4, command.y + 4, false, false);
        open_edit(&mut app, EditTarget::OpenWithName, "Slideshow");
        app.commit_edit();
        app.open_with_start_field(EditTarget::OpenWithCommand);
        open_edit(&mut app, EditTarget::OpenWithCommand, "viewer %x");
        app.commit_edit();
        app.click(save.x + 4, save.y + 4, false, false);
        assert!(
            app.open_with_editor()
                .and_then(|e| e.error.as_deref())
                .is_some_and(|e| e.contains("unsupported field code")),
            "validation must stay in the editor"
        );
        // Escape asks before throwing away the edited draft.
        app.overlay_key(KEY_ESCAPE, false, false);
        assert!(
            app.open_with_editor().is_some_and(|e| e.confirm_leave),
            "dirty editor must not be discarded immediately"
        );
        app.overlay_key(KEY_ESCAPE, false, false);
        assert!(
            app.open_with_editor().is_some_and(|e| !e.confirm_leave),
            "the confirmation can be kept open"
        );
        app.overlay_key(KEY_ESCAPE, false, false);
        assert!(app.open_with_editor().is_some_and(|e| e.confirm_leave));
        app.overlay_key(KEY_RETURN, false, false);
        assert!(matches!(
            app.open_with.as_ref().map(|s| &s.page),
            Some(OpenWithPage::Chooser)
        ));
        assert_eq!(
            app.edit.as_ref().map(|e| e.text.as_str()),
            Some("view"),
            "the chooser filter must survive round-tripping through the editor"
        );
    }

    #[test]
    fn custom_manager_delete_confirms_and_add_uses_all_files_scope() {
        use crate::openwith_custom::{Scope, Source};
        let mut app = test_app(1400, 900);
        install_open_with_state(
            &mut app,
            OpenWithPage::Manager(OpenWithManager {
                sel: 0,
                scroll: 0,
                confirm_remove: false,
                pending: false,
                from_chooser: true,
                error: None,
            }),
            vec![open_with_test_app(
                "viewer.desktop",
                "Viewer",
                &["text/plain"],
            )],
            vec![custom_test_item(
                1,
                Source::Command {
                    name: "Slideshow".into(),
                    command: "viewer %f".into(),
                },
                Scope::Mime("text/plain".into()),
            )],
            "text/plain",
            None,
        );
        app.overlay_key(KEY_DELETE, false, false);
        assert!(matches!(
            app.open_with.as_ref().map(|s| &s.page),
            Some(OpenWithPage::Manager(m)) if m.confirm_remove
        ));
        app.overlay_key(KEY_ESCAPE, false, false);
        assert!(matches!(
            app.open_with.as_ref().map(|s| &s.page),
            Some(OpenWithPage::Manager(m)) if !m.confirm_remove
        ));
        app.overlay_key(0x6e, false, true);
        let editor = app
            .open_with_editor()
            .expect("Ctrl+N opens the manager editor");
        assert!(editor.from_manager);
        assert!(editor.allow_mime.is_none());
        assert_eq!(editor.scope, Scope::Any);
    }

    #[test]
    fn custom_app_picker_chooses_an_installed_application() {
        let mut app = test_app(1400, 900);
        let mut hidden = open_with_test_app("hidden.desktop", "Hidden", &[]);
        hidden.no_display = true;
        install_open_with_state(
            &mut app,
            OpenWithPage::Chooser,
            vec![open_with_test_app("viewer.desktop", "Viewer", &[]), hidden],
            Vec::new(),
            "text/plain",
            None,
        );
        app.open_with_editor_add();
        app.open_with_open_app_picker();
        assert!(matches!(
            app.open_with.as_ref().map(|s| &s.page),
            Some(OpenWithPage::AppPicker(_))
        ));
        let picker = match app.open_with.as_ref().map(|s| &s.page) {
            Some(OpenWithPage::AppPicker(p)) => p,
            _ => unreachable!(),
        };
        assert_eq!(
            picker.matches.len(),
            2,
            "NoDisplay is selectable explicitly"
        );
        let idx = picker
            .matches
            .iter()
            .position(|&i| app.open_with.as_ref().unwrap().apps[i].id == "hidden.desktop")
            .unwrap();
        app.open_with.as_mut().unwrap().page =
            OpenWithPage::AppPicker(Box::new(OpenWithAppPicker {
                editor: match &app.open_with.as_ref().unwrap().page {
                    OpenWithPage::AppPicker(p) => p.editor.clone(),
                    _ => unreachable!(),
                },
                matches: picker.matches.clone(),
                sel: idx,
                scroll: 0,
            }));
        app.open_with_choose_app();
        assert_eq!(
            app.open_with_editor().and_then(|e| e.app_id.as_deref()),
            Some("hidden.desktop")
        );
    }

    #[test]
    fn custom_open_with_pages_paint_and_publish_accessible_titles() {
        use crate::openwith_custom::{Scope, Source};
        let apps = vec![open_with_test_app(
            "viewer.desktop",
            "Viewer",
            &["text/plain"],
        )];
        let custom = vec![custom_test_item(
            1,
            Source::Command {
                name: "Slideshow".into(),
                command: "viewer --slide %F".into(),
            },
            Scope::Any,
        )];
        let editor = Box::new(OpenWithEditor {
            id: None,
            source_kind: OpenWithEditorSource::Command,
            app_id: None,
            name: "Slideshow".into(),
            command: "viewer --slide %F".into(),
            scope: Scope::Any,
            allow_mime: Some("text/plain".into()),
            from_manager: false,
            manager_from_chooser: false,
            dirty: false,
            confirm_leave: false,
            focus_field: None,
            error: None,
            pending: false,
        });
        let picker = Box::new(OpenWithAppPicker {
            editor: editor.clone(),
            matches: vec![0],
            sel: 0,
            scroll: 0,
        });
        for (page, title) in [
            (OpenWithPage::Chooser, "Open With"),
            (
                OpenWithPage::Manager(OpenWithManager {
                    sel: 0,
                    scroll: 0,
                    confirm_remove: false,
                    pending: false,
                    from_chooser: true,
                    error: None,
                }),
                "Custom Open With items",
            ),
            (OpenWithPage::Editor(editor), "Add custom Open With item"),
            (
                OpenWithPage::AppPicker(picker),
                "Choose an installed application",
            ),
        ] {
            let mut app = test_app(1200, 800);
            install_open_with_state(
                &mut app,
                page,
                apps.clone(),
                custom.clone(),
                "text/plain",
                None,
            );
            assert!(painted_pixels(&mut app) > 0, "{title} must paint");
            let dialog = app.accessibility_snapshot().dialog.unwrap();
            assert_eq!(dialog.title, title);
            assert!(!dialog.detail.is_empty(), "{title} must publish a detail");
        }
    }

    #[test]
    fn open_with_close_and_backdrop_cancel_without_launching() {
        let mut app = test_app(1400, 900);
        let open = |app: &mut App| {
            let (tx, rx) = mpsc::channel();
            app.open_with = Some(OpenWithState {
                paths: vec![PathBuf::from("/tmp/example.txt")],
                mime: "text/plain".into(),
                apps: Vec::new(),
                rows: Vec::new(),
                custom: Vec::new(),
                custom_diagnostics: Vec::new(),
                custom_writable: true,
                query: String::new(),
                page: OpenWithPage::Chooser,
                default_id: None,
                sel: 0,
                scroll: 0,
                loading: false,
                error: None,
                tx,
                rx,
            });
            app.overlay = Overlay::OpenWith;
            open_edit(app, EditTarget::OpenWithSearch, "");
        };
        open(&mut app);
        let r = app.open_with_rect();
        app.click(r.right() - 26, r.y + 20, false, false);
        assert!(app.open_with.is_none());
        assert!(app.edit.is_none());
        assert_eq!(app.overlay, Overlay::None);
        assert!(
            app.msg.as_ref().map(|m| m.0.as_str()) != Some("Launching application…"),
            "closing the chooser must not launch anything"
        );

        open(&mut app);
        app.click(4, 4, false, false);
        assert!(app.open_with.is_none());
        assert!(app.edit.is_none());
        assert_eq!(app.overlay, Overlay::None);
        assert!(
            app.msg.as_ref().map(|m| m.0.as_str()) != Some("Launching application…"),
            "an outside click must cancel, not launch"
        );
    }

    #[test]
    fn help_close_and_customize_act_on_first_click_while_search_focused() {
        let mut app = test_app(1400, 900);
        app.overlay = Overlay::Help;
        open_edit(&mut app, EditTarget::HelpSearch, "zoom");
        let r = app.help_rect();
        let customize = app.help_customize_rect(r);
        app.click(customize.x + 10, customize.y + 10, false, false);
        assert_eq!(
            app.overlay,
            Overlay::Settings,
            "Customize must switch overlays on the first click"
        );
        assert!(app.edit.is_none());
    }

    #[test]
    fn modal_prompt_outside_click_cancels_instead_of_committing() {
        let mut app = test_app(1400, 900);
        app.cfg.confirm_operations = true;
        app.overlay = Overlay::None;
        open_edit(&mut app, EditTarget::NewFolder, "unwanted-dir");
        let mr = app.edit_prompt_rect();
        assert!(!mr.contains(8, 8));
        app.click(8, 8, false, false);
        assert!(app.edit.is_none(), "outside click must cancel the prompt");
        assert!(
            app.confirm.is_none(),
            "no plan or confirmation may be created by a cancel"
        );
        assert_eq!(app.overlay, Overlay::None);
        assert!(app.progress.is_none(), "no operation may start");
    }

    #[test]
    fn narrow_window_filter_uses_modal_prompt() {
        let mut app = test_app(1400, 900);
        assert!(
            !app.uses_modal_edit_prompt(EditTarget::Filter),
            "the full 220 px filter box is inline at 1400 px"
        );
        assert!(!app.uses_modal_edit_prompt(EditTarget::Path));
        assert!(app.uses_modal_edit_prompt(EditTarget::NewFolder));
        app.x.w = 800;
        assert!(
            app.uses_modal_edit_prompt(EditTarget::Filter),
            "the collapsed filter icon must open the modal prompt at 800 px"
        );
    }

    fn journal(label: &str, path: &str) -> crate::ops::Journal {
        crate::ops::Journal {
            label: label.into(),
            undo: vec![crate::ops::Undo::Remove {
                path: PathBuf::from(path),
                is_dir: false,
            }],
            redo: vec![],
        }
    }

    #[test]
    fn undo_history_is_operation_scoped_and_bounded() {
        let mut app = test_app(1200, 800);
        app.record_journal(journal("first", "/tmp/ms-journal-first"));
        app.record_journal(journal("second", "/tmp/ms-journal-second"));
        assert_eq!(app.undo_stack.len(), 2);
        assert_eq!(app.undo_stack[0].label, "first");
        assert_eq!(app.undo_stack[1].label, "second");

        // Undo pops only the latest group; the earlier group remains.
        app.undo_last();
        assert_eq!(app.undo_stack.len(), 1);
        assert_eq!(app.undo_stack[0].label, "first");
        assert_eq!(app.journal_pending, Some(crate::ops::Direction::Undo));
        assert!(app.progress.is_some());

        // A new operation invalidates the redo branch.
        app.journal_pending = None;
        app.progress = None;
        app.redo_stack
            .push(journal("undone", "/tmp/ms-journal-undone"));
        app.record_journal(journal("third", "/tmp/ms-journal-third"));
        assert!(app.redo_stack.is_empty());
        assert_eq!(app.undo_stack.len(), 2);

        // The history is bounded by group count.
        for i in 0..40 {
            app.record_journal(journal(&format!("g{i}"), "/tmp/ms-journal-many"));
        }
        assert!(app.undo_stack.len() <= 32);
    }

    #[test]
    fn redo_reports_when_there_is_nothing_to_redo() {
        let mut app = test_app(1200, 800);
        assert_eq!(
            app.command_reason(Cmd::Redo),
            Some("Nothing to redo"),
            "an empty redo stack must be explained"
        );
        app.redo_stack.push(journal("rename", "/tmp/ms-redo"));
        assert_eq!(app.command_reason(Cmd::Redo), None);
    }

    fn app_with_names(names: &[(&str, u8)]) -> (App, PathBuf) {
        use millscale_io::dirent::Ent;
        let mut app = test_app(1200, 800);
        let dir = app.active_tab().unwrap().cwd.clone();
        std::fs::create_dir_all(&dir).unwrap();
        let mut table = millscale_io::NameTable::with_capacity(names.len());
        let mut off = 0u32;
        for (name, dtype) in names {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: *dtype,
            });
            off += name.len() as u32 + 1;
        }
        let key = app.active_tab().unwrap().key;
        app.handle_msg(Msg::Scanned {
            key,
            generation: 0,
            table,
            order: (0..names.len() as u32).collect(),
            enum_ms: 0.0,
            err: None,
        });
        (app, dir)
    }

    #[test]
    fn batch_pattern_tokens_expand_and_unknown_tokens_are_rejected() {
        assert_eq!(
            expand_batch_pattern("{name}-{n}.{ext}", "photo", "jpg", 7, 2).unwrap(),
            "photo-07.jpg"
        );
        assert_eq!(
            expand_batch_pattern("{{{name}}}", "a", "txt", 1, 1).unwrap(),
            "{a}"
        );
        assert!(expand_batch_pattern("{name", "a", "txt", 1, 1).is_err());
        assert!(expand_batch_pattern("{bogus}", "a", "txt", 1, 1).is_err());
    }

    #[test]
    fn batch_preview_reports_duplicates_and_existing_targets() {
        let (mut app, dir) = app_with_names(&[
            ("a.txt", millscale_io::DT_REG),
            ("b.txt", millscale_io::DT_REG),
            ("taken.txt", millscale_io::DT_REG),
        ]);
        let sources = vec![dir.join("a.txt"), dir.join("b.txt")];
        let state = BatchRenameState {
            dir: dir.clone(),
            sources: sources.clone(),
            pattern: "same".into(),
            start: "1".into(),
            preserve_ext: false,
            focus: BatchFocus::Pattern,
            preview: Vec::new(),
            error: None,
            scroll: 0,
        };
        app.batch_rename = Some(state);
        app.batch_recompute();
        let preview = &app.batch_rename.as_ref().unwrap().preview;
        assert_eq!(preview.len(), 2);
        assert_eq!(preview[0].state, BatchRowState::Ok);
        assert_eq!(preview[1].state, BatchRowState::Duplicate);
        assert!(app.batch_rename.as_ref().unwrap().error.is_some());

        app.batch_rename.as_mut().unwrap().pattern = "taken.{ext}".into();
        app.batch_recompute();
        assert_eq!(
            app.batch_rename.as_ref().unwrap().preview[0].state,
            BatchRowState::Exists
        );

        app.batch_rename.as_mut().unwrap().pattern = "{name}-{n}".into();
        app.batch_rename.as_mut().unwrap().preserve_ext = true;
        app.batch_recompute();
        let preview = &app.batch_rename.as_ref().unwrap().preview;
        assert_eq!(preview[0].new, "a-1.txt");
        assert_eq!(preview[1].new, "b-2.txt");
        assert!(preview.iter().all(|p| p.state == BatchRowState::Ok));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn batch_rename_command_needs_two_selected_items() {
        let (mut app, dir) = app_with_names(&[
            ("a.txt", millscale_io::DT_REG),
            ("b.txt", millscale_io::DT_REG),
        ]);
        assert_eq!(
            app.command_reason(Cmd::BatchRename),
            Some("Select at least two items")
        );
        app.active_tab_mut().unwrap().selected.insert(0);
        assert_eq!(
            app.command_reason(Cmd::BatchRename),
            Some("Select at least two items")
        );
        app.active_tab_mut().unwrap().selected.insert(1);
        assert_eq!(app.command_reason(Cmd::BatchRename), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn batch_rename_opens_with_a_live_preview_and_escape_closes() {
        let (mut app, dir) = app_with_names(&[
            ("a.txt", millscale_io::DT_REG),
            ("b.txt", millscale_io::DT_REG),
        ]);
        app.active_tab_mut().unwrap().selected.insert(0);
        app.active_tab_mut().unwrap().selected.insert(1);
        app.run_command(Cmd::BatchRename);
        assert_eq!(app.overlay, Overlay::BatchRename);
        assert_eq!(
            app.edit.as_ref().map(|e| e.target),
            Some(EditTarget::BatchPattern)
        );
        let state = app.batch_rename.as_ref().unwrap();
        assert_eq!(state.preview.len(), 2);
        assert_eq!(state.preview[0].new, "a-1.txt");
        assert_eq!(state.preview[1].new, "b-2.txt");
        app.key(KEY_ESCAPE, false, false, false, false, false);
        assert!(app.edit.is_none(), "Escape first cancels the field edit");
        app.key(KEY_ESCAPE, false, false, false, false, false);
        assert_eq!(app.overlay, Overlay::None);
        assert!(app.batch_rename.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn archive_entry(name: &str, is_dir: bool, index: u64) -> crate::ops::ArchiveEntry {
        crate::ops::ArchiveEntry {
            name: name.into(),
            is_dir,
            size: 1,
            date: "2026-12-06".into(),
            index,
        }
    }

    fn archive_state(entries: Vec<crate::ops::ArchiveEntry>) -> ArchiveListState {
        ArchiveListState {
            archive: PathBuf::from("/tmp/example.zip"),
            token: 3,
            identity: None,
            entries,
            current: Vec::new(),
            children: Vec::new(),
            preview: None,
            preview_loading: false,
            preview_index: None,
            truncated: false,
            loading: false,
            sel: 0,
            scroll: 0,
            error: None,
        }
    }

    #[test]
    fn archive_children_are_synthesised_and_navigate() {
        let mut state = archive_state(vec![
            archive_entry("dir/", true, 0),
            archive_entry("dir/a.txt", false, 1),
            archive_entry("dir/sub/b.txt", false, 2),
            archive_entry("root.txt", false, 3),
        ]);
        state.rebuild_children();
        let names: Vec<&str> = state.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["dir", "root.txt"]);
        assert!(state.children[0].is_dir);
        assert!(!state.children[1].is_dir);

        state.current.push("dir".into());
        state.rebuild_children();
        let names: Vec<&str> = state.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["sub", "a.txt"]);
        assert!(state.children[0].is_dir);
        assert_eq!(state.children[1].index, Some(1));

        state.current.push("sub".into());
        state.rebuild_children();
        assert_eq!(state.children.len(), 1);
        assert_eq!(state.children[0].name, "b.txt");
        assert_eq!(state.children[0].index, Some(2));
    }

    #[test]
    fn archive_listing_and_preview_ignore_stale_tokens() {
        let mut app = test_app(1200, 800);
        let mut state = archive_state(Vec::new());
        state.loading = true;
        state.preview_index = Some(0);
        app.archive_list = Some(state);
        app.overlay = Overlay::ArchiveList;
        app.handle_op_msg(crate::ops::Msg::ArchiveListing {
            archive: PathBuf::from("/tmp/example.zip"),
            token: 999,
            identity: None,
            entries: vec![archive_entry("stale.txt", false, 0)],
            truncated: false,
            error: None,
        });
        let state = app.archive_list.as_ref().unwrap();
        assert!(state.entries.is_empty(), "stale listing must be ignored");
        assert!(state.loading);

        app.handle_op_msg(crate::ops::Msg::ArchivePreview {
            token: 3,
            index: 5,
            result: Ok(crate::ops::ArchivePreview::Binary { size: 4 }),
        });
        assert!(app.archive_list.as_ref().unwrap().preview.is_none());
        app.handle_op_msg(crate::ops::Msg::ArchivePreview {
            token: 3,
            index: 0,
            result: Ok(crate::ops::ArchivePreview::Binary { size: 4 }),
        });
        assert!(matches!(
            app.archive_list.as_ref().unwrap().preview,
            Some(crate::ops::ArchivePreview::Binary { size: 4 })
        ));
    }

    #[test]
    fn archive_extract_selected_expands_a_directory_and_prompts() {
        let mut app = test_app(1200, 800);
        let mut state = archive_state(vec![
            archive_entry("dir/", true, 0),
            archive_entry("dir/a.txt", false, 1),
            archive_entry("dir/sub/b.txt", false, 2),
            archive_entry("other.txt", false, 3),
        ]);
        state.children.push(ArchiveChild {
            name: "dir".into(),
            is_dir: true,
            index: None,
            size: 0,
            date: String::new(),
        });
        app.archive_list = Some(state);
        app.overlay = Overlay::ArchiveList;
        app.archive_extract_selected();
        let (archive, indices, _dest, _identity) = app.pending_archive_extract.as_ref().unwrap();
        assert_eq!(archive, &PathBuf::from("/tmp/example.zip"));
        assert_eq!(indices, &[0, 1, 2]);
        assert_eq!(
            app.edit.as_ref().map(|e| e.target),
            Some(EditTarget::ExtractSelectedName)
        );
    }

    #[test]
    fn extract_archive_accepts_bzip2_names_and_keeps_browsing_entry_indexed() {
        let (mut app, dir) = app_with_names(&[
            ("notes.txt.bz2", millscale_io::DT_REG),
            ("bundle.tar.bz2", millscale_io::DT_REG),
            ("bundle.tbz2", millscale_io::DT_REG),
            ("bundle.tbz", millscale_io::DT_REG),
            ("plain.txt", millscale_io::DT_REG),
        ]);
        let select = |app: &mut App, index: usize| {
            let t = app.active_tab_mut().unwrap();
            t.sel = index;
            t.selected.clear();
            t.selected.insert(index as u32);
        };

        select(&mut app, 0);
        assert_eq!(app.command_reason(Cmd::ExtractArchive), None);
        assert!(
            app.command_reason(Cmd::ListArchive)
                .unwrap()
                .contains("single compressed file"),
            "a plain .bz2 has no entry index to browse"
        );

        for index in 1..=3 {
            select(&mut app, index);
            assert_eq!(
                app.command_reason(Cmd::ExtractArchive),
                None,
                "tar.bz2 aliases are extractable"
            );
            assert_eq!(
                app.command_reason(Cmd::ListArchive),
                None,
                "tar.bz2 aliases are browsable archives"
            );
        }

        select(&mut app, 4);
        assert_eq!(
            app.command_reason(Cmd::ExtractArchive),
            Some("Select a ZIP, TAR or bzip2 file")
        );
        assert_eq!(
            app.command_reason(Cmd::ListArchive),
            Some("Select a ZIP or TAR archive")
        );

        select(&mut app, 0);
        app.run_command(Cmd::ExtractArchive);
        assert_eq!(
            app.edit.as_ref().map(|e| e.text.as_str()),
            Some("notes.txt"),
            "the .bz2 suffix is removed from the destination default"
        );
        app.edit = None;

        select(&mut app, 1);
        app.run_command(Cmd::ExtractArchive);
        assert_eq!(
            app.edit.as_ref().map(|e| e.text.as_str()),
            Some("bundle"),
            "the full .tar.bz2 suffix is removed from the destination default"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn virtual_temp_dir(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "ms-virtual-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn install_virtual_rows(
        app: &mut App,
        key: TabId,
        kind: ipc::VirtualLocation,
        rows: Vec<VirtualRow>,
    ) {
        let generation = app.work.gens.bump(key);
        if let Some(tab) = app.tab_by_key_mut(key) {
            tab.generation = generation;
        }
        app.handle_msg(crate::work::Msg::VirtualList {
            key,
            generation,
            kind,
            rows,
            error: None,
        });
    }

    fn wait_for_op(app: &mut App) -> crate::ops::Msg {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match app
                .op_rx
                .recv_timeout(std::time::Duration::from_millis(100))
            {
                Ok(msg @ crate::ops::Msg::Done { .. }) => return msg,
                Ok(crate::ops::Msg::Failed { error, .. })
                | Ok(crate::ops::Msg::Refused { error, .. }) => {
                    panic!("trash operation failed: {error}")
                }
                Ok(crate::ops::Msg::NeedPolicy { .. }) => panic!("unexpected conflict policy"),
                Ok(_) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "trash operation timed out"
                    );
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    panic!("trash operation worker disconnected")
                }
            }
        }
    }

    fn trash_fixture(root: &Path) -> (PathBuf, Vec<crate::ops::TrashEntry>) {
        let trash = root.join("Trash");
        std::fs::create_dir_all(trash.join("files")).unwrap();
        std::fs::create_dir_all(trash.join("info")).unwrap();
        for (name, date) in [
            ("a.txt", "2026-12-17T12:34:56"),
            ("b.txt", "2026-12-16T01:02:03"),
        ] {
            std::fs::write(trash.join("files").join(name), name.as_bytes()).unwrap();
            std::fs::write(
                trash.join("info").join(format!("{name}.trashinfo")),
                format!(
                    "[Trash Info]\nPath={}\nDeletionDate={date}\n",
                    root.join("restore").join(name).display()
                ),
            )
            .unwrap();
        }
        let (entries, malformed) =
            crate::ops::trash_entries_from_roots(std::slice::from_ref(&trash));
        assert_eq!(malformed, 0);
        (trash, entries)
    }

    #[test]
    fn virtual_launch_opens_typed_tabs_and_renders_rows() {
        let root = virtual_temp_dir("open");
        let recent_dir = root.join("recent");
        std::fs::create_dir_all(&recent_dir).unwrap();
        let recent_file = recent_dir.join("note.txt");
        std::fs::write(&recent_file, b"recent").unwrap();
        let xbel = root.join("recently-used.xbel");
        std::fs::write(
            &xbel,
            format!(
                "<xbel><bookmark href=\"{}\"/></xbel>",
                crate::x11::path_to_uri(&recent_file)
            ),
        )
        .unwrap();
        let recent_rows: Vec<VirtualRow> = crate::recents::load_from(&xbel)
            .into_iter()
            .map(recent_virtual_row)
            .collect();
        assert_eq!(recent_rows.len(), 1);
        assert_eq!(recent_rows[0].detail, recent_file.display().to_string());

        let mount = root.join("mount");
        std::fs::create_dir_all(&mount).unwrap();
        let computer = SidebarItem {
            label: "USB".into(),
            path: mount.clone(),
            icon: Icon::Drive,
            header: false,
            exists: true,
            bookmark: None,
            action: None,
            network: None,
            reveal: false,
            device: Some("mtp://device".into()),
            device_mount: Some(mount.clone()),
            device_eject: true,
        };
        let network = SidebarItem {
            label: "NAS".into(),
            path: mount.clone(),
            icon: Icon::Drive,
            header: false,
            exists: true,
            bookmark: None,
            action: None,
            network: None,
            reveal: false,
            device: None,
            device_mount: None,
            device_eject: false,
        };
        let (trash, entries) = trash_fixture(&root);

        let mut app = test_app(1200, 800);
        app.apply_cold_launch(Launch {
            entries: vec![
                LaunchEntry::Virtual(ipc::VirtualLocation::Recent),
                LaunchEntry::Virtual(ipc::VirtualLocation::Computer),
                LaunchEntry::Virtual(ipc::VirtualLocation::Network),
                LaunchEntry::Trash,
            ],
            startup_id: String::new(),
        });
        let keys: Vec<TabId> = app.pane(1).unwrap().tabs.iter().map(|t| t.key).collect();
        assert_eq!(keys.len(), 4);
        assert_eq!(
            app.tab_by_key(keys[0]).unwrap().virtual_kind,
            Some(ipc::VirtualLocation::Recent)
        );
        assert_eq!(
            app.tab_by_key(keys[1]).unwrap().virtual_kind,
            Some(ipc::VirtualLocation::Computer)
        );
        assert_eq!(
            app.tab_by_key(keys[2]).unwrap().virtual_kind,
            Some(ipc::VirtualLocation::Network)
        );
        assert_eq!(
            app.tab_by_key(keys[3]).unwrap().virtual_kind,
            Some(ipc::VirtualLocation::Trash)
        );
        assert_eq!(tab_title(app.tab_by_key(keys[3]).unwrap()), "Trash");

        install_virtual_rows(&mut app, keys[0], ipc::VirtualLocation::Recent, recent_rows);
        install_virtual_rows(
            &mut app,
            keys[1],
            ipc::VirtualLocation::Computer,
            vec![computer_virtual_row(&computer)],
        );
        install_virtual_rows(
            &mut app,
            keys[2],
            ipc::VirtualLocation::Network,
            vec![network_virtual_row(&network), connect_server_row()],
        );
        install_virtual_rows(
            &mut app,
            keys[3],
            ipc::VirtualLocation::Trash,
            entries.into_iter().map(trash_virtual_row).collect(),
        );
        assert_eq!(app.tab_by_key(keys[0]).unwrap().virtual_rows.len(), 1);
        assert_eq!(app.tab_by_key(keys[1]).unwrap().virtual_rows.len(), 1);
        assert_eq!(app.tab_by_key(keys[2]).unwrap().virtual_rows.len(), 2);
        let trash_rows = app.tab_by_key(keys[3]).unwrap().virtual_rows.clone();
        assert_eq!(trash_rows.len(), 2);
        assert!(
            trash_rows
                .iter()
                .all(|r| r.detail.starts_with(root.to_str().unwrap()))
        );
        assert!(
            painted_pixels(&mut app) > 0,
            "the virtual Trash tab must paint"
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = trash;
    }

    #[test]
    fn remote_launch_tab_becomes_local_after_worker_resolution() {
        let root = virtual_temp_dir("remote");
        let mounted = root.join("mounted");
        std::fs::create_dir_all(&mounted).unwrap();
        std::fs::write(mounted.join("file.txt"), b"x").unwrap();
        let mut app = test_app(800, 600);
        app.apply_cold_launch(Launch {
            entries: vec![LaunchEntry::Virtual(ipc::VirtualLocation::Remote(
                "sftp://host/".into(),
            ))],
            startup_id: String::new(),
        });
        let key = app.active_tab_key().unwrap();
        assert_eq!(
            app.active_tab().unwrap().virtual_kind,
            Some(ipc::VirtualLocation::Remote("sftp://host/".into()))
        );
        let generation = app.work.gens.bump(key);
        if let Some(tab) = app.tab_by_key_mut(key) {
            tab.generation = generation;
        }
        app.handle_msg(crate::work::Msg::VirtualRemote {
            key,
            generation,
            result: Ok(mounted.clone()),
        });
        let tab = app.tab_by_key(key).unwrap();
        assert!(tab.virtual_kind.is_none());
        assert_eq!(tab.cwd, mounted);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn virtual_tabs_are_not_serialized_in_the_saved_session() {
        let mut app = test_app(800, 600);
        let local = app.active_tab().unwrap().cwd.clone();
        let _ = app
            .push_virtual_tab(ipc::VirtualLocation::Trash, false)
            .unwrap();
        let session = app.current_session();
        assert_eq!(session.panes.len(), 1);
        assert_eq!(session.panes[0].tabs.len(), 1);
        assert_eq!(session.panes[0].tabs[0].path, local);
    }

    #[test]
    fn trash_tab_restores_and_permanently_deletes_selected_entries() {
        let root = virtual_temp_dir("actions");
        let restore_dir = root.join("restore");
        std::fs::create_dir_all(&restore_dir).unwrap();
        let (trash, entries) = trash_fixture(&root);
        let rows: Vec<VirtualRow> = entries.into_iter().map(trash_virtual_row).collect();
        let mut app = test_app(1200, 800);
        let key = app
            .push_virtual_tab(ipc::VirtualLocation::Trash, false)
            .unwrap();
        install_virtual_rows(&mut app, key, ipc::VirtualLocation::Trash, rows.clone());
        let select_by_name = |app: &mut App, name: &str| {
            let tab = app.active_tab_mut().unwrap();
            let pos = tab
                .view
                .iter()
                .position(|&e| {
                    matches!(
                        &tab.virtual_rows[e as usize].item,
                        VirtualItem::Trash(entry) if entry.name == name
                    )
                })
                .unwrap();
            tab.sel = pos;
            tab.selected.clear();
            let e = tab.entry(pos);
            tab.selected.insert(e);
        };
        select_by_name(&mut app, "a.txt");
        app.run_command(Cmd::RestoreTrash);
        let _ = wait_for_op(&mut app);
        assert_eq!(std::fs::read(root.join("restore/a.txt")).unwrap(), b"a.txt");
        assert!(!trash.join("files/a.txt").exists());
        assert!(!trash.join("info/a.txt.trashinfo").exists());

        let (remaining, _) = crate::ops::trash_entries_from_roots(std::slice::from_ref(&trash));
        install_virtual_rows(
            &mut app,
            key,
            ipc::VirtualLocation::Trash,
            remaining.into_iter().map(trash_virtual_row).collect(),
        );
        select_by_name(&mut app, "b.txt");
        app.cfg.confirm_operations = true;
        app.run_command(Cmd::PermanentDelete);
        assert!(
            app.confirm.is_some(),
            "permanent deletion must be confirmed"
        );
        assert!(
            trash.join("files/b.txt").exists(),
            "nothing is deleted before confirmation"
        );
        let state = app.confirm.take().unwrap();
        app.run_confirmed(state);
        let _ = wait_for_op(&mut app);
        assert!(!trash.join("files/b.txt").exists());
        assert!(!trash.join("info/b.txt.trashinfo").exists());
        assert!(!root.join("restore/b.txt").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn launch_startup_token_is_forwarded_to_window_activation() {
        let root = virtual_temp_dir("activation-token");
        std::fs::create_dir_all(&root).unwrap();
        let mut app = test_app(800, 600);
        app.apply_running_launch(Launch {
            entries: vec![LaunchEntry::Dir(root.clone())],
            startup_id: "xdg-token-42".into(),
        });
        assert_eq!(app.pending_startup_id.as_deref(), Some("xdg-token-42"));
        assert!(app.pending_activate);
        app.activate_window();
        assert_eq!(app.x.raised.last(), Some(&Some("xdg-token-42".to_string())));
        assert!(!app.pending_activate);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sanitize_edit_input_strips_newlines_tabs_and_control_bytes() {
        assert_eq!(sanitize_edit_input("foo\nbar\r\nbaz\x07\n"), "foo bar baz");
        assert_eq!(
            sanitize_edit_input("  keep trailing space  "),
            "  keep trailing space  "
        );
        let long: String = "x".repeat(MAX_EDIT_CHARS + 100);
        let clean = sanitize_edit_input(&long);
        assert_eq!(clean.chars().count(), MAX_EDIT_CHARS);
        assert!(clean.chars().all(|c| c == 'x'));
    }
}

// ---------------------------------------------------------------- helpers

fn split_batch_name(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, ext),
        _ => (name, ""),
    }
}

/// Expand the small batch-rename pattern language. `{{` and `}}` are literal
/// braces. Unknown or unterminated tokens are reported before any file changes.
fn expand_batch_pattern(
    pattern: &str,
    stem: &str,
    ext: &str,
    n: u32,
    width: usize,
) -> Result<String, String> {
    let mut out = String::with_capacity(pattern.len() + stem.len() + 8);
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    out.push('{');
                    continue;
                }
                let mut token = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    token.push(c);
                }
                if !closed {
                    return Err("Unclosed { in the pattern".into());
                }
                match token.as_str() {
                    "name" => out.push_str(stem),
                    "ext" => out.push_str(ext),
                    "n" => out.push_str(&format!("{n:0width$}")),
                    other => return Err(format!("Unknown pattern token {{{other}}}")),
                }
            }
            '}' => {
                if chars.peek() == Some(&'}') {
                    chars.next();
                }
                out.push('}');
            }
            _ => out.push(c),
        }
    }
    Ok(out)
}

pub fn tab_title(t: &Tab) -> String {
    if let Some(kind) = &t.virtual_kind {
        return kind.label();
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if home.as_ref() == Some(&t.cwd) {
        return "Home".into();
    }
    match t.cwd.file_name() {
        Some(n) => n.to_string_lossy().to_string(),
        None => t.cwd.display().to_string(),
    }
}

pub fn crumbs(t: &Tab) -> Vec<(String, PathBuf)> {
    if let Some(kind) = &t.virtual_kind {
        return vec![(kind.label(), PathBuf::new())];
    }
    let mut segs = Vec::new();
    let mut acc = PathBuf::new();
    for c in t.cwd.components() {
        acc.push(c);
        let label = match c {
            std::path::Component::RootDir => "/".to_string(),
            _ => c.as_os_str().to_string_lossy().to_string(),
        };
        segs.push((label, acc.clone()));
    }
    if segs.is_empty() {
        segs.push(("/".into(), PathBuf::from("/")));
    }
    segs
}

pub fn content_id(key: TabId, entry: u64, preview: bool) -> u64 {
    (key << 33) | ((preview as u64) << 32) | (entry & 0xFFFF_FFFF)
}

pub fn media_kind(ext: &str) -> Option<u8> {
    if is_image_ext(ext) {
        Some(0)
    } else if is_video_ext(ext) {
        Some(1)
    } else {
        None
    }
}

pub fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext,
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff"
    )
}

pub fn is_video_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp4" | "m4v" | "wmv" | "avi" | "mkv" | "webm" | "mov" | "mpg" | "mpeg"
    )
}

fn char_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

fn key_menu_label(key: SortKey) -> &'static str {
    match key {
        SortKey::Name => "Name",
        SortKey::Size => "Size",
        SortKey::Type => "Type",
        SortKey::Mtime => "Modified",
    }
}

fn archive_name_is_listable(name: &str) -> bool {
    name.ends_with(".zip")
        || name.ends_with(".tar")
        || name.ends_with(".tar.gz")
        || name.ends_with(".tgz")
        || name.ends_with(".tar.zst")
        || name.ends_with(".tzst")
        || name.ends_with(".tar.bz2")
        || name.ends_with(".tbz2")
        || name.ends_with(".tbz")
}

fn archive_name_is_extractable(name: &str) -> bool {
    archive_name_is_listable(name) || name.ends_with(".bz2")
}

pub fn menu_items() -> &'static [(Cmd, &'static str)] {
    // Curated to stay usable at the 900x600 minimum window size. Every
    // remaining command is still reachable from the context menu, the command
    // palette, its shortcut and Keyboard Shortcuts settings.
    &[
        (Cmd::NewTab, "New tab"),
        (Cmd::NewWindow, "New window"),
        (Cmd::Refresh, "Refresh"),
        (Cmd::PathEdit, "Go to path"),
        (Cmd::Filter, "Filter"),
        (Cmd::FindFiles, "Find files…"),
        (Cmd::ToggleHidden, "Toggle hidden files"),
        (Cmd::CopyFiles, "Copy"),
        (Cmd::CutFiles, "Cut"),
        (Cmd::PasteFiles, "Paste"),
        (Cmd::SwapPanes, "Swap panes"),
        (Cmd::SyncDir, "Synchronize directory"),
        (Cmd::AddNetworkLocation, "Add network location…"),
        (Cmd::ConnectServer, "Connect to Server…"),
        (Cmd::DisconnectServer, "Disconnect from Server"),
        (Cmd::MountDevice, "Mount device"),
        (Cmd::UnmountDevice, "Unmount device"),
        (Cmd::EjectDevice, "Eject device"),
        (Cmd::DiscoverShares, "Discover network shares…"),
        (Cmd::WorkspaceSave, "Save workspace…"),
        (Cmd::WorkspaceRestore, "Restore workspace…"),
        (Cmd::CompressZip, "Compress to ZIP…"),
        (Cmd::ExtractArchive, "Extract archive…"),
        (Cmd::BatchRename, "Batch rename…"),
        (Cmd::ListArchive, "Inspect archive…"),
        (Cmd::RunCustomAction, "Run custom action…"),
        (Cmd::Properties, "Properties"),
        (Cmd::Settings, "Settings"),
        (Cmd::ToggleDiagnostics, "Diagnostics"),
        (Cmd::Help, "Keyboard shortcuts"),
        (Cmd::About, "About Millscale"),
        (Cmd::Quit, "Quit"),
    ]
}

pub struct SearchLayout {
    pub dialog: Rect,
    pub simple_tab: Rect,
    pub advanced_tab: Rect,
    pub simple_query: Option<Rect>,
    pub name: Option<Rect>,
    pub content: Option<Rect>,
    pub types: Option<Rect>,
    pub min: Option<Rect>,
    pub max: Option<Rect>,
    pub options: Vec<(SearchFocus, Rect)>,
    pub results: Rect,
    pub result_rows: Vec<Rect>,
    pub run: Rect,
    pub close: Rect,
    pub status: Rect,
}

pub struct ToolbarRects {
    pub back: Option<Rect>,
    pub fwd: Option<Rect>,
    pub up: Option<Rect>,
    pub home: Option<Rect>,
    pub filter: Option<Rect>,
    pub search: Option<Rect>,
    pub view_list: Option<Rect>,
    pub view_grid: Option<Rect>,
    pub layout: Option<Rect>,
    pub palette: Option<Rect>,
    pub settings: Option<Rect>,
    pub menu: Option<Rect>,
    pub crumb: Rect,
}

impl Default for ToolbarRects {
    fn default() -> Self {
        Self {
            back: None,
            fwd: None,
            up: None,
            home: None,
            filter: None,
            search: None,
            view_list: None,
            view_grid: None,
            layout: None,
            palette: None,
            settings: None,
            menu: None,
            crumb: Rect::ZERO,
        }
    }
}

pub type PaneRects = (Vec<(PaneId, Rect)>, Vec<(Rect, Vec<u8>)>);

pub struct CrumbPlan {
    pub segs: Vec<(String, PathBuf)>,
    pub items: Vec<(usize, Rect)>,
}

pub struct Chrome {
    pub toolbar: Rect,
    pub sidebar: Rect,
    pub workspace: Rect,
    pub status: Rect,
    pub fkeys: Rect,
}

// ---------------------------------------------------------------- places

/// Build every sidebar section off the UI thread. This is the only caller of
/// the mount-table parser and the mount-path probes on the startup path.
fn path_type_label(path: &Path, is_dir: bool) -> String {
    if is_dir {
        return "dir".into();
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    crate::gfx::type_label(millscale_io::DT_REG, ext)
}

fn recent_virtual_row(recent: crate::recents::Recent) -> VirtualRow {
    let meta = std::fs::metadata(&recent.path).ok();
    let exists = meta.is_some();
    let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
    let size = meta
        .as_ref()
        .map(|m| if m.is_dir() { 0 } else { m.len() })
        .unwrap_or(0);
    let mtime = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let date = if exists {
        crate::gfx::fmt_time(mtime)
    } else {
        "missing".into()
    };
    VirtualRow {
        name: recent.label,
        detail: recent.path.display().to_string(),
        date,
        date_key: mtime,
        size,
        kind_label: path_type_label(&recent.path, is_dir),
        is_dir,
        item: VirtualItem::Recent {
            path: recent.path,
            exists,
        },
    }
}

fn computer_virtual_row(item: &SidebarItem) -> VirtualRow {
    let path = if item.path.as_os_str().is_empty() {
        item.device_mount.clone()
    } else {
        Some(item.path.clone())
    };
    let detail = path
        .as_ref()
        .map(|p| p.display().to_string())
        .or_else(|| item.device.clone())
        .unwrap_or_default();
    VirtualRow {
        name: item.label.clone(),
        detail,
        date: String::new(),
        date_key: 0,
        size: 0,
        kind_label: if item.device.is_some() {
            "device".into()
        } else {
            "mount".into()
        },
        is_dir: item.exists,
        item: VirtualItem::Computer {
            path,
            device: item.device.clone(),
            ejectable: item.device_eject,
        },
    }
}

fn network_virtual_row(item: &SidebarItem) -> VirtualRow {
    let path = if item.path.as_os_str().is_empty() {
        None
    } else {
        Some(item.path.clone())
    };
    VirtualRow {
        name: item.label.clone(),
        detail: path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        date: String::new(),
        date_key: 0,
        size: 0,
        kind_label: "network".into(),
        is_dir: item.exists,
        item: VirtualItem::Network { path },
    }
}

fn connect_server_row() -> VirtualRow {
    VirtualRow {
        name: "Connect to Server…".into(),
        detail: "Mount an SMB, SFTP, WebDAV or FTP location through GVFS".into(),
        date: String::new(),
        date_key: 0,
        size: 0,
        kind_label: "action".into(),
        is_dir: false,
        item: VirtualItem::ConnectServer,
    }
}

fn trash_virtual_row(entry: crate::ops::TrashEntry) -> VirtualRow {
    let kind_label = path_type_label(&entry.original, entry.is_dir);
    let date_key = crate::ops::trash_date_seconds(&entry.date);
    VirtualRow {
        name: entry.name.clone(),
        detail: entry.original.display().to_string(),
        date: entry.date.clone(),
        date_key,
        size: entry.size,
        kind_label,
        is_dir: entry.is_dir,
        item: VirtualItem::Trash(entry),
    }
}

/// Build one virtual-location listing on a worker. Recent, Computer, Network and
/// Trash reuse the bounded readers used by the sidebar and Trash engine; no
/// filesystem or device probe runs on the UI thread.
pub fn build_virtual_rows(
    kind: &ipc::VirtualLocation,
    network_paths: &[String],
) -> (Vec<VirtualRow>, Option<String>) {
    match kind {
        ipc::VirtualLocation::Recent => {
            let rows = crate::recents::load_tab()
                .into_iter()
                .map(recent_virtual_row)
                .collect();
            (rows, None)
        }
        ipc::VirtualLocation::Computer => {
            let (_, devices, _) = build_sidebar(network_paths.to_vec());
            (devices.iter().map(computer_virtual_row).collect(), None)
        }
        ipc::VirtualLocation::Network => {
            let (_, _, networks) = build_sidebar(network_paths.to_vec());
            let mut rows: Vec<VirtualRow> = networks.iter().map(network_virtual_row).collect();
            rows.push(connect_server_row());
            (rows, None)
        }
        ipc::VirtualLocation::Trash => {
            let (entries, error) = crate::ops::list_trash();
            (entries.into_iter().map(trash_virtual_row).collect(), error)
        }
        ipc::VirtualLocation::Remote(_) => (
            Vec::new(),
            Some("remote locations are resolved on a separate worker request".into()),
        ),
    }
}

/// Resolve or mount one validated remote URI on a worker (ADR-0032). GVFS and
/// the device stack own credentials; no password appears in argv or logs.
pub fn resolve_remote_launch(uri: &str) -> Result<PathBuf, String> {
    let scheme = uri.split("://").next().unwrap_or("");
    if scheme.eq_ignore_ascii_case("mtp") || scheme.eq_ignore_ascii_case("gphoto2") {
        let trim = |s: &str| s.trim_end_matches('/').to_string();
        let wanted = trim(uri);
        let devices = crate::devices::list();
        let Some(device) = devices.iter().find(|d| {
            let root = trim(&d.device);
            root == wanted
                || wanted.starts_with(&format!("{root}/"))
                || d.mount_point
                    .as_ref()
                    .is_some_and(|p| crate::x11::path_to_uri(p) == uri)
        }) else {
            return Err(
                "The device location is not currently listed by GVFS or udisks; connect the device and try again"
                    .into(),
            );
        };
        if let Some(path) = &device.mount_point
            && path.is_dir()
        {
            return Ok(path.clone());
        }
        let outcome = crate::devices::run(crate::devices::Op::Mount, &device.device, None)?;
        return outcome.mount_point.ok_or_else(|| {
            "The device mounted, but its local mount path could not be resolved".into()
        });
    }
    if let Some(path) = crate::gvfs::path_for_uri(uri)
        && path.is_dir()
    {
        return Ok(path);
    }
    let outcome = crate::gvfs::run(crate::gvfs::Op::Mount, uri)?;
    outcome.path.ok_or_else(|| {
        "The remote location mounted, but its local GVFS path could not be resolved".into()
    })
}

pub(crate) fn build_sidebar(
    network_paths: Vec<String>,
) -> (Vec<SidebarItem>, Vec<SidebarItem>, Vec<SidebarItem>) {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let mut devices = build_devices();
    for d in crate::devices::list() {
        if devices.iter().any(|e| {
            e.device.as_deref() == Some(d.device.as_str())
                || e.path == d.mount_point.clone().unwrap_or_default()
        }) {
            continue;
        }
        devices.push(SidebarItem {
            label: d.label,
            path: d.mount_point.clone().unwrap_or_default(),
            icon: Icon::Drive,
            header: false,
            exists: d.mount_point.is_some(),
            bookmark: None,
            action: None,
            network: None,
            reveal: false,
            device: Some(d.device),
            device_mount: d.mount_point,
            device_eject: d.ejectable,
        });
    }
    devices.truncate(20);
    (
        build_places(&home),
        devices,
        build_networks(&network_paths, build_network_mounts()),
    )
}

fn build_places(home: &Path) -> Vec<SidebarItem> {
    let mut out = Vec::new();
    let mut add = |label: &str, path: PathBuf, icon: Icon| {
        let exists = path.is_dir();
        out.push(SidebarItem {
            label: label.into(),
            path,
            icon,
            header: false,
            exists,
            bookmark: None,
            action: None,
            network: None,
            reveal: false,
            device: None,
            device_mount: None,
            device_eject: false,
        });
    };
    add("Home", home.to_path_buf(), Icon::Home);
    for (label, name, icon) in [
        ("Desktop", "Desktop", Icon::Grid),
        ("Documents", "Documents", Icon::Text),
        ("Downloads", "Downloads", Icon::FolderOpen),
        ("Music", "Music", Icon::Music),
        ("Pictures", "Pictures", Icon::Image),
        ("Videos", "Videos", Icon::Video),
    ] {
        add(label, home.join(name), icon);
    }
    let recent = crate::recents::load();
    if !recent.is_empty() {
        out.push(SidebarItem::header("RECENT", Icon::File));
        for r in recent {
            let is_dir = r.path.is_dir();
            out.push(SidebarItem {
                label: r.label,
                path: r.path.clone(),
                icon: if is_dir { Icon::Folder } else { Icon::File },
                header: false,
                exists: r.path.exists(),
                bookmark: None,
                action: None,
                network: None,
                reveal: !is_dir,
                device: None,
                device_mount: None,
                device_eject: false,
            });
        }
    }
    out
}

pub const NETWORK_PATHS_MAX: usize = 16;

fn build_networks(network_paths: &[String], mount_items: Vec<SidebarItem>) -> Vec<SidebarItem> {
    // Manual locations ship first and are the ones the user can remove;
    // discovered mounts and GVFS entries stay read-only.
    let mut out: Vec<SidebarItem> = Vec::new();
    for (i, raw) in network_paths.iter().enumerate() {
        let path = PathBuf::from(raw);
        if !path.is_absolute() {
            continue;
        }
        out.push(SidebarItem {
            label: path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string()),
            exists: path.is_dir(),
            path,
            icon: Icon::Drive,
            header: false,
            bookmark: None,
            action: None,
            network: Some(i),
            reveal: false,
            device: None,
            device_mount: None,
            device_eject: false,
        });
    }
    for item in mount_items {
        if out.len() >= 24 {
            break;
        }
        if out.iter().any(|e| e.path == item.path) {
            continue;
        }
        out.push(item);
    }
    out
}

fn build_network_mounts() -> Vec<SidebarItem> {
    let mut out = Vec::new();
    let Ok(table) = std::fs::read_to_string("/proc/self/mounts") else {
        return out;
    };
    let mut seen = std::collections::HashSet::new();
    for entry in crate::mounts::parse(&table) {
        if !matches!(
            entry.fstype.as_str(),
            "cifs" | "smb3" | "smb" | "nfs" | "nfs4" | "fuse.sshfs" | "fuse.rclone"
        ) {
            continue;
        }
        let path = entry.path;
        if !seen.insert(path.clone()) {
            continue;
        }
        let label = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        out.push(SidebarItem {
            label,
            exists: path.is_dir(),
            path,
            icon: Icon::Drive,
            header: false,
            bookmark: None,
            action: None,
            network: None,
            reveal: false,
            device: None,
            device_mount: None,
            device_eject: false,
        });
        if out.len() >= 8 {
            break;
        }
    }
    if let Some(uid) = crate::mounts::current_uid() {
        let gvfs = PathBuf::from("/run/user").join(uid).join("gvfs");
        if let Ok(rd) = std::fs::read_dir(&gvfs) {
            for entry in rd.flatten().take(8) {
                let path = entry.path();
                if path.is_dir() {
                    let label = path
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    out.push(SidebarItem {
                        label,
                        exists: true,
                        path,
                        icon: Icon::Drive,
                        header: false,
                        bookmark: None,
                        action: None,
                        network: None,
                        reveal: false,
                        device: None,
                        device_mount: None,
                        device_eject: false,
                    });
                }
            }
        }
    }
    out
}

fn build_devices() -> Vec<SidebarItem> {
    let mut out = Vec::new();
    let Ok(table) = std::fs::read_to_string("/proc/self/mounts") else {
        return out;
    };
    let mut seen = std::collections::HashSet::new();
    for entry in crate::mounts::parse(&table) {
        if !matches!(
            entry.fstype.as_str(),
            "ext4" | "xfs" | "btrfs" | "vfat" | "exfat" | "ntfs" | "ntfs3" | "f2fs" | "zfs"
        ) {
            continue;
        }
        let path = entry.path;
        if !seen.insert(path.clone()) {
            continue;
        }
        let dev = entry.device;
        let label = if path == Path::new("/") {
            "/ (root)".to_string()
        } else if dev.starts_with("/dev/") {
            let base = dev.rsplit('/').next().unwrap_or(&dev);
            format!(
                "{} ({})",
                path.file_name().unwrap_or_default().to_string_lossy(),
                base
            )
        } else {
            path.to_string_lossy().to_string()
        };
        out.push(SidebarItem {
            label,
            exists: path.is_dir(),
            path,
            icon: Icon::Drive,
            header: false,
            bookmark: None,
            action: None,
            network: None,
            reveal: false,
            device: None,
            device_mount: None,
            device_eject: false,
        });
        if out.len() >= 8 {
            break;
        }
    }
    out
}

// ---------------------------------------------------------------- settings model

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingKey {
    StartLocation,
    RestoreSession,
    ShowHidden,
    Sidebar,
    FkeyStrip,
    Density,
    TextScale,
    Theme,
    ThumbSize,
    ThumbPresetSmall,
    ThumbPresetMedium,
    ThumbPresetLarge,
    ThumbPresetExtraLarge,
    ThumbPresetXxl,
    UiScale,
    FoldersFirst,
    TrashVisible,
    NetworkVisible,
    DeleteKey,
    ConfirmOperations,
    ConfirmOperationClose,
    Notifications,
    DndMoveSource,
    WindowPlacement,
    Terminal,
    MouseBack,
    MouseForward,
    Layout,
    Images,
    Videos,
    FramePct,
    Prefetch,
    Workers,
    MetaWorkers,
    WorkerMemory,
    CacheMb,
    Diagnostics,
    KeyboardHelp,
    ResetLayout,
}

pub struct SettingRow {
    pub key: SettingKey,
    pub label: &'static str,
    pub desc: &'static str,
}

/// Boolean settings render as a switch instead of a value chip. Keep this in
/// sync with `setting_value`'s `on_off` arms.
pub fn setting_is_toggle(key: SettingKey) -> bool {
    matches!(
        key,
        SettingKey::RestoreSession
            | SettingKey::ShowHidden
            | SettingKey::FkeyStrip
            | SettingKey::Images
            | SettingKey::Videos
            | SettingKey::Diagnostics
            | SettingKey::FoldersFirst
            | SettingKey::ConfirmOperations
            | SettingKey::ConfirmOperationClose
            | SettingKey::Notifications
    )
}

pub const KEYBOARD_CAT: usize = 5;

pub fn settings_category_desc(cat: usize) -> &'static str {
    match cat {
        0 => "Startup, navigation and shell elements. Changes take effect immediately.",
        1 => "Typography, density and the default thumbnail preset.",
        2 => "Editable logical dimensions for the five thumbnail presets.",
        3 => "Pane layout defaults, folders-first and divider management.",
        4 => "Window placement, terminal and mouse-button navigation.",
        5 => "Choose a keyboard profile, search every command and assign or remove shortcuts.",
        6 => {
            "Native image and video thumbnails. No external thumbnailer or FFmpeg runtime is used."
        }
        _ => "Scheduler, decoder containment and cache limits. Some fields apply after restart.",
    }
}

pub fn settings_categories() -> &'static [&'static str] {
    &[
        "General",
        "Appearance",
        "Thumbnails",
        "Panes",
        "Desktop",
        "Keyboard Shortcuts",
        "Media",
        "Performance",
    ]
}

pub fn settings_rows(cat: usize) -> &'static [SettingRow] {
    const GENERAL: &[SettingRow] = &[
        SettingRow {
            key: SettingKey::StartLocation,
            label: "Start location",
            desc: "Where new windows open",
        },
        SettingRow {
            key: SettingKey::RestoreSession,
            label: "Restore session",
            desc: "Reopen tabs, panes and layout on launch",
        },
        SettingRow {
            key: SettingKey::ShowHidden,
            label: "Show hidden files",
            desc: "Include dotfiles in listings",
        },
        SettingRow {
            key: SettingKey::Sidebar,
            label: "Sidebar",
            desc: "Expanded, icon rail or hidden",
        },
        SettingRow {
            key: SettingKey::FkeyStrip,
            label: "F-key strip",
            desc: "Show the clickable function-key strip",
        },
        SettingRow {
            key: SettingKey::TrashVisible,
            label: "Trash in sidebar",
            desc: "Show the Trash location",
        },
        SettingRow {
            key: SettingKey::NetworkVisible,
            label: "Network in sidebar",
            desc: "Show mounted network locations",
        },
        SettingRow {
            key: SettingKey::DeleteKey,
            label: "Delete key",
            desc: "Move to Trash or delete permanently; Shift+Delete is always permanent",
        },
        SettingRow {
            key: SettingKey::ConfirmOperations,
            label: "Confirm operations",
            desc: "Show the extra confirmation dialog before a file change starts",
        },
        SettingRow {
            key: SettingKey::ConfirmOperationClose,
            label: "Confirm closing reports",
            desc: "Keep successful copy and move reports open until Close or Esc",
        },
        SettingRow {
            key: SettingKey::Notifications,
            label: "Desktop notifications",
            desc: "Notify when a long or failed file operation finishes",
        },
    ];
    const APPEARANCE: &[SettingRow] = &[
        SettingRow {
            key: SettingKey::Density,
            label: "Density",
            desc: "Row height in detailed listings",
        },
        SettingRow {
            key: SettingKey::TextScale,
            label: "Text size",
            desc: "UI text scale",
        },
        SettingRow {
            key: SettingKey::Theme,
            label: "Theme",
            desc: "Semantic palette; applies immediately and persists",
        },
        SettingRow {
            key: SettingKey::ThumbSize,
            label: "Default thumbnail preset",
            desc: "Preset used for new tabs; the active tab updates immediately",
        },
        SettingRow {
            key: SettingKey::UiScale,
            label: "Display scale",
            desc: "Physical pixels per logical pixel for thumbnail requests",
        },
    ];
    const THUMBNAILS: &[SettingRow] = &[
        SettingRow {
            key: SettingKey::ThumbPresetSmall,
            label: "Small preset",
            desc: "Logical image box, for example 112×84",
        },
        SettingRow {
            key: SettingKey::ThumbPresetMedium,
            label: "Medium preset",
            desc: "Logical image box, for example 150×112",
        },
        SettingRow {
            key: SettingKey::ThumbPresetLarge,
            label: "Large preset",
            desc: "Logical image box",
        },
        SettingRow {
            key: SettingKey::ThumbPresetExtraLarge,
            label: "Extra-large preset",
            desc: "Logical image box",
        },
        SettingRow {
            key: SettingKey::ThumbPresetXxl,
            label: "XXL preset",
            desc: "Logical image box for 4K and ultrawide displays",
        },
    ];
    const DESKTOP: &[SettingRow] = &[
        SettingRow {
            key: SettingKey::WindowPlacement,
            label: "Window placement",
            desc: "Restore, primary display or window-manager placement",
        },
        SettingRow {
            key: SettingKey::DndMoveSource,
            label: "Drag-out move",
            desc: "What happens to your originals when another app accepts a drag as a move",
        },
        SettingRow {
            key: SettingKey::Terminal,
            label: "Terminal",
            desc: "Detected automatically; click to set an absolute executable",
        },
        SettingRow {
            key: SettingKey::MouseBack,
            label: "Mouse back button",
            desc: "Click, then press a side button; Esc cancels",
        },
        SettingRow {
            key: SettingKey::MouseForward,
            label: "Mouse forward button",
            desc: "Click, then press a side button; Esc cancels",
        },
    ];
    const PANES: &[SettingRow] = &[
        SettingRow {
            key: SettingKey::Layout,
            label: "Default layout",
            desc: "Layout used for new sessions",
        },
        SettingRow {
            key: SettingKey::FoldersFirst,
            label: "Folders first",
            desc: "Default for new tabs; toggle per tab from the sort control",
        },
        SettingRow {
            key: SettingKey::ResetLayout,
            label: "Reset divider positions",
            desc: "Restore equal splits",
        },
    ];
    const KEYBOARD: &[SettingRow] = &[SettingRow {
        key: SettingKey::KeyboardHelp,
        label: "Keyboard shortcuts",
        desc: "Profiles, search and shortcut editing",
    }];
    const MEDIA: &[SettingRow] = &[
        SettingRow {
            key: SettingKey::Images,
            label: "Image thumbnails",
            desc: "Decode still images in galleries and Quick Look",
        },
        SettingRow {
            key: SettingKey::Videos,
            label: "Video thumbnails",
            desc: "Decode one representative frame per video",
        },
        SettingRow {
            key: SettingKey::FramePct,
            label: "Representative frame",
            desc: "Position sampled from the video timeline",
        },
        SettingRow {
            key: SettingKey::Prefetch,
            label: "Prefetch rows",
            desc: "Rows decoded outside the viewport",
        },
    ];
    const PERFORMANCE: &[SettingRow] = &[
        SettingRow {
            key: SettingKey::Workers,
            label: "Decoder workers",
            desc: "Isolated processes; applies after restart",
        },
        SettingRow {
            key: SettingKey::MetaWorkers,
            label: "Metadata workers",
            desc: "Applies after restart",
        },
        SettingRow {
            key: SettingKey::WorkerMemory,
            label: "Worker memory ceiling",
            desc: "Hard aggregate RLIMIT_AS across decoders; restart required",
        },
        SettingRow {
            key: SettingKey::CacheMb,
            label: "Thumbnail cache",
            desc: "Disk budget in MiB; applies after restart",
        },
        SettingRow {
            key: SettingKey::Diagnostics,
            label: "Diagnostics panel",
            desc: "Show measured engine activity",
        },
    ];
    match cat {
        0 => GENERAL,
        1 => APPEARANCE,
        2 => THUMBNAILS,
        3 => PANES,
        4 => DESKTOP,
        5 => KEYBOARD,
        6 => MEDIA,
        _ => PERFORMANCE,
    }
}

impl App {
    pub fn setting_value(&self, key: SettingKey) -> String {
        match key {
            SettingKey::StartLocation => self.cfg.start_location.label().into(),
            SettingKey::RestoreSession => on_off(self.cfg.restore_session),
            SettingKey::ShowHidden => on_off(self.cfg.show_hidden),
            SettingKey::Sidebar => self.cfg.sidebar.label().into(),
            SettingKey::FkeyStrip => on_off(self.cfg.fkey_strip),
            SettingKey::Density => self.cfg.density.label().into(),
            SettingKey::TextScale => self.cfg.text_scale.label().into(),
            SettingKey::Theme => crate::theme::active().label().into(),
            SettingKey::ThumbSize => self.cfg.thumb_size.label().into(),
            SettingKey::ThumbPresetSmall => {
                preset_text(self.cfg.preset_box(crate::theme::ThumbSize::Small))
            }
            SettingKey::ThumbPresetMedium => {
                preset_text(self.cfg.preset_box(crate::theme::ThumbSize::Medium))
            }
            SettingKey::ThumbPresetLarge => {
                preset_text(self.cfg.preset_box(crate::theme::ThumbSize::Large))
            }
            SettingKey::ThumbPresetExtraLarge => {
                preset_text(self.cfg.preset_box(crate::theme::ThumbSize::ExtraLarge))
            }
            SettingKey::ThumbPresetXxl => {
                preset_text(self.cfg.preset_box(crate::theme::ThumbSize::Xxl))
            }
            SettingKey::UiScale => self
                .cfg
                .ui_scale
                .map(|v| format!("{v:.2}×"))
                .unwrap_or_else(|| format!("Auto ({:.2}×)", self.ui_scale)),
            SettingKey::FoldersFirst => on_off(self.cfg.folders_first),
            SettingKey::TrashVisible => on_off(self.cfg.trash_visible),
            SettingKey::NetworkVisible => on_off(self.cfg.network_visible),
            SettingKey::DeleteKey => {
                if self.cfg.delete_key_permanent {
                    "Permanent".into()
                } else {
                    "Trash".into()
                }
            }
            SettingKey::ConfirmOperations => on_off(self.cfg.confirm_operations),
            SettingKey::ConfirmOperationClose => on_off(self.cfg.confirm_operation_close),
            SettingKey::Notifications => on_off(self.cfg.notifications),
            SettingKey::DndMoveSource => self.cfg.dnd_move_source.label().into(),
            SettingKey::WindowPlacement => self.cfg.window_placement.label().into(),
            SettingKey::Terminal => self
                .cfg
                .terminal
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "Auto".into()),
            SettingKey::MouseBack => format!("Button {}", self.cfg.mouse_back_button),
            SettingKey::MouseForward => format!("Button {}", self.cfg.mouse_forward_button),
            SettingKey::Layout => self.cfg.layout.short().into(),
            SettingKey::Images => on_off(self.cfg.images),
            SettingKey::Videos => on_off(self.cfg.videos),
            SettingKey::FramePct => format!("{}%", self.cfg.frame_pct),
            SettingKey::Prefetch => format!("{} rows", self.cfg.prefetch_rows),
            SettingKey::Workers => self.cfg.workers.to_string(),
            SettingKey::MetaWorkers => self.cfg.meta_workers.to_string(),
            SettingKey::WorkerMemory => format!("{} MiB", self.cfg.worker_mem_mb),
            SettingKey::CacheMb => format!("{} MiB", self.cfg.cache_mb),
            SettingKey::Diagnostics => on_off(self.show_metrics),
            SettingKey::KeyboardHelp => "Reference".into(),
            SettingKey::ResetLayout => "Reset".into(),
        }
    }

    pub fn settings_adjust(&mut self, cat: usize, row: usize, back: bool) {
        let rows = settings_rows(cat);
        let Some(r) = rows.get(row) else { return };
        let step = if back { -1 } else { 1 };
        match r.key {
            SettingKey::StartLocation => {
                self.cfg.start_location = match self.cfg.start_location {
                    StartLocation::Home => StartLocation::LastSession,
                    StartLocation::LastSession => StartLocation::CurrentDir,
                    StartLocation::CurrentDir => StartLocation::Home,
                };
            }
            SettingKey::RestoreSession => self.cfg.restore_session = !self.cfg.restore_session,
            SettingKey::ShowHidden => self.toggle_hidden(),
            SettingKey::Sidebar => {
                self.cfg.sidebar = match self.cfg.sidebar {
                    SidebarMode::Expanded => SidebarMode::Rail,
                    SidebarMode::Rail => SidebarMode::Hidden,
                    SidebarMode::Hidden => SidebarMode::Expanded,
                };
            }
            SettingKey::FkeyStrip => self.cfg.fkey_strip = !self.cfg.fkey_strip,
            SettingKey::Density => {
                self.cfg.density = self.cfg.density.next();
            }
            SettingKey::TextScale => {
                self.cfg.text_scale = self.cfg.text_scale.next();
            }
            SettingKey::Theme => {
                let all = crate::theme::ThemeId::ALL;
                let pos = all.iter().position(|t| *t == self.cfg.theme).unwrap_or(0);
                let next = if back {
                    (pos + all.len() - 1) % all.len()
                } else {
                    (pos + 1) % all.len()
                };
                self.cfg.theme = all[next];
                crate::theme::set_theme(self.cfg.theme);
                self.brand = BrandMark::load((28.0 * self.ui_scale).round() as u32);
                self.invalidate_all();
            }
            SettingKey::ThumbSize => {
                let preset = self.cfg.thumb_size.next();
                self.cfg.thumb_size = preset;
                let (w, h) = self.cfg.preset_box(preset);
                if let Some(t) = self.active_tab_mut() {
                    t.set_thumb_box(w, h, preset);
                }
            }
            SettingKey::ThumbPresetSmall
            | SettingKey::ThumbPresetMedium
            | SettingKey::ThumbPresetLarge
            | SettingKey::ThumbPresetExtraLarge
            | SettingKey::ThumbPresetXxl => {
                let preset = match r.key {
                    SettingKey::ThumbPresetSmall => crate::theme::ThumbSize::Small,
                    SettingKey::ThumbPresetMedium => crate::theme::ThumbSize::Medium,
                    SettingKey::ThumbPresetLarge => crate::theme::ThumbSize::Large,
                    SettingKey::ThumbPresetExtraLarge => crate::theme::ThumbSize::ExtraLarge,
                    _ => crate::theme::ThumbSize::Xxl,
                };
                self.start_edit_with_text(
                    EditTarget::ThumbPreset(preset),
                    preset_text(self.cfg.preset_box(preset)),
                );
                return;
            }
            SettingKey::UiScale => {
                self.cfg.ui_scale = match self.cfg.ui_scale {
                    None => Some(1.0),
                    Some(v) if v < 1.15 => Some(1.25),
                    Some(v) if v < 1.4 => Some(1.5),
                    Some(v) if v < 1.9 => Some(2.0),
                    Some(_) => None,
                };
                self.ui_scale = self
                    .cfg
                    .ui_scale
                    .or_else(|| self.x.recommended_scale())
                    .map(|s| s.clamp(1.0, 2.5))
                    .unwrap_or(1.0);
                self.x.set_scale(self.ui_scale);
                if self.x.is_wayland() {
                    if let Some((w, h)) = self.x.app_logical_size() {
                        self.x.w = w.max(1);
                        self.x.h = h.max(1);
                    }
                } else if let Some((_, _, pw, ph)) = self.x.window_geometry() {
                    self.x.w = ((pw as f32) / self.ui_scale).round().max(1.0) as u16;
                    self.x.h = ((ph as f32) / self.ui_scale).round().max(1.0) as u16;
                }
                self.brand = BrandMark::load((28.0 * self.ui_scale).round() as u32);
                self.content.bump_generation();
                for pane in &mut self.panes {
                    for tab in &mut pane.tabs {
                        tab.last_thumb_w = 0;
                        tab.media.clear();
                        tab.thumbs.iter_mut().for_each(|s| *s = ThumbState::None);
                    }
                }
                self.content.bump_generation();
            }
            SettingKey::TrashVisible => {
                self.cfg.trash_visible = !self.cfg.trash_visible;
            }
            SettingKey::NetworkVisible => {
                self.cfg.network_visible = !self.cfg.network_visible;
            }
            SettingKey::DeleteKey => {
                self.cfg.delete_key_permanent = !self.cfg.delete_key_permanent;
            }
            SettingKey::ConfirmOperations => {
                self.cfg.confirm_operations = !self.cfg.confirm_operations;
            }
            SettingKey::ConfirmOperationClose => {
                self.cfg.confirm_operation_close = !self.cfg.confirm_operation_close;
            }
            SettingKey::Notifications => {
                self.cfg.notifications = !self.cfg.notifications;
            }
            SettingKey::DndMoveSource => {
                self.cfg.dnd_move_source = self.cfg.dnd_move_source.next();
            }
            SettingKey::FoldersFirst => {
                let on = !self.cfg.folders_first;
                self.cfg.folders_first = on;
                if let Some(t) = self.active_tab_mut() {
                    t.folders_first = on;
                    t.resort();
                }
            }
            SettingKey::WindowPlacement => {
                self.cfg.window_placement = self.cfg.window_placement.next();
            }
            SettingKey::Terminal => {
                let current = self
                    .cfg
                    .terminal
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                self.start_edit_with_text(EditTarget::TerminalPath, current);
                return;
            }
            SettingKey::MouseBack | SettingKey::MouseForward => {
                let action = if r.key == SettingKey::MouseBack {
                    MouseNav::Back
                } else {
                    MouseNav::Forward
                };
                self.settings_ui.mouse_capture = Some(action);
                self.set_msg(
                    "Press a mouse button to assign it; Esc cancels. Left/right click stay reserved",
                    false,
                );
                self.invalidate_all();
                return;
            }
            SettingKey::Layout => {
                let all = LayoutPreset::ALL;
                let i = all.iter().position(|&p| p == self.cfg.layout).unwrap_or(1);
                let next = ((i as i32 + step).rem_euclid(all.len() as i32)) as usize;
                self.cfg.layout = all[next];
            }
            SettingKey::Images => self.cfg.images = !self.cfg.images,
            SettingKey::Videos => self.cfg.videos = !self.cfg.videos,
            SettingKey::FramePct => {
                let old = self.cfg.frame_pct;
                self.cfg.frame_pct = (self.cfg.frame_pct as i32 + step * 5).clamp(5, 90) as u8;
                if self.cfg.frame_pct != old {
                    self.invalidate_video_thumbs();
                }
            }
            SettingKey::Prefetch => {
                self.cfg.prefetch_rows = (self.cfg.prefetch_rows as i32 + step).clamp(0, 12) as u8;
            }
            SettingKey::Workers => {
                self.cfg.workers = (self.cfg.workers as i32 + step).clamp(1, 8) as u8
            }
            SettingKey::MetaWorkers => {
                self.cfg.meta_workers = (self.cfg.meta_workers as i32 + step).clamp(1, 16) as u8
            }
            SettingKey::WorkerMemory => {
                self.cfg.worker_mem_mb =
                    (self.cfg.worker_mem_mb as i64 + step as i64 * 128).clamp(128, 8192) as u32;
            }
            SettingKey::CacheMb => {
                self.cfg.cache_mb =
                    (self.cfg.cache_mb as i64 + step as i64 * 32).clamp(16, 4096) as u32;
            }
            SettingKey::Diagnostics => {
                self.show_metrics = !self.show_metrics;
                self.overlay = if self.show_metrics {
                    Overlay::Diagnostics
                } else {
                    Overlay::Settings
                };
            }
            SettingKey::KeyboardHelp => {
                self.open_help();
                return;
            }
            SettingKey::ResetLayout => {
                let ids: Vec<PaneId> = self
                    .panes
                    .iter()
                    .take(self.preset.panes())
                    .map(|p| p.id)
                    .collect();
                self.layout = LayoutNode::from_preset(self.preset, &ids);
            }
        }
        self.apply_live_settings();
        self.save_config();
        self.invalidate_all();
    }

    /// Drop video stills so the next scheduling tick samples the new frame
    /// position. In-flight results are discarded by the content generation bump
    /// in `apply_live_settings`.
    fn invalidate_video_thumbs(&mut self) {
        for p in &mut self.panes {
            for t in &mut p.tabs {
                let videos: Vec<u32> = t
                    .media
                    .iter()
                    .filter(|(_, m)| m.kind == 1)
                    .map(|(e, _)| *e)
                    .collect();
                for e in videos {
                    if let Some(m) = t.media.get_mut(&e) {
                        m.thumb = None;
                        m.retry_at = None;
                        m.attempts = 0;
                    }
                    if let Some(st) = t.thumbs.get_mut(e as usize) {
                        *st = ThumbState::None;
                    }
                }
                if t.preview_entry.is_some_and(|e| t.kind(e) == 1) {
                    t.preview_img = None;
                    t.preview_entry = None;
                    t.last_preview = 0;
                }
            }
        }
    }

    fn apply_live_settings(&mut self) {
        self.metrics = Metrics::new(self.cfg.density, self.cfg.text_scale);
        for p in &mut self.panes {
            for t in &mut p.tabs {
                // Thumbnail size is per-tab state. A settings change that is
                // meant for the active tab is applied there explicitly; this
                // pass must never overwrite another pane's chosen size.
                // Turning a media class off hides its already-decoded images,
                // not just future requests.
                let disabled: Vec<u32> = t
                    .media
                    .iter()
                    .filter(|(_, m)| {
                        (m.kind == 0 && !self.cfg.images) || (m.kind == 1 && !self.cfg.videos)
                    })
                    .map(|(e, _)| *e)
                    .collect();
                for e in disabled {
                    if let Some(m) = t.media.get_mut(&e) {
                        m.thumb = None;
                    }
                    if let Some(st) = t.thumbs.get_mut(e as usize) {
                        *st = ThumbState::None;
                    }
                }
                if let Some(pe) = t.preview_entry {
                    let kind = t.kind(pe);
                    if (kind == 0 && !self.cfg.images) || (kind == 1 && !self.cfg.videos) {
                        t.preview_img = None;
                        t.preview_entry = None;
                    }
                }
                t.show_hidden = self.cfg.show_hidden;
                t.rebuild_view();
            }
        }
        self.content.bump_generation();
    }

    fn capture_mouse_button(&mut self, action: MouseNav, button: u8) {
        if button == 1 || button == 3 {
            self.settings_ui.mouse_capture = None;
            self.set_msg(
                "Left and right clicks are reserved; choose a side or wheel button",
                true,
            );
            self.invalidate_all();
            return;
        }
        match action {
            MouseNav::Back => {
                let old = self.cfg.mouse_back_button;
                self.cfg.mouse_back_button = button;
                if self.cfg.mouse_forward_button == button {
                    self.cfg.mouse_forward_button = old;
                }
            }
            MouseNav::Forward => {
                let old = self.cfg.mouse_forward_button;
                self.cfg.mouse_forward_button = button;
                if self.cfg.mouse_back_button == button {
                    self.cfg.mouse_back_button = old;
                }
            }
        }
        self.settings_ui.mouse_capture = None;
        self.save_config();
        self.set_msg(
            &format!(
                "Mouse buttons: back {}, forward {}",
                self.cfg.mouse_back_button, self.cfg.mouse_forward_button
            ),
            false,
        );
        self.invalidate_all();
    }

    pub fn settings_click(&mut self, x: i32, y: i32) {
        // Keyboard search is drawn inline by Settings itself. A click inside
        // it keeps editing; any other click commits the query and continues,
        // so categories, profile buttons, actions and Close act on the very
        // first click instead of being swallowed to blur the field.
        let pending_search = self
            .edit
            .as_ref()
            .filter(|e| e.target == EditTarget::KeyboardSearch)
            .map(|e| e.text.clone());
        if let Some(text) = pending_search {
            let r = self.settings_rect();
            let (_, _, body) = self.settings_geometry(r);
            if self.keyboard_search_rect(body).contains(x, y) {
                if let Some(e) = &mut self.edit {
                    e.select_all = false;
                }
                return;
            }
            self.settings_ui.kb_search = text;
            self.edit = None;
        }
        if self.point_in_close(x, y) {
            self.overlay = Overlay::None;
            self.invalidate_all();
            return;
        }
        let r = self.settings_rect();
        let close = self.settings_close_rect(r);
        if close.contains(x, y) {
            self.overlay = Overlay::None;
            self.invalidate_all();
            return;
        }
        let (cats, rows, _) = self.settings_geometry(r);
        for (i, rr) in cats.iter().enumerate() {
            if rr.contains(x, y) {
                self.settings_ui.cat = i;
                self.settings_ui.focus = 0;
                self.settings_ui.scroll = 0;
                self.invalidate_all();
                return;
            }
        }
        if self.settings_ui.cat == KEYBOARD_CAT {
            let (_, _, body) = self.settings_geometry(r);
            self.settings_keyboard_click(x, y, body);
            return;
        }
        for (i, rr) in rows.iter().enumerate() {
            if rr.contains(x, y) {
                self.settings_ui.focus = i;
                let back = x < rr.x + rr.w / 2;
                self.settings_adjust(self.settings_ui.cat, i, back);
                return;
            }
        }
    }

    fn settings_keyboard_click(&mut self, x: i32, y: i32, body: Rect) {
        if let Some(_capture) = self.settings_ui.capture {
            let r = self.keyboard_capture_rect(body);
            let escape = self.keyboard_capture_escape_rect(r);
            if escape.contains(x, y) {
                self.keyboard_assign_escape();
            } else if !r.contains(x, y) {
                self.settings_ui.capture = None;
                self.invalidate_all();
            }
            return;
        }
        if self.settings_ui.conflict.is_some() {
            let r = self.keyboard_conflict_rect(body);
            let bw = (r.w - 56) / 3;
            let by = r.bottom() - 48;
            if Rect::new(r.x + 16, by, bw, 30).contains(x, y) {
                self.keyboard_replace_conflict();
            } else if Rect::new(r.x + 24 + bw, by, bw, 30).contains(x, y) {
                if let Some(c) = self.settings_ui.conflict {
                    self.settings_ui.conflict = None;
                    self.keyboard_capture_start(KeyboardCapture::Add(c.cmd));
                }
            } else if Rect::new(r.x + 32 + bw * 2, by, bw, 30).contains(x, y) {
                self.settings_ui.conflict = None;
                self.invalidate_all();
            }
            return;
        }
        for (p, r) in self.keyboard_profile_rects(body) {
            if r.contains(x, y) {
                self.keymap.set_profile(p);
                self.save_keymap();
                self.set_msg(&format!("Keyboard profile: {}", p.label()), false);
                return;
            }
        }
        if self.keyboard_search_rect(body).contains(x, y) {
            self.start_edit(EditTarget::KeyboardSearch);
            return;
        }
        for (f, r) in self.keyboard_filter_rects(body) {
            if r.contains(x, y) {
                self.settings_ui.kb_show = f;
                self.settings_ui.kb_sel = 0;
                self.settings_ui.kb_scroll = 0;
                self.invalidate_all();
                return;
            }
        }
        if self.keyboard_category_rect(body).contains(x, y) {
            self.settings_ui.kb_category = match self.settings_ui.kb_category {
                None => Some(commands::Category::ORDER[0]),
                Some(cat) => {
                    let i = commands::Category::ORDER
                        .iter()
                        .position(|&c| c == cat)
                        .unwrap_or(0);
                    commands::Category::ORDER.get(i + 1).copied()
                }
            };
            self.settings_ui.kb_sel = 0;
            self.settings_ui.kb_scroll = 0;
            self.invalidate_all();
            return;
        }
        let (start, rows) = self.keyboard_list_geometry(body);
        for (i, r) in rows.iter().enumerate() {
            if r.contains(x, y) {
                self.settings_ui.kb_sel = start + i;
                self.settings_ui.kb_shortcut = 0;
                if let Some(cmd) = self.keyboard_current_cmd() {
                    self.keyboard_capture_start(KeyboardCapture::Replace(cmd, 0));
                }
                return;
            }
        }
        let actions = self.keyboard_action_rects(body);
        for (i, r) in actions.iter().enumerate() {
            if r.contains(x, y) {
                match i {
                    0 => self.keyboard_reset_command(),
                    1 => self.keyboard_reset_all(),
                    2 => self.keyboard_export(),
                    _ => self.keyboard_import(),
                }
                return;
            }
        }
    }

    fn settings_scroll_into_view(&mut self) {
        let r = self.settings_rect();
        let (_, _, body) = self.settings_geometry(r);
        let step = 68;
        let top = 76 + self.settings_ui.focus as i32 * step;
        let view_h = body.h - 76 - 8;
        let mut scroll = self.settings_ui.scroll.max(0);
        if top < scroll {
            scroll = top;
        } else if top + 60 > scroll + view_h {
            scroll = top + 60 - view_h;
        }
        let n = settings_rows(self.settings_ui.cat).len().max(1) as i32;
        let max = (76 + n * step - body.h + 16).max(0);
        self.settings_ui.scroll = scroll.clamp(0, max);
    }

    pub fn settings_geometry(&self, r: Rect) -> (Vec<Rect>, Vec<Rect>, Rect) {
        let nav = Rect::new(r.x + 1, r.y + 56, 224, r.h - 57);
        let body = Rect::new(
            nav.right() + 20,
            r.y + 56,
            r.right() - nav.right() - 36,
            r.h - 57 - 56,
        );
        let cats = settings_categories()
            .iter()
            .enumerate()
            .map(|(i, _)| Rect::new(nav.x + 10, nav.y + 14 + i as i32 * 42, nav.w - 20, 36))
            .collect();
        let items = settings_rows(self.settings_ui.cat);
        // Keep every row above the reserved footer. Eleven General rows do not
        // fit at the nominal 68 px pitch on an 800x600 window; shrink the pitch
        // instead of painting past the dialog edge.
        let step = if items.is_empty() {
            68
        } else {
            ((body.h - 92) / items.len() as i32).clamp(48, 68)
        };
        let n = items.len().max(1) as i32;
        let max_scroll = (76 + n * step - body.h + 16).max(0);
        let scroll = self.settings_ui.scroll.clamp(0, max_scroll);
        let rows = items
            .iter()
            .enumerate()
            .map(|(i, _)| {
                Rect::new(
                    body.x,
                    body.y + 76 + i as i32 * step - scroll,
                    body.w,
                    step - 8,
                )
            })
            .collect();
        (cats, rows, body)
    }
}

fn on_off(v: bool) -> String {
    if v { "On".into() } else { "Off".into() }
}
