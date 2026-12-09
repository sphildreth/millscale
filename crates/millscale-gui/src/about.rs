//! Identity, diagnostic text, layout and interaction state for **About Millscale**.
//!
//! All identity strings come from authoritative project material: the package
//! version is the root Cargo package version, the tagline and repository URL are
//! the ones in `README.md`, the copyright line is the one in `LICENSE`, and the
//! crate graph is generated from `Cargo.lock` by `scripts/generate-about-deps.sh`.
//! Nothing here enumerates dependencies, reads a manifest, touches the
//! filesystem or performs a network request.

use std::time::Instant;

use crate::geom::Rect;

#[path = "about/deps_generated.rs"]
pub mod deps_generated;

pub use deps_generated::CrateEntry;

/// The approved product name. It is never combined with an edition or mode.
pub const APP_NAME: &str = "Millscale";
/// The approved tagline in the root README.
pub const TAGLINE: &str = "Engineered for speed. Designed to just work.";
/// Canonical project repository (also the README clone URL and RPM URL).
pub const REPOSITORY: &str = "https://github.com/sphildreth/millscale";
/// The license established by the root package and `LICENSE`.
pub const LICENSE: &str = "MIT";
/// The copyright line established by `LICENSE`.
pub const COPYRIGHT: &str = "Copyright (c) 2026 Millscale contributors";
/// The root Cargo package version; never duplicated in GUI source.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Full target triple of this build, exported by `build.rs`.
pub const BUILD_TARGET: &str = env!("MILLSCALE_BUILD_TARGET");
/// Commit revision supplied by the build script when available.
pub const BUILD_REVISION: &str = match option_env!("MILLSCALE_BUILD_REVISION") {
    Some(v) => v,
    None => "unknown",
};

pub const ABOUT_W: i32 = 560;
pub const ABOUT_H: i32 = 640;
pub const HEADER_H: i32 = 48;
pub const FOOTER_H: i32 = 56;
pub const PAD: i32 = 20;
pub const BUTTON_H: i32 = 30;

/// Layout tier derived from available dialog height. Identity stays visible;
/// only padding and the logo shrink on short windows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tier {
    Full,
    Compact,
    Small,
    Tiny,
    /// Very short windows (for example 900 x 600 at 2x scaling). Everything is
    /// compressed so at least one scrollable crate row remains.
    Ultra,
}

impl Tier {
    pub fn for_height(h: i32) -> Self {
        if h >= 560 {
            Tier::Full
        } else if h >= 460 {
            Tier::Compact
        } else if h >= 380 {
            Tier::Small
        } else if h >= 376 {
            Tier::Tiny
        } else {
            Tier::Ultra
        }
    }
    pub fn logo(self) -> i32 {
        match self {
            Tier::Full => 84,
            Tier::Compact => 56,
            Tier::Small => 36,
            Tier::Tiny => 32,
            Tier::Ultra => 24,
        }
    }
    pub fn row_h(self) -> i32 {
        match self {
            Tier::Full | Tier::Compact => 26,
            Tier::Small | Tier::Tiny => 24,
            Tier::Ultra => 18,
        }
    }
    pub fn button_h(self) -> i32 {
        match self {
            Tier::Full | Tier::Compact => BUTTON_H,
            Tier::Small | Tier::Tiny => 28,
            Tier::Ultra => 20,
        }
    }
    pub fn footer_h(self) -> i32 {
        match self {
            Tier::Ultra => 40,
            _ => FOOTER_H,
        }
    }
    pub fn toggle_h(self) -> i32 {
        match self {
            Tier::Ultra => 20,
            _ => 28,
        }
    }
    pub fn show_copyright(self) -> bool {
        matches!(self, Tier::Full | Tier::Compact)
    }
    pub fn show_description(self) -> bool {
        matches!(self, Tier::Full)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AboutLayout {
    pub rect: Rect,
    pub tier: Tier,
    pub plate: Rect,
    pub logo: Rect,
    pub name: i32,
    pub tagline: i32,
    pub version: i32,
    pub copyright: Option<i32>,
    pub buttons: [Rect; 3],
    pub separator: i32,
    pub section_title: i32,
    pub section_desc: Option<i32>,
    pub section_count: i32,
    pub table_header: Rect,
    pub list: Rect,
    pub row_h: i32,
    pub toggle: Rect,
    pub footer: Rect,
    pub close: Rect,
    pub hint: i32,
}

impl AboutLayout {
    pub fn new(rect: Rect) -> Self {
        let tier = Tier::for_height(rect.h);
        let logo_size = tier.logo();
        let pad_top = match tier {
            Tier::Full => 18,
            Tier::Compact => 12,
            Tier::Small | Tier::Tiny => 4,
            Tier::Ultra => 0,
        };
        let gap_logo = match tier {
            Tier::Full => 10,
            Tier::Compact => 8,
            Tier::Small | Tier::Tiny => 3,
            Tier::Ultra => 1,
        };
        let top = rect.y + HEADER_H + pad_top;
        let plate_size = logo_size + 12;
        let plate = Rect::new(
            rect.x + (rect.w - plate_size) / 2,
            top,
            plate_size,
            plate_size,
        );
        let logo = Rect::new(plate.x + 6, plate.y + 6, logo_size, logo_size);

        let mut y = plate.bottom() + gap_logo;
        let (name_off, name_step, tagline_off, tagline_step, version_off, version_step) =
            if tier == Tier::Ultra {
                (13, 16, 10, 14, 9, 13)
            } else {
                (19, 22, 12, 18, 10, 15)
            };
        let name = y + name_off;
        y += name_step;
        let tagline = y + tagline_off;
        y += tagline_step;
        let version = y + version_off;
        y += version_step;
        let copyright = if tier.show_copyright() {
            let base = y + 9;
            y += 15;
            Some(base)
        } else {
            None
        };

        let button_h = tier.button_h();
        let button_w = ((rect.w - 2 * PAD - 16) / 3).clamp(84, 132);
        let total = button_w * 3 + 16;
        let bx = rect.x + (rect.w - total) / 2;
        let by = y + if tier == Tier::Ultra { 3 } else { 4 };
        let buttons = [
            Rect::new(bx, by, button_w, button_h),
            Rect::new(bx + button_w + 8, by, button_w, button_h),
            Rect::new(bx + 2 * (button_w + 8), by, button_w, button_h),
        ];
        y = by
            + button_h
            + match tier {
                Tier::Full => 12,
                Tier::Compact => 10,
                Tier::Small | Tier::Tiny => 4,
                Tier::Ultra => 1,
            };
        let separator = y;
        let section_y = separator + if tier == Tier::Ultra { 3 } else { 10 };
        let section_title = section_y + if tier == Tier::Ultra { 11 } else { 13 };
        let (section_desc, section_count, section_block) = if tier.show_description() {
            (Some(section_y + 30), section_y + 46, 50)
        } else if tier == Tier::Ultra {
            (None, section_y + 24, 26)
        } else {
            (None, section_y + 30, 34)
        };
        let table_header = Rect::new(
            rect.x + PAD,
            section_y + section_block,
            rect.w - 2 * PAD,
            if tier == Tier::Ultra { 0 } else { 18 },
        );
        let list_top = table_header.bottom() + 2;

        let footer_h = tier.footer_h();
        let footer_y = rect.bottom() - footer_h;
        let toggle_h = tier.toggle_h();
        let toggle = Rect::new(
            rect.x + PAD,
            footer_y - toggle_h - if tier == Tier::Ultra { 6 } else { 8 },
            rect.w - 2 * PAD,
            toggle_h,
        );
        let list_bottom = toggle.y - if tier == Tier::Ultra { 4 } else { 6 };
        // When vertical space is exhausted the list has zero height; pin its
        // origin above the toggle so the geometry never crosses the controls.
        let list = Rect::new(
            rect.x + PAD,
            list_top.min(list_bottom),
            rect.w - 2 * PAD,
            (list_bottom - list_top).max(0),
        );
        let footer = Rect::new(rect.x, footer_y, rect.w, footer_h);
        let close_h = if tier == Tier::Ultra { 22 } else { BUTTON_H };
        let close = Rect::new(
            rect.right() - PAD - 96,
            footer_y + (footer_h - close_h) / 2,
            96,
            close_h,
        );
        let hint = footer_y + footer_h / 2 + 4;

        Self {
            rect,
            tier,
            plate,
            logo,
            name,
            tagline,
            version,
            copyright,
            buttons,
            separator,
            section_title,
            section_desc,
            section_count,
            table_header,
            list,
            row_h: tier.row_h(),
            toggle,
            footer,
            close,
            hint,
        }
    }

    pub fn visible_rows(&self) -> usize {
        if self.list.h <= 0 {
            0
        } else {
            (self.list.h / self.row_h).max(0) as usize
        }
    }

    pub fn row_rect(&self, visible_row: usize) -> Rect {
        Rect::new(
            self.list.x,
            self.list.y + visible_row as i32 * self.row_h,
            (self.list.w - 16).max(0),
            self.row_h,
        )
    }

    pub fn scrollbar_track(&self) -> Rect {
        Rect::new(self.list.right() - 12, self.list.y, 12, self.list.h.max(0))
    }

    pub fn columns(&self) -> CrateColumns {
        let content = (self.list.w - 16).max(1);
        let name_w = (content * 42 / 100).max(1);
        let version_w = (content * 16 / 100).clamp(48, 84);
        let license_x = self.list.x + name_w + version_w + 12;
        let link_w = 20;
        let license_w = (content - name_w - version_w - 12 - link_w).max(0);
        CrateColumns {
            name_x: self.list.x,
            name_w,
            version_x: self.list.x + name_w,
            version_w,
            license_x,
            license_w,
            link_x: self.list.right() - 16 - link_w,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrateColumns {
    pub name_x: i32,
    pub name_w: i32,
    pub version_x: i32,
    pub version_w: i32,
    pub license_x: i32,
    pub license_w: i32,
    pub link_x: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AboutFocus {
    List,
    GitHub,
    License,
    CopyInfo,
    Transitive,
    Close,
}

impl AboutFocus {
    pub fn next(self) -> Self {
        match self {
            AboutFocus::List => AboutFocus::GitHub,
            AboutFocus::GitHub => AboutFocus::License,
            AboutFocus::License => AboutFocus::CopyInfo,
            AboutFocus::CopyInfo => AboutFocus::Transitive,
            AboutFocus::Transitive => AboutFocus::Close,
            AboutFocus::Close => AboutFocus::List,
        }
    }
    pub fn prev(self) -> Self {
        match self {
            AboutFocus::List => AboutFocus::Close,
            AboutFocus::GitHub => AboutFocus::List,
            AboutFocus::License => AboutFocus::GitHub,
            AboutFocus::CopyInfo => AboutFocus::License,
            AboutFocus::Transitive => AboutFocus::CopyInfo,
            AboutFocus::Close => AboutFocus::Transitive,
        }
    }
}

pub struct AboutState {
    pub show_transitive: bool,
    pub sel: usize,
    pub scroll: usize,
    pub focus: AboutFocus,
    /// Short-lived confirmation text shown in the footer.
    pub flash: Option<(String, Instant)>,
}

impl Default for AboutState {
    fn default() -> Self {
        Self {
            show_transitive: false,
            sel: 0,
            scroll: 0,
            focus: AboutFocus::List,
            flash: None,
        }
    }
}

impl AboutState {
    pub fn entries(&self) -> &'static [CrateEntry] {
        if self.show_transitive {
            deps_generated::TRANSITIVE
        } else {
            deps_generated::DIRECT
        }
    }

    pub fn selected(&self) -> Option<&'static CrateEntry> {
        self.entries().get(self.sel)
    }

    pub fn max_scroll(&self, rows: usize) -> usize {
        self.entries().len().saturating_sub(rows)
    }

    pub fn follow(&mut self, rows: usize) {
        let max = self.max_scroll(rows);
        if self.scroll > max {
            self.scroll = max;
        }
        if rows == 0 {
            self.scroll = 0;
            return;
        }
        if self.sel < self.scroll {
            self.scroll = self.sel;
        } else if self.sel >= self.scroll + rows {
            self.scroll = self.sel + 1 - rows;
        }
    }

    pub fn clamp(&mut self, rows: usize) {
        let n = self.entries().len();
        self.sel = self.sel.min(n.saturating_sub(1));
        self.follow(rows);
    }

    pub fn move_by(&mut self, delta: isize, rows: usize) {
        let n = self.entries().len();
        if n == 0 {
            return;
        }
        let next = (self.sel as isize + delta).clamp(0, n as isize - 1) as usize;
        self.sel = next;
        self.follow(rows);
    }

    pub fn page(&mut self, dir: isize, rows: usize) {
        let step = rows.max(1) as isize;
        self.move_by(dir * step, rows);
    }

    pub fn home(&mut self, rows: usize) {
        self.sel = 0;
        self.follow(rows);
    }

    pub fn end(&mut self, rows: usize) {
        self.sel = self.entries().len().saturating_sub(1);
        self.follow(rows);
    }

    pub fn set_transitive(&mut self, on: bool, rows: usize) {
        self.show_transitive = on;
        self.sel = 0;
        self.scroll = 0;
        self.clamp(rows);
    }

    pub fn note(&mut self, text: impl Into<String>) {
        self.flash = Some((text.into(), Instant::now()));
    }

    pub fn flash_text(&self) -> Option<&str> {
        self.flash
            .as_ref()
            .filter(|(_, at)| at.elapsed().as_secs_f32() < 1.8)
            .map(|(text, _)| text.as_str())
    }
}

/// Build-aware version line. Debug builds are always identified; a semver
/// prerelease suffix is reported as a prerelease build even in release mode.
pub fn version_label(version: &str, debug: bool) -> String {
    if version.contains('-') {
        format!("Version {version} · prerelease build")
    } else if debug {
        format!("Version {version} · development build")
    } else {
        format!("Version {version}")
    }
}

pub fn build_channel(version: &str, debug: bool) -> &'static str {
    if version.contains('-') {
        "prerelease"
    } else if debug {
        "development"
    } else {
        "release"
    }
}

fn scale_text(scale: f32) -> String {
    let s = (scale.max(0.0) * 100.0).round() / 100.0;
    if (s - s.round()).abs() < f32::EPSILON {
        format!("{s:.0}")
    } else if (s * 10.0 - (s * 10.0).round()).abs() < f32::EPSILON {
        format!("{s:.1}")
    } else {
        format!("{s:.2}")
    }
}

fn os_label(os: &str) -> String {
    match os {
        "linux" => "Linux".into(),
        "macos" => "macOS".into(),
        "windows" => "Windows".into(),
        other => {
            let mut c = other.chars();
            match c.next() {
                Some(first) => first.to_uppercase().collect::<String>() + c.as_str(),
                None => "Unknown".into(),
            }
        }
    }
}

pub struct Diagnostics<'a> {
    pub backend: &'a str,
    pub ui_scale: f32,
    pub theme: &'a str,
    pub revision: &'a str,
}

/// Plain-text diagnostic summary suitable for pasting into a GitHub issue.
/// Deliberately excludes usernames, home paths, hostnames, addresses,
/// environment variables and credentials.
pub fn diagnostics_summary(d: &Diagnostics<'_>) -> String {
    let debug = cfg!(debug_assertions);
    let target = if BUILD_TARGET.is_empty() {
        "unknown"
    } else {
        BUILD_TARGET
    };
    format!(
        "{APP_NAME}\n\
         Version: {VERSION}\n\
         Build revision: {}\n\
         Build channel: {}\n\
         Target: {target}\n\
         Architecture: {}\n\
         Operating system: {}\n\
         Display backend: {}\n\
         UI scale: {}\n\
         Theme: {}\n\
         License: {LICENSE}\n\
         Rust crates: {} direct, {} resolved\n",
        if d.revision.is_empty() {
            "unknown"
        } else {
            d.revision
        },
        build_channel(VERSION, debug),
        std::env::consts::ARCH,
        os_label(std::env::consts::OS),
        d.backend,
        scale_text(d.ui_scale),
        d.theme,
        deps_generated::DIRECT.len(),
        deps_generated::TRANSITIVE.len(),
    )
}

/// A safe external URL: only HTTP(S) is handed to the platform opener.
pub fn safe_url(url: &str) -> Option<&str> {
    let url = url.trim();
    if url.starts_with("https://") || url.starts_with("http://") {
        Some(url)
    } else {
        None
    }
}

/// Preferred clickable metadata for a crate: repository, homepage, then
/// crates.io for registry packages. Missing metadata yields no link rather than
/// a fabricated one.
pub fn crate_link(e: &CrateEntry) -> Option<String> {
    if let Some(url) = e.repository.and_then(safe_url) {
        return Some(url.to_string());
    }
    if let Some(url) = e.homepage.and_then(safe_url) {
        return Some(url.to_string());
    }
    if e.crates_io {
        return Some(format!("https://crates.io/crates/{}/{}", e.name, e.version));
    }
    None
}

pub fn license_text(e: &CrateEntry) -> &str {
    e.license.unwrap_or("not declared")
}

/// Exact text copied by Ctrl+C on a selected crate row.
pub fn crate_row_text(e: &CrateEntry) -> String {
    let mut out = format!("{} {}\nLicense: {}\n", e.name, e.version, license_text(e));
    match crate_link(e) {
        Some(url) => out.push_str(&format!("{url}\n")),
        None => out.push_str("No repository, homepage or crates.io link declared\n"),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_comes_from_authoritative_project_metadata() {
        assert_eq!(APP_NAME, "Millscale");
        assert_eq!(TAGLINE, "Engineered for speed. Designed to just work.");
        assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
        assert_eq!(deps_generated::ROOT_VERSION, VERSION);
        assert_eq!(REPOSITORY, "https://github.com/sphildreth/millscale");
        assert_eq!(LICENSE, "MIT");
        assert_eq!(
            COPYRIGHT, "Copyright (c) 2026 Millscale contributors",
            "must match LICENSE"
        );
        assert_eq!(deps_generated::FORMAT_VERSION, 1);
        assert!(
            deps_generated::TARGETS.contains(&BUILD_TARGET),
            "generated metadata must cover the build target"
        );
    }

    #[test]
    fn branding_constants_do_not_drift_from_the_authoritative_files() {
        let readme = include_str!("../../../README.md");
        let license = include_str!("../../../LICENSE");
        assert!(readme.contains(TAGLINE), "README tagline drifted");
        assert!(readme.contains(REPOSITORY), "README repository drifted");
        assert!(license.contains(COPYRIGHT), "LICENSE copyright drifted");
        assert!(!BUILD_REVISION.is_empty());
        assert!(
            !BUILD_REVISION.contains(['/', ' ']) && !BUILD_REVISION.contains('\n'),
            "build revision must be a revision, not a path or free text"
        );
    }

    #[test]
    fn crate_graph_has_expected_shape_and_no_internal_crates() {
        assert!(!deps_generated::DIRECT.is_empty());
        assert!(deps_generated::TRANSITIVE.len() >= deps_generated::DIRECT.len());
        for e in deps_generated::DIRECT
            .iter()
            .chain(deps_generated::TRANSITIVE)
        {
            assert!(
                !e.name.starts_with("millscale"),
                "internal crate leaked into attribution: {}",
                e.name
            );
            assert!(!e.name.is_empty());
            assert!(!e.version.is_empty());
        }
        // Duplicate names with different versions are represented, not merged.
        let mut seen = std::collections::HashSet::new();
        let mut duplicates = 0;
        for e in deps_generated::TRANSITIVE {
            if !seen.insert(e.name) {
                duplicates += 1;
            }
        }
        assert!(
            duplicates > 0,
            "the resolved graph contains duplicate names"
        );
    }

    #[test]
    fn direct_is_a_subset_of_transitive_by_package_identity() {
        let all: std::collections::HashSet<(&str, &str)> = deps_generated::TRANSITIVE
            .iter()
            .map(|e| (e.name, e.version))
            .collect();
        for e in deps_generated::DIRECT {
            assert!(
                all.contains(&(e.name, e.version)),
                "{}-{} is not in the resolved graph",
                e.name,
                e.version
            );
        }
    }

    #[test]
    fn entries_are_alphabetical_and_deterministic() {
        for list in [deps_generated::DIRECT, deps_generated::TRANSITIVE] {
            let mut sorted = list.to_vec();
            sorted.sort_by(|a, b| {
                a.name
                    .to_lowercase()
                    .cmp(&b.name.to_lowercase())
                    .then_with(|| a.version.cmp(b.version))
            });
            let got: Vec<(&str, &str)> = list.iter().map(|e| (e.name, e.version)).collect();
            let want: Vec<(&str, &str)> = sorted.iter().map(|e| (e.name, e.version)).collect();
            assert_eq!(got, want);
        }
    }

    #[test]
    fn license_expressions_are_preserved_not_simplified() {
        let all = deps_generated::TRANSITIVE;
        assert!(all.iter().any(|e| e.license == Some("MIT OR Apache-2.0")));
        assert!(all.iter().any(|e| e.license == Some("MPL-2.0")));
        for e in all {
            if let Some(l) = e.license {
                assert!(!l.contains(','), "unexpected non-SPDX separator in {l}");
            }
        }
    }

    #[test]
    fn version_labels_identify_development_and_prerelease_builds() {
        assert_eq!(version_label("1.2.3", false), "Version 1.2.3");
        assert_eq!(
            version_label("1.2.3", true),
            "Version 1.2.3 · development build"
        );
        assert_eq!(
            version_label("2.0.0-beta.1", false),
            "Version 2.0.0-beta.1 · prerelease build"
        );
        assert_eq!(build_channel("1.2.3", true), "development");
        assert_eq!(build_channel("2.0.0-beta.1", false), "prerelease");
        assert_eq!(build_channel("1.2.3", false), "release");
    }

    #[test]
    fn diagnostics_are_stable_and_contain_no_machine_specific_paths() {
        let text = diagnostics_summary(&Diagnostics {
            backend: "Wayland",
            ui_scale: 1.25,
            theme: "Graphite",
            revision: "0123456789ab",
        });
        let expected = format!(
            "Millscale\n\
             Version: {VERSION}\n\
             Build revision: 0123456789ab\n\
             Build channel: {}\n\
             Target: {BUILD_TARGET}\n\
             Architecture: {}\n\
             Operating system: {}\n\
             Display backend: Wayland\n\
             UI scale: 1.25\n\
             Theme: Graphite\n\
             License: {LICENSE}\n\
         Rust crates: {} direct, {} resolved\n",
            build_channel(VERSION, cfg!(debug_assertions)),
            std::env::consts::ARCH,
            os_label(std::env::consts::OS),
            deps_generated::DIRECT.len(),
            deps_generated::TRANSITIVE.len(),
        );
        assert_eq!(text, expected);
        assert!(!text.contains(" /"), "no absolute paths");
        assert!(!text.contains('@'), "no usernames or addresses");
        assert!(!text.contains('='), "no environment assignments");
    }

    #[test]
    fn scale_formatting_avoids_false_precision() {
        assert_eq!(scale_text(1.0), "1");
        assert_eq!(scale_text(1.25), "1.25");
        assert_eq!(scale_text(1.5), "1.5");
        assert_eq!(scale_text(2.0), "2");
    }

    #[test]
    fn crate_links_follow_metadata_and_never_invent_one() {
        let e = CrateEntry {
            name: "demo",
            version: "1.0.0",
            license: Some("MIT OR Apache-2.0"),
            repository: Some("https://example.invalid/repo"),
            homepage: Some("https://example.invalid/home"),
            crates_io: true,
        };
        assert_eq!(
            crate_link(&e).as_deref(),
            Some("https://example.invalid/repo")
        );
        let e = CrateEntry {
            repository: None,
            ..e
        };
        assert_eq!(
            crate_link(&e).as_deref(),
            Some("https://example.invalid/home")
        );
        let e = CrateEntry {
            homepage: None,
            ..e
        };
        assert_eq!(
            crate_link(&e).as_deref(),
            Some("https://crates.io/crates/demo/1.0.0")
        );
        let e = CrateEntry {
            crates_io: false,
            ..e
        };
        assert_eq!(crate_link(&e), None);
        assert_eq!(safe_url("javascript:alert(1)"), None);
        assert_eq!(safe_url("file:///etc/passwd"), None);
        let missing = CrateEntry {
            name: "bare",
            version: "0.1.0",
            license: None,
            repository: None,
            homepage: None,
            crates_io: false,
        };
        assert_eq!(license_text(&missing), "not declared");
        assert!(!crate_row_text(&missing).contains("https://"));
    }

    #[test]
    fn layout_keeps_identity_toggle_and_close_visible_at_every_tier() {
        for h in [240, 276, 300, 360, 376, 400, 480, 560, 640] {
            let r = Rect::new(20, 20, 560, h);
            let l = AboutLayout::new(r);
            assert!(l.rect.h >= 240);
            assert!(l.name < l.tagline);
            assert!(l.tagline < l.version);
            assert!(l.version < l.buttons[0].y);
            assert!(l.buttons[0].y + l.buttons[0].h <= l.separator);
            assert!(l.separator <= l.section_title);
            assert!(l.section_title < l.list.y || l.list.h == 0);
            assert!(l.list.bottom() <= l.toggle.y);
            assert!(l.toggle.bottom() <= l.footer.y);
            assert!(l.close.bottom() <= l.rect.bottom());
            for b in l.buttons {
                assert!(b.x >= r.x && b.right() <= r.right());
            }
            assert!(l.close.x >= r.x && l.close.right() <= r.right());
            if h >= 276 {
                assert!(
                    l.visible_rows() >= 1,
                    "height {h} must show at least one crate row"
                );
            }
        }
    }

    #[test]
    fn layout_fits_the_default_and_minimum_supported_windows() {
        let d = AboutLayout::new(Rect::new(0, 0, ABOUT_W, ABOUT_H));
        assert_eq!(d.tier, Tier::Full);
        assert!(d.visible_rows() >= 5);
        assert!(d.list.w > 400);
        let scalable = AboutLayout::new(Rect::new(0, 0, 560, 376));
        assert_eq!(scalable.tier, Tier::Tiny);
        assert!(scalable.visible_rows() >= 1);
        // 900 x 600 at 2x scaling leaves a 276 px logical dialog.
        let ultra = AboutLayout::new(Rect::new(0, 0, 560, 276));
        assert_eq!(ultra.tier, Tier::Ultra);
        assert!(ultra.visible_rows() >= 1);
        assert!(ultra.close.bottom() <= ultra.rect.bottom());
        let cols = d.columns();
        assert!(cols.name_w > 0 && cols.version_w > 0 && cols.license_w > 0);
        assert!(cols.link_x + 16 <= d.list.right());
        assert!(cols.license_x + cols.license_w <= cols.link_x);
    }

    #[test]
    fn selection_scrolls_and_pages_within_bounds() {
        let l = AboutLayout::new(Rect::new(0, 0, 560, 640));
        let rows = l.visible_rows();
        let mut s = AboutState::default();
        s.move_by(-5, rows);
        assert_eq!(s.sel, 0);
        s.end(rows);
        assert_eq!(s.sel, s.entries().len() - 1);
        assert_eq!(s.scroll, s.entries().len().saturating_sub(rows));
        s.home(rows);
        assert_eq!((s.sel, s.scroll), (0, 0));
        s.page(1, rows);
        assert_eq!(s.sel, rows);
        s.set_transitive(true, rows);
        assert!(s.show_transitive);
        assert_eq!((s.sel, s.scroll), (0, 0));
        assert_eq!(s.entries().len(), deps_generated::TRANSITIVE.len());
    }

    #[test]
    fn focus_order_cycles_forward_and_backward() {
        let mut f = AboutFocus::List;
        for _ in 0..6 {
            f = f.next();
        }
        assert_eq!(f, AboutFocus::List);
        assert_eq!(AboutFocus::List.prev(), AboutFocus::Close);
        assert_eq!(AboutFocus::Close.next(), AboutFocus::List);
    }
}
