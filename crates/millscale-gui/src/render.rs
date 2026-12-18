//! Millscale renderer.
//!
//! Immediate-mode drawing into the damage rectangle's canvas. All colours and
//! metrics come from `theme.rs`; geometry comes from `App` so hit-testing and
//! painting cannot disagree.

use crate::app::*;
use crate::commands;
use crate::geom::Rect;
use crate::gfx::{Canvas, Fonts, Px, fmt_duration, fmt_size, fmt_time, type_label};
use crate::icons::{self as ic, Icon};
use crate::model::*;
use crate::theme as th;
use std::os::unix::ffi::OsStrExt;

pub struct Pen<'a> {
    pub cv: &'a mut Canvas,
    pub f: &'a mut Fonts,
    /// Physical damage-rectangle origin.
    pub ox: i32,
    pub oy: i32,
    /// Physical pixels per logical pixel.
    pub scale: f32,
    pub m: crate::theme::Metrics,
}

impl<'a> Pen<'a> {
    #[inline]
    fn px(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }
    #[inline]
    fn fs(&self, v: f32) -> f32 {
        v * self.scale
    }
    /// Convert a decoded image's physical dimensions into logical units.
    #[inline]
    /// Restrict subsequent drawing to a logical rectangle (intersected with the
    /// damage canvas). Used for scrolling list bodies so partial rows/cells can
    /// never paint into the tab strip or footer.
    pub fn clip(&mut self, r: Rect) {
        let x = self.px(r.x) - self.ox;
        let y = self.px(r.y) - self.oy;
        self.cv.set_clip(x, y, self.px(r.w), self.px(r.h));
    }
    pub fn unclip(&mut self) {
        self.cv.reset_clip();
    }
    pub fn image_size(&self, w: u32, h: u32) -> (i32, i32) {
        (
            ((w as f32) / self.scale).ceil().max(1.0) as i32,
            ((h as f32) / self.scale).ceil().max(1.0) as i32,
        )
    }
    #[inline]
    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: Px) {
        self.cv.fill_rect(
            self.px(x) - self.ox,
            self.px(y) - self.oy,
            self.px(w),
            self.px(h),
            c,
        );
    }
    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, w: i32, h: i32, c: Px, a: u8) {
        self.cv.blend_rect(
            self.px(x) - self.ox,
            self.px(y) - self.oy,
            self.px(w),
            self.px(h),
            c,
            a,
        );
    }
    #[inline]
    pub fn rect(&mut self, r: Rect, c: Px) {
        self.fill(r.x, r.y, r.w, r.h, c);
    }
    #[inline]
    pub fn round(&mut self, r: Rect, radius: i32, c: Px) {
        self.cv.fill_round_rect(
            self.px(r.x) - self.ox,
            self.px(r.y) - self.oy,
            self.px(r.w),
            self.px(r.h),
            self.px(radius),
            c,
        );
    }
    #[inline]
    pub fn stroke(&mut self, r: Rect, c: Px, t: i32) {
        self.cv.stroke_rect(
            self.px(r.x) - self.ox,
            self.px(r.y) - self.oy,
            self.px(r.w),
            self.px(r.h),
            self.px(t).max(1),
            c,
        );
    }
    #[inline]
    pub fn stroke_round(&mut self, r: Rect, radius: i32, c: Px, t: i32) {
        self.cv.stroke_round_rect(
            self.px(r.x) - self.ox,
            self.px(r.y) - self.oy,
            self.px(r.w),
            self.px(r.h),
            self.px(radius),
            self.px(t).max(1),
            c,
        );
    }
    #[inline]
    pub fn hline(&mut self, x: i32, y: i32, w: i32, c: Px) {
        self.fill(x, y, w, 1, c);
    }
    #[inline]
    pub fn vline(&mut self, x: i32, y: i32, h: i32, c: Px) {
        self.fill(x, y, 1, h, c);
    }
    /// Draw text and return the advance width. The advance is converted back
    /// into the logical space shared by every other `Pen` coordinate; the
    /// font itself is rasterised at physical size.
    #[inline]
    pub fn rtl_caret_x(&mut self, size: f32, right: i32, s: &str, cursor: usize) -> i32 {
        let byte = s
            .char_indices()
            .nth(cursor)
            .map(|(i, _)| i)
            .unwrap_or(s.len());
        let total = self.f.shaped_width(s, self.fs(size));
        let left = self.f.rtl_caret_from_left(s, self.fs(size), byte);
        self.px((right as f32 - total + left).round() as i32)
    }

    pub fn text_shaped_right(&mut self, size: f32, right: i32, base: i32, s: &str, c: Px) -> i32 {
        let width = self.f.shaped_width(s, self.fs(size)) as i32;
        self.text_shaped(size, right - width, base, s, c)
    }

    pub fn text_shaped_complex(
        &mut self,
        size: f32,
        x: i32,
        base: i32,
        s: &str,
        c: Px,
        script: crate::gfx::ComplexScript,
    ) -> i32 {
        let advance = self.f.draw_shaped_complex(
            self.cv,
            self.fs(size),
            self.px(x) - self.ox,
            self.px(base) - self.oy,
            s,
            c,
            script,
        );
        self.to_logical(advance as f32)
    }

    pub fn text_shaped(&mut self, size: f32, x: i32, base: i32, s: &str, c: Px) -> i32 {
        let advance = self.f.draw_shaped(
            self.cv,
            self.fs(size),
            self.px(x) - self.ox,
            self.px(base) - self.oy,
            s,
            c,
        );
        self.to_logical(advance as f32)
    }

    pub fn text(&mut self, size: f32, bold: bool, x: i32, base: i32, s: &str, c: Px) -> i32 {
        let advance = self.f.draw(
            self.cv,
            self.fs(size),
            bold,
            self.px(x) - self.ox,
            self.px(base) - self.oy,
            s,
            c,
        );
        self.to_logical(advance as f32)
    }
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn text_fit(
        &mut self,
        size: f32,
        bold: bool,
        x: i32,
        base: i32,
        s: &str,
        max_w: i32,
        c: Px,
    ) -> i32 {
        let advance = self.f.draw_fit(
            self.cv,
            self.fs(size),
            bold,
            self.px(x) - self.ox,
            self.px(base) - self.oy,
            s,
            self.px(max_w.max(1)),
            c,
        );
        self.to_logical(advance as f32)
    }
    /// Advance width in logical pixels. Measuring at `fs(size)` and then
    /// converting back keeps this comparable with every other coordinate in
    /// this module; returning the physical width made carets drift by
    /// `scale - 1` times the text width.
    #[inline]
    pub fn width(&mut self, size: f32, bold: bool, s: &str) -> i32 {
        let size = self.fs(size);
        let w = if bold {
            self.f.width_bold(size, s)
        } else {
            self.f.width(size, s)
        };
        self.to_logical(w)
    }
    /// Monospace text for diagrams, code and JSON trees.
    #[inline]
    #[allow(dead_code)]
    pub fn mono_text(&mut self, size: f32, x: i32, base: i32, s: &str, c: Px) -> i32 {
        let advance = self.f.draw_face(
            self.cv,
            self.fs(size),
            crate::gfx::Face::Mono,
            self.px(x) - self.ox,
            self.px(base) - self.oy,
            s,
            c,
        );
        self.to_logical(advance as f32)
    }
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn mono_text_fit(
        &mut self,
        size: f32,
        x: i32,
        base: i32,
        s: &str,
        max_w: i32,
        c: Px,
    ) -> i32 {
        let advance = self.f.draw_fit_face(
            self.cv,
            self.fs(size),
            crate::gfx::Face::Mono,
            self.px(x) - self.ox,
            self.px(base) - self.oy,
            s,
            self.px(max_w.max(1)),
            c,
        );
        self.to_logical(advance as f32)
    }
    #[inline]
    pub fn mono_width(&mut self, size: f32, s: &str) -> i32 {
        let size = self.fs(size);
        let w = self.f.width_face(size, crate::gfx::Face::Mono, s);
        self.to_logical(w)
    }
    #[inline]
    fn to_logical(&self, physical: f32) -> i32 {
        (physical / self.scale).round() as i32
    }
    /// True when a logical rectangle overlaps the current physical clip. Used
    /// to skip whole chrome regions during partial-damage repaints.
    #[inline]
    pub fn intersects(&self, r: Rect) -> bool {
        if r.w <= 0 || r.h <= 0 {
            return false;
        }
        let x0 = self.px(r.x) - self.ox;
        let y0 = self.px(r.y) - self.oy;
        let x1 = x0 + self.px(r.w);
        let y1 = y0 + self.px(r.h);
        x1 > self.cv.clip.0 && y1 > self.cv.clip.1 && x0 < self.cv.clip.2 && y0 < self.cv.clip.3
    }
    #[inline]
    pub fn text_right(&mut self, size: f32, bold: bool, right: i32, base: i32, s: &str, c: Px) {
        let w = self.width(size, bold, s);
        self.text(size, bold, right - w, base, s, c);
    }
    /// Right-align text, shrinking it into `max_w` instead of letting it run
    /// left over the neighbouring column on a narrow pane.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn text_right_fit(
        &mut self,
        size: f32,
        bold: bool,
        right: i32,
        base: i32,
        s: &str,
        max_w: i32,
        c: Px,
    ) {
        let w = self.width(size, bold, s);
        if w <= max_w {
            self.text_right(size, bold, right, base, s, c);
        } else {
            self.text_fit(size, bold, right - max_w.max(1), base, s, max_w, c);
        }
    }
    #[inline]
    pub fn text_center(&mut self, size: f32, bold: bool, cx: i32, base: i32, s: &str, c: Px) {
        let w = self.width(size, bold, s);
        self.text(size, bold, cx - w / 2, base, s, c);
    }
    /// Baseline that vertically centres text of `size` inside `r`.
    pub fn base(&self, r: Rect, size: f32) -> i32 {
        r.y + ((r.h as f32 + size * 0.72) / 2.0).round() as i32
    }
    #[inline]
    pub fn circle(&mut self, cx: i32, cy: i32, r: i32, c: Px) {
        self.cv
            .fill_circle(self.px(cx) - self.ox, self.px(cy) - self.oy, self.px(r), c);
    }
    #[inline]
    pub fn icon(&mut self, icon: Icon, x: i32, y: i32, size: i32, c: Px) {
        ic::draw(
            self.cv,
            icon,
            self.px(x) - self.ox,
            self.px(y) - self.oy,
            self.px(size),
            c,
        );
    }
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn blit_scaled(&mut self, x: i32, y: i32, dw: i32, dh: i32, px: &[Px], w: u32, h: u32) {
        self.cv.blit_scaled(
            self.px(x) - self.ox,
            self.px(y) - self.oy,
            self.px(dw),
            self.px(dh),
            px,
            w,
            h,
        );
    }
    #[inline]
    pub fn blit_rgba(&mut self, x: i32, y: i32, px: &[u8], w: u32, h: u32) {
        self.cv
            .blit_rgba(self.px(x) - self.ox, self.px(y) - self.oy, px, w, h);
    }
}

// ---------------------------------------------------------------- scene

pub fn scene(app: &App, p: &mut Pen) {
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    p.fill(0, 0, w, h, th::WINDOW);
    // During a partial repaint, skip chrome regions that cannot intersect the
    // damage rectangle. A modal prompt or mouse-capture overlay disables this
    // shortcut because those surfaces deliberately dim/blur what is beneath.
    let cull = app.overlay == Overlay::None
        && app
            .edit
            .as_ref()
            .is_none_or(|e| !app.uses_modal_edit_prompt(e.target))
        && app.settings_ui.mouse_capture.is_none();
    let chrome = app.chrome();
    if !cull || p.intersects(chrome.toolbar) {
        draw_toolbar(app, p);
    }
    if chrome.sidebar.w > 0 && (!cull || p.intersects(chrome.sidebar)) {
        draw_sidebar(app, p);
    }
    let (rects, divs) = app.pane_rects();
    for (id, r) in &rects {
        if !cull || p.intersects(*r) {
            draw_pane(app, p, *id, *r);
        }
    }
    for (i, (r, _)) in divs.iter().enumerate() {
        if cull && !p.intersects(*r) {
            continue;
        }
        let hot = app.drag.is_some() || app.hover == Hover::Divider(i);
        p.fill(r.x, r.y, r.w, r.h, th::WINDOW);
        p.fill(
            r.x + r.w / 2 - 1,
            r.y,
            if hot { 2 } else { 1 },
            r.h,
            if hot { th::ORANGE } else { th::BORDER },
        );
        if hot {
            p.rect(
                Rect::new(r.x + r.w / 2 - 2, r.y + r.h / 2 - 16, 4, 32),
                th::ORANGE,
            );
        }
    }
    if app.cfg.fkey_strip && (!cull || p.intersects(chrome.fkeys)) {
        draw_fkeys(app, p);
    }
    if !cull || p.intersects(chrome.status) {
        draw_status(app, p);
    }
    if app.overlay == Overlay::None && app.edit.is_none() {
        draw_tooltip(app, p);
    }
    match app.overlay {
        Overlay::None => {}
        Overlay::Palette => draw_palette(app, p),
        Overlay::Settings => draw_settings(app, p),
        Overlay::Quick => draw_quick(app, p),
        Overlay::Props => draw_props(app, p),
        Overlay::About => draw_about(app, p),
        Overlay::Menu => draw_menu(app, p),
        Overlay::Help => draw_help(app, p),
        Overlay::Diagnostics => draw_diagnostics(app, p),
        Overlay::Confirm => draw_confirm(app, p),
        Overlay::Conflict => draw_conflict(app, p),
        Overlay::Operation => draw_operation(app, p),
        Overlay::Trash => draw_trash(app, p),
        Overlay::BatchRename => draw_batch_rename(app, p),
        Overlay::ArchiveList => draw_archive_list(app, p),
        Overlay::ActionPick => draw_action_pick(app, p),
        Overlay::OpenWith => draw_open_with(app, p),
        Overlay::Discovery => draw_discovery(app, p),
        Overlay::Search => draw_search(app, p),
    }
    if let Some(action) = app.settings_ui.mouse_capture {
        draw_mouse_capture(app, p, action);
    }
    if let Some(edit) = &app.edit
        && app.uses_modal_edit_prompt(edit.target)
    {
        draw_edit_prompt(app, p, edit);
    }
}

fn draw_mouse_capture(app: &App, p: &mut Pen, action: MouseNav) {
    let w = 520.min(app.x.w as i32 - 48);
    let h = 150;
    let r = Rect::new((app.x.w as i32 - w) / 2, (app.x.h as i32 - h) / 2, w, h);
    p.blend(0, 0, app.x.w as i32, app.x.h as i32, 0, 120);
    p.round(r, th::RADIUS, th::ELEVATED);
    p.stroke_round(r, th::RADIUS, th::FOCUS, 1);
    let title = match action {
        MouseNav::Back => "Assign mouse back button",
        MouseNav::Forward => "Assign mouse forward button",
    };
    p.text(p.m.type_.dialog, true, r.x + 20, r.y + 34, title, th::TEXT);
    p.text_fit(
        p.m.type_.body,
        false,
        r.x + 20,
        r.y + 66,
        "Press a side button now. Buttons 8/9 are the X11 defaults; 4/5 are wheel.",
        r.w - 40,
        th::TEXT_DIM,
    );
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 20,
        r.bottom() - 18,
        "Esc cancels · left/right clicks stay reserved",
        th::TEXT_FAINT,
    );
}

/// Small modal input used by bookmark labels, preset dimensions, workspace
/// actions, file-operation names and the narrow-window filter. Geometry comes
/// from `App` so hit-testing uses the exact drawn rectangle. The field is
/// keyboard-driven; Enter saves and Escape or an outside click cancels.
fn draw_edit_prompt(app: &App, p: &mut Pen, edit: &Edit) {
    let r = app.edit_prompt_rect();
    p.blend(0, 0, app.x.w as i32, app.x.h as i32, 0, 110);
    p.round(r, th::RADIUS, th::ELEVATED);
    p.stroke_round(r, th::RADIUS, th::BORDER_STRONG, 1);
    let (title, hint) = match edit.target {
        EditTarget::BookmarkLabel(_) => (
            "Rename bookmark label",
            "This changes the label only; the folder is never modified.",
        ),
        EditTarget::ThumbPreset(preset) => (
            "Thumbnail preset dimensions",
            match preset {
                crate::theme::ThumbSize::Small => "Small preset, width×height in logical pixels",
                crate::theme::ThumbSize::Medium => "Medium preset, width×height",
                crate::theme::ThumbSize::Large => "Large preset, width×height",
                crate::theme::ThumbSize::ExtraLarge => "Extra-large preset, width×height",
                crate::theme::ThumbSize::Xxl => "XXL preset, width×height",
            },
        ),
        EditTarget::TerminalPath => (
            "Terminal executable",
            "Absolute path. Leave empty for automatic detection.",
        ),
        EditTarget::WorkspaceSave => (
            "Save workspace",
            "A name for the current panes, tabs, histories and view state.",
        ),
        EditTarget::WorkspaceRestore => (
            "Restore workspace",
            "Type a saved workspace name. The current workspace is replaced.",
        ),
        EditTarget::WorkspaceRename => (
            "Rename workspace",
            "Enter old=new. Saved names are listed in the status bar.",
        ),
        EditTarget::WorkspaceDelete => (
            "Delete workspace",
            "Type the saved workspace name to delete. No files are touched.",
        ),
        EditTarget::Rename => (
            "Rename item",
            "Enter a new name. The item stays in its current folder.",
        ),
        EditTarget::NewFolder => ("New folder", "Create a directory in the active pane."),
        EditTarget::NewFile => ("New file", "Create an empty file in the active pane."),
        EditTarget::Symlink => (
            "Create link",
            "Create a symbolic link. The target may be absolute or relative to this folder.",
        ),
        EditTarget::Mode => (
            "Permissions",
            "Octal mode bits, 000–777. Ownership and setuid/setgid are not changed.",
        ),
        EditTarget::AdminChmod => (
            "Administrator permissions",
            "One item, octal 000–777, through PolicyKit. No setuid/setgid.",
        ),
        EditTarget::AdminChown => (
            "Administrator owner",
            "One item, owner or owner:group, through PolicyKit.",
        ),
        EditTarget::AdminRename => (
            "Administrator rename",
            "One item; the target must not exist. PolicyKit may ask for authorization.",
        ),
        EditTarget::AdminAcl => (
            "Administrator ACL",
            "One item, for example u:alice:rw or g:users:rx. PolicyKit may ask.",
        ),
        EditTarget::AdminXattr => (
            "Extended attribute",
            "user.name=value. An empty value removes that user.* attribute.",
        ),
        EditTarget::SearchSave => (
            "Save search",
            "Name this query; only the criteria are saved, not the results.",
        ),
        EditTarget::CompressZip => (
            "Create ZIP archive",
            "Name the archive. The selected items are the sources.",
        ),
        EditTarget::CompressTarGz => (
            "Create tar.gz archive",
            "Name the archive. The selected items are the sources.",
        ),
        EditTarget::CompressTarZst => (
            "Create tar.zst archive",
            "Name the archive. The selected items are the sources.",
        ),
        EditTarget::ExtractName => (
            "Extract archive",
            "Name the destination folder in the active pane.",
        ),
        EditTarget::ExtractSelectedName => (
            "Extract selected archive entries",
            "Name the destination folder in the active pane. Only the selected entries are written.",
        ),
        EditTarget::TrashRestoreTo => (
            "Restore from Trash",
            "Enter the absolute destination directory.",
        ),
        EditTarget::AddNetwork => (
            "Add network location",
            "Enter an absolute path such as smb://server/share.",
        ),
        EditTarget::Filter => (
            "Filter this pane",
            "Case-insensitive substring over filenames. Leave empty to clear.",
        ),
        _ => ("Edit", ""),
    };
    p.text(
        p.m.type_.dialog,
        true,
        r.x + 20,
        r.y + 34,
        &crate::i18n::tr(&app.cfg.language, title),
        th::TEXT,
    );
    p.text_fit(
        p.m.type_.small,
        false,
        r.x + 20,
        r.y + 58,
        &crate::i18n::tr(&app.cfg.language, hint),
        r.w - 40,
        th::TEXT_DIM,
    );
    let field = app.edit_prompt_field_rect();
    p.round(field, th::RADIUS_SMALL, th::WINDOW);
    p.stroke_round(field, th::RADIUS_SMALL, th::FOCUS, 1);
    let maxw = field.w - 20;
    let rtl = crate::model::rtl_only(&edit.text);
    let (shown, before) = if rtl {
        (edit.text.clone(), String::new())
    } else {
        ellipsize_around(p, p.m.type_.body, &edit.text, edit.cursor, maxw)
    };
    if rtl {
        p.text_shaped_right(
            p.m.type_.body,
            field.right() - 10,
            p.base(field, p.m.type_.body),
            &shown,
            th::TEXT,
        );
    } else {
        p.text(
            p.m.type_.body,
            false,
            field.x + 10,
            p.base(field, p.m.type_.body),
            &shown,
            th::TEXT,
        );
    }
    let caret_x = if rtl {
        p.rtl_caret_x(p.m.type_.body, field.right() - 10, &edit.text, edit.cursor)
    } else {
        field.x + 10 + p.width(p.m.type_.body, false, &before) + 1
    };
    p.fill(caret_x, field.y + 9, 1, field.h - 18, th::FOCUS);
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 20,
        r.bottom() - 18,
        "Enter saves · Esc or outside click cancels",
        th::TEXT_FAINT,
    );
}

// ---------------------------------------------------------------- tooltip

fn tool_label(tool: Tool) -> &'static str {
    match tool {
        Tool::Back => "Back",
        Tool::Forward => "Forward",
        Tool::Up => "Parent folder",
        Tool::Home => "Home folder",
        Tool::Filter => "Filter this pane",
        Tool::Search => "Find files and folders",
        Tool::ViewList => "Detailed list",
        Tool::ViewGrid => "Thumbnail gallery",
        Tool::Layout => "Layout and panes",
        Tool::Palette => "Command palette",
        Tool::Settings => "Settings",
        Tool::Menu => "Application menu",
        Tool::Path => "Edit path",
    }
}

fn tool_command(tool: Tool) -> Option<commands::Cmd> {
    use commands::Cmd;
    match tool {
        Tool::Back => Some(Cmd::Back),
        Tool::Forward => Some(Cmd::Forward),
        Tool::Up => Some(Cmd::Parent),
        Tool::Home => Some(Cmd::Home),
        Tool::Filter => Some(Cmd::Filter),
        Tool::Search => Some(Cmd::FindFiles),
        Tool::ViewList => Some(Cmd::ViewList),
        Tool::ViewGrid => Some(Cmd::ViewGrid),
        Tool::Palette => Some(Cmd::Palette),
        Tool::Settings => Some(Cmd::Settings),
        Tool::Menu => Some(Cmd::Menu),
        Tool::Path => Some(Cmd::PathEdit),
        Tool::Layout => None,
    }
}

fn draw_tooltip(app: &App, p: &mut Pen) {
    let mut label: Option<String> = None;
    let mut hint: String = String::new();
    let mut reason: Option<String> = None;
    match app.hover {
        Hover::Tool(tool) => {
            label = Some(crate::i18n::tr(&app.cfg.language, tool_label(tool)));
            hint = tool_command(tool)
                .map(|c| app.shortcut_text(c))
                .unwrap_or_default();
            if let Some(t) = app.active_tab() {
                let disabled = match tool {
                    Tool::Back => !t.history.can_back(),
                    Tool::Forward => !t.history.can_forward(),
                    _ => false,
                };
                if disabled {
                    reason = Some(
                        if tool == Tool::Back {
                            "No earlier location in this pane"
                        } else {
                            "No later location in this pane"
                        }
                        .into(),
                    );
                }
            }
        }
        Hover::Fkey(num) => {
            if let Some(cmd) = app.fkey_command(num) {
                let meta = commands::command(cmd);
                label = Some(meta.label.to_string());
                hint = format!("F{num}");
                reason = app.command_reason(cmd).map(|r| r.to_string());
            }
        }
        Hover::PaneView(id, grid) => {
            label = Some(
                if grid {
                    "Thumbnail gallery"
                } else {
                    "Detailed list"
                }
                .into(),
            );
            hint = app.shortcut_text(if grid {
                commands::Cmd::ViewGrid
            } else {
                commands::Cmd::ViewList
            });
            let _ = id;
        }
        Hover::ThumbSlider(id) => {
            if let Some(t) = app.pane(id).map(|p| p.tab()) {
                label = Some(format!("Thumbnail size: {}×{}", t.thumb_w, t.thumb_h));
                hint = "drag to resize".into();
            }
        }
        Hover::Refresh(_) => {
            label = Some("Refresh this pane".into());
            hint = app.shortcut_text(commands::Cmd::Refresh);
        }
        Hover::SortLabel(_) => {
            label = Some("Sort field".into());
            hint = "click to choose name, size, type or modified".into();
        }
        Hover::SortDir(_) => {
            label = Some(
                if app.active_tab().map(|t| t.desc).unwrap_or(false) {
                    "Descending"
                } else {
                    "Ascending"
                }
                .into(),
            );
            hint = "click to reverse".into();
        }
        Hover::Diagnostics => {
            label = Some("Diagnostics".into());
            let sc = app.shortcut_text(commands::Cmd::ToggleDiagnostics);
            hint = if sc.is_empty() { "click".into() } else { sc };
        }
        Hover::Sidebar(i) => {
            if let Some((_, item)) = app.sidebar_layout().get(i) {
                label = Some(item.label.clone());
                hint = if item.action.is_some() {
                    "add the active directory to bookmarks".into()
                } else if item.path.as_os_str().is_empty() {
                    String::new()
                } else {
                    item.path.display().to_string()
                };
                if !item.exists {
                    reason = Some("This location is unavailable".into());
                }
            }
        }
        Hover::Scrollbar(id) => {
            if let Some(t) = app.pane(id).map(|p| p.tab()) {
                label = Some(crate::i18n::items(&app.cfg.language, t.len()));
                hint = "drag or scroll".into();
            }
        }
        Hover::TabClose(_, _) => {
            label = Some("Close tab".into());
            hint = app.shortcut_text(commands::Cmd::CloseTab);
        }
        Hover::NewTab(_) => {
            label = Some("New tab".into());
            hint = app.shortcut_text(commands::Cmd::NewTab);
        }
        _ => {}
    }
    let Some(label) = label else { return };
    let mut width = p.width(p.m.type_.small, true, &label)
        + if hint.is_empty() {
            28
        } else {
            p.width(p.m.type_.tiny, false, &hint) + 52
        };
    if let Some(r) = &reason {
        width = width.max(p.width(p.m.type_.tiny, false, r) + 24);
    }
    width = width.clamp(120, 420);
    let h = if reason.is_some() { 52 } else { 34 };
    let (mx, my) = app.mouse;
    let x = (mx + 14).min(app.x.w as i32 - width - 8).max(8);
    let y = if my + 24 + h > app.x.h as i32 {
        (my - h - 10).max(8)
    } else {
        my + 24
    };
    let r = Rect::new(x, y, width, h);
    p.round(r, th::RADIUS_SMALL, th::ELEVATED);
    p.stroke_round(r, th::RADIUS_SMALL, th::BORDER_STRONG, 1);
    p.text(p.m.type_.small, true, r.x + 10, r.y + 20, &label, th::TEXT);
    if !hint.is_empty() {
        p.text_right(
            p.m.type_.tiny,
            false,
            r.right() - 10,
            r.y + 20,
            &hint,
            th::TEXT_FAINT,
        );
    }
    if let Some(reason) = reason {
        p.text_fit(
            p.m.type_.tiny,
            false,
            r.x + 10,
            r.y + 40,
            &reason,
            r.w - 20,
            th::WARN,
        );
    }
}

// ---------------------------------------------------------------- toolbar

fn draw_toolbar(app: &App, p: &mut Pen) {
    let c = app.chrome();
    let r = c.toolbar;
    p.rect(r, th::WINDOW);
    p.hline(r.x, r.bottom() - 1, r.w, th::BORDER);

    // Compact brand block: approved fast-folder mark plus the Millscale
    // wordmark. No edition or mode descriptor is appended to the product name.
    // The plate keeps the silver outline visible on light themes.
    let rtl = app.rtl_layout();
    let plate_x = if rtl { r.right() - 43 } else { 9 };
    if let Some(b) = &app.brand {
        let plate = Rect::new(plate_x, r.y + (r.h - 34) / 2, 34, 34);
        p.round(plate, th::RADIUS_SMALL, th::LOGO_PLATE);
        p.stroke_round(plate, th::RADIUS_SMALL, th::BORDER, 1);
        let (bw, bh) = p.image_size(b.w, b.h);
        let bx = plate.x + (plate.w - bw).max(0) / 2;
        let by = plate.y + (plate.h - bh).max(0) / 2;
        p.blit_rgba(bx, by, &b.px, b.w, b.h);
    }
    let title_base = r.y + (r.h as f32 + 16.0 * 0.72) as i32 / 2;
    if rtl {
        p.text_right(
            16.0,
            true,
            plate_x - 6,
            title_base,
            "Millscale",
            th::BRAND_SILVER,
        );
        p.vline(r.right() - 161, r.y + 10, r.h - 20, th::BORDER);
    } else {
        p.text(16.0, true, 50, title_base, "Millscale", th::BRAND_SILVER);
        p.vline(161, r.y + 10, r.h - 20, th::BORDER);
    }

    let tr = app.toolbar_rects();
    let tab = app.active_tab();
    let (can_back, can_fwd) = tab
        .map(|t| (t.history.can_back(), t.history.can_forward()))
        .unwrap_or((false, false));
    tool_btn(
        p,
        tr.back,
        Icon::Back,
        app.hover == Hover::Tool(Tool::Back),
        can_back,
    );
    tool_btn(
        p,
        tr.fwd,
        Icon::Forward,
        app.hover == Hover::Tool(Tool::Forward),
        can_fwd,
    );
    tool_btn(p, tr.up, Icon::Up, app.hover == Hover::Tool(Tool::Up), true);
    tool_btn(
        p,
        tr.home,
        Icon::Home,
        app.hover == Hover::Tool(Tool::Home),
        true,
    );

    // Active-pane path chip. Clicking it starts the path editor; the pane's own
    // breadcrumb remains independent and is never overwritten by this control.
    let path_hot = app.hover == Hover::Tool(Tool::Path);
    p.round(
        tr.crumb,
        th::RADIUS,
        if path_hot { th::HOVER } else { th::PANE },
    );
    p.stroke_round(
        tr.crumb,
        th::RADIUS,
        if path_hot {
            th::BORDER_STRONG
        } else {
            th::BORDER
        },
        1,
    );
    if let Some(t) = tab {
        let edited = app
            .edit
            .as_ref()
            .filter(|e| e.target == EditTarget::Path)
            .map(|e| (e.text.clone(), e.cursor, e.select_all));
        if let Some((text, cursor, select_all)) = edited {
            p.icon(
                Icon::Folder,
                tr.crumb.x + 10,
                tr.crumb.y + (tr.crumb.h - 17) / 2,
                17,
                th::ORANGE,
            );
            let base = p.base(tr.crumb, p.m.type_.body);
            let tx = tr.crumb.x + 34;
            let maxw = tr.crumb.w - 48;
            if select_all {
                let w = p.width(p.m.type_.body, false, &text).min(maxw);
                p.round(
                    Rect::new(tx - 2, tr.crumb.y + 4, w + 4, tr.crumb.h - 8),
                    th::RADIUS_SMALL,
                    th::ORANGE_SOFT,
                );
            }
            let shown = ellipsize_around(p, p.m.type_.body, &text, cursor, maxw);
            p.text(p.m.type_.body, false, tx, base, &shown.0, th::TEXT);
            let caret = tx + p.width(p.m.type_.body, false, &shown.1) + 1;
            p.fill(caret, tr.crumb.y + 7, 1, tr.crumb.h - 14, th::FOCUS);
        } else {
            let name = t
                .cwd
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "/".into());
            let parent = t
                .cwd
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let base = p.base(tr.crumb, p.m.type_.body);
            p.icon(
                Icon::Folder,
                tr.crumb.x + 10,
                tr.crumb.y + (tr.crumb.h - 17) / 2,
                17,
                th::C_DIR,
            );
            let name_w = p.text(15.0, true, tr.crumb.x + 34, base, &name, th::TEXT);
            let hint = app.shortcut_text(commands::Cmd::PathEdit);
            let hint_w = if tr.crumb.w > 360 {
                p.width(p.m.type_.tiny, false, &hint) + 18
            } else {
                0
            };
            let px = tr.crumb.x + 34 + name_w + 12;
            let avail = tr.crumb.right() - 10 - hint_w - px;
            if avail > 40 {
                p.text_fit(
                    p.m.type_.small,
                    false,
                    px,
                    base,
                    &parent,
                    avail,
                    th::TEXT_FAINT,
                );
            }
            if hint_w > 0 {
                p.text(
                    p.m.type_.tiny,
                    false,
                    tr.crumb.right() - hint_w + 4,
                    base,
                    &hint,
                    th::TEXT_FAINT,
                );
            }
        }
    } else {
        p.text(
            p.m.type_.small,
            false,
            tr.crumb.x + 12,
            p.base(tr.crumb, p.m.type_.small),
            "No pane",
            th::TEXT_FAINT,
        );
    }

    // Filter field, or its icon-sized form on narrow windows.
    if let Some(r) = tr.filter
        && r.w <= th::CONTROL_H
    {
        let active = app
            .active_tab()
            .map(|t| !t.filter.is_empty())
            .unwrap_or(false);
        let hot = app.hover == Hover::Tool(Tool::Filter);
        p.round(
            r,
            th::RADIUS,
            if active {
                th::ORANGE_SOFT
            } else if hot {
                th::HOVER
            } else {
                th::PANE
            },
        );
        p.stroke_round(
            r,
            th::RADIUS,
            if active { th::ORANGE } else { th::BORDER },
            1,
        );
        p.icon(
            Icon::Filter,
            r.x + (r.w - 16) / 2,
            r.y + (r.h - 16) / 2,
            16,
            if active {
                th::ORANGE_TEXT
            } else {
                th::TEXT_DIM
            },
        );
    } else if let Some(r) = tr.filter {
        let editing = app
            .edit
            .as_ref()
            .map(|e| e.target == EditTarget::Filter)
            .unwrap_or(false);
        p.round(r, th::RADIUS, if editing { th::ELEVATED } else { th::PANE });
        p.stroke_round(
            r,
            th::RADIUS,
            if editing { th::FOCUS } else { th::BORDER },
            1,
        );
        p.icon(
            Icon::Filter,
            r.x + 10,
            r.y + (r.h - 16) / 2,
            16,
            th::TEXT_DIM,
        );
        let base = p.base(r, p.m.type_.small);
        let filter = app.active_tab().map(|t| t.filter.as_str()).unwrap_or("");
        if editing {
            let e = app.edit.as_ref().unwrap();
            let tx = r.x + 34;
            let maxw = (r.w - 76).max(1);
            let (shown, before) = ellipsize_around(p, p.m.type_.small, &e.text, e.cursor, maxw);
            p.text(p.m.type_.small, false, tx, base, &shown, th::TEXT);
            let caret = tx + p.width(p.m.type_.small, false, &before) + 1;
            p.fill(caret, r.y + 7, 1, r.h - 14, th::FOCUS);
        } else if filter.is_empty() {
            p.text_fit(
                p.m.type_.small,
                false,
                r.x + 34,
                base,
                "Filter files…",
                r.w - 88,
                th::TEXT_FAINT,
            );
            p.text(
                p.m.type_.tiny,
                false,
                r.right() - 46,
                base,
                &app.shortcut_text(commands::Cmd::Filter),
                th::TEXT_FAINT,
            );
        } else {
            p.text_fit(
                p.m.type_.small,
                false,
                r.x + 34,
                base,
                filter,
                r.w - 76,
                th::ORANGE_TEXT,
            );
            let clear = Rect::new(r.right() - 26, r.y + 8, 18, r.h - 16);
            let hot = app.hover == Hover::Tool(Tool::Filter);
            p.icon(
                Icon::Close,
                clear.x + 1,
                clear.y + 1,
                15,
                if hot { th::TEXT } else { th::TEXT_DIM },
            );
        }
    }

    if let Some(r) = tr.search {
        let hot = app.hover == Hover::Tool(Tool::Search);
        p.round(r, th::RADIUS, if hot { th::HOVER } else { th::PANE });
        p.stroke_round(r, th::RADIUS, th::BORDER, 1);
        p.icon(
            Icon::Search,
            r.x + (r.w - 17) / 2,
            r.y + (r.h - 17) / 2,
            17,
            if hot { th::ORANGE_TEXT } else { th::TEXT_DIM },
        );
    }
    let mode = tab.map(|t| t.mode).unwrap_or(Mode::Detailed);
    if let (Some(list), Some(grid)) = (tr.view_list, tr.view_grid) {
        let group = Rect::new(list.x - 4, list.y, grid.right() - list.x + 8, list.h);
        p.round(group, th::RADIUS, th::PANE);
        p.stroke_round(group, th::RADIUS, th::BORDER, 1);
        view_btn(
            p,
            tr.view_list,
            Icon::List,
            app.hover == Hover::Tool(Tool::ViewList),
            mode == Mode::Detailed,
        );
        view_btn(
            p,
            tr.view_grid,
            Icon::Grid,
            app.hover == Hover::Tool(Tool::ViewGrid),
            mode == Mode::Thumbs,
        );
    }
    let layout_icon = match app.preset {
        crate::config::LayoutPreset::Single => Icon::Columns,
        crate::config::LayoutPreset::DualH => Icon::SplitH,
        crate::config::LayoutPreset::DualV => Icon::SplitV,
        crate::config::LayoutPreset::Triple => Icon::SplitH,
        crate::config::LayoutPreset::Quad => Icon::Grid,
    };
    tool_btn(
        p,
        tr.layout,
        layout_icon,
        app.hover == Hover::Tool(Tool::Layout),
        true,
    );

    if let Some(r) = tr.palette {
        let hot = app.hover == Hover::Tool(Tool::Palette);
        p.round(r, th::RADIUS, if hot { th::HOVER } else { th::PANE });
        p.stroke_round(r, th::RADIUS, th::BORDER, 1);
        p.icon(
            Icon::Palette,
            r.x + 9,
            r.y + (r.h - 17) / 2,
            17,
            if hot { th::ORANGE_TEXT } else { th::TEXT_DIM },
        );
        if r.w > 70 {
            p.text_fit(
                p.m.type_.small,
                false,
                r.x + 32,
                p.base(r, p.m.type_.small),
                "Commands",
                r.w - 40,
                th::TEXT_DIM,
            );
        }
    }
    tool_btn(
        p,
        tr.settings,
        Icon::Settings,
        app.hover == Hover::Tool(Tool::Settings),
        true,
    );
    tool_btn(
        p,
        tr.menu,
        Icon::Menu,
        app.hover == Hover::Tool(Tool::Menu),
        true,
    );
}

fn tool_btn(p: &mut Pen, r: Option<Rect>, icon: Icon, hot: bool, enabled: bool) {
    let Some(r) = r else { return };
    if hot && enabled {
        p.round(r, th::RADIUS, th::HOVER);
    }
    let col = if !enabled {
        th::TEXT_FAINT
    } else if hot {
        th::TEXT
    } else {
        th::TEXT_DIM
    };
    p.icon(
        icon,
        r.x + (r.w - th::ICON) / 2,
        r.y + (r.h - th::ICON) / 2,
        th::ICON,
        col,
    );
}

fn view_btn(p: &mut Pen, r: Option<Rect>, icon: Icon, hot: bool, active: bool) {
    let Some(r) = r else { return };
    let bg = if active {
        th::ORANGE_SOFT
    } else if hot {
        th::HOVER
    } else {
        th::PANE
    };
    p.round(r.inset(2), th::RADIUS_SMALL, bg);
    if active {
        p.stroke_round(r.inset(2), th::RADIUS_SMALL, th::ORANGE, 1);
    }
    p.icon(
        icon,
        r.x + (r.w - th::ICON) / 2,
        r.y + (r.h - th::ICON) / 2,
        th::ICON,
        if active {
            th::ORANGE_TEXT
        } else {
            th::TEXT_DIM
        },
    );
}

fn draw_crumbs(app: &App, p: &mut Pen, crumb: Rect, id: PaneId) {
    p.icon(
        Icon::Home,
        crumb.x + 10,
        crumb.y + (crumb.h - 16) / 2,
        16,
        th::TEXT_DIM,
    );
    let plan = app.crumb_plan_with(id, crumb, p.f);
    let base = p.base(crumb, p.m.type_.small);
    for (i, r) in plan.items.iter() {
        if *i == usize::MAX {
            p.round(*r, th::RADIUS_SMALL, th::WINDOW);
            p.text_center(
                p.m.type_.small,
                true,
                r.x + r.w / 2,
                base,
                "…",
                th::TEXT_DIM,
            );
            continue;
        }
        let (label, _) = &plan.segs[*i];
        let hot = app.hover == Hover::Crumb(id, *i);
        if hot {
            p.round(*r, th::RADIUS_SMALL, th::HOVER);
        }
        let last = *i + 1 == plan.segs.len();
        let col = if last { th::TEXT } else { th::TEXT_DIM };
        p.text_fit(p.m.type_.small, last, r.x + 4, base, label, r.w - 8, col);
        if !last {
            p.icon(
                Icon::ChevronRight,
                r.right() + 4,
                crumb.y + (crumb.h - 12) / 2,
                12,
                th::TEXT_FAINT,
            );
        }
    }
    // Per-pane view selector, refresh and sort controls. Narrow panes drop
    // optional controls instead of crushing the breadcrumbs into slivers.
    let show_views = crumb.w >= 300;
    let show_sort = crumb.w >= 220;
    let (list, grid) = app.pane_view_buttons(id, crumb);
    let (refresh, sort) = app.crumb_buttons(id, crumb);
    let dir = app.crumb_dir_button(id, crumb);
    if let Some(t) = app.pane(id).map(|p| p.tab()) {
        if show_views {
            for (btn, icon, on, hover) in [
                (
                    list,
                    Icon::List,
                    t.mode == Mode::Detailed,
                    app.hover == Hover::PaneView(id, false),
                ),
                (
                    grid,
                    Icon::Grid,
                    t.mode == Mode::Thumbs,
                    app.hover == Hover::PaneView(id, true),
                ),
            ] {
                if on {
                    p.round(btn, th::RADIUS_SMALL, th::ORANGE_SOFT);
                } else if hover {
                    p.round(btn, th::RADIUS_SMALL, th::HOVER);
                }
                p.icon(
                    icon,
                    btn.x + (btn.w - 16) / 2,
                    btn.y + (btn.h - 16) / 2,
                    16,
                    if on { th::ORANGE_TEXT } else { th::TEXT_DIM },
                );
            }
        }
        if app.hover == Hover::Refresh(id) {
            p.round(refresh, th::RADIUS_SMALL, th::HOVER);
        }
        p.icon(
            Icon::Refresh,
            refresh.x + (refresh.w - 16) / 2,
            refresh.y + (refresh.h - 16) / 2,
            16,
            th::TEXT_DIM,
        );
        if show_sort {
            if app.hover == Hover::SortLabel(id) {
                p.round(sort, th::RADIUS_SMALL, th::HOVER);
            }
            let label = t.sort.label();
            p.text_fit(
                p.m.type_.small,
                false,
                sort.x + 6,
                p.base(sort, p.m.type_.small),
                label,
                sort.w - 24,
                th::TEXT_DIM,
            );
            p.icon(
                Icon::ChevronDown,
                sort.right() - 16,
                sort.y + (sort.h - 12) / 2,
                12,
                th::TEXT_FAINT,
            );
        }
        let hot_dir = app.hover == Hover::SortDir(id);
        if hot_dir {
            p.round(dir, th::RADIUS_SMALL, th::ORANGE_SOFT);
        }
        p.icon(
            if t.desc { Icon::ChevronDown } else { Icon::Up },
            dir.x + (dir.w - 14) / 2,
            dir.y + (dir.h - 14) / 2,
            14,
            if hot_dir {
                th::ORANGE_TEXT
            } else {
                th::TEXT_DIM
            },
        );
    }
}

// ---------------------------------------------------------------- sidebar

fn draw_sidebar(app: &App, p: &mut Pen) {
    let c = app.chrome();
    let s = c.sidebar;
    p.rect(s, th::PANE);
    p.vline(s.right() - 1, s.y, s.h, th::BORDER);
    let items = app.sidebar_layout();
    let rail = s.w <= th::SIDEBAR_RAIL_W + 8;
    p.clip(s);
    for (i, (r, item)) in items.iter().enumerate() {
        if item.header {
            p.text(
                p.m.type_.tiny,
                true,
                r.x + 4,
                r.bottom() - 4,
                &item.label,
                th::TEXT_FAINT,
            );
            continue;
        }
        let active = app
            .active_tab()
            .map(|t| t.cwd == item.path)
            .unwrap_or(false);
        let hot = app.hover == Hover::Sidebar(i);
        if active {
            p.round(*r, th::RADIUS, th::ORANGE_SOFT);
            p.rect(Rect::new(r.x, r.y + 5, 3, r.h - 10), th::ORANGE);
        } else if hot {
            p.round(*r, th::RADIUS, th::HOVER);
        }
        let col = if !item.exists {
            th::TEXT_FAINT
        } else if active {
            th::ORANGE_TEXT
        } else {
            th::TEXT
        };
        let icon_col = if active {
            th::ORANGE_TEXT
        } else if !item.exists {
            th::TEXT_FAINT
        } else {
            th::TEXT_DIM
        };
        if rail {
            p.icon(
                item.icon,
                r.x + (r.w - 20) / 2,
                r.y + (r.h - 20) / 2,
                20,
                icon_col,
            );
        } else {
            let icon_size = 18;
            p.icon(
                item.icon,
                r.x + 8,
                r.y + (r.h - icon_size) / 2,
                icon_size,
                icon_col,
            );
            p.text_fit(
                p.m.type_.body,
                active,
                r.x + 34,
                p.base(*r, p.m.type_.body),
                &item.label,
                r.w - 42,
                col,
            );
            if active {
                p.circle(r.right() - 14, r.y + r.h / 2, 2, th::ORANGE);
            }
        }
    }
    p.unclip();
    // Subtle thumb only when the sections genuinely overflow.
    let content_h = app.sidebar_content_height();
    let max = (content_h - s.h).max(0);
    if max > 0 {
        let track_h = (s.h - 16).max(1);
        let thumb_h =
            ((track_h as f32 * s.h as f32 / content_h.max(1) as f32) as i32).clamp(24, track_h);
        let pos =
            s.y + 8 + ((track_h - thumb_h) as f32 * app.sidebar_scroll as f32 / max as f32) as i32;
        p.round(
            Rect::new(s.right() - 7, pos, 4, thumb_h),
            2,
            th::BORDER_STRONG,
        );
    }
}

// ---------------------------------------------------------------- pane

fn draw_pane(app: &App, p: &mut Pen, id: PaneId, pr: Rect) {
    let Some(pane) = app.pane(id) else { return };
    let tab = pane.tab();
    let active = id == app.active;
    p.rect(pr, th::PANE);
    p.stroke(
        pr,
        if active { th::ORANGE } else { th::BORDER },
        if active { 2 } else { 1 },
    );
    // Everything a pane draws is clipped to its own rectangle. Right-anchored
    // controls in a narrow right-hand pane must never bleed over the left pane.
    p.clip(pr);

    // Tab strip.
    let strip = app.tab_strip_rect(pr);
    let strip_visible = p.intersects(strip);
    if strip_visible {
        p.rect(strip, th::WINDOW);
        let (tabs, plus) = app.tab_layout_with(id, p.f);
        for (i, (r, close)) in tabs.iter().enumerate() {
            let is_active = i == pane.active;
            let hot = app.hover == Hover::Tab(id, i);
            if is_active {
                p.rect(*r, th::PANE);
                p.fill(r.x, r.y, r.w, 2, th::ORANGE);
                p.vline(r.x, r.y, r.h, th::BORDER);
                p.vline(r.right() - 1, r.y, r.h, th::BORDER);
            } else if hot {
                p.round(*r, th::RADIUS_SMALL, th::HOVER);
            }
            let col = if is_active { th::TEXT } else { th::TEXT_DIM };
            p.icon(
                Icon::Folder,
                r.x + 10,
                r.y + (r.h - 17) / 2,
                17,
                if is_active { th::C_DIR } else { th::TEXT_FAINT },
            );
            let close_w = 24;
            p.text_fit(
                p.m.type_.body,
                is_active,
                r.x + 34,
                p.base(*r, p.m.type_.body),
                &tab_title(&pane.tabs[i]),
                r.w - 40 - close_w,
                col,
            );
            let show_close = is_active || app.hover == Hover::Tab(id, i);
            if show_close {
                let chot = app.hover == Hover::TabClose(id, i);
                if chot {
                    p.round(
                        Rect::new(close.x, close.y, close.w, close.h),
                        th::RADIUS_SMALL,
                        th::HOVER,
                    );
                }
                p.icon(
                    Icon::Close,
                    close.x + 2,
                    close.y + 2,
                    12,
                    if chot { th::TEXT } else { th::TEXT_DIM },
                );
            }
        }
        let hot_plus = app.hover == Hover::NewTab(id);
        p.round(
            plus,
            th::RADIUS_SMALL,
            if hot_plus { th::HOVER } else { th::WINDOW },
        );
        p.icon(
            Icon::Plus,
            plus.x + (plus.w - 14) / 2,
            plus.y + (plus.h - 14) / 2,
            14,
            if hot_plus { th::TEXT } else { th::TEXT_DIM },
        );
        // Explicit textual pane role in addition to the border colour. Active and
        // destination are never communicated by colour alone.
        if let Some((role, chip)) = app.pane_role(id, pr) {
            let (fill, stroke, fg) = if active {
                (th::ORANGE, th::ORANGE, th::SEL_TEXT)
            } else if role == "TARGET →" {
                (th::ORANGE_SOFT, th::ORANGE, th::ORANGE_TEXT)
            } else {
                (th::PANE, th::BORDER, th::TEXT_DIM)
            };
            p.round(chip, th::RADIUS, fill);
            p.stroke_round(chip, th::RADIUS, stroke, 1);
            p.text_center(
                p.m.type_.tiny,
                true,
                chip.x + chip.w / 2,
                p.base(chip, p.m.type_.tiny),
                role,
                fg,
            );
        }
    }
    // Breadcrumb bar.
    let crumb = app.crumb_rect(pr);
    if p.intersects(crumb) {
        p.rect(crumb, th::PANE);
        draw_crumbs(app, p, crumb, id);
        p.hline(crumb.x, crumb.bottom() - 1, crumb.w, th::BORDER);
    }

    let lr = app.list_rect(id);
    let lr_visible = p.intersects(lr);
    if lr_visible {
        p.rect(lr, th::PANE);
        p.unclip();
        p.clip(pr.intersect(lr));
        if let Some(err) = &tab.err {
            draw_state_message(p, lr, Icon::Info, "Cannot open this location", err, th::ERR);
        } else if tab.scanning && tab.len() == 0 {
            p.text_center(
                p.m.type_.body,
                false,
                lr.x + lr.w / 2,
                lr.y + lr.h / 2,
                "Loading…",
                th::TEXT_DIM,
            );
        } else if tab.sort_pending {
            let pct = tab.loaded_meta_count * 100 / tab.meta.len().max(1);
            let label = match tab.sort {
                crate::model::SortKey::Mtime => format!("Sorting by modified time… ({pct}%)"),
                _ => format!("Sorting by size… ({pct}%)"),
            };
            p.text_center(
                p.m.type_.body,
                false,
                lr.x + lr.w / 2,
                lr.y + lr.h / 2,
                &label,
                th::TEXT_DIM,
            );
        } else if tab.len() == 0 {
            if let Some(kind) = &tab.virtual_kind {
                let (title, sub) = match kind {
                    crate::ipc::VirtualLocation::Trash => (
                        "Trash is empty",
                        "Deleted items appear here; Empty Trash clears the home Trash",
                    ),
                    crate::ipc::VirtualLocation::Recent => {
                        ("No recent files", "The desktop recent-files list is empty")
                    }
                    crate::ipc::VirtualLocation::Computer => (
                        "No mounts or devices",
                        "Mounted filesystems and removable devices appear here",
                    ),
                    crate::ipc::VirtualLocation::Network => (
                        "No network locations",
                        "Use Connect to Server to mount a network location",
                    ),
                    crate::ipc::VirtualLocation::Remote(_) => {
                        ("Not connected", "The remote location is not available")
                    }
                };
                draw_state_message(p, lr, Icon::Info, title, sub, th::TEXT_DIM);
            } else {
                let (icon, title, sub) = if !tab.filter.is_empty() {
                    (
                        Icon::Filter,
                        "No items match the filter",
                        "Clear the filter with Escape".to_string(),
                    )
                } else if !tab.show_hidden {
                    let sc = app.shortcut_text(commands::Cmd::ToggleHidden);
                    (
                        Icon::FolderOpen,
                        "This folder is empty",
                        if sc.is_empty() {
                            "Hidden files may be filtered; assign a shortcut or use the menu"
                                .to_string()
                        } else {
                            format!("Hidden files may be filtered — press {sc}")
                        },
                    )
                } else {
                    (
                        Icon::FolderOpen,
                        "This folder is empty",
                        "There is nothing here".to_string(),
                    )
                };
                draw_state_message(p, lr, icon, title, &sub, th::TEXT_DIM);
            }
        } else if tab.is_virtual() {
            draw_virtual_detailed(app, p, id, lr);
        } else {
            match tab.mode {
                Mode::Detailed => draw_detailed(app, p, id, lr),
                Mode::Column => draw_columns(app, p, id, lr),
                Mode::Tree => draw_tree(app, p, id, lr),
                Mode::Thumbs => draw_grid(app, p, id, lr),
            }
        }
        p.unclip();
        p.clip(pr);
    }

    if lr_visible {
        draw_scrollbar(app, p, id, lr);
    }
    if p.intersects(app.pane_footer_rect(id)) {
        draw_pane_footer(app, p, id, pr);
    }
    p.unclip();
}

fn draw_state_message(p: &mut Pen, lr: Rect, icon: Icon, title: &str, sub: &str, col: Px) {
    let cy = lr.y + lr.h / 2 - 16;
    p.icon(icon, lr.x + lr.w / 2 - 16, cy - 44, 32, col);
    p.text_center(p.m.type_.title, true, lr.x + lr.w / 2, cy, title, col);
    p.text_center(
        p.m.type_.small,
        false,
        lr.x + lr.w / 2,
        cy + 22,
        sub,
        th::TEXT_FAINT,
    );
}

fn draw_tree(app: &App, p: &mut Pen, id: PaneId, lr: Rect) {
    let Some(tab) = app.pane(id).map(|pane| pane.tab()) else {
        return;
    };
    p.rect(lr, th::PANE);
    let row_h = p.m.row_h;
    let first = (tab.scroll / row_h.max(1) as i64).max(0) as usize;
    let rows = (lr.h / row_h.max(1)) as usize + 2;
    for (i, row) in tab.tree_rows.iter().enumerate().skip(first).take(rows) {
        let y = lr.y + (i - first) as i32 * row_h;
        if y + row_h <= lr.y || y >= lr.bottom() {
            continue;
        }
        let rr = Rect::new(lr.x, y, lr.w, row_h);
        let cursor = i == tab.tree_sel;
        if cursor {
            p.rect(rr, th::SEL_ROW);
            p.fill(lr.x, y, 3, row_h, th::ORANGE);
        } else if i % 2 == 1 {
            p.rect(rr, th::PANE_ALT);
        }
        let x = lr.x + 8 + row.depth as i32 * 18;
        let is_dir = row.dtype == millscale_io::DT_DIR;
        if is_dir {
            let open = tab.tree_expanded.contains(&row.path);
            p.icon(
                if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                x,
                y + (row_h - 12) / 2,
                12,
                th::TEXT_DIM,
            );
            p.icon(
                if open { Icon::FolderOpen } else { Icon::Folder },
                x + 16,
                y + (row_h - 17) / 2,
                17,
                th::C_DIR,
            );
        } else {
            p.icon(Icon::File, x + 16, y + (row_h - 16) / 2, 16, th::TEXT_FAINT);
        }
        p.text_fit(
            p.m.type_.body,
            cursor,
            x + 40,
            p.base(rr, p.m.type_.body),
            &crate::model::visual_text(&row.name),
            lr.w - (x - lr.x) - 48,
            if cursor {
                th::SEL_TEXT
            } else if is_dir {
                th::C_DIR
            } else {
                th::TEXT
            },
        );
    }
}

fn draw_columns(app: &App, p: &mut Pen, id: PaneId, lr: Rect) {
    let Some(tab) = app.pane(id).map(|pane| pane.tab()) else {
        return;
    };
    let full = app.full_list_rect(id);
    let n = tab.ancestors.len().max(1);
    let col_w = (full.w / (n as i32 + 1)).max(1);
    for i in 0..n {
        let x = full.x + i as i32 * col_w;
        let col = Rect::new(x, full.y, col_w - 1, full.h);
        p.rect(col, th::PANE_ALT);
        p.vline(col.right(), col.y, col.h, th::BORDER);
        let (path, rows) = if let Some((path, rows)) = tab.ancestors.get(i) {
            (path.display().to_string(), rows)
        } else if let Some(rows) = tab.parent_rows.as_ref() {
            (
                tab.cwd
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                rows,
            )
        } else {
            (String::new(), &Vec::new())
        };
        if !path.is_empty() {
            p.text_fit(
                p.m.type_.tiny,
                true,
                col.x + 8,
                col.y + 18,
                &path,
                col.w - 16,
                th::TEXT_FAINT,
            );
        }
        let mut y = col.y + 28;
        for (name, dtype) in rows {
            if y + 23 > col.bottom() {
                break;
            }
            let base = p.base(Rect::new(col.x, y, col.w, 23), p.m.type_.small);
            p.icon(
                if *dtype == 1 {
                    Icon::Folder
                } else {
                    Icon::File
                },
                col.x + 6,
                y + 3,
                16,
                if *dtype == 1 {
                    th::C_DIR
                } else {
                    th::TEXT_FAINT
                },
            );
            p.text_fit(
                p.m.type_.small,
                false,
                col.x + 28,
                base,
                &crate::model::visual_text(name),
                col.w - 34,
                if *dtype == 1 { th::TEXT } else { th::TEXT_DIM },
            );
            y += 23;
        }
    }
    draw_detailed(app, p, id, lr);
}

#[allow(clippy::too_many_arguments)]
fn draw_name(
    p: &mut Pen,
    size: f32,
    bold: bool,
    x: i32,
    base: i32,
    raw: &str,
    max_w: i32,
    color: Px,
    right_align: bool,
) {
    if crate::model::rtl_only(raw) {
        if right_align {
            p.text_shaped_right(size, x + max_w, base, raw, color);
        } else {
            p.text_shaped(size, x, base, raw, color);
        }
    } else if let Some(script) = crate::gfx::complex_script(raw) {
        p.text_shaped_complex(size, x, base, raw, color, script);
    } else {
        let visual = crate::model::visual_text(raw);
        if right_align {
            let shown = ellipsize_around(p, size, &visual, visual.chars().count(), max_w).0;
            let w = p.width(size, bold, &shown);
            p.text(size, bold, x + max_w - w, base, &shown, color);
        } else {
            p.text_fit(size, bold, x, base, &visual, max_w, color);
        }
    }
}

fn draw_virtual_detailed(app: &App, p: &mut Pen, id: PaneId, lr: Rect) {
    let Some(tab) = app.pane(id).map(|pane| pane.tab()) else {
        return;
    };
    let hdr_h = th::COLHDR_H;
    let hdr = Rect::new(lr.x, lr.y, lr.w, hdr_h);
    let body = Rect::new(lr.x, lr.y + hdr_h, lr.w, lr.h - hdr_h);
    let pane_active = id == app.active;
    let row_h = p.m.row_h;
    let first = (tab.scroll / row_h.max(1) as i64).max(0) as i32;
    let rows = (body.h / row_h.max(1)) + 2;
    p.rect(body, th::PANE);

    // Name | Type | Original/Location | Date | Size. The right-hand columns
    // disappear on narrow panes rather than shrinking into slivers.
    let w = lr.w;
    let size_w = if w >= 440 { 88 } else { 0 };
    let date_w = if w >= 600 { 150 } else { 0 };
    let type_w = if w >= 400 { 82 } else { 0 };
    let name_w = ((w - size_w - date_w - type_w) * 2 / 5).clamp(120, 420);
    let detail_w = (w - size_w - date_w - type_w - name_w).max(0);
    let x0 = lr.x;
    let x1 = x0 + name_w;
    let x2 = x1 + type_w;
    let x3 = x2 + detail_w;
    let x4 = x3 + date_w;
    let cols = [
        Rect::new(x0, lr.y, name_w, lr.h),
        Rect::new(x1, lr.y, type_w, lr.h),
        Rect::new(x2, lr.y, detail_w, lr.h),
        Rect::new(x3, lr.y, date_w, lr.h),
        Rect::new(x4, lr.y, size_w, lr.h),
    ];
    let detail_label = match &tab.virtual_kind {
        Some(crate::ipc::VirtualLocation::Trash) => "Original location",
        Some(crate::ipc::VirtualLocation::Computer) => "Mount",
        Some(crate::ipc::VirtualLocation::Network) => "Location",
        Some(crate::ipc::VirtualLocation::Recent) => "Path",
        Some(crate::ipc::VirtualLocation::Remote(_)) => "Location",
        None => "Location",
    };
    let date_label = match &tab.virtual_kind {
        Some(crate::ipc::VirtualLocation::Trash) => "Deleted",
        Some(crate::ipc::VirtualLocation::Recent) => "Modified",
        _ => "Date",
    };

    for row in first..first + rows {
        let y = body.y + row * row_h - tab.scroll as i32;
        if y + row_h <= body.y || y >= body.bottom() {
            continue;
        }
        let item = row as usize;
        if item >= tab.len() {
            break;
        }
        let Some(row_data) = tab.virtual_row(item) else {
            continue;
        };
        let e = tab.entry(item);
        let selected = tab.selected.contains(&e);
        let cursor = item == tab.sel;
        let hovered = app.hover == Hover::Row(tab.key, item);
        let rr = Rect::new(body.x, y, body.w, row_h);
        if cursor {
            p.rect(
                rr,
                if pane_active {
                    th::SEL_ROW
                } else {
                    th::SEL_MUTED
                },
            );
            p.fill(body.x, y, 3, row_h, th::ORANGE);
        } else if selected {
            p.rect(rr, th::ORANGE_SOFT);
            p.fill(body.x, y, 2, row_h, th::ORANGE);
        } else if hovered {
            p.rect(rr, th::HOVER);
        } else if row % 2 == 1 {
            p.rect(rr, th::PANE_ALT);
        }
        let sel_fg = if pane_active {
            th::SEL_TEXT
        } else {
            th::SEL_MUTED_TEXT
        };
        let fg = if cursor {
            sel_fg
        } else if row_data.is_dir {
            th::C_DIR
        } else {
            th::TEXT
        };
        let dim = if cursor && selected {
            sel_fg
        } else {
            th::TEXT_DIM
        };
        let drive = matches!(
            row_data.item,
            VirtualItem::Computer { .. } | VirtualItem::Network { .. }
        );
        let (icon, icon_col) = if drive {
            (Icon::Drive, th::TEXT_DIM)
        } else {
            ic::kind_icon(row_data.is_dir, false, tab.ext(item))
        };
        let icon_col = if cursor && selected { sel_fg } else { icon_col };
        let ib = y + (row_h - 18) / 2;
        p.icon(icon, body.x + 10, ib, 18, icon_col);
        let base = p.base(rr, p.m.type_.body);
        draw_name(
            p,
            p.m.type_.body,
            cursor,
            cols[0].x + 38,
            base,
            &tab.display_name(item),
            (cols[0].w - 48).max(1),
            fg,
            app.rtl_layout(),
        );
        if cols[1].w > 0 {
            p.text_fit(
                p.m.type_.small,
                false,
                cols[1].x + 8,
                base,
                &row_data.kind_label,
                (cols[1].w - 14).max(1),
                dim,
            );
        }
        if cols[2].w > 0 {
            p.text_fit(
                p.m.type_.small,
                false,
                cols[2].x + 8,
                base,
                &row_data.detail,
                (cols[2].w - 14).max(1),
                dim,
            );
        }
        if cols[3].w > 0 {
            p.text_right_fit(
                p.m.type_.small,
                false,
                cols[3].right() - 10,
                base,
                &row_data.date,
                (cols[3].w - 16).max(1),
                dim,
            );
        }
        if cols[4].w > 0 {
            let size = if row_data.size == 0 {
                "—".to_string()
            } else {
                fmt_size(row_data.size)
            };
            p.text_right_fit(
                p.m.type_.small,
                false,
                cols[4].right() - 10,
                base,
                &size,
                (cols[4].w - 16).max(1),
                dim,
            );
        }
    }

    p.rect(hdr, th::PANE_ALT);
    p.hline(hdr.x, hdr.bottom() - 1, hdr.w, th::BORDER);
    let sort = tab.sort;
    let arrow = if tab.desc { "↓" } else { "↑" };
    let base = p.base(hdr, p.m.type_.small);
    let label = |name: &str, key: SortKey| -> String {
        if sort == key {
            format!("{name} {arrow}")
        } else {
            name.to_string()
        }
    };
    p.text_fit(
        p.m.type_.small,
        sort == SortKey::Name,
        cols[0].x + 38,
        base,
        &label("Name", SortKey::Name),
        (cols[0].w - 48).max(1),
        if sort == SortKey::Name {
            th::TEXT
        } else {
            th::TEXT_DIM
        },
    );
    if cols[1].w > 0 {
        p.text_fit(
            p.m.type_.small,
            sort == SortKey::Type,
            cols[1].x + 8,
            base,
            &label("Type", SortKey::Type),
            (cols[1].w - 14).max(1),
            if sort == SortKey::Type {
                th::TEXT
            } else {
                th::TEXT_DIM
            },
        );
    }
    if cols[2].w > 0 {
        p.text_fit(
            p.m.type_.small,
            false,
            cols[2].x + 8,
            base,
            detail_label,
            (cols[2].w - 14).max(1),
            th::TEXT_DIM,
        );
    }
    if cols[3].w > 0 {
        p.text_right_fit(
            p.m.type_.small,
            sort == SortKey::Mtime,
            cols[3].right() - 10,
            base,
            &label(date_label, SortKey::Mtime),
            (cols[3].w - 16).max(1),
            if sort == SortKey::Mtime {
                th::TEXT
            } else {
                th::TEXT_DIM
            },
        );
    }
    if cols[4].w > 0 {
        p.text_right_fit(
            p.m.type_.small,
            sort == SortKey::Size,
            cols[4].right() - 10,
            base,
            &label("Size", SortKey::Size),
            (cols[4].w - 16).max(1),
            if sort == SortKey::Size {
                th::TEXT
            } else {
                th::TEXT_DIM
            },
        );
    }
}

fn draw_detailed(app: &App, p: &mut Pen, id: PaneId, lr: Rect) {
    let Some(tab) = app.pane(id).map(|p| p.tab()) else {
        return;
    };
    let cols = app.detail_columns(tab, lr);
    let hdr_h = th::COLHDR_H;
    let hdr = Rect::new(lr.x, lr.y, lr.w, hdr_h);

    let body = Rect::new(lr.x, lr.y + hdr_h, lr.w, lr.h - hdr_h);
    let dim = th::TEXT_FAINT;
    let pane_active = id == app.active;
    let row_h = p.m.row_h;
    let grouping = tab.group_by != crate::model::GroupBy::None;
    let gutter = if grouping { 88 } else { 0 };
    let first = (tab.scroll / row_h.max(1) as i64).max(0) as i32;
    let rows = (body.h / row_h.max(1)) + 2;
    p.rect(body, th::PANE);
    for row in first..first + rows {
        let y = body.y + row * row_h - tab.scroll as i32;
        if y + row_h <= body.y || y >= body.bottom() {
            continue;
        }
        let item = row as usize;
        if item >= tab.len() {
            break;
        }
        let e = tab.entry(item) as usize;
        let m = tab.meta.get(e).copied().unwrap_or_default();
        let selected = tab.selected.contains(&(e as u32));
        let cursor = item == tab.sel;
        let hovered = app.hover == Hover::Row(tab.key, item);
        let rr = Rect::new(body.x, y, body.w, row_h);
        if cursor {
            p.rect(
                rr,
                if pane_active {
                    th::SEL_ROW
                } else {
                    th::SEL_MUTED
                },
            );
            p.fill(body.x, y, 3, row_h, th::ORANGE);
        } else if selected {
            p.rect(rr, th::ORANGE_SOFT);
            p.fill(body.x, y, 2, row_h, th::ORANGE);
        } else if hovered {
            p.rect(rr, th::HOVER);
        } else if row % 2 == 1 {
            p.rect(rr, th::PANE_ALT);
        }
        let sel_fg = if pane_active {
            th::SEL_TEXT
        } else {
            th::SEL_MUTED_TEXT
        };
        let fg = if cursor {
            sel_fg
        } else if tab.dtype(item) == millscale_io::DT_DIR {
            th::C_DIR
        } else if tab.dtype(item) == millscale_io::DT_LNK {
            th::C_LINK
        } else {
            th::TEXT
        };
        let dim = if cursor && selected {
            sel_fg
        } else {
            th::TEXT_DIM
        };
        let (icon, icon_col) = ic::kind_icon(
            tab.is_dir(item),
            tab.dtype(item) == millscale_io::DT_LNK,
            tab.ext(item),
        );
        let icon_col = if cursor && selected { sel_fg } else { icon_col };
        if grouping {
            p.vline(body.x + gutter, y, row_h, th::BORDER);
            if let Some(label) = tab.group_at(item) {
                p.fill(body.x + 4, y + 2, gutter - 8, row_h - 4, th::PANE_ALT);
                p.text_fit(
                    p.m.type_.tiny,
                    true,
                    body.x + 8,
                    p.base(rr, p.m.type_.tiny),
                    label,
                    gutter - 16,
                    th::ORANGE_TEXT,
                );
            }
        }
        let ib = y + (row_h - 18) / 2;
        p.icon(icon, body.x + 10 + gutter, ib, 18, icon_col);
        let base = p.base(rr, p.m.type_.body);
        draw_name(
            p,
            p.m.type_.body,
            cursor,
            cols[0].x + 38 + gutter,
            base,
            &tab.display_name(item),
            (cols[0].w - 48 - gutter).max(1),
            fg,
            app.rtl_layout(),
        );
        let is_dir = tab.is_dir(item);
        let known = m.loaded && !m.err;
        let size_s = if !known {
            "…".to_string()
        } else if is_dir {
            "—".to_string()
        } else {
            fmt_size(m.size)
        };
        if cols[1].w > 0 {
            p.text_right_fit(
                p.m.type_.small,
                false,
                cols[1].right() - 14,
                base,
                &size_s,
                (cols[1].w - 18).max(1),
                dim,
            );
        }
        if cols[2].w > 0 {
            let tl = type_label(tab.dtype(item), tab.ext(item));
            p.text_fit(
                p.m.type_.small,
                false,
                cols[2].x + 12,
                base,
                &tl,
                cols[2].w - 20,
                dim,
            );
        }
        if cols[3].w > 0 {
            let date = if m.loaded {
                fmt_time(m.mtime)
            } else {
                "…".into()
            };
            p.text_right_fit(
                p.m.type_.small,
                false,
                cols[3].right() - 14,
                base,
                &date,
                (cols[3].w - 18).max(1),
                dim,
            );
        }
    }
    // Draw the column header last so a partially visible first row can never
    // paint over it. The header is a fixed overlay onto the scrolling body.
    draw_detailed_header(p, tab, &cols, hdr);
    let _ = dim;
}

fn draw_detailed_header(p: &mut Pen, tab: &Tab, cols: &[Rect; 4], hdr: Rect) {
    p.rect(hdr, th::PANE_ALT);
    p.hline(hdr.x, hdr.bottom() - 1, hdr.w, th::BORDER);
    let sort = tab.sort;
    let arrow = if tab.desc { "↓" } else { "↑" };
    let base = p.base(hdr, p.m.type_.small);
    let label = |name: &str, key: SortKey| -> String {
        if sort == key {
            format!("{name} {arrow}")
        } else {
            name.to_string()
        }
    };
    p.text_fit(
        p.m.type_.small,
        sort == SortKey::Name,
        cols[0].x + 38,
        base,
        &label("Name", SortKey::Name),
        (cols[0].w - 48).max(1),
        if sort == SortKey::Name {
            th::TEXT
        } else {
            th::TEXT_DIM
        },
    );
    if cols[1].w > 0 {
        p.text_right_fit(
            p.m.type_.small,
            sort == SortKey::Size,
            cols[1].right() - 14,
            base,
            &label("Size", SortKey::Size),
            (cols[1].w - 18).max(1),
            if sort == SortKey::Size {
                th::TEXT
            } else {
                th::TEXT_DIM
            },
        );
    }
    if cols[2].w > 0 {
        p.text_fit(
            p.m.type_.small,
            sort == SortKey::Type,
            cols[2].x + 12,
            base,
            &label("Type", SortKey::Type),
            (cols[2].w - 16).max(1),
            if sort == SortKey::Type {
                th::TEXT
            } else {
                th::TEXT_DIM
            },
        );
    }
    if cols[3].w > 0 {
        p.text_right_fit(
            p.m.type_.small,
            sort == SortKey::Mtime,
            cols[3].right() - 14,
            base,
            &label("Modified", SortKey::Mtime),
            (cols[3].w - 18).max(1),
            if sort == SortKey::Mtime {
                th::TEXT
            } else {
                th::TEXT_DIM
            },
        );
    }
    for c in cols.iter().take(3) {
        if c.w > 0 {
            p.vline(c.right() - 1, hdr.y + 6, hdr.h - 12, th::BORDER);
        }
    }
}

fn draw_grid(app: &App, p: &mut Pen, id: PaneId, lr: Rect) {
    let Some(tab) = app.pane(id).map(|p| p.tab()) else {
        return;
    };
    let (cols, cell_w, cell_h) = app.cell_metrics(tab, lr);
    let img_h = tab.thumb_h;
    p.rect(lr, th::PANE);
    let grouped = tab.group_by != crate::model::GroupBy::None;
    let (cells, headers) = if grouped {
        app.grid_group_placements(tab, cols, cell_h, tab.scroll, lr)
    } else {
        let first = (tab.scroll / cell_h.max(1) as i64).max(0) as i32;
        let rows = (lr.h / cell_h.max(1)) + 2;
        let mut cells = Vec::new();
        for row in first..first + rows {
            let y = lr.y + row * cell_h - tab.scroll as i32;
            if y + cell_h <= lr.y || y >= lr.bottom() {
                continue;
            }
            for col in 0..cols {
                let item = row as usize * cols + col;
                if item >= tab.len() {
                    break;
                }
                cells.push((item, lr.x + col as i32 * cell_w, y));
            }
        }
        (cells, Vec::new())
    };
    for (y, label) in headers {
        if y + 24 <= lr.y || y >= lr.bottom() {
            continue;
        }
        p.fill(lr.x, y, lr.w, 24, th::PANE_ALT);
        p.hline(lr.x, y + 23, lr.w, th::BORDER);
        p.text_fit(
            p.m.type_.tiny,
            true,
            lr.x + 8,
            p.base(Rect::new(lr.x, y, lr.w, 24), p.m.type_.tiny),
            &label,
            lr.w - 16,
            th::ORANGE_TEXT,
        );
    }
    for (item, x, y) in cells {
        let e = tab.entry(item) as usize;
        let m = tab.meta.get(e).copied().unwrap_or_default();
        let cell = Rect::new(x + 4, y + 4, cell_w - 8, cell_h - 8);
        let pane_active = id == app.active;
        let cursor = item == tab.sel;
        let selected = tab.selected.contains(&(e as u32));
        let hovered = app.hover == Hover::Cell(tab.key, item);
        if cursor {
            p.round(cell, th::RADIUS, th::SEL_ROW);
            p.stroke_round(
                cell,
                th::RADIUS,
                if pane_active {
                    th::ORANGE
                } else {
                    th::BORDER_STRONG
                },
                1,
            );
        } else if selected {
            p.round(cell, th::RADIUS, th::ORANGE_SOFT);
            p.stroke_round(cell, th::RADIUS, th::ORANGE, 1);
        } else if hovered {
            p.round(cell, th::RADIUS, th::HOVER);
            p.stroke_round(cell, th::RADIUS, th::BORDER_STRONG, 1);
        }
        let img = Rect::new(cell.x + 6, cell.y + 6, cell.w - 12, img_h);
        p.round(img, th::RADIUS_SMALL, th::WINDOW);
        p.stroke_round(img, th::RADIUS_SMALL, th::BORDER, 1);
        let is_dir = tab.is_dir(item);
        let is_link = tab.dtype(item) == millscale_io::DT_LNK;
        let thumb = if is_link { None } else { tab.thumb_px(e) };
        let ext = tab.ext(item);
        let kind = if is_link {
            None
        } else {
            media_kind(&ext.to_ascii_lowercase())
        };
        match thumb {
            Some((px, w, h)) => {
                // The decode may be larger than the logical box when the
                // display scale requires extra pixels. Fit it down into the
                // slot rather than clipping or ignoring the scale.
                let (sw, sh) = p.image_size(*w, *h);
                let scale = (img.w as f32 / sw.max(1) as f32)
                    .min(img.h as f32 / sh.max(1) as f32)
                    .min(1.0);
                let dw = (sw as f32 * scale).round().max(1.0) as i32;
                let dh = (sh as f32 * scale).round().max(1.0) as i32;
                let bx = img.x + (img.w - dw) / 2;
                let by = img.y + (img.h - dh) / 2;
                p.blit_scaled(bx, by, dw, dh, px, *w, *h);
            }
            None => {
                let (label, col) = if is_link {
                    ("Link", th::C_LINK)
                } else if is_dir {
                    ("Folder", th::C_DIR)
                } else if kind.is_none() {
                    ("File", th::TEXT_FAINT)
                } else if (kind == Some(0) && !app.cfg.images)
                    || (kind == Some(1) && !app.cfg.videos)
                {
                    ("Thumbnails off", th::TEXT_FAINT)
                } else {
                    match tab.thumbs.get(e) {
                        Some(ThumbState::Queued) | Some(ThumbState::Ready) => {
                            ("Decoding…", th::TEXT_FAINT)
                        }
                        _ => {
                            let r = tab.reason(e);
                            if r != 0 {
                                ("Unavailable", th::WARN)
                            } else {
                                ("File", th::TEXT_FAINT)
                            }
                        }
                    }
                };
                if is_dir {
                    p.icon(
                        Icon::Folder,
                        img.x + (img.w - 54) / 2,
                        img.y + (img.h - 54) / 2,
                        54,
                        th::C_DIR,
                    );
                } else if kind.is_none() {
                    p.icon(
                        Icon::File,
                        img.x + (img.w - 42) / 2,
                        img.y + (img.h - 42) / 2,
                        42,
                        th::TEXT_FAINT,
                    );
                } else {
                    let (icon, ic_col) = if kind == Some(1) {
                        (Icon::Video, th::C_VIDEO)
                    } else {
                        (Icon::Image, th::C_IMAGE)
                    };
                    p.icon(
                        icon,
                        img.x + (img.w - 34) / 2,
                        img.y + (img.h - 34) / 2 - 10,
                        34,
                        ic_col,
                    );
                    p.text_center(
                        p.m.type_.tiny,
                        label != "Decoding…",
                        img.x + img.w / 2,
                        img.y + img.h / 2 + 28,
                        label,
                        col,
                    );
                }
            }
        }
        // Duration badge, bottom-right so it does not cover the caption.
        let dur = tab.duration_ms(e);
        if dur > 0 && thumb.is_some() {
            let label = fmt_duration(dur);
            let tw = p.width(p.m.type_.tiny, true, &label) + 22;
            let bad = Rect::new(img.right() - tw - 6, img.bottom() - 21, tw, 16);
            p.round(bad, th::RADIUS_SMALL, th::WINDOW);
            p.icon(Icon::Video, bad.x + 5, bad.y + 3, 10, th::TEXT);
            p.text(
                p.m.type_.tiny,
                true,
                bad.x + 18,
                bad.y + 12,
                &label,
                th::TEXT,
            );
        }
        let name_base = cell.y + img_h + 22;
        let fg = if cursor {
            th::SEL_TEXT
        } else if is_link {
            th::C_LINK
        } else if is_dir {
            th::C_DIR
        } else {
            th::TEXT
        };
        draw_name(
            p,
            p.m.type_.small,
            cursor,
            cell.x + 6,
            name_base,
            &tab.display_name(item),
            cell.w - 12,
            fg,
            app.rtl_layout(),
        );
        let meta_base = name_base + 16;
        let reason = tab.reason(e);
        let meta = if reason != 0 {
            app.reason_text(reason).to_string()
        } else if m.loaded && !m.err && !is_dir {
            if kind == Some(1) {
                let dims = tab.src_dims(e);
                if dims.0 > 0 {
                    format!("{} · {}×{}", fmt_size(m.size), dims.0, dims.1)
                } else {
                    fmt_size(m.size)
                }
            } else {
                fmt_size(m.size)
            }
        } else if is_dir {
            "Folder".into()
        } else {
            "…".into()
        };
        p.text_fit(
            p.m.type_.tiny,
            false,
            cell.x + 6,
            meta_base,
            &meta,
            cell.w - 12,
            if cursor { th::SEL_TEXT } else { th::TEXT_FAINT },
        );
    }
    let preview = app.preview_pane_rect(id);
    if preview.w > 0 {
        draw_preview_pane(app, p, id, preview);
    }
}

fn draw_preview_pane(app: &App, p: &mut Pen, id: PaneId, r: Rect) {
    let Some(tab) = app.pane(id).map(|pane| pane.tab()) else {
        return;
    };
    p.rect(r, th::PANE);
    p.stroke(r, th::BORDER, 1);
    p.text(
        p.m.type_.tiny,
        true,
        r.x + 10,
        r.y + 18,
        "PREVIEW",
        th::TEXT_FAINT,
    );
    if tab.len() == 0 {
        p.text_center(
            p.m.type_.small,
            false,
            r.x + r.w / 2,
            r.y + r.h / 2,
            "Nothing selected",
            th::TEXT_DIM,
        );
        return;
    }
    let pos = tab.sel.min(tab.len() - 1);
    let e = tab.entry(pos);
    let ei = e as usize;
    let img = Rect::new(r.x + 10, r.y + 30, r.w - 20, (r.h * 44 / 100).max(72));
    p.round(img, th::RADIUS, th::WINDOW);
    p.stroke_round(img, th::RADIUS, th::BORDER, 1);
    if let Some((px, tw, th)) = tab.thumb_px(ei) {
        let (twl, thl) = p.image_size(*tw, *th);
        let scale = (img.w as f64 / twl as f64)
            .min(img.h as f64 / thl as f64)
            .min(1.0);
        let dw = (twl as f64 * scale).round().max(1.0) as i32;
        let dh = (thl as f64 * scale).round().max(1.0) as i32;
        p.blit_scaled(
            img.x + (img.w - dw) / 2,
            img.y + (img.h - dh) / 2,
            dw,
            dh,
            px.as_slice(),
            *tw,
            *th,
        );
    } else {
        let (icon, _) = ic::kind_icon(
            tab.is_dir(pos),
            tab.dtype(pos) == millscale_io::DT_LNK,
            tab.ext(pos),
        );
        p.icon(
            icon,
            img.x + img.w / 2 - 28,
            img.y + img.h / 2 - 28,
            56,
            th::C_DOC,
        );
    }
    let mut y = img.bottom() + 22;
    draw_name(
        p,
        p.m.type_.body,
        true,
        r.x + 10,
        y,
        &tab.display_name(pos),
        r.w - 20,
        th::TEXT,
        app.rtl_layout(),
    );
    y += 22;
    let m = tab.meta.get(ei).copied().unwrap_or_default();
    let rows = [
        ("Type", type_label(tab.dtype(pos), tab.ext(pos))),
        (
            "Size",
            if m.loaded {
                fmt_size(m.size)
            } else {
                "…".into()
            },
        ),
        (
            "Modified",
            if m.loaded {
                fmt_time(m.mtime)
            } else {
                "…".into()
            },
        ),
    ];
    for (k, v) in rows {
        if y > r.bottom() - 70 {
            break;
        }
        p.text(p.m.type_.tiny, false, r.x + 10, y, k, th::TEXT_FAINT);
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 10,
            y + 15,
            &v,
            r.w - 20,
            th::TEXT,
        );
        y += 38;
    }
    p.text_fit(
        p.m.type_.tiny,
        false,
        r.x + 10,
        r.bottom() - 22,
        &tab.source_path(pos)
            .unwrap_or_default()
            .display()
            .to_string(),
        r.w - 20,
        th::TEXT_FAINT,
    );
}

fn draw_scrollbar(app: &App, p: &mut Pen, id: PaneId, lr: Rect) {
    let Some((track, thumb)) = app.scrollbar_parts(id, lr) else {
        return;
    };
    let hot = app.hover == Hover::Scrollbar(id);
    p.round(track, th::RADIUS_SMALL, th::ELEVATED);
    p.round(
        thumb,
        th::RADIUS_SMALL,
        if hot { th::ORANGE } else { th::TEXT_FAINT },
    );
}

fn draw_pane_footer(app: &App, p: &mut Pen, id: PaneId, pr: Rect) {
    let Some(tab) = app.pane(id).map(|p| p.tab()) else {
        return;
    };
    let f = app.pane_footer_rect(id);
    p.rect(f, th::PANE_ALT);
    p.hline(f.x, f.y, f.w, th::BORDER);
    let base = p.base(f, p.m.type_.small);
    let mut left = crate::i18n::items(&app.cfg.language, tab.len());
    if !tab.filter.is_empty() {
        left.push_str(&format!(
            " · {} \"{}\"",
            crate::i18n::tr(&app.cfg.language, "filter"),
            tab.filter
        ));
    }
    if !tab.selected.is_empty() {
        let n = tab.selected.len();
        left.push_str(&format!(
            " · {}",
            crate::i18n::selected(&app.cfg.language, n)
        ));
        let bytes = tab.selected_bytes();
        if bytes > 0 {
            left.push_str(&format!(" ({})", fmt_size(bytes)));
        }
    }
    if tab.scanning {
        left.push_str(&format!(
            " · {}",
            crate::i18n::tr(&app.cfg.language, "scanning…")
        ));
    }
    let show_slider = tab.mode == Mode::Thumbs && f.w >= 120;
    let right_w = if tab.mode == Mode::Thumbs {
        if show_slider { 196 } else { 0 }
    } else if f.w < 240 {
        0
    } else {
        let sort = format!(
            "sort: {} {}",
            tab.sort.label(),
            if tab.desc { "↓" } else { "↑" }
        );
        let sw = p.width(p.m.type_.tiny, false, &sort);
        p.text(
            p.m.type_.tiny,
            false,
            f.right() - 8 - sw,
            base,
            &sort,
            th::TEXT_FAINT,
        );
        sw + 24
    };
    p.text_fit(
        p.m.type_.small,
        false,
        f.x + 12,
        base,
        &left,
        f.w - right_w - 24,
        th::TEXT_DIM,
    );
    if show_slider {
        let track = app.thumb_slider_rect(id);
        let label = tab.thumb.short();
        p.text(
            p.m.type_.tiny,
            true,
            track.right() + 8,
            base,
            label,
            if app.hover == Hover::ThumbSlider(id) {
                th::ORANGE_TEXT
            } else {
                th::TEXT_DIM
            },
        );
        p.round(track, th::RADIUS, th::PANE);
        p.stroke_round(track, th::RADIUS, th::BORDER, 1);
        let f = ((tab.thumb_h - th::THUMB_MIN) as f32
            / (th::THUMB_MAX - th::THUMB_MIN).max(1) as f32)
            .clamp(0.0, 1.0);
        let kx = track.x + 8 + ((track.w - 16) as f32 * f) as i32;
        p.fill(
            track.x + 8,
            track.y + track.h / 2,
            (kx - track.x - 8).max(0),
            2,
            th::ORANGE,
        );
        p.circle(kx, track.y + track.h / 2, 6, th::TEXT);
        let _ = pr;
    }
}

// ---------------------------------------------------------------- status / fkeys

fn draw_status(app: &App, p: &mut Pen) {
    let c = app.chrome();
    let r = c.status;
    p.rect(r, th::WINDOW);
    p.hline(r.x, r.y, r.w, th::BORDER);
    let base = p.base(r, p.m.type_.small);
    let target = app
        .pane(app.target)
        .map(|p| tab_title(p.tab()))
        .unwrap_or_default();
    let tchip = if app.target != app.active {
        format!("→ {target}")
    } else {
        format!("{target} (target)")
    };
    let tpack_w = p.width(p.m.type_.small, false, &tchip) + 20;
    let diag = if app.content.queue_len() > 0 {
        if crate::i18n::normalize(&app.cfg.language) == "de" {
            format!(
                "{} · {} {}",
                crate::i18n::tr(&app.cfg.language, "working"),
                app.content.queue_len(),
                crate::i18n::tr(&app.cfg.language, "queued")
            )
        } else {
            format!("working · {} queued", app.content.queue_len())
        }
    } else {
        crate::i18n::tr(&app.cfg.language, "idle")
    };
    let dw = p.width(p.m.type_.small, false, &diag) + 26;
    let rtl = app.rtl_layout();
    let dr = if rtl {
        Rect::new(r.x + 8, r.y + 3, dw, r.h - 6)
    } else {
        Rect::new(r.right() - dw - 8, r.y + 3, dw, r.h - 6)
    };
    let tchip_r = if rtl {
        Rect::new(dr.right() + 12, r.y + 3, tpack_w, r.h - 6)
    } else {
        Rect::new(dr.x - tpack_w - 12, r.y + 3, tpack_w, r.h - 6)
    };
    p.round(
        tchip_r,
        th::RADIUS,
        if app.target != app.active {
            th::ORANGE_SOFT
        } else {
            th::PANE
        },
    );
    p.text_center(
        p.m.type_.tiny,
        app.target != app.active,
        tchip_r.x + tchip_r.w / 2,
        p.base(tchip_r, p.m.type_.tiny),
        &tchip,
        if app.target != app.active {
            th::ORANGE_TEXT
        } else {
            th::TEXT_FAINT
        },
    );
    if app.hover == Hover::Diagnostics {
        p.round(dr, th::RADIUS, th::HOVER);
    }
    p.circle(
        dr.x + 12,
        r.y + r.h / 2,
        3,
        if app.content.queue_len() > 0 {
            th::ORANGE
        } else {
            th::OK
        },
    );
    p.text(p.m.type_.small, false, dr.x + 20, base, &diag, th::TEXT_DIM);

    if let Some((text, err)) = app.status_text() {
        if rtl {
            let right = r.right() - 12;
            let maxw = (right - tchip_r.right() - 12).max(1);
            let shown = ellipsize_around(p, p.m.type_.small, &text, text.chars().count(), maxw).0;
            let w = p.width(p.m.type_.small, false, &shown);
            p.text(
                p.m.type_.small,
                false,
                right - w,
                base,
                &shown,
                if err { th::ERR } else { th::TEXT },
            );
        } else {
            p.text_fit(
                p.m.type_.small,
                false,
                r.x + 12,
                base,
                &text,
                tchip_r.x - r.x - 30,
                if err { th::ERR } else { th::TEXT },
            );
        }
    } else if let Some(tab) = app.active_tab() {
        let info = if tab.len() > 0 {
            let item = tab.sel.min(tab.len() - 1);
            let kind = if tab.is_dir(item) { "folder" } else { "file" };
            format!(
                "{}  ·  {}  ·  {}",
                tab.display_name(item),
                kind,
                tab.cwd.display()
            )
        } else if let Some(err) = &tab.err {
            err.clone()
        } else {
            tab.cwd.display().to_string()
        };
        if rtl {
            let right = r.right() - 12;
            let maxw = (right - tchip_r.right() - 12).max(1);
            let shown = ellipsize_around(p, p.m.type_.small, &info, info.chars().count(), maxw).0;
            let w = p.width(p.m.type_.small, false, &shown);
            p.text(
                p.m.type_.small,
                false,
                right - w,
                base,
                &shown,
                if tab.err.is_some() {
                    th::ERR
                } else {
                    th::TEXT_DIM
                },
            );
        } else {
            p.text_fit(
                p.m.type_.small,
                false,
                r.x + 12,
                base,
                &info,
                tchip_r.x - r.x - 30,
                if tab.err.is_some() {
                    th::ERR
                } else {
                    th::TEXT_DIM
                },
            );
        }
    }
}

fn draw_fkeys(app: &App, p: &mut Pen) {
    let c = app.chrome();
    let r = c.fkeys;
    p.rect(r, th::WINDOW);
    p.hline(r.x, r.y, r.w, th::BORDER);
    for (br, num) in app.fkey_rects() {
        let Some(cmd) = app.fkey_command(num) else {
            continue;
        };
        let meta = commands::command(cmd);
        let disabled = app.command_reason(cmd).is_some();
        let hot = app.hover == Hover::Fkey(num);
        p.round(
            br,
            th::RADIUS,
            if hot && !disabled {
                th::HOVER
            } else {
                th::ELEVATED
            },
        );
        p.stroke_round(
            br,
            th::RADIUS,
            if hot { th::BORDER_STRONG } else { th::BORDER },
            1,
        );
        let key = format!("F{num}");
        let key_col = if disabled {
            th::TEXT_FAINT
        } else {
            th::ORANGE_TEXT
        };
        let label_col = if disabled { th::TEXT_FAINT } else { th::TEXT };
        let key_w = p.width(p.m.type_.small, true, &key);
        if br.w >= 112 {
            p.icon(
                command_icon(cmd),
                br.x + 12,
                br.y + (br.h - 18) / 2,
                18,
                if disabled {
                    th::TEXT_FAINT
                } else {
                    th::TEXT_DIM
                },
            );
            p.text(
                p.m.type_.small,
                true,
                br.x + 38,
                p.base(br, p.m.type_.small),
                &key,
                key_col,
            );
            p.text_fit(
                p.m.type_.small,
                false,
                br.x + 38 + key_w + 8,
                p.base(br, p.m.type_.small),
                meta.short_label(),
                br.w - 52 - key_w,
                label_col,
            );
        } else if br.w >= 68 {
            p.text(
                p.m.type_.small,
                true,
                br.x + 8,
                p.base(br, p.m.type_.small),
                &key,
                key_col,
            );
            p.text_fit(
                p.m.type_.small,
                false,
                br.x + 8 + key_w + 6,
                p.base(br, p.m.type_.small),
                meta.short_label(),
                br.w - 18 - key_w,
                label_col,
            );
        } else {
            p.text_center(
                p.m.type_.small,
                true,
                br.x + br.w / 2,
                p.base(br, p.m.type_.small),
                &key,
                key_col,
            );
        }
    }
}

fn command_icon(cmd: commands::Cmd) -> Icon {
    use commands::Cmd::*;
    match cmd {
        Help => Icon::Help,
        Rename | BatchRename => Icon::Edit,
        Viewer | QuickLook => Icon::Eye,
        Edit => Icon::Edit,
        Copy | CopyPath => Icon::Copy,
        Move | ManageOpenWith => Icon::Move,
        NewFolder => Icon::Plus,
        Trash | OpenTrash | RestoreTrash | RestoreTrashTo | EmptyTrash => Icon::Trash,
        AddNetworkLocation
        | ConnectServer
        | DisconnectServer
        | RemoveNetworkLocation
        | MountDevice
        | UnmountDevice
        | EjectDevice => Icon::Drive,
        CompressZip | CompressTarGz | CompressTarZst | ExtractArchive | ListArchive => {
            Icon::Archive
        }
        RunCustomAction => Icon::Terminal,
        Terminal => Icon::Terminal,
        Menu => Icon::Menu,
        Open => Icon::FolderOpen,
        NextPane | PrevPane | LayoutDualH => Icon::SplitH,
        Parent => Icon::Up,
        Back => Icon::Back,
        Forward => Icon::Forward,
        ViewList => Icon::List,
        ViewGrid | LayoutQuad => Icon::Grid,
        Palette => Icon::Palette,
        PathEdit => Icon::Folder,
        Filter => Icon::Filter,
        FindFiles => Icon::Search,
        Settings => Icon::Settings,
        NewTab => Icon::Plus,
        CloseTab | Dismiss => Icon::Close,
        SelectAll => Icon::Check,
        ToggleHidden | TogglePreviewPane => Icon::Eye,
        CycleLanguage => Icon::Palette,
        ViewColumns => Icon::Columns,
        ViewTree => Icon::List,
        CycleGroupBy => Icon::Columns,
        Refresh => Icon::Refresh,
        Properties | ToggleDiagnostics | About => Icon::Info,
        ToggleSidebar => Icon::Columns,
        AddBookmark | BookmarkSelection | BookmarkImport => Icon::Star,
        BookmarkRename => Icon::Edit,
        BookmarkRemove => Icon::Trash,
        BookmarkMoveUp => Icon::Up,
        BookmarkMoveDown => Icon::ChevronDown,
        BookmarkOpenTab => Icon::FolderOpen,
        OpenExternal | OpenWith => Icon::Move,
        DiscoverShares => Icon::Search,
        SortName | SortSize | SortType | SortDate | ToggleSortDirection | ToggleFoldersFirst => {
            Icon::Sort
        }
        LayoutSingle => Icon::Columns,
        LayoutDualV | LayoutTriple => Icon::SplitV,
        ToggleFkeys => Icon::Menu,
        Home => Icon::Home,
        PermanentDelete => Icon::Trash,
        Undo => Icon::Back,
        Redo => Icon::Forward,
        CopyFilename | CopyParent | CopyDirectory => Icon::Copy,
        CopyFiles => Icon::Copy,
        CutFiles => Icon::Move,
        PasteFiles => Icon::Copy,
        ToggleSelection | InvertSelection => Icon::Check,
        ZoomIn => Icon::Plus,
        ZoomOut => Icon::Close,
        ZoomReset => Icon::Refresh,
        SwapPanes => Icon::SplitH,
        SyncDir => Icon::Refresh,
        WorkspaceSave | WorkspaceRestore => Icon::Star,
        WorkspaceRename => Icon::Edit,
        WorkspaceDelete => Icon::Trash,
        NextDestination => Icon::Move,
        NextTab | PrevTab | ReopenTab | NewWindow => Icon::Plus,
        ContextMenu => Icon::Menu,
        Quit => Icon::Close,
        CleanTemp => Icon::Trash,
        NewFile => Icon::File,
        Duplicate => Icon::Copy,
        Symlink => Icon::Link,
        Chmod | AdminChmod | AdminChown | AdminRename => Icon::Edit,
        AdminDelete => Icon::Trash,
        AdminAcl | AdminXattr => Icon::Edit,
    }
}

// ---------------------------------------------------------------- dialogs

fn scrim(p: &mut Pen, w: i32, h: i32) {
    p.blend(0, 0, w, h, th::SCRIM, 150);
}

fn dialog_head(app: &App, p: &mut Pen, r: Rect, icon: Icon, title: &str) {
    p.round(r, th::RADIUS, th::ELEVATED);
    p.stroke_round(r, th::RADIUS, th::BORDER_STRONG, 1);
    p.icon(icon, r.x + 16, r.y + 14, 20, th::ORANGE_TEXT);
    p.text(p.m.type_.dialog, true, r.x + 46, r.y + 31, title, th::TEXT);
    // Close affordance.
    let close = app.dialog_close_rect(r);
    let hot = app.hover == Hover::CloseDialog;
    if hot {
        p.round(close, th::RADIUS_SMALL, th::HOVER);
    }
    p.icon(
        Icon::Close,
        close.x + 7,
        close.y + 7,
        14,
        if hot { th::TEXT } else { th::TEXT_DIM },
    );
    p.hline(r.x, r.y + 48, r.w, th::BORDER);
}

fn draw_palette(app: &App, p: &mut Pen) {
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    scrim(p, w, h);
    let r = app.palette_rect();
    dialog_head(app, p, r, Icon::Palette, "Command palette");
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 52,
        r.y + 31,
        &app.shortcut_text(commands::Cmd::Palette),
        th::TEXT_FAINT,
    );
    // Query field.
    let q = app.palette_query_rect(r);
    p.round(q, th::RADIUS, th::WINDOW);
    p.stroke_round(q, th::RADIUS, th::ORANGE, 1);
    p.icon(
        Icon::Search,
        q.x + 12,
        q.y + (q.h - 18) / 2,
        18,
        th::TEXT_DIM,
    );
    let base = p.base(q, p.m.type_.body);
    let tx = q.x + 40;
    let maxw = (q.w - 56).max(1);
    if let Some(e) = &app.edit {
        let rtl = crate::model::rtl_only(&e.text);
        let (shown, before) = if rtl {
            (e.text.clone(), String::new())
        } else {
            ellipsize_around(p, p.m.type_.body, &e.text, e.cursor, maxw)
        };
        if shown.is_empty() {
            p.text(
                p.m.type_.body,
                false,
                tx,
                base,
                "Type a command, action or setting…",
                th::TEXT_FAINT,
            );
        } else if rtl {
            p.text_shaped_right(p.m.type_.body, q.right() - 16, base, &shown, th::TEXT);
        } else {
            p.text(p.m.type_.body, false, tx, base, &shown, th::TEXT);
        }
        let caret = if rtl {
            p.rtl_caret_x(p.m.type_.body, q.right() - 16, &e.text, e.cursor)
        } else {
            tx + p.width(p.m.type_.body, false, &before) + 1
        };
        p.fill(caret, q.y + 8, 1, q.h - 16, th::FOCUS);
    } else {
        p.text(
            p.m.type_.body,
            false,
            tx,
            base,
            "Type a command, action or setting…",
            th::TEXT_FAINT,
        );
    }
    // Rows.
    let rows = app.palette_row_rects(r);
    let start = app.palette.scroll;
    for (vis, rr) in rows.iter().enumerate() {
        let idx = start + vis;
        let Some(&ci) = app.palette.matches.get(idx) else {
            break;
        };
        let cmd = &commands::COMMANDS[ci];
        let sel = idx == app.palette.sel;
        let hot = app.hover == Hover::PaletteRow(vis);
        if sel {
            p.round(*rr, th::RADIUS, th::ORANGE_SOFT);
            p.rect(Rect::new(rr.x, rr.y + 4, 3, rr.h - 8), th::ORANGE);
        } else if hot {
            p.round(*rr, th::RADIUS, th::HOVER);
        }
        let fg = th::TEXT;
        let dim = th::TEXT_DIM;
        let disabled = app.command_reason(cmd.id);
        let icon_bg = if sel { th::ORANGE_SOFT } else { th::PANE };
        p.round(
            Rect::new(rr.x + 12, rr.y + 13, 30, 30),
            th::RADIUS_SMALL,
            icon_bg,
        );
        p.icon(
            command_icon(cmd.id),
            rr.x + 18,
            rr.y + 19,
            18,
            if disabled.is_some() {
                th::TEXT_FAINT
            } else if sel {
                th::ORANGE_TEXT
            } else {
                th::TEXT_DIM
            },
        );
        p.text_fit(
            p.m.type_.body,
            true,
            rr.x + 52,
            rr.y + 26,
            cmd.label,
            rr.w - 260,
            if disabled.is_some() { th::TEXT_DIM } else { fg },
        );
        let desc = match disabled {
            Some(reason) => format!("{} — {}", cmd.desc, reason),
            None => cmd.desc.to_string(),
        };
        p.text_fit(
            p.m.type_.tiny,
            false,
            rr.x + 52,
            rr.y + 44,
            &desc,
            rr.w - 200,
            if disabled.is_some() {
                th::TEXT_FAINT
            } else {
                dim
            },
        );
        let shortcut = app.shortcut_text(cmd.id);
        if !shortcut.is_empty() {
            let label = shortcut.as_str();
            let cw = p.width(p.m.type_.tiny, false, label) + 14;
            let chip = Rect::new(rr.right() - cw - 12, rr.y + 10, cw, 20);
            p.round(chip, th::RADIUS_SMALL, th::PANE);
            p.stroke_round(chip, th::RADIUS_SMALL, th::BORDER, 1);
            p.text(
                p.m.type_.tiny,
                false,
                chip.x + 7,
                chip.y + 14,
                label,
                th::TEXT_DIM,
            );
        }
        // Enabled state is textual, not colour-only.
        let state = if disabled.is_some() {
            "disabled"
        } else {
            "ready"
        };
        p.text_right(
            p.m.type_.tiny,
            false,
            rr.right() - 12,
            rr.y + 46,
            state,
            if disabled.is_some() {
                th::WARN
            } else {
                th::TEXT_FAINT
            },
        );
    }
    if app.palette.matches.is_empty() {
        p.icon(
            Icon::Search,
            r.x + r.w / 2 - 20,
            r.y + 160,
            40,
            th::TEXT_FAINT,
        );
        p.text_center(
            p.m.type_.body,
            false,
            r.x + r.w / 2,
            r.y + 226,
            "No matching commands",
            th::TEXT_DIM,
        );
        p.text_center(
            p.m.type_.tiny,
            false,
            r.x + r.w / 2,
            r.y + 246,
            "Try a verb, a format or a setting name",
            th::TEXT_FAINT,
        );
    } else {
        // Scrollable results indicator.
        let visible = rows.len().max(1);
        let total = app.palette.matches.len();
        if total > visible {
            let track = Rect::new(r.right() - 12, r.y + 112, 4, r.h - 148);
            p.round(track, th::RADIUS_SMALL, th::PANE);
            let th = (track.h as i64 * visible as i64 / total as i64).max(24) as i32;
            let maxs = (total - visible).max(1);
            let pos = ((track.h - th) as i64 * app.palette.scroll as i64 / maxs as i64) as i32;
            p.round(
                Rect::new(track.x, track.y + pos, 4, th),
                th::RADIUS_SMALL,
                th::BORDER_STRONG,
            );
        }
    }
    p.hline(r.x, r.bottom() - 32, r.w, th::BORDER);
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.bottom() - 14,
        &format!(
            "{} matching · {} total",
            app.palette.matches.len(),
            commands::COMMANDS.len()
        ),
        th::TEXT_FAINT,
    );
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 16,
        r.bottom() - 14,
        "↑↓ navigate · Enter run · Esc close",
        th::TEXT_FAINT,
    );
}

fn draw_settings(app: &App, p: &mut Pen) {
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    scrim(p, w, h);
    let r = app.settings_rect();
    dialog_head(app, p, r, Icon::Settings, "Settings");
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 160,
        r.y + 31,
        "Preferences",
        th::TEXT_FAINT,
    );
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 56,
        r.y + 31,
        "saved automatically",
        th::TEXT_FAINT,
    );
    let (cats, rows, body) = app.settings_geometry(r);
    p.rect(Rect::new(r.x + 1, r.y + 56, 224, r.h - 57), th::PANE);
    p.vline(r.x + 225, r.y + 56, r.h - 57, th::BORDER);
    let cats_list = settings_categories();
    for (i, cr) in cats.iter().enumerate() {
        let active = i == app.settings_ui.cat;
        let label = crate::i18n::tr(&app.cfg.language, cats_list[i]);
        if active {
            p.round(*cr, th::RADIUS, th::ORANGE_SOFT);
            p.rect(Rect::new(cr.x, cr.y + 6, 3, cr.h - 12), th::ORANGE);
        } else if app.hover == Hover::SettingsCat(i) {
            p.round(*cr, th::RADIUS, th::HOVER);
        }
        p.text_fit(
            p.m.type_.body,
            active,
            cr.x + 12,
            p.base(*cr, p.m.type_.body),
            &label,
            cr.w - 24,
            if active { th::ORANGE_TEXT } else { th::TEXT },
        );
    }
    // Category heading and explanation.
    p.text(
        p.m.type_.dialog,
        true,
        body.x,
        body.y + 24,
        &crate::i18n::tr(
            &app.cfg.language,
            cats_list[app.settings_ui.cat.min(cats_list.len() - 1)],
        ),
        th::TEXT,
    );
    p.text_fit(
        p.m.type_.small,
        false,
        body.x,
        body.y + 46,
        &crate::i18n::tr(
            &app.cfg.language,
            settings_category_desc(app.settings_ui.cat),
        ),
        body.w,
        th::TEXT_DIM,
    );
    if app.settings_ui.cat == KEYBOARD_CAT {
        draw_keyboard_settings(app, p, body);
        return;
    }
    p.clip(Rect::new(body.x, body.y + 70, body.w, (body.h - 70).max(1)));
    let items = settings_rows(app.settings_ui.cat);
    for (i, rr) in rows.iter().enumerate() {
        let item = &items[i];
        let focused = i == app.settings_ui.focus;
        if app.hover == Hover::SettingsRow(i) {
            p.round(*rr, th::RADIUS, th::ELEVATED);
        }
        if focused {
            p.stroke_round(*rr, th::RADIUS, th::FOCUS, 1);
        }
        let label = crate::i18n::tr(&app.cfg.language, item.label);
        let desc = crate::i18n::tr(&app.cfg.language, item.desc);
        p.text(p.m.type_.body, true, rr.x + 14, rr.y + 24, &label, th::TEXT);
        p.text_fit(
            p.m.type_.tiny,
            false,
            rr.x + 14,
            rr.y + 44,
            &desc,
            rr.w - 260,
            th::TEXT_DIM,
        );
        let value = app.setting_value(item.key);
        let is_toggle = setting_is_toggle(item.key);
        let is_action = matches!(item.key, SettingKey::KeyboardHelp | SettingKey::ResetLayout);
        if is_toggle {
            let on = value == "On";
            let tr = Rect::new(rr.right() - 76, rr.y + 18, 48, 24);
            p.round(
                tr,
                th::RADIUS,
                if on { th::ORANGE } else { th::BORDER_STRONG },
            );
            let knob_x = if on { tr.right() - 21 } else { tr.x + 3 };
            p.circle(
                knob_x + 9,
                tr.y + 12,
                9,
                if on { th::TEXT } else { th::TEXT_DIM },
            );
            p.text_right(
                p.m.type_.tiny,
                false,
                tr.x - 10,
                p.base(*rr, p.m.type_.tiny),
                if on { "On" } else { "Off" },
                if on { th::TEXT } else { th::TEXT_FAINT },
            );
        } else if is_action {
            let br = Rect::new(rr.right() - 124, rr.y + 15, 108, 30);
            let hot = app.hover == Hover::SettingsRow(i);
            p.round(br, th::RADIUS_SMALL, if hot { th::HOVER } else { th::PANE });
            p.stroke_round(br, th::RADIUS_SMALL, th::BORDER, 1);
            p.text_center(
                p.m.type_.small,
                false,
                br.x + br.w / 2,
                p.base(br, p.m.type_.small),
                if item.key == SettingKey::KeyboardHelp {
                    "Open reference"
                } else {
                    "Reset split"
                },
                th::TEXT,
            );
        } else {
            let chip = Rect::new(rr.right() - 192, rr.y + 15, 176, 30);
            p.round(chip, th::RADIUS_SMALL, th::PANE);
            p.stroke_round(chip, th::RADIUS_SMALL, th::BORDER, 1);
            p.icon(
                Icon::ChevronRight,
                chip.x + 8,
                chip.y + (chip.h - 12) / 2,
                12,
                th::TEXT_FAINT,
            );
            p.text_center(
                p.m.type_.small,
                false,
                chip.x + chip.w / 2,
                p.base(chip, p.m.type_.small),
                &value,
                th::TEXT,
            );
            p.icon(
                Icon::ChevronDown,
                chip.right() - 20,
                chip.y + (chip.h - 12) / 2,
                12,
                th::TEXT_FAINT,
            );
        }
    }
    // Contextual live previews/read-only information, never dead controls.
    let below = rows.last().map(|r| r.bottom() + 16).unwrap_or(body.y + 76);
    let card_h = match app.settings_ui.cat {
        1 => 116,
        2 => 122,
        _ => 0,
    };
    if card_h == 0 || below + card_h > body.bottom() {
        // The footer owns the bottom strip; never paint the contextual card
        // over it.
    } else {
        match app.settings_ui.cat {
            1 => {
                let card = Rect::new(body.x, below, body.w, 116);
                p.round(card, th::RADIUS, th::PANE);
                p.stroke_round(card, th::RADIUS, th::BORDER, 1);
                p.text(
                    p.m.type_.tiny,
                    true,
                    card.x + 16,
                    card.y + 22,
                    "LIVE PREVIEW",
                    th::TEXT_FAINT,
                );
                p.text(
                    p.m.type_.body,
                    true,
                    card.x + 16,
                    card.y + 48,
                    "The quick brown fox jumps over the lazy dog",
                    th::TEXT,
                );
                p.text(
                    p.m.type_.small,
                    false,
                    card.x + 16,
                    card.y + 68,
                    "Secondary metadata · 12 logical pixels",
                    th::TEXT_DIM,
                );
                let swatches = [
                    (th::WINDOW, "Window"),
                    (th::PANE, "Surface"),
                    (th::ELEVATED, "Raised"),
                    (th::SEL_ROW, "Selected"),
                    (th::ORANGE, "Accent"),
                ];
                let mut x = card.x + 16;
                for (c, label) in swatches {
                    p.round(Rect::new(x, card.y + 82, 24, 18), th::RADIUS_SMALL, c);
                    p.stroke_round(
                        Rect::new(x, card.y + 82, 24, 18),
                        th::RADIUS_SMALL,
                        th::BORDER,
                        1,
                    );
                    p.text(
                        p.m.type_.tiny,
                        false,
                        x + 30,
                        card.y + 96,
                        label,
                        th::TEXT_FAINT,
                    );
                    x += p.width(p.m.type_.tiny, false, label) + 62;
                }
            }
            4 => {
                let card = Rect::new(body.x, below, body.w, 96);
                p.round(card, th::RADIUS, th::PANE);
                p.stroke_round(card, th::RADIUS, th::BORDER, 1);
                p.text(
                    p.m.type_.tiny,
                    true,
                    card.x + 16,
                    card.y + 22,
                    "CURRENTLY IMPLEMENTED",
                    th::TEXT_FAINT,
                );
                p.text_fit(
                    p.m.type_.small,
                    false,
                    card.x + 16,
                    card.y + 48,
                    "Images: JPEG, PNG, WebP, GIF, BMP, TIFF. Video: MP4, MKV, AVI, ASF/WMV2.",
                    card.w - 32,
                    th::TEXT,
                );
                p.text_fit(
                p.m.type_.tiny,
                false,
                card.x + 16,
                card.y + 72,
                "Unsupported codecs are reported inline; they are never rendered as partial frames.",
                card.w - 32,
                th::TEXT_DIM,
            );
            }
            5 => {
                let card = Rect::new(body.x, below, body.w, 140);
                p.round(card, th::RADIUS, th::PANE);
                p.stroke_round(card, th::RADIUS, th::BORDER, 1);
                p.text(
                    p.m.type_.tiny,
                    true,
                    card.x + 16,
                    card.y + 22,
                    "LIVE — MEASURED",
                    th::TEXT_FAINT,
                );
                let lines = [
                    format!(
                        "thumbnail cache   {} entries · {:.0}/{:.0} MiB",
                        app.cache_snap.entries,
                        app.cache_snap.bytes as f64 / 1048576.0,
                        app.cache_snap.budget as f64 / 1048576.0
                    ),
                    format!(
                        "decoder workers   {} isolated processes (applies after restart)",
                        app.cfg.workers
                    ),
                    format!(
                        "content queue     {} pending · {} stale",
                        app.content.queue_len(),
                        app.content_snap.dropped_stale
                    ),
                    format!(
                        "process memory    app {:.1} MiB · workers {:.1} MiB · aggregate {:.1} MiB",
                        app.tel.rss_kb as f64 / 1024.0,
                        app.tel.worker_rss_kb.saturating_sub(app.tel.rss_kb) as f64 / 1024.0,
                        app.tel.worker_rss_kb as f64 / 1024.0
                    ),
                    format!(
                        "worker faults     crashes {} · timeouts {} · restarts {}",
                        app.tel.worker_crashes, app.tel.worker_timeouts, app.tel.worker_restarts
                    ),
                ];
                let mut y = card.y + 44;
                for line in lines {
                    p.text_fit(
                        p.m.type_.small,
                        false,
                        card.x + 16,
                        y,
                        &line,
                        card.w - 32,
                        th::TEXT_DIM,
                    );
                    y += 22;
                }
            }
            2 => {
                let card = Rect::new(body.x, below, body.w, 122);
                p.round(card, th::RADIUS, th::PANE);
                p.stroke_round(card, th::RADIUS, th::BORDER, 1);
                p.text(
                    p.m.type_.tiny,
                    true,
                    card.x + 16,
                    card.y + 22,
                    "WORKSPACE MODEL",
                    th::TEXT_FAINT,
                );
                p.text_fit(
                    p.m.type_.small,
                    false,
                    card.x + 16,
                    card.y + 48,
                    "One global content scheduler shares queue, memory and worker limits across all",
                    card.w - 32,
                    th::TEXT,
                );
                p.text_fit(
                    p.m.type_.small,
                    false,
                    card.x + 16,
                    card.y + 68,
                    "visible panes. Hidden tabs submit no thumbnail work. Dividers drag; layouts 1–4.",
                    card.w - 32,
                    th::TEXT,
                );
                p.text(
                    p.m.type_.tiny,
                    false,
                    card.x + 16,
                    card.y + 100,
                    "Default layout changes apply to new sessions; the current workspace is saved on exit.",
                    th::TEXT_FAINT,
                );
            }
            _ => {}
        }
    }
    p.unclip();

    // Footer with live cache usage and a real close action.
    p.hline(r.x, r.bottom() - 48, r.w, th::BORDER);
    let cache = format!(
        "thumbnail cache {:.0}/{:.0} MiB · {} entries · hit {:.0}%",
        app.cache_snap.bytes as f64 / 1048576.0,
        app.cache_snap.budget as f64 / 1048576.0,
        app.cache_snap.entries,
        app.tel.thumb_hit_rate * 100.0
    );
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.bottom() - 20,
        &cache,
        th::TEXT_FAINT,
    );
    let close = app.settings_close_rect(r);
    let hot = app.hover == Hover::CloseDialog;
    p.round(
        close,
        th::RADIUS_SMALL,
        if hot { th::ORANGE_HOVER } else { th::ORANGE },
    );
    p.text_center(
        p.m.type_.small,
        true,
        close.x + close.w / 2,
        p.base(close, p.m.type_.small),
        "Close",
        th::SEL_TEXT,
    );
}

/// Reserved footer strip inside the preview body so the mode/truncation hint
/// never paints over the last line of text.
const QUICK_FOOTER_H: i32 = 22;

fn draw_quick(app: &App, p: &mut Pen) {
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    scrim(p, w, h);
    let r = app.quick_rect();
    let Some(q) = &app.quick else { return };
    let Some(tab) = app.tab_by_key(q.tab_key) else {
        return;
    };
    if tab.len() == 0 {
        return;
    }
    let pos = tab
        .view
        .iter()
        .position(|&e| e == q.entry)
        .unwrap_or(tab.sel);
    let name = tab.display_name(pos);
    let kind = if q.viewer { "Viewer" } else { "Quick Look" };
    dialog_head(app, p, r, Icon::Eye, kind);
    let title_w = p.width(p.m.type_.dialog, true, kind);
    p.text_fit(
        p.m.type_.small,
        false,
        r.x + 46 + title_w + 24,
        r.y + 31,
        &name,
        r.w - 160 - title_w,
        th::TEXT_DIM,
    );
    p.text_right(
        p.m.type_.small,
        false,
        r.right() - 52,
        r.y + 31,
        &format!("{} of {}", pos + 1, tab.len()),
        th::TEXT_FAINT,
    );

    let footer = app.quick_footer_rect(r);
    let body = app.quick_body_rect(r);
    let split = if q.viewer {
        body.w
    } else {
        (body.w * 68 / 100).max(280)
    };
    let img_area = crate::app::App::quick_image_area_rect(body, split);
    p.round(img_area, th::RADIUS, th::WINDOW);
    p.stroke_round(img_area, th::RADIUS, th::BORDER, 1);

    let is_media = media_kind(&tab.ext(pos).to_ascii_lowercase());
    let e = q.entry as usize;
    let gif_thumb = q
        .gif
        .as_ref()
        .and_then(|g| g.frames.get(g.idx))
        .map(|f| (f.px.as_slice(), f.w, f.h));
    let thumb: Option<(&[crate::gfx::Px], u32, u32)> = if q.hex {
        None
    } else if let Some((buf, tw, th)) = gif_thumb {
        Some((buf, tw, th))
    } else if let Some((buf, tw, th)) = &q.rotated {
        Some((buf.as_slice(), *tw, *th))
    } else if tab.preview_entry == Some(e) {
        tab.preview_img
            .as_ref()
            .map(|(buf, tw, th)| (buf.as_slice(), *tw, *th))
    } else {
        tab.thumb_px(e)
            .map(|(buf, tw, th)| (buf.as_slice(), *tw, *th))
    };
    if tab.is_dir(pos) {
        p.icon(
            Icon::Folder,
            img_area.x + img_area.w / 2 - 44,
            img_area.y + img_area.h / 2 - 60,
            88,
            th::C_DIR,
        );
        p.text_center(
            p.m.type_.small,
            false,
            img_area.x + img_area.w / 2,
            img_area.y + img_area.h / 2 + 50,
            "Folder",
            th::TEXT_DIM,
        );
    } else if let Some((px, tw, th)) = thumb {
        let (twl, thl) = p.image_size(tw, th);
        let scale = (img_area.w as f64 / twl as f64)
            .min(img_area.h as f64 / thl as f64)
            .min(1.0)
            * q.zoom as f64;
        let dw = (twl as f64 * scale).round().max(1.0) as i32;
        let dh = (thl as f64 * scale).round().max(1.0) as i32;
        let bx = img_area.x + (img_area.w - dw) / 2 + q.pan.0;
        let by = img_area.y + (img_area.h - dh) / 2 + q.pan.1;
        p.blit_scaled(bx, by, dw, dh, px, tw, th);
    } else {
        match q.text.as_ref() {
            Some(Err(e)) => {
                let (icon, col) = if is_media.is_some() {
                    (Icon::Image, th::WARN)
                } else {
                    (Icon::Text, th::TEXT_FAINT)
                };
                p.icon(
                    icon,
                    img_area.x + img_area.w / 2 - 26,
                    img_area.y + img_area.h / 2 - 64,
                    52,
                    col,
                );
                p.text_center(
                    p.m.type_.body,
                    true,
                    img_area.x + img_area.w / 2,
                    img_area.y + img_area.h / 2,
                    "No preview available",
                    col,
                );
                p.text_fit(
                    p.m.type_.small,
                    false,
                    img_area.x + 24,
                    img_area.y + img_area.h / 2 + 24,
                    e,
                    img_area.w - 48,
                    th::TEXT_FAINT,
                );
            }
            Some(Ok((text, truncated))) => {
                let line_h = app.quick_line_h();
                let text_area = Rect::new(
                    img_area.x + 1,
                    img_area.y + 1,
                    img_area.w - 2,
                    (img_area.h - QUICK_FOOTER_H - 2).max(16),
                );
                let max_lines = ((text_area.h - 8) / line_h).max(1) as usize;
                let doc = q.doc.as_ref();
                let raw_lines;
                let lines: &[crate::textview::Line] = if let Some(d) = doc {
                    if q.raw {
                        raw_lines = crate::textview::raw_lines(d);
                        &raw_lines
                    } else if d.kind == crate::textview::Kind::Json && q.json_tree {
                        &d.tree
                    } else {
                        &d.lines
                    }
                } else {
                    raw_lines = text
                        .lines()
                        .map(|l| crate::textview::Line {
                            text: l.to_string(),
                            style: crate::textview::Style::Body,
                            spans: Vec::new(),
                        })
                        .collect();
                    &raw_lines
                };
                let start = q.scroll.min(lines.len().saturating_sub(1));
                let has_scroll = lines.len() > max_lines;
                let right = text_area.right() - if has_scroll { 14 } else { 8 };
                p.clip(text_area);
                let mut y = text_area.y + 12;
                for (i, line) in lines.iter().enumerate().skip(start).take(max_lines) {
                    if q.sel.is_some_and(|(a, b)| {
                        let (a, b) = (a.min(b), a.max(b));
                        i >= a && i <= b
                    }) {
                        p.fill(
                            text_area.x + 4,
                            y - 11,
                            text_area.w - 8,
                            line_h,
                            th::SEL_ROW,
                        );
                    }
                    let (base, bold) = match line.style {
                        crate::textview::Style::Heading => (th::TEXT, true),
                        crate::textview::Style::Diagram => (th::ORANGE_TEXT, false),
                        crate::textview::Style::Code => (th::C_DOC, false),
                        crate::textview::Style::Error => (th::ERR, false),
                        crate::textview::Style::Quote => (th::TEXT_DIM, false),
                        _ => (th::TEXT, false),
                    };
                    let mono = matches!(
                        line.style,
                        crate::textview::Style::Diagram | crate::textview::Style::Code
                    ) || doc
                        .is_some_and(|d| d.kind == crate::textview::Kind::Json && !q.raw);
                    let mut x = text_area.x + 14;
                    let mut pos = 0usize;
                    for (range, token) in &line.spans {
                        if range.start > pos && range.start <= line.text.len() {
                            let seg = &line.text[pos..range.start];
                            let w = if mono {
                                p.mono_width(p.m.type_.small, seg)
                            } else {
                                p.width(p.m.type_.small, bold, seg)
                            };
                            if mono {
                                p.mono_text_fit(
                                    p.m.type_.small,
                                    x,
                                    y,
                                    seg,
                                    (right - x).max(1),
                                    base,
                                );
                            } else {
                                p.text_fit(
                                    p.m.type_.small,
                                    bold,
                                    x,
                                    y,
                                    seg,
                                    (right - x).max(1),
                                    base,
                                );
                            }
                            x += w;
                        }
                        if range.end <= line.text.len() && range.start <= range.end {
                            let seg = &line.text[range.clone()];
                            let color = match token {
                                crate::textview::Token::Keyword => th::ORANGE_TEXT,
                                crate::textview::Token::String => th::OK,
                                crate::textview::Token::Comment => th::TEXT_FAINT,
                                crate::textview::Token::Number => th::C_IMAGE,
                            };
                            let w = if mono {
                                p.mono_width(p.m.type_.small, seg)
                            } else {
                                p.width(p.m.type_.small, bold, seg)
                            };
                            if mono {
                                p.mono_text_fit(
                                    p.m.type_.small,
                                    x,
                                    y,
                                    seg,
                                    (right - x).max(1),
                                    color,
                                );
                            } else {
                                p.text_fit(
                                    p.m.type_.small,
                                    bold,
                                    x,
                                    y,
                                    seg,
                                    (right - x).max(1),
                                    color,
                                );
                            }
                            x += w;
                            pos = range.end;
                        }
                        if x >= right {
                            break;
                        }
                    }
                    if pos < line.text.len() && x < right {
                        if mono {
                            p.mono_text_fit(
                                p.m.type_.small,
                                x,
                                y,
                                &line.text[pos..],
                                (right - x).max(1),
                                base,
                            );
                        } else {
                            p.text_fit(
                                p.m.type_.small,
                                bold,
                                x,
                                y,
                                &line.text[pos..],
                                (right - x).max(1),
                                base,
                            );
                        }
                    }
                    y += line_h;
                }
                p.unclip();
                if has_scroll {
                    let track =
                        Rect::new(text_area.right() - 10, text_area.y + 4, 8, text_area.h - 8);
                    p.fill(track.x + 3, track.y, 2, track.h, th::PANE_ALT);
                    let total = lines.len().max(1) as f32;
                    let thumb_h = ((track.h as f32 * max_lines as f32) / total)
                        .clamp(20.0, track.h as f32) as i32;
                    let max_scroll = lines.len().saturating_sub(max_lines);
                    let frac = if max_scroll == 0 {
                        0.0
                    } else {
                        (q.scroll.min(max_scroll) as f32) / max_scroll as f32
                    };
                    let ty = track.y + ((track.h - thumb_h) as f32 * frac) as i32;
                    p.round(Rect::new(track.x + 2, ty, 4, thumb_h), 2, th::BORDER_STRONG);
                }
                // Footer strip: mode hint plus the honest preview-truncation
                // badge. It is painted after the text and never overlaps it.
                let fy = img_area.bottom() - QUICK_FOOTER_H;
                p.fill(
                    img_area.x + 1,
                    fy,
                    img_area.w - 2,
                    QUICK_FOOTER_H - 1,
                    th::PANE_ALT,
                );
                p.hline(img_area.x + 1, fy, img_area.w - 2, th::BORDER);
                let mut label = if let Some(d) = doc {
                    if d.kind == crate::textview::Kind::Json {
                        let view = if q.raw {
                            "raw"
                        } else if q.json_tree {
                            "tree"
                        } else {
                            "formatted"
                        };
                        format!("Json · t {view} · r raw · Ctrl+A/C copy")
                    } else if d.toggleable {
                        let view = if q.raw || !d.rendered {
                            "raw"
                        } else {
                            "rendered"
                        };
                        format!("{:?} · r {view} · Ctrl+A/C copy", d.kind)
                    } else {
                        format!("{:?} · Ctrl+A/C copy", d.kind)
                    }
                } else {
                    "Text · Ctrl+A/C copy".to_string()
                };
                if *truncated {
                    label.push_str(" · truncated at 512 KiB");
                }
                p.text_fit(
                    p.m.type_.tiny,
                    false,
                    img_area.x + 10,
                    p.base(
                        Rect::new(img_area.x, fy, img_area.w, QUICK_FOOTER_H),
                        p.m.type_.tiny,
                    ),
                    &label,
                    img_area.w - 20,
                    if *truncated { th::WARN } else { th::TEXT_FAINT },
                );
            }
            None => {
                p.text_center(
                    p.m.type_.body,
                    false,
                    img_area.x + img_area.w / 2,
                    img_area.y + img_area.h / 2,
                    "Decoding preview…",
                    th::TEXT_DIM,
                );
            }
        }
    }

    // Metadata column. The full viewer keeps the whole body for the preview.
    if !q.viewer {
        let meta_base_x = img_area.right() + 16;
        let meta = Rect::new(meta_base_x, body.y, body.right() - meta_base_x, body.h);
        p.round(meta, th::RADIUS, th::PANE);
        p.stroke_round(meta, th::RADIUS, th::BORDER, 1);
        let m = tab.meta.get(e).copied().unwrap_or_default();
        let (icon, _) = ic::kind_icon(
            tab.is_dir(pos),
            tab.dtype(pos) == millscale_io::DT_LNK,
            tab.ext(pos),
        );
        p.icon(icon, meta.x + 16, meta.y + 16, 26, th::C_DOC);
        p.text_fit(
            p.m.type_.title,
            true,
            meta.x + 52,
            meta.y + 36,
            &name,
            meta.w - 70,
            th::TEXT,
        );
        let mut y = meta.y + 72;
        let dims = tab.src_dims(e);
        let virtual_row = tab.virtual_row(pos);
        let type_text = virtual_row
            .map(|row| row.kind_label.clone())
            .unwrap_or_else(|| type_label(tab.dtype(pos), tab.ext(pos)));
        let size_text = virtual_row
            .map(|row| {
                if row.size == 0 {
                    "—".into()
                } else {
                    fmt_size(row.size)
                }
            })
            .unwrap_or_else(|| {
                if m.loaded {
                    fmt_size(m.size)
                } else {
                    "…".into()
                }
            });
        let date_label = match &tab.virtual_kind {
            Some(crate::ipc::VirtualLocation::Trash) => "Deleted",
            _ => "Modified",
        };
        let date_text = virtual_row
            .map(|row| row.date.clone())
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| {
                if m.loaded {
                    fmt_time(m.mtime)
                } else {
                    "…".into()
                }
            });
        let mut rows: Vec<(&str, String)> = vec![
            ("Type", type_text),
            ("Size", size_text),
            (
                "Dimensions",
                if dims.0 > 0 {
                    format!("{} × {}", dims.0, dims.1)
                } else {
                    "—".into()
                },
            ),
            (date_label, date_text),
        ];
        let source_path = tab.source_path(pos).unwrap_or_default();
        if millscale_content::audio::is_audio_extension(&source_path)
            && let Some(Ok((text, _))) = q.text.as_ref()
        {
            for line in text.lines().take(5) {
                if let Some((key, value)) = line.split_once(": ") {
                    let key = match key {
                        "Title" => "Title",
                        "Artist" => "Artist",
                        "Album" => "Album",
                        "Cover" => "Cover",
                        _ => continue,
                    };
                    rows.push((key, value.to_string()));
                }
            }
        }
        if tab.kind(e) == 1 {
            let dur = tab.duration_ms(e);
            rows.push(("Duration", fmt_duration(dur)));
            rows.push((
                "Frame",
                format!("representative still ({}%)", app.cfg.frame_pct),
            ));
            let codec = tab.codec(e).to_string();
            if !codec.is_empty() {
                rows.push(("Codec", codec));
            }
        }
        for (k, v) in &rows {
            if y > meta.bottom() - 90 {
                break;
            }
            p.text(p.m.type_.tiny, false, meta.x + 16, y, k, th::TEXT_FAINT);
            p.text_fit(
                p.m.type_.small,
                false,
                meta.x + 104,
                y,
                v,
                meta.w - 120,
                th::TEXT,
            );
            y += 25;
        }
        let path = tab.source_path(pos).unwrap_or_default();
        let (path_label, path_text) = match tab.virtual_row(pos) {
            Some(row) if matches!(tab.virtual_kind, Some(crate::ipc::VirtualLocation::Trash)) => {
                ("Original location", row.detail.clone())
            }
            Some(row) => ("Location", row.detail.clone()),
            None => ("Path", path.display().to_string()),
        };
        let pr = Rect::new(meta.x + 12, meta.bottom() - 64, meta.w - 24, 44);
        p.text(
            p.m.type_.tiny,
            false,
            pr.x,
            pr.y - 6,
            path_label,
            th::TEXT_FAINT,
        );
        p.round(pr, th::RADIUS_SMALL, th::BORDER);
        p.text_fit(
            p.m.type_.small,
            false,
            pr.x + 8,
            pr.y + 22,
            &path_text,
            pr.w - 16,
            th::TEXT_DIM,
        );
        let reason = tab.reason(e);
        if reason != 0 {
            p.text_fit(
                p.m.type_.tiny,
                false,
                meta.x + 12,
                meta.bottom() - 10,
                &format!("No preview: {}", app.reason_text(reason)),
                meta.w - 24,
                th::WARN,
            );
        } else if is_media.is_some() && thumb.is_none() {
            p.text(
                p.m.type_.tiny,
                false,
                meta.x + 12,
                meta.bottom() - 10,
                "Native decoder · no external thumbnailer",
                th::TEXT_FAINT,
            );
        }
    }

    // Footer buttons.
    let n_buttons = 4;
    let bw = (footer.w - 8 * (n_buttons - 1)) / n_buttons;
    let labels = [
        (Icon::Back, "Previous"),
        (Icon::Forward, "Next"),
        (Icon::Move, "Open externally"),
        (Icon::Close, "Close"),
    ];
    for (i, (icon, label)) in labels.iter().enumerate() {
        let br = Rect::new(footer.x + i as i32 * (bw + 8), footer.y, bw, footer.h);
        let primary = i == 2;
        let hot = app.hover == Hover::QuickButton(i as u8);
        p.round(
            br,
            th::RADIUS,
            if primary {
                if hot { th::ORANGE_HOVER } else { th::ORANGE }
            } else if hot {
                th::HOVER
            } else {
                th::PANE
            },
        );
        if !primary {
            p.stroke_round(br, th::RADIUS, th::BORDER, 1);
        }
        let col = if primary { th::SEL_TEXT } else { th::TEXT };
        p.icon(*icon, br.x + 16, br.y + (br.h - 16) / 2, 16, col);
        p.text(
            p.m.type_.small,
            primary,
            br.x + 40,
            p.base(br, p.m.type_.small),
            label,
            col,
        );
    }
}

fn draw_virtual_props(p: &mut Pen, r: Rect, row: &VirtualRow) {
    let mut y = r.y + 66;
    p.text_fit(
        p.m.type_.title,
        true,
        r.x + 16,
        y + 18,
        &row.name,
        r.w - 32,
        th::TEXT,
    );
    p.text_fit(
        p.m.type_.tiny,
        false,
        r.x + 16,
        y + 38,
        &row.kind_label,
        r.w - 32,
        th::TEXT_DIM,
    );
    y += 64;
    let mut rows: Vec<(&str, String)> = Vec::new();
    match &row.item {
        VirtualItem::Trash(entry) => {
            rows.push(("Original location", row.detail.clone()));
            rows.push(("Deleted", entry.date.clone()));
            rows.push((
                "Size",
                if row.size == 0 {
                    "—".into()
                } else {
                    fmt_size(row.size)
                },
            ));
            rows.push(("Type", row.kind_label.clone()));
            rows.push(("Trash entry", entry.path.display().to_string()));
        }
        VirtualItem::Recent { path, .. } => {
            rows.push(("Path", path.display().to_string()));
            rows.push(("Type", row.kind_label.clone()));
            rows.push((
                "Size",
                if row.size == 0 {
                    "—".into()
                } else {
                    fmt_size(row.size)
                },
            ));
            rows.push(("Modified", row.date.clone()));
        }
        VirtualItem::Computer { path, .. } => {
            rows.push(("Mount", row.detail.clone()));
            rows.push(("Type", row.kind_label.clone()));
            rows.push((
                "State",
                if path.is_some() {
                    "mounted".into()
                } else {
                    "not mounted".into()
                },
            ));
        }
        VirtualItem::Network { path } => {
            rows.push(("Location", row.detail.clone()));
            rows.push(("Type", row.kind_label.clone()));
            rows.push((
                "State",
                if path.is_some() {
                    "available".into()
                } else {
                    "not mounted".into()
                },
            ));
        }
        VirtualItem::ConnectServer => {
            rows.push(("Action", "Connect to Server…".into()));
        }
    }
    for (key, value) in rows {
        if y > r.bottom() - 32 {
            break;
        }
        p.text(p.m.type_.tiny, false, r.x + 16, y, key, th::TEXT_FAINT);
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 150,
            y,
            &value,
            r.w - 166,
            th::TEXT,
        );
        y += 26;
    }
}

fn draw_props(app: &App, p: &mut Pen) {
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    scrim(p, w, h);
    let r = app.props_rect();
    dialog_head(app, p, r, Icon::Info, "Properties");
    let Some(ps) = app.props else { return };
    let Some(tab) = app.tab_by_key(ps.tab_key) else {
        return;
    };
    let e = ps.entry as usize;
    if e >= tab.table.ents.len() {
        return;
    }
    let Some(pos) = tab.view.iter().position(|&x| x as usize == e) else {
        // The entry may be filtered out; resolve from its typed row or by name.
        if let Some(row) = tab.virtual_rows.get(e) {
            if let Some(path) = row.local_path() {
                draw_props_generic(p, r, path, None);
            } else {
                draw_props_generic(p, r, std::path::Path::new(""), None);
            }
        } else {
            let name = tab.table.ents[e].name(&tab.table);
            use std::os::unix::ffi::OsStrExt;
            let path = tab.cwd.join(std::ffi::OsStr::from_bytes(name));
            draw_props_generic(p, r, &path, None);
        }
        return;
    };
    if let Some(row) = tab.virtual_row(pos) {
        draw_virtual_props(p, r, row);
        return;
    }
    let name = tab.display_name(pos).to_string();
    let path = tab.source_path(pos).unwrap_or_default();
    let m = tab.meta.get(e).copied().unwrap_or_default();
    let dims = tab.src_dims(e);
    let thumb = tab.thumb_px(e);
    let mut y = r.y + 66;
    let thumb_r = Rect::new(r.x + 16, y, 150, 112);
    p.round(thumb_r, th::RADIUS, th::WINDOW);
    p.stroke_round(thumb_r, th::RADIUS, th::BORDER, 1);
    if let Some((px, tw, th)) = thumb {
        let (twl, thl) = p.image_size(*tw, *th);
        let scale = (thumb_r.w as f64 / twl as f64)
            .min(thumb_r.h as f64 / thl as f64)
            .min(1.0);
        let dw = (twl as f64 * scale).round().max(1.0) as i32;
        let dh = (thl as f64 * scale).round().max(1.0) as i32;
        let bx = thumb_r.x + (thumb_r.w - dw) / 2;
        let by = thumb_r.y + (thumb_r.h - dh) / 2;
        p.blit_scaled(bx, by, dw, dh, px, *tw, *th);
    } else {
        let (icon, col) = ic::kind_icon(
            tab.is_dir(pos),
            tab.dtype(pos) == millscale_io::DT_LNK,
            tab.ext(pos),
        );
        p.icon(
            icon,
            thumb_r.x + (thumb_r.w - 42) / 2,
            thumb_r.y + (thumb_r.h - 42) / 2,
            42,
            col,
        );
    }
    let mx = thumb_r.right() + 16;
    p.text_fit(
        p.m.type_.title,
        true,
        mx,
        y + 18,
        &name,
        r.right() - mx - 16,
        th::TEXT,
    );
    p.text_fit(
        p.m.type_.tiny,
        false,
        mx,
        y + 38,
        &type_label(tab.dtype(pos), tab.ext(pos)),
        r.right() - mx - 16,
        th::TEXT_DIM,
    );
    y += 128;
    let rows: Vec<(&str, String)> = vec![
        (
            "Size",
            if tab.is_dir(pos) {
                app.props_size
                    .map(|s| fmt_size(s.bytes))
                    .unwrap_or_else(|| "calculating…".into())
            } else if m.loaded {
                fmt_size(m.size)
            } else {
                "…".into()
            },
        ),
        (
            "Free space",
            app.props_size
                .and_then(|s| s.free)
                .map(fmt_size)
                .unwrap_or_else(|| "—".into()),
        ),
        (
            "Modified",
            if m.loaded {
                fmt_time(m.mtime)
            } else {
                "…".into()
            },
        ),
        (
            "Resolution",
            if dims.0 > 0 {
                format!("{} × {}", dims.0, dims.1)
            } else {
                "—".into()
            },
        ),
        (
            "Kind",
            if tab.kind(e) == 1 {
                "video".into()
            } else if tab.is_dir(pos) {
                "folder".into()
            } else {
                "file".into()
            },
        ),
        (
            "Duration",
            if tab.kind(e) == 1 {
                let d = tab.duration_ms(e);
                if d > 0 { fmt_duration(d) } else { "…".into() }
            } else {
                "—".into()
            },
        ),
        ("Codec", {
            let c = tab.codec(e);
            if c.is_empty() {
                "—".into()
            } else {
                c.to_string()
            }
        }),
        (
            "Mode",
            if m.loaded {
                format!("{:04o}", m.mode & 0o7777)
            } else {
                "…".into()
            },
        ),
        (
            "Owner",
            if let Some(identity) = app.props_identity.as_ref() {
                let user = identity
                    .user
                    .clone()
                    .unwrap_or_else(|| identity.uid.to_string());
                let group = identity
                    .group
                    .clone()
                    .unwrap_or_else(|| identity.gid.to_string());
                format!("{user} ({}) · {group} ({})", identity.uid, identity.gid)
            } else if m.loaded {
                format!("uid {} · gid {}", m.uid, m.gid)
            } else {
                "…".into()
            },
        ),
        (
            "Checksum",
            if tab.is_dir(pos) {
                "—".into()
            } else if let Some((_, hex, _)) = &app.props_checksum {
                hex.clone()
            } else {
                "press c to compute".into()
            },
        ),
        (
            "Entries",
            if tab.is_dir(pos) {
                app.props_size
                    .map(|s| {
                        let mut text = format!("{} files, {} folders", s.files, s.dirs);
                        if s.cancelled {
                            text.push_str(", cancelled");
                        } else if s.errors > 0 {
                            text.push_str(&format!(", {} unreadable", s.errors));
                        }
                        text
                    })
                    .unwrap_or_else(|| "calculating…".into())
            } else {
                "—".into()
            },
        ),
    ];
    for (k, v) in rows {
        p.text(p.m.type_.tiny, false, r.x + 16, y, k, th::TEXT_FAINT);
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 120,
            y,
            &v,
            r.w - 140,
            th::TEXT,
        );
        y += 24;
    }
    let path_r = Rect::new(r.x + 16, r.bottom() - 74, r.w - 32, 50);
    p.text(
        p.m.type_.tiny,
        false,
        path_r.x,
        path_r.y - 4,
        "Path",
        th::TEXT_FAINT,
    );
    p.round(path_r, th::RADIUS_SMALL, th::BORDER);
    p.text_fit(
        p.m.type_.small,
        false,
        path_r.x + 8,
        path_r.y + 22,
        &path.display().to_string(),
        path_r.w - 16,
        th::TEXT_DIM,
    );
}

#[allow(clippy::too_many_arguments)]
fn about_center_fit(
    p: &mut Pen,
    size: f32,
    bold: bool,
    cx: i32,
    max_w: i32,
    base: i32,
    s: &str,
    c: Px,
) {
    let w = p.width(size, bold, s);
    if w <= max_w {
        p.text(size, bold, cx - w / 2, base, s, c);
    } else {
        p.text_fit(size, bold, cx - max_w / 2, base, s, max_w, c);
    }
}

fn about_button(p: &mut Pen, r: Rect, label: &str, hot: bool, focused: bool) {
    dialog_button(p, r, label, hot, false);
    if focused {
        p.stroke_round(r.inset(-1), th::RADIUS_SMALL, th::FOCUS, 2);
    }
}

fn draw_about(app: &App, p: &mut Pen) {
    let Some(state) = &app.about else { return };
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    scrim(p, w, h);
    let l = app.about_layout();
    dialog_head(app, p, l.rect, Icon::Info, "About Millscale");
    let cx = l.rect.x + l.rect.w / 2;
    let max_text = l.rect.w - 40;

    // Approved primary mark on its deliberate dark presentation tile.
    p.round(l.plate, th::RADIUS, th::LOGO_PLATE);
    p.stroke_round(l.plate, th::RADIUS, th::BORDER, 1);
    if let Some(b) = &app.about_logo {
        let (lw, lh) = p.image_size(b.w, b.h);
        let bx = l.logo.x + (l.logo.w - lw).max(0) / 2;
        let by = l.logo.y + (l.logo.h - lh).max(0) / 2;
        p.blit_rgba(bx, by, &b.px, b.w, b.h);
    } else {
        p.icon(
            Icon::Folder,
            l.logo.x + (l.logo.w - 28) / 2,
            l.logo.y + (l.logo.h - 28) / 2,
            28,
            th::BRAND_SILVER,
        );
    }

    let name_size = match l.tier {
        crate::about::Tier::Full => 20.0,
        crate::about::Tier::Compact => 19.0,
        crate::about::Tier::Small | crate::about::Tier::Tiny => 17.0,
        crate::about::Tier::Ultra => 14.0,
    };
    about_center_fit(
        p,
        name_size,
        true,
        cx,
        max_text,
        l.name,
        crate::about::APP_NAME,
        th::BRAND_SILVER,
    );
    about_center_fit(
        p,
        p.m.type_.small,
        false,
        cx,
        max_text,
        l.tagline,
        crate::about::TAGLINE,
        th::TEXT_DIM,
    );
    about_center_fit(
        p,
        p.m.type_.tiny,
        false,
        cx,
        max_text,
        l.version,
        &crate::about::version_label(crate::about::VERSION, cfg!(debug_assertions)),
        th::TEXT_DIM,
    );
    if let Some(base) = l.copyright {
        about_center_fit(
            p,
            p.m.type_.tiny,
            false,
            cx,
            max_text,
            base,
            &format!(
                "{} · {} licensed",
                crate::about::COPYRIGHT,
                crate::about::LICENSE
            ),
            th::TEXT_FAINT,
        );
    }

    for (i, (label, focus)) in [
        ("GitHub", crate::about::AboutFocus::GitHub),
        ("License", crate::about::AboutFocus::License),
        ("Copy Info", crate::about::AboutFocus::CopyInfo),
    ]
    .into_iter()
    .enumerate()
    {
        about_button(
            p,
            l.buttons[i],
            label,
            app.hover == Hover::DialogButton(i as u8),
            state.focus == focus,
        );
    }

    p.hline(
        l.rect.x + crate::about::PAD,
        l.separator,
        l.rect.w - 2 * crate::about::PAD,
        th::BORDER,
    );
    let heading = match l.tier {
        crate::about::Tier::Small | crate::about::Tier::Tiny => p.m.type_.small,
        crate::about::Tier::Ultra => p.m.type_.tiny,
        _ => p.m.type_.body,
    };
    p.text(
        heading,
        true,
        l.rect.x + crate::about::PAD,
        l.section_title,
        "Built with Rust",
        th::TEXT,
    );
    if let Some(base) = l.section_desc {
        p.text_fit(
            p.m.type_.small,
            false,
            l.rect.x + crate::about::PAD,
            base,
            "Millscale is made possible by the following open-source Rust crates.",
            max_text,
            th::TEXT_DIM,
        );
    }
    let count = format!(
        "{} direct runtime crates · {} resolved with transitive dependencies",
        crate::about::deps_generated::DIRECT.len(),
        crate::about::deps_generated::TRANSITIVE.len(),
    );
    p.text_fit(
        p.m.type_.tiny,
        false,
        l.rect.x + crate::about::PAD,
        l.section_count,
        &count,
        max_text,
        th::TEXT_FAINT,
    );

    let cols = l.columns();
    if l.table_header.h > 0 {
        let head_base = p.base(l.table_header, p.m.type_.tiny);
        p.text(
            p.m.type_.tiny,
            true,
            cols.name_x + 6,
            head_base,
            "Crate",
            th::TEXT_FAINT,
        );
        p.text_right(
            p.m.type_.tiny,
            true,
            cols.version_x + cols.version_w - 4,
            head_base,
            "Version",
            th::TEXT_FAINT,
        );
        p.text(
            p.m.type_.tiny,
            true,
            cols.license_x,
            head_base,
            "License",
            th::TEXT_FAINT,
        );
        p.hline(
            l.table_header.x,
            l.table_header.bottom() - 1,
            l.table_header.w,
            th::BORDER,
        );
    }

    let rows = l.visible_rows();
    let total = state.entries().len();
    if rows == 0 {
        p.text_fit(
            p.m.type_.small,
            false,
            l.rect.x + crate::about::PAD,
            l.list.y + 14,
            "Resize the window taller to list crates.",
            max_text,
            th::TEXT_FAINT,
        );
    } else if total == 0 {
        p.text_fit(
            p.m.type_.small,
            false,
            l.rect.x + crate::about::PAD,
            l.list.y + 14,
            "No third-party Rust crates were resolved.",
            max_text,
            th::TEXT_FAINT,
        );
    }
    p.clip(l.list);
    for i in 0..rows {
        let idx = state.scroll + i;
        let Some(e) = state.entries().get(idx) else {
            break;
        };
        let row = l.row_rect(i);
        let selected = idx == state.sel;
        let hot = matches!(
            app.hover,
            Hover::AboutRow(h) | Hover::AboutLink(h) if h == i
        );
        if selected {
            p.round(row, th::RADIUS_SMALL, th::SEL_ROW);
            p.fill(row.x, row.y + 4, 3, row.h - 8, th::ORANGE);
        } else if hot {
            p.round(row, th::RADIUS_SMALL, th::HOVER);
        }
        let base = p.base(row, p.m.type_.tiny);
        let fg = if selected { th::SEL_TEXT } else { th::TEXT };
        let dim = if selected { th::SEL_TEXT } else { th::TEXT_DIM };
        p.text_fit(
            p.m.type_.tiny,
            selected,
            cols.name_x + 8,
            base,
            e.name,
            cols.name_w - 12,
            fg,
        );
        p.text_right_fit(
            p.m.type_.tiny,
            false,
            cols.version_x + cols.version_w - 4,
            base,
            e.version,
            cols.version_w - 8,
            dim,
        );
        p.text_fit(
            p.m.type_.tiny,
            false,
            cols.license_x,
            base,
            crate::about::license_text(e),
            cols.license_w,
            dim,
        );
        if crate::about::crate_link(e).is_some() {
            p.icon(
                Icon::External,
                cols.link_x + 2,
                row.y + (row.h - 16) / 2,
                16,
                if selected {
                    th::SEL_TEXT
                } else if hot {
                    th::ORANGE_TEXT
                } else {
                    th::TEXT_FAINT
                },
            );
        }
    }
    p.unclip();

    if total > rows && rows > 0 {
        let track = l.scrollbar_track();
        p.round(track, th::RADIUS_SMALL, th::ELEVATED);
        let thumb_h = ((track.h as i64 * rows as i64 / total as i64) as i32)
            .max(24)
            .min(track.h);
        let max = total - rows;
        let y = track.y
            + ((track.h - thumb_h).max(0) as i64 * state.scroll as i64 / max.max(1) as i64) as i32;
        p.round(
            Rect::new(track.x + 2, y, 8, thumb_h),
            th::RADIUS_SMALL,
            if app.hover == Hover::AboutScrollbar {
                th::ORANGE
            } else {
                th::TEXT_FAINT
            },
        );
    }
    if state.focus == crate::about::AboutFocus::List {
        p.stroke_round(l.list.inset(-1), th::RADIUS_SMALL, th::FOCUS, 2);
    }

    let toggle_hot = app.hover == Hover::AboutToggle;
    if toggle_hot {
        p.round(l.toggle, th::RADIUS_SMALL, th::HOVER);
    }
    if state.focus == crate::about::AboutFocus::Transitive {
        p.stroke_round(l.toggle.inset(-1), th::RADIUS_SMALL, th::FOCUS, 2);
    }
    let box_r = Rect::new(l.toggle.x + 6, l.toggle.y + (l.toggle.h - 16) / 2, 16, 16);
    p.round(
        box_r,
        th::RADIUS_SMALL,
        if state.show_transitive {
            th::ORANGE
        } else {
            th::WINDOW
        },
    );
    p.stroke_round(
        box_r,
        th::RADIUS_SMALL,
        if state.show_transitive {
            th::ORANGE
        } else {
            th::BORDER
        },
        1,
    );
    if state.show_transitive {
        p.icon(Icon::Check, box_r.x + 2, box_r.y + 2, 12, th::SEL_TEXT);
    }
    p.text_fit(
        p.m.type_.small,
        false,
        box_r.right() + 10,
        p.base(l.toggle, p.m.type_.small),
        "Show transitive dependencies",
        l.toggle.w - 190,
        th::TEXT,
    );
    p.text_right(
        p.m.type_.tiny,
        false,
        l.toggle.right() - 8,
        p.base(l.toggle, p.m.type_.tiny),
        &format!("{} crates", total),
        th::TEXT_FAINT,
    );

    p.hline(l.footer.x, l.footer.y, l.footer.w, th::BORDER);
    // On the shortest tier the identity copyright line is omitted; keep the
    // established copyright and license statement visible in the footer instead.
    let default_hint = if l.copyright.is_some() {
        "↑/↓ select · Enter opens link · Ctrl+C copies row · Tab moves focus"
    } else {
        "MIT · Copyright (c) 2026 Millscale contributors"
    };
    let hint = state.flash_text().unwrap_or(default_hint);
    p.text_fit(
        p.m.type_.tiny,
        false,
        l.rect.x + crate::about::PAD,
        l.hint,
        hint,
        l.close.x - l.rect.x - crate::about::PAD - 12,
        if state.flash.is_some() {
            th::ORANGE_TEXT
        } else {
            th::TEXT_FAINT
        },
    );
    about_button(
        p,
        l.close,
        "Close",
        app.hover == Hover::DialogButton(3),
        state.focus == crate::about::AboutFocus::Close,
    );
}

fn draw_props_generic(p: &mut Pen, r: Rect, path: &std::path::Path, meta: Option<&Meta>) {
    let mut y = r.y + 66;
    p.text_fit(
        p.m.type_.title,
        true,
        r.x + 16,
        y + 18,
        &path.display().to_string(),
        r.w - 32,
        th::TEXT,
    );
    y += 50;
    for (k, v) in [
        (
            "Size",
            meta.map(|m| fmt_size(m.size)).unwrap_or_else(|| "…".into()),
        ),
        (
            "Modified",
            meta.map(|m| fmt_time(m.mtime))
                .unwrap_or_else(|| "…".into()),
        ),
    ] {
        p.text(p.m.type_.tiny, false, r.x + 16, y, k, th::TEXT_FAINT);
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 120,
            y,
            &v,
            r.w - 140,
            th::TEXT,
        );
        y += 24;
    }
}

fn draw_keyboard_settings(app: &App, p: &mut Pen, body: Rect) {
    // Profile selector.
    for (profile, r) in app.keyboard_profile_rects(body) {
        let active = app.keymap.profile == profile;
        p.round(
            r,
            th::RADIUS,
            if active { th::ORANGE_SOFT } else { th::PANE },
        );
        p.stroke_round(
            r,
            th::RADIUS,
            if active { th::ORANGE } else { th::BORDER },
            1,
        );
        p.text_fit(
            p.m.type_.small,
            active,
            r.x + 10,
            r.y + 18,
            profile.label(),
            r.w - 20,
            if active { th::ORANGE_TEXT } else { th::TEXT },
        );
        p.text_fit(
            p.m.type_.tiny,
            false,
            r.x + 10,
            r.y + 36,
            match profile {
                crate::keymap::Profile::Millscale => "Modern + commander",
                crate::keymap::Profile::ClassicCommander => "Function-key workflow",
                crate::keymap::Profile::LinuxDesktop => "Desktop conventions",
                crate::keymap::Profile::Custom => "Your overrides",
            },
            r.w - 20,
            th::TEXT_DIM,
        );
    }

    // Search and filters.
    let search = app.keyboard_search_rect(body);
    p.round(search, th::RADIUS, th::WINDOW);
    p.stroke_round(
        search,
        th::RADIUS,
        if app
            .edit
            .as_ref()
            .map(|e| e.target == EditTarget::KeyboardSearch)
            .unwrap_or(false)
        {
            th::FOCUS
        } else {
            th::BORDER
        },
        1,
    );
    p.icon(
        Icon::Search,
        search.x + 11,
        search.y + (search.h - 16) / 2,
        16,
        th::TEXT_DIM,
    );
    let kb_edit = app
        .edit
        .as_ref()
        .filter(|e| e.target == EditTarget::KeyboardSearch);
    let kb_query = kb_edit
        .map(|e| e.text.as_str())
        .unwrap_or(&app.settings_ui.kb_search);
    let kb_base = p.base(search, p.m.type_.small);
    if kb_query.is_empty() {
        p.text(
            p.m.type_.small,
            false,
            search.x + 36,
            kb_base,
            "Search commands or shortcuts…",
            th::TEXT_FAINT,
        );
    } else if let Some(e) = kb_edit {
        let tx = search.x + 36;
        let (shown, before) = ellipsize_around(
            p,
            p.m.type_.small,
            &e.text,
            e.cursor,
            (search.w - 90).max(1),
        );
        p.text(p.m.type_.small, false, tx, kb_base, &shown, th::TEXT);
        let caret = tx + p.width(p.m.type_.small, false, &before) + 1;
        p.fill(caret, search.y + 7, 1, search.h - 14, th::FOCUS);
    } else {
        p.text(
            p.m.type_.small,
            false,
            search.x + 36,
            kb_base,
            kb_query,
            th::TEXT,
        );
    }
    p.text_right(
        p.m.type_.tiny,
        false,
        search.right() - 10,
        p.base(search, p.m.type_.tiny),
        "/ to search",
        th::TEXT_FAINT,
    );
    for (filter, r) in app.keyboard_filter_rects(body) {
        let active = app.settings_ui.kb_show == filter;
        p.round(
            r,
            th::RADIUS_SMALL,
            if active { th::ORANGE_SOFT } else { th::PANE },
        );
        p.stroke_round(
            r,
            th::RADIUS_SMALL,
            if active { th::ORANGE } else { th::BORDER },
            1,
        );
        p.text_center(
            p.m.type_.tiny,
            active,
            r.x + r.w / 2,
            p.base(r, p.m.type_.tiny),
            filter.label(),
            if active {
                th::ORANGE_TEXT
            } else {
                th::TEXT_DIM
            },
        );
    }
    let cr = app.keyboard_category_rect(body);
    let active = app.settings_ui.kb_category.is_some();
    p.round(
        cr,
        th::RADIUS_SMALL,
        if active { th::ORANGE_SOFT } else { th::PANE },
    );
    p.stroke_round(
        cr,
        th::RADIUS_SMALL,
        if active { th::ORANGE } else { th::BORDER },
        1,
    );
    let cat_label = crate::i18n::tr(
        &app.cfg.language,
        app.settings_ui
            .kb_category
            .map(|c| c.label())
            .unwrap_or("All categories"),
    );
    p.text_center(
        p.m.type_.tiny,
        active,
        cr.x + cr.w / 2,
        p.base(cr, p.m.type_.tiny),
        &cat_label,
        if active {
            th::ORANGE_TEXT
        } else {
            th::TEXT_DIM
        },
    );

    // Command table.
    let (start, row_rects) = app.keyboard_list_geometry(body);
    let cmds = app.keyboard_visible_cmds();
    if cmds.is_empty() {
        p.text_center(
            p.m.type_.small,
            false,
            body.x + body.w / 2,
            body.y + 260,
            "No commands match this filter",
            th::TEXT_DIM,
        );
    }
    for (i, rr) in row_rects.iter().enumerate() {
        let Some(&cmd) = cmds.get(start + i) else {
            break;
        };
        let meta = commands::command(cmd);
        let selected = start + i == app.settings_ui.kb_sel;
        let customized =
            app.keymap.profile == crate::keymap::Profile::Custom && app.keymap.is_customized(cmd);
        if selected {
            p.round(*rr, th::RADIUS_SMALL, th::ELEVATED);
            p.stroke_round(*rr, th::RADIUS_SMALL, th::FOCUS, 1);
            p.rect(Rect::new(rr.x, rr.y + 5, 3, rr.h - 10), th::ORANGE);
        }
        p.text_fit(
            p.m.type_.small,
            selected,
            rr.x + 12,
            rr.y + 16,
            meta.label,
            rr.w / 2,
            th::TEXT,
        );
        p.text_fit(
            p.m.type_.tiny,
            false,
            rr.x + 12,
            rr.y + 30,
            &crate::i18n::tr(&app.cfg.language, meta.category.label()),
            rr.w / 2,
            th::TEXT_FAINT,
        );
        let chords = app.keymap.effective(cmd);
        if chords.is_empty() {
            p.text_right(
                p.m.type_.tiny,
                false,
                rr.right() - 12,
                rr.y + 24,
                "Unassigned",
                th::TEXT_FAINT,
            );
        } else {
            draw_chords_right(p, rr.right() - 12, rr.y + 8, chords, rr.w / 2);
        }
        if customized {
            p.text_right(
                p.m.type_.tiny,
                true,
                rr.right() - 12,
                rr.y + 30,
                "changed",
                th::ORANGE_TEXT,
            );
        }
    }

    // Actions.
    let actions = app.keyboard_action_rects(body);
    for (i, r) in actions.iter().enumerate() {
        let label = ["Reset command", "Reset all", "Export", "Import"][i];
        p.round(*r, th::RADIUS_SMALL, th::PANE);
        p.stroke_round(*r, th::RADIUS_SMALL, th::BORDER, 1);
        p.text_center(
            p.m.type_.tiny,
            false,
            r.x + r.w / 2,
            p.base(*r, p.m.type_.tiny),
            label,
            th::TEXT,
        );
    }
    if let Some((msg, error)) = app.status_text() {
        p.text_right(
            p.m.type_.tiny,
            false,
            body.right(),
            body.bottom() - 86,
            &msg,
            if error { th::WARN } else { th::TEXT_FAINT },
        );
    }
    p.text(
        p.m.type_.tiny,
        false,
        body.x,
        body.bottom() - 86,
        "Enter edits · A adds · D removes · R resets · P profile · C category",
        th::TEXT_FAINT,
    );

    // Shortcut capture card.
    if let Some(capture) = app.settings_ui.capture {
        p.blend(body.x, body.y, body.w, body.h, 0, 90);
        let r = app.keyboard_capture_rect(body);
        p.round(r, th::RADIUS, th::ELEVATED);
        p.stroke_round(r, th::RADIUS, th::ORANGE, 1);
        let cmd = match capture {
            KeyboardCapture::Replace(c, _) | KeyboardCapture::Add(c) => c,
        };
        p.text(
            p.m.type_.dialog,
            true,
            r.x + 20,
            r.y + 30,
            if matches!(capture, KeyboardCapture::Add(_)) {
                "Add shortcut"
            } else {
                "Assign shortcut"
            },
            th::TEXT,
        );
        p.text(
            p.m.type_.small,
            true,
            r.x + 20,
            r.y + 62,
            commands::command(cmd).label,
            th::ORANGE_TEXT,
        );
        let current = app.keymap.effective(cmd);
        let current_text = if current.is_empty() {
            "Current: unassigned".to_string()
        } else {
            format!(
                "Current: {}",
                current
                    .iter()
                    .map(crate::keymap::Chord::display)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        p.text(
            p.m.type_.tiny,
            false,
            r.x + 20,
            r.y + 86,
            &current_text,
            th::TEXT_DIM,
        );
        p.text(
            p.m.type_.body,
            false,
            r.x + 20,
            r.y + 120,
            "Press the desired key combination…",
            th::TEXT,
        );
        p.text(
            p.m.type_.tiny,
            false,
            r.x + 20,
            r.y + 140,
            "It will not run while being captured. Escape cancels.",
            th::TEXT_FAINT,
        );
        let esc = app.keyboard_capture_escape_rect(r);
        p.round(esc, th::RADIUS_SMALL, th::PANE);
        p.stroke_round(esc, th::RADIUS_SMALL, th::BORDER, 1);
        p.text_center(
            p.m.type_.tiny,
            false,
            esc.x + esc.w / 2,
            p.base(esc, p.m.type_.tiny),
            "Assign Escape",
            th::TEXT_DIM,
        );
    }

    // Conflict resolution card.
    if let Some(conflict) = app.settings_ui.conflict {
        p.blend(body.x, body.y, body.w, body.h, 0, 100);
        let r = app.keyboard_conflict_rect(body);
        p.round(r, th::RADIUS, th::ELEVATED);
        p.stroke_round(r, th::RADIUS, th::WARN, 1);
        p.text(
            p.m.type_.dialog,
            true,
            r.x + 20,
            r.y + 30,
            "Shortcut conflict",
            th::TEXT,
        );
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 20,
            r.y + 62,
            &format!(
                "{} is already assigned to {}.",
                conflict.chord.display(),
                commands::command(conflict.other).label
            ),
            r.w - 40,
            th::TEXT,
        );
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 20,
            r.y + 84,
            &format!(
                "Assigning it to {} removes it from {}.",
                commands::command(conflict.cmd).label,
                commands::command(conflict.other).label
            ),
            r.w - 40,
            th::TEXT_DIM,
        );
        p.text(
            p.m.type_.tiny,
            false,
            r.x + 20,
            r.y + 106,
            "Choose how to resolve this conflict.",
            th::TEXT_FAINT,
        );
        let bw = (r.w - 56) / 3;
        let by = r.bottom() - 48;
        let buttons = [
            (Rect::new(r.x + 16, by, bw, 30), "Replace assignment"),
            (Rect::new(r.x + 24 + bw, by, bw, 30), "Choose another"),
            (Rect::new(r.x + 32 + bw * 2, by, bw, 30), "Cancel"),
        ];
        for (i, (br, label)) in buttons.iter().enumerate() {
            p.round(
                *br,
                th::RADIUS_SMALL,
                if i == 0 { th::ORANGE } else { th::PANE },
            );
            p.stroke_round(
                *br,
                th::RADIUS_SMALL,
                if i == 0 { th::ORANGE } else { th::BORDER },
                1,
            );
            p.text_center(
                p.m.type_.tiny,
                false,
                br.x + br.w / 2,
                p.base(*br, p.m.type_.tiny),
                label,
                if i == 0 { th::SEL_TEXT } else { th::TEXT },
            );
        }
    }

    // Close affordance consistent with the rest of Settings.
    let close = Rect::new(body.right() - 72, body.bottom() - 38, 92, 28);
    p.round(close, th::RADIUS_SMALL, th::PANE);
    p.stroke_round(close, th::RADIUS_SMALL, th::BORDER, 1);
    p.text_center(
        p.m.type_.tiny,
        false,
        close.x + close.w / 2,
        p.base(close, p.m.type_.tiny),
        "Close",
        th::TEXT_DIM,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_wrapped(
    p: &mut Pen,
    size: f32,
    bold: bool,
    x: i32,
    y: i32,
    max_w: i32,
    text: &str,
    color: Px,
    max_lines: usize,
) {
    let mut line = String::new();
    let mut lines = 0usize;
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if p.width(size, bold, &candidate) > max_w && !line.is_empty() {
            p.text(
                size,
                bold,
                x,
                y + lines as i32 * (size * 1.35) as i32,
                &line,
                color,
            );
            lines += 1;
            if lines >= max_lines {
                return;
            }
            line = word.to_string();
        } else {
            line = candidate;
        }
    }
    if lines < max_lines && !line.is_empty() {
        p.text(
            size,
            bold,
            x,
            y + lines as i32 * (size * 1.35) as i32,
            &line,
            color,
        );
    }
}

fn dialog_button(p: &mut Pen, r: Rect, label: &str, hot: bool, primary: bool) {
    p.round(
        r,
        th::RADIUS_SMALL,
        if primary {
            if hot { th::ORANGE_HOVER } else { th::ORANGE }
        } else if hot {
            th::HOVER
        } else {
            th::PANE
        },
    );
    if !primary {
        p.stroke_round(r, th::RADIUS_SMALL, th::BORDER, 1);
    }
    p.text_center(
        p.m.type_.small,
        primary,
        r.x + r.w / 2,
        p.base(r, p.m.type_.small),
        label,
        if primary { th::SEL_TEXT } else { th::TEXT },
    );
}

fn draw_confirm(app: &App, p: &mut Pen) {
    let Some(c) = &app.confirm else { return };
    scrim(p, app.x.w as i32, app.x.h as i32);
    let r = app.confirm_rect();
    dialog_head(app, p, r, Icon::Info, &c.title);
    draw_wrapped(
        p,
        p.m.type_.body,
        false,
        r.x + 20,
        r.y + 60,
        r.w - 40,
        &c.detail,
        th::TEXT_DIM,
        3,
    );
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 20,
        r.bottom() - 60,
        "Enter confirms · Esc cancels",
        th::TEXT_FAINT,
    );
    let b = app.confirm_buttons(r);
    dialog_button(
        p,
        b[0],
        "Cancel",
        app.hover == Hover::DialogButton(0),
        false,
    );
    dialog_button(
        p,
        b[1],
        c.confirm_label,
        app.hover == Hover::DialogButton(1),
        true,
    );
}

fn draw_conflict(app: &App, p: &mut Pen) {
    let Some(c) = &app.conflict else { return };
    scrim(p, app.x.w as i32, app.x.h as i32);
    let r = app.conflict_rect();
    dialog_head(app, p, r, Icon::Copy, "Conflicts need a decision");
    let n = c.conflicts.len();
    let sample = c
        .conflicts
        .first()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    draw_wrapped(
        p,
        p.m.type_.body,
        false,
        r.x + 20,
        r.y + 58,
        r.w - 40,
        &format!("{n} destination item(s) already exist. {sample}"),
        th::TEXT_DIM,
        2,
    );
    p.text_fit(
        p.m.type_.tiny,
        false,
        r.x + 20,
        r.y + 82,
        "R replace · Shift+R replace all · S skip · Shift+S skip all · K keep both · Shift+K keep all · Esc cancel.",
        r.w - 40,
        th::TEXT_FAINT,
    );
    let b = app.conflict_buttons(r);
    for (i, (label, primary)) in [
        ("Replace", false),
        ("Skip", false),
        ("Keep both", true),
        ("Cancel", false),
    ]
    .iter()
    .enumerate()
    {
        dialog_button(
            p,
            b[i],
            label,
            app.hover == Hover::DialogButton(i as u8),
            *primary,
        );
    }
}

fn draw_operation(app: &App, p: &mut Pen) {
    if let Some(report) = &app.report {
        draw_op_report(app, p, report);
        return;
    }
    let Some(op) = &app.progress else { return };
    scrim(p, app.x.w as i32, app.x.h as i32);
    let r = app.operation_rect();
    dialog_head(app, p, r, Icon::Copy, "File operation");
    p.text_fit(
        p.m.type_.body,
        false,
        r.x + 20,
        r.y + 60,
        if op.current.is_empty() {
            "Working…"
        } else {
            &op.current
        },
        r.w - 40,
        th::TEXT,
    );
    let frac = if op.total > 0 {
        (op.done as f32 / op.total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let track = Rect::new(r.x + 20, r.y + 88, r.w - 40, 8);
    p.round(track, th::RADIUS_SMALL, th::WINDOW);
    p.fill(
        track.x,
        track.y,
        (track.w as f32 * frac) as i32,
        track.h,
        th::ORANGE,
    );
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 20,
        r.y + 116,
        &format!("{} / {}", op.done, op.total.max(1)),
        th::TEXT_DIM,
    );
    let cancel = app.operation_cancel_rect(r);
    dialog_button(
        p,
        cancel,
        "Cancel",
        app.hover == Hover::DialogButton(0),
        false,
    );
}

fn draw_op_report(app: &App, p: &mut Pen, report: &crate::app::OpReport) {
    scrim(p, app.x.w as i32, app.x.h as i32);
    let r = app.operation_rect();
    dialog_head(app, p, r, Icon::Copy, "Operation report");
    p.text_fit(
        p.m.type_.body,
        false,
        r.x + 20,
        r.y + 58,
        &report.summary,
        r.w - 40,
        th::TEXT,
    );
    let mut y = r.y + 84;
    if let Some(error) = &report.error {
        p.text_fit(p.m.type_.tiny, false, r.x + 20, y, error, r.w - 40, th::ERR);
        y += 20;
    }
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 20,
        y,
        "Outcome",
        th::TEXT_FAINT,
    );
    p.text(p.m.type_.tiny, false, r.x + 92, y, "Item", th::TEXT_FAINT);
    y += 16;
    let row_h = 18;
    let max_rows = ((r.bottom() - 56 - y) / row_h).max(1) as usize;
    p.clip(Rect::new(r.x + 16, y, r.w - 32, max_rows as i32 * row_h));
    for (path, outcome, reason) in report.items.iter().skip(report.scroll).take(max_rows) {
        let (label, colour) = match outcome {
            crate::ops::ItemOutcome::Done => ("done", th::OK),
            crate::ops::ItemOutcome::Skipped => ("skipped", th::TEXT_DIM),
            crate::ops::ItemOutcome::Failed => ("failed", th::ERR),
        };
        p.text(p.m.type_.tiny, false, r.x + 20, y, label, colour);
        let detail = match reason {
            Some(reason) => format!("{} — {reason}", path.display()),
            None => path.display().to_string(),
        };
        p.text_fit(
            p.m.type_.tiny,
            false,
            r.x + 92,
            y,
            &detail,
            r.w - 116,
            th::TEXT,
        );
        y += row_h;
    }
    p.unclip();
    let can_retry = !report.failed.is_empty()
        && report.plan.as_ref().is_some_and(|plan| {
            matches!(plan.kind, crate::ops::Kind::Copy | crate::ops::Kind::Move)
        });
    if can_retry {
        dialog_button(
            p,
            app.operation_retry_rect(r),
            "Retry failed",
            app.hover == crate::app::Hover::DialogButton(1),
            true,
        );
    }
    dialog_button(
        p,
        app.operation_cancel_rect(r),
        "Close",
        app.hover == crate::app::Hover::DialogButton(0),
        false,
    );
}

fn draw_trash(app: &App, p: &mut Pen) {
    scrim(p, app.x.w as i32, app.x.h as i32);
    let r = app.trash_rect();
    dialog_head(app, p, r, Icon::Trash, "Trash");
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.y + 58,
        "Name",
        th::TEXT_FAINT,
    );
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 220,
        r.y + 58,
        "Original location",
        th::TEXT_FAINT,
    );
    p.text(
        p.m.type_.tiny,
        false,
        r.x + r.w - 270,
        r.y + 58,
        "Deleted",
        th::TEXT_FAINT,
    );
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 16,
        r.y + 58,
        "Size",
        th::TEXT_FAINT,
    );
    if app.trash_loading {
        p.text_center(
            p.m.type_.body,
            false,
            r.x + r.w / 2,
            r.y + 160,
            "Reading Trash…",
            th::TEXT_DIM,
        );
    } else if let Some(state) = &app.trash {
        if let Some(err) = &state.error {
            p.text_fit(
                p.m.type_.small,
                false,
                r.x + 16,
                r.y + 130,
                err,
                r.w - 32,
                th::ERR,
            );
        } else if state.entries.is_empty() {
            p.text_center(
                p.m.type_.body,
                false,
                r.x + r.w / 2,
                r.y + 160,
                "Trash is empty",
                th::TEXT_DIM,
            );
        }
        for (i, rr) in app.trash_rows(r).iter().enumerate() {
            let idx = state.scroll + i;
            let Some(e) = state.entries.get(idx) else {
                break;
            };
            let selected = idx == state.sel;
            if selected {
                p.round(*rr, th::RADIUS_SMALL, th::SEL_ROW);
            } else if app.hover == Hover::TrashRow(i) {
                p.round(*rr, th::RADIUS_SMALL, th::HOVER);
            }
            let fg = if selected { th::SEL_TEXT } else { th::TEXT };
            p.text_fit(
                p.m.type_.small,
                selected,
                rr.x + 8,
                p.base(*rr, p.m.type_.small),
                &e.name,
                190,
                fg,
            );
            p.text_fit(
                p.m.type_.small,
                false,
                rr.x + 204,
                p.base(*rr, p.m.type_.small),
                &e.original.display().to_string(),
                rr.w - 470,
                if selected { th::SEL_TEXT } else { th::TEXT_DIM },
            );
            if e.raw_original {
                // Interoperability note: this record's original path is not
                // valid UTF-8; other managers may not decode it.
                p.text(
                    p.m.type_.tiny,
                    true,
                    rr.x + 204,
                    p.base(*rr, p.m.type_.tiny) + 16,
                    "non-UTF-8 original",
                    th::ORANGE_TEXT,
                );
            }
            p.text(
                p.m.type_.tiny,
                false,
                rr.x + rr.w - 250,
                p.base(*rr, p.m.type_.tiny),
                &e.date,
                if selected {
                    th::SEL_TEXT
                } else {
                    th::TEXT_FAINT
                },
            );
            p.text_right(
                p.m.type_.tiny,
                false,
                rr.right() - 8,
                p.base(*rr, p.m.type_.tiny),
                &fmt_size(e.size),
                if selected {
                    th::SEL_TEXT
                } else {
                    th::TEXT_FAINT
                },
            );
        }
    }
    let b = app.trash_buttons(r);
    for (i, (label, primary)) in [
        ("Restore", true),
        ("Restore to…", false),
        ("Delete permanently", false),
        ("Empty Trash", false),
        ("Close", false),
    ]
    .iter()
    .enumerate()
    {
        dialog_button(
            p,
            b[i],
            label,
            app.hover == Hover::DialogButton(i as u8),
            *primary,
        );
    }
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 16,
        r.bottom() - 60,
        "↑/↓ select · Enter restore · Restore to… chooses a folder · Delete permanently deletes · Esc closes",
        th::TEXT_FAINT,
    );
}

fn draw_menu(app: &App, p: &mut Pen) {
    let r = app.menu_rect();
    p.blend(0, 0, app.x.w as i32, app.x.h as i32, 0, 20);
    p.round(r, th::RADIUS, th::ELEVATED);
    p.stroke_round(r, th::RADIUS, th::BORDER_STRONG, 1);
    let rows = app.menu_rows(r);
    let entries = app.menu_entries();
    for (i, rr) in rows.iter().enumerate() {
        let (cmd, label) = &entries[i];
        let cmd = *cmd;
        let hot = i == app.menu.sel || app.hover == Hover::MenuRow(i);
        if hot {
            p.round(*rr, th::RADIUS_SMALL, th::ORANGE_SOFT);
        }
        let disabled = app.command_reason(cmd).is_some();
        p.icon(
            command_icon(cmd),
            rr.x + 10,
            rr.y + (rr.h - 16) / 2,
            16,
            if disabled {
                th::TEXT_FAINT
            } else {
                th::TEXT_DIM
            },
        );
        if app.menu_checked(cmd) {
            p.icon(
                Icon::Check,
                rr.x + 28,
                rr.y + (rr.h - 12) / 2,
                12,
                th::ORANGE_TEXT,
            );
        }
        let label = crate::i18n::tr(&app.cfg.language, label);
        p.text_fit(
            p.m.type_.body,
            false,
            rr.x + 46,
            p.base(*rr, p.m.type_.body),
            &label,
            rr.w - 126,
            if disabled { th::TEXT_FAINT } else { th::TEXT },
        );
        let shortcut = app.shortcut_text(cmd);
        if !shortcut.is_empty() {
            p.text_right(
                p.m.type_.tiny,
                false,
                rr.right() - 10,
                p.base(*rr, p.m.type_.tiny),
                &shortcut,
                th::TEXT_FAINT,
            );
        }
    }
    if app.menu.kind != crate::app::MenuKind::Application {
        p.text(
            p.m.type_.tiny,
            false,
            r.x + 12,
            r.bottom() - 7,
            "Esc closes · disabled commands show a reason on click",
            th::TEXT_FAINT,
        );
    }
}

enum HelpItem {
    Command(&'static commands::Command),
    Mouse(&'static str, &'static str),
}

struct HelpSection {
    header: String,
    rows: Vec<HelpItem>,
}

const MOUSE_HELP: &[(&str, &str)] = &[
    ("Click", "Focus or select an item"),
    ("Double-click", "Open a folder or preview a file"),
    ("Ctrl+Click", "Toggle an item in the selection"),
    ("Shift+Click", "Extend the selection from the anchor"),
    ("Right-click", "Context menu for the selection or pane"),
    ("Wheel", "Scroll the pane under the pointer"),
    ("Drag divider", "Resize adjacent panes"),
    ("Click tab / + / x", "Switch, create or close a tab"),
    ("Click F-key", "Run the command shown in the strip"),
];

fn help_sections(app: &App) -> Vec<HelpSection> {
    let q = app.help_query.to_lowercase();
    let matches = |hay: &str| q.is_empty() || hay.to_lowercase().contains(&q);
    let mut sections = Vec::new();
    for cat in commands::Category::ORDER {
        let mut rows = Vec::new();
        for c in commands::category_commands(cat) {
            if !c.reference {
                continue;
            }
            let chords = app.keymap.effective(c.id);
            if chords.is_empty() {
                continue;
            }
            let shortcut = chords
                .iter()
                .map(|ch| ch.display())
                .collect::<Vec<_>>()
                .join(" ");
            let hay = format!(
                "{} {} {} {} {}",
                c.label,
                c.desc,
                cat.label(),
                crate::i18n::tr(&app.cfg.language, cat.label()),
                shortcut
            );
            if matches(&hay) {
                rows.push(HelpItem::Command(c));
            }
        }
        if !rows.is_empty() {
            sections.push(HelpSection {
                header: crate::i18n::tr(&app.cfg.language, cat.label()),
                rows,
            });
        }
    }
    let mouse: Vec<HelpItem> = MOUSE_HELP
        .iter()
        .copied()
        .filter(|(a, b)| matches(&format!("{a} {b}")))
        .map(|(a, b)| HelpItem::Mouse(a, b))
        .collect();
    if !mouse.is_empty() {
        sections.push(HelpSection {
            header: crate::i18n::tr(&app.cfg.language, "Mouse interactions"),
            rows: mouse,
        });
    }
    sections
}

fn keycap_w(p: &mut Pen, text: &str) -> i32 {
    p.width(p.m.type_.tiny, false, text) + 12
}

fn chord_w(p: &mut Pen, chord: &crate::keymap::Chord) -> i32 {
    let tokens = chord.tokens();
    let mut w = 0;
    for (i, t) in tokens.iter().enumerate() {
        if i > 0 {
            w += 4;
        }
        w += keycap_w(p, t);
    }
    w
}

fn chords_w(p: &mut Pen, chords: &[crate::keymap::Chord]) -> i32 {
    let mut w = 0;
    for (i, c) in chords.iter().enumerate() {
        if i > 0 {
            w += 16;
        }
        w += chord_w(p, c);
    }
    w
}

fn draw_chords_right(p: &mut Pen, right: i32, y: i32, chords: &[crate::keymap::Chord], max_w: i32) {
    let total = chords_w(p, chords);
    if total > max_w {
        let text = chords
            .iter()
            .map(|c| c.display())
            .collect::<Vec<_>>()
            .join(" / ");
        p.text_right(p.m.type_.tiny, false, right, y + 13, &text, th::TEXT_DIM);
        return;
    }
    let mut x = right - total;
    for (ci, chord) in chords.iter().enumerate() {
        if ci > 0 {
            p.text(p.m.type_.tiny, false, x + 5, y + 13, "/", th::TEXT_FAINT);
            x += 16;
        }
        let tokens = chord.tokens();
        for (ti, t) in tokens.iter().enumerate() {
            if ti > 0 {
                x += 4;
            }
            let cw = keycap_w(p, t);
            let cap = Rect::new(x, y, cw, 18);
            p.round(cap, 4, th::PANE);
            p.stroke_round(cap, 4, th::BORDER, 1);
            let col = if ti + 1 == tokens.len() {
                th::TEXT
            } else {
                th::TEXT_DIM
            };
            p.text_center(p.m.type_.tiny, false, cap.x + cap.w / 2, cap.y + 13, t, col);
            x += cw;
        }
    }
}

fn draw_help(app: &App, p: &mut Pen) {
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    scrim(p, w, h);
    let r = app.help_rect();
    dialog_head(app, p, r, Icon::Help, "Keyboard shortcuts");

    // Search.
    let search = app.help_search_rect(r);
    p.round(search, th::RADIUS, th::WINDOW);
    p.stroke_round(
        search,
        th::RADIUS,
        if app
            .edit
            .as_ref()
            .map(|e| e.target == EditTarget::HelpSearch)
            .unwrap_or(false)
        {
            th::FOCUS
        } else {
            th::BORDER
        },
        1,
    );
    p.icon(
        Icon::Search,
        search.x + 11,
        search.y + (search.h - 16) / 2,
        16,
        th::TEXT_DIM,
    );
    let base = p.base(search, p.m.type_.small);
    let editing = app
        .edit
        .as_ref()
        .filter(|e| e.target == EditTarget::HelpSearch);
    let query = editing.map(|e| e.text.as_str()).unwrap_or(&app.help_query);
    if query.is_empty() {
        p.text(
            p.m.type_.small,
            false,
            search.x + 36,
            base,
            "Search shortcuts…",
            th::TEXT_FAINT,
        );
    } else {
        let tx = search.x + 36;
        let maxw = (search.w - 78).max(1);
        if let Some(e) = editing {
            let (shown, before) = ellipsize_around(p, p.m.type_.small, &e.text, e.cursor, maxw);
            p.text(p.m.type_.small, false, tx, base, &shown, th::TEXT);
            let caret = tx + p.width(p.m.type_.small, false, &before) + 1;
            p.fill(caret, search.y + 7, 1, search.h - 14, th::FOCUS);
        } else {
            p.text(p.m.type_.small, false, tx, base, query, th::TEXT);
        }
        p.icon(
            Icon::Close,
            search.right() - 26,
            search.y + (search.h - 12) / 2,
            12,
            th::TEXT_FAINT,
        );
    }

    let top = search.bottom() + 8;
    let bottom = r.bottom() - 56;
    let sections = help_sections(app);
    let row_h = 26;
    let wide = r.w >= 780;
    let cols = if wide { 2 } else { 1 };
    let gap = 28;
    let col_w = (r.w - 40 - gap * (cols as i32 - 1)) / cols as i32;
    let cap = (((bottom - top) / row_h).max(1)) as usize;
    let start = app.help_scroll.min(sections.len().saturating_sub(1));
    if sections.is_empty() {
        p.icon(
            Icon::Search,
            r.x + r.w / 2 - 18,
            r.y + r.h / 2 - 42,
            36,
            th::TEXT_FAINT,
        );
        p.text_center(
            p.m.type_.body,
            false,
            r.x + r.w / 2,
            r.y + r.h / 2,
            "No shortcuts match your search",
            th::TEXT_DIM,
        );
        p.text_center(
            p.m.type_.tiny,
            false,
            r.x + r.w / 2,
            r.y + r.h / 2 + 22,
            "Try a command name, category or key combination.",
            th::TEXT_FAINT,
        );
    }
    // Pack whole sections into columns. A category header is never separated
    // from its rows, and overflowing sections move as a unit.
    let mut col = 0usize;
    let mut used = 0usize;
    for section in sections.iter().skip(start) {
        let need = 1 + section.rows.len();
        if used > 0 && used + need > cap {
            col += 1;
            used = 0;
        }
        if col >= cols {
            break;
        }
        let x = r.x + 20 + col as i32 * (col_w + gap);
        let mut y = top + used as i32 * row_h;
        if used > 0 {
            p.hline(x, y - 6, col_w, th::BORDER);
        }
        p.text(
            p.m.type_.tiny,
            true,
            x,
            y + 16,
            &section.header.to_uppercase(),
            th::ORANGE_TEXT,
        );
        y += row_h;
        for row in &section.rows {
            match row {
                HelpItem::Command(c) => {
                    p.text_fit(
                        p.m.type_.small,
                        false,
                        x,
                        y + 17,
                        c.label,
                        col_w - 150,
                        th::TEXT,
                    );
                    draw_chords_right(
                        p,
                        x + col_w,
                        y,
                        app.keymap.effective(c.id),
                        (col_w / 2).max(120),
                    );
                }
                HelpItem::Mouse(a, b) => {
                    p.text(p.m.type_.small, false, x, y + 17, a, th::TEXT);
                    p.text_fit(
                        p.m.type_.tiny,
                        false,
                        x + 150,
                        y + 17,
                        b,
                        col_w - 156,
                        th::TEXT_DIM,
                    );
                }
            }
            y += row_h;
        }
        used += need;
    }

    // Footer: active profile, customization entry point and dismissal.
    p.hline(r.x, bottom + 6, r.w, th::BORDER);
    let chip = Rect::new(r.x + 20, r.bottom() - 44, 210, 28);
    p.text(
        p.m.type_.tiny,
        false,
        chip.x,
        chip.y + 12,
        "PROFILE",
        th::TEXT_FAINT,
    );
    p.text(
        p.m.type_.small,
        true,
        chip.x,
        chip.y + 26,
        app.keymap.profile.label(),
        th::TEXT,
    );
    let customize = app.help_customize_rect(r);
    let hot = app.hover == Hover::CloseDialog
        || (app.mouse.0 >= customize.x
            && app.mouse.0 < customize.right()
            && app.mouse.1 >= customize.y
            && app.mouse.1 < customize.bottom());
    p.round(
        customize,
        th::RADIUS_SMALL,
        if hot { th::HOVER } else { th::PANE },
    );
    p.stroke_round(customize, th::RADIUS_SMALL, th::BORDER, 1);
    p.text_center(
        p.m.type_.small,
        false,
        customize.x + customize.w / 2,
        p.base(customize, p.m.type_.small),
        "Customize shortcuts…",
        th::TEXT,
    );
    p.text_right(
        p.m.type_.tiny,
        false,
        customize.x - 18,
        p.base(customize, p.m.type_.tiny),
        "Esc closes · scroll for more",
        th::TEXT_FAINT,
    );
}

fn draw_diagnostics(app: &App, p: &mut Pen) {
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    scrim(p, w, h);
    let r = app.diagnostics_rect();
    dialog_head(app, p, r, Icon::Info, "Diagnostics — measured");
    let t = &app.tel;
    let lines = [
        format!(
            "enumeration     last {:.2} ms   p50 {:.2}   p95 {:.2}",
            t.enum_ms.last(),
            t.enum_ms.p50(),
            t.enum_ms.p95()
        ),
        format!(
            "metadata        {:.1} µs/entry   batch p95 {:.2} ms",
            t.meta_per_entry_us.last(),
            t.meta_ms.p95()
        ),
        format!(
            "first paint     {}",
            t.first_paint_ms
                .map(|v| format!("{v:.2} ms"))
                .unwrap_or_else(|| "-".into())
        ),
        format!(
            "frame app time  p50 {:.2} ms   p99 {:.2} ms",
            t.frame_ms.p50(),
            t.frame_ms.p99()
        ),
        format!(
            "thumb decode    p50 {:.1} ms   p95 {:.1} ms",
            t.decode_ms.p50(),
            t.decode_ms.p95()
        ),
        format!(
            "first thumbnail {}   viewport {}",
            t.first_thumb_ms
                .map(|v| format!("{v:.1} ms"))
                .unwrap_or_else(|| "-".into()),
            t.viewport_done_ms
                .map(|v| format!("{v:.1} ms"))
                .unwrap_or_else(|| "-".into())
        ),
        format!(
            "memory          app {:.1} MiB + workers {:.1} MiB = aggregate {:.1} MiB   cpu {:.1}%",
            t.rss_kb as f64 / 1024.0,
            t.worker_rss_kb.saturating_sub(t.rss_kb) as f64 / 1024.0,
            t.worker_rss_kb as f64 / 1024.0,
            t.cpu_pct
        ),
        format!(
            "workers         crashes {}   timeouts {}   restarts {}   spawn-fail {}",
            t.worker_crashes, t.worker_timeouts, t.worker_restarts, t.worker_spawn_failures
        ),
        format!(
            "content         queued {}   decoded {}   failed {}   stale {}",
            app.content.queue_len(),
            t.c_decoded,
            t.c_failed,
            t.c_stale
        ),
        format!(
            "cache           {}/{} entries  {:.1}/{:.0} MiB  hit {:.1}%  corrupt {}  stale {}",
            app.cache_snap.entries,
            t.cache_entries,
            app.cache_snap.bytes as f64 / 1048576.0,
            app.cache_snap.budget as f64 / 1048576.0,
            t.thumb_hit_rate * 100.0,
            t.cache_corrupt,
            t.cache_stale
        ),
        format!(
            "read bytes      {}   decode ms total {:.0}",
            t.c_bytes_read,
            t.c_decode_us as f64 / 1000.0
        ),
    ];
    let mut y = r.y + 78;
    for line in lines {
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 20,
            y,
            &line,
            r.w - 40,
            th::TEXT,
        );
        y += 26;
    }
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 20,
        r.bottom() - 18,
        "The status-bar chip or the Diagnostics command closes this panel. Assign a shortcut in Settings. No idle sampling.",
        th::TEXT_FAINT,
    );
}

// ---------------------------------------------------------------- helpers

fn ellipsize_around(
    p: &mut Pen,
    size: f32,
    text: &str,
    cursor: usize,
    max_w: i32,
) -> (String, String) {
    if p.width(size, false, text) <= max_w {
        let before: String = text.chars().take(cursor).collect();
        return (text.to_string(), before);
    }
    let chars: Vec<char> = text.chars().collect();
    // Keep the caret in view: centre a 48-character window on it.
    let start = cursor.saturating_sub(24);
    let end = (start + 48).min(chars.len());
    let mut shown = String::new();
    if start > 0 {
        shown.push('…');
    }
    shown.extend(chars[start..end].iter());
    if end < chars.len() {
        shown.push('…');
    }
    let mut before = String::new();
    if start > 0 {
        before.push('…');
    }
    for c in chars[start.min(cursor)..cursor].iter() {
        before.push(*c);
    }
    (shown, before)
}

/// Inline field drawing shared by the pattern and starting-number boxes.
fn draw_batch_field(
    app: &App,
    p: &mut Pen,
    r: Rect,
    target: EditTarget,
    value: &str,
    focused: bool,
) {
    p.round(r, th::RADIUS_SMALL, th::WINDOW);
    p.stroke_round(
        r,
        th::RADIUS_SMALL,
        if focused { th::FOCUS } else { th::BORDER },
        1,
    );
    let (text, cursor) = match &app.edit {
        Some(edit) if edit.target == target => (edit.text.as_str(), Some(edit.cursor)),
        _ => (value, None),
    };
    let (shown, before) = ellipsize_around(p, p.m.type_.body, text, cursor.unwrap_or(0), r.w - 20);
    p.text(
        p.m.type_.body,
        false,
        r.x + 10,
        p.base(r, p.m.type_.body),
        &shown,
        th::TEXT,
    );
    if cursor.is_some() {
        let caret_x = r.x + 10 + p.width(p.m.type_.body, false, &before) + 1;
        p.fill(caret_x, r.y + 9, 1, r.h - 18, th::FOCUS);
    }
}

fn draw_batch_rename(app: &App, p: &mut Pen) {
    let Some(state) = &app.batch_rename else {
        return;
    };
    scrim(p, app.x.w as i32, app.x.h as i32);
    let r = app.batch_rename_rect();
    dialog_head(app, p, r, Icon::Edit, "Batch rename");
    p.text_fit(
        p.m.type_.tiny,
        false,
        r.x + 46,
        r.y + 46,
        "Pattern tokens: {name}, {ext}, {n}. Existing items are never overwritten.",
        r.w - 96,
        th::TEXT_FAINT,
    );
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.y + 72,
        "Pattern",
        th::TEXT_DIM,
    );
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 16,
        r.y + 72,
        "Start",
        th::TEXT_DIM,
    );
    let pattern_rect = app.batch_pattern_rect(r);
    let start_rect = app.batch_start_rect(r);
    draw_batch_field(
        app,
        p,
        pattern_rect,
        EditTarget::BatchPattern,
        &state.pattern,
        state.focus == BatchFocus::Pattern
            || app
                .edit
                .as_ref()
                .is_some_and(|e| e.target == EditTarget::BatchPattern),
    );
    draw_batch_field(
        app,
        p,
        start_rect,
        EditTarget::BatchStart,
        &state.start,
        state.focus == BatchFocus::Start
            || app
                .edit
                .as_ref()
                .is_some_and(|e| e.target == EditTarget::BatchStart),
    );
    let preserve = app.batch_preserve_rect(r);
    if state.focus == BatchFocus::Preserve {
        p.round(preserve, th::RADIUS_SMALL, th::HOVER);
    }
    p.text(
        p.m.type_.small,
        false,
        preserve.x + 4,
        p.base(preserve, p.m.type_.small),
        if state.preserve_ext { "[x]" } else { "[ ]" },
        th::TEXT,
    );
    p.text(
        p.m.type_.small,
        false,
        preserve.x + 34,
        p.base(preserve, p.m.type_.small),
        "Keep original extension when the pattern has no {ext}",
        th::TEXT_DIM,
    );
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.y + 164,
        "Current",
        th::TEXT_FAINT,
    );
    p.text(
        p.m.type_.tiny,
        false,
        r.x + (r.w / 2),
        r.y + 164,
        "New name",
        th::TEXT_FAINT,
    );
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 16,
        r.y + 164,
        "Status",
        th::TEXT_FAINT,
    );
    for (i, row_rect) in app.batch_rename_rows(r).iter().enumerate() {
        let idx = state.scroll + i;
        let Some(row) = state.preview.get(idx) else {
            break;
        };
        let (status, color) = match row.state {
            BatchRowState::Ok => ("ready", th::TEXT_FAINT),
            BatchRowState::Unchanged => ("unchanged", th::TEXT_FAINT),
            BatchRowState::Invalid => ("invalid", th::ERR),
            BatchRowState::Duplicate => ("duplicate", th::ERR),
            BatchRowState::Exists => ("exists", th::ERR),
        };
        p.text_fit(
            p.m.type_.small,
            false,
            row_rect.x + 8,
            p.base(*row_rect, p.m.type_.small),
            &row.old,
            row_rect.w / 2 - 16,
            th::TEXT_DIM,
        );
        p.text_fit(
            p.m.type_.small,
            false,
            row_rect.x + row_rect.w / 2,
            p.base(*row_rect, p.m.type_.small),
            &row.new,
            row_rect.w / 2 - 90,
            if row.state == BatchRowState::Ok {
                th::TEXT
            } else {
                color
            },
        );
        p.text_right(
            p.m.type_.tiny,
            false,
            row_rect.right() - 8,
            p.base(*row_rect, p.m.type_.tiny),
            status,
            color,
        );
    }
    if let Some(error) = &state.error {
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 16,
            r.bottom() - 72,
            error,
            r.w - 32,
            th::ERR,
        );
    }
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 300,
        r.bottom() - 58,
        "Enter edits · Tab next field · Esc closes",
        th::TEXT_FAINT,
    );
    let [rename, cancel] = app.batch_rename_buttons(r);
    dialog_button(
        p,
        cancel,
        "Cancel",
        app.hover == Hover::DialogButton(0),
        false,
    );
    dialog_button(
        p,
        rename,
        "Rename",
        app.hover == Hover::DialogButton(1),
        true,
    );
}

fn draw_archive_list(app: &App, p: &mut Pen) {
    scrim(p, app.x.w as i32, app.x.h as i32);
    let r = app.archive_list_rect();
    dialog_head(app, p, r, Icon::Archive, "Archive contents");
    let list_w = app.archive_list_width(r);
    let preview = app.archive_preview_rect(r);
    if let Some(state) = &app.archive_list {
        let archive_name = state
            .archive
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| state.archive.display().to_string());
        let mut crumbs = archive_name;
        for part in &state.current {
            crumbs.push_str(" / ");
            crumbs.push_str(part);
        }
        p.text_fit(
            p.m.type_.tiny,
            false,
            r.x + 46,
            r.y + 46,
            &crumbs,
            r.w - 96,
            th::TEXT_FAINT,
        );
        p.text(
            p.m.type_.tiny,
            false,
            r.x + 16,
            r.y + 92,
            "Name",
            th::TEXT_FAINT,
        );
        p.text_right(
            p.m.type_.tiny,
            false,
            r.x + list_w - 100,
            r.y + 92,
            "Modified",
            th::TEXT_FAINT,
        );
        p.text_right(
            p.m.type_.tiny,
            false,
            r.x + list_w - 16,
            r.y + 92,
            "Size",
            th::TEXT_FAINT,
        );
        if state.loading {
            p.text_center(
                p.m.type_.body,
                false,
                r.x + list_w / 2,
                r.y + 180,
                "Reading archive…",
                th::TEXT_DIM,
            );
        } else if let Some(err) = &state.error {
            p.text_fit(
                p.m.type_.small,
                false,
                r.x + 16,
                r.y + 150,
                err,
                list_w - 32,
                th::ERR,
            );
        } else if state.children.is_empty() {
            p.text_center(
                p.m.type_.body,
                false,
                r.x + list_w / 2,
                r.y + 180,
                if state.current.is_empty() {
                    "Archive has no entries"
                } else {
                    "This archive folder is empty"
                },
                th::TEXT_DIM,
            );
        }
        for (i, rr) in app.archive_list_rows(r).iter().enumerate() {
            let idx = state.scroll + i;
            let Some(child) = state.children.get(idx) else {
                break;
            };
            let selected = idx == state.sel;
            if selected {
                p.round(*rr, th::RADIUS_SMALL, th::SEL_ROW);
            } else if app.hover == Hover::ArchiveRow(i) {
                p.round(*rr, th::RADIUS_SMALL, th::HOVER);
            }
            let name = if child.is_dir {
                format!("{}/", child.name)
            } else {
                child.name.clone()
            };
            let fg = if selected { th::SEL_TEXT } else { th::TEXT };
            p.text_fit(
                p.m.type_.small,
                selected,
                rr.x + 8,
                p.base(*rr, p.m.type_.small),
                &name,
                rr.w - 112,
                fg,
            );
            p.text_right(
                p.m.type_.tiny,
                false,
                rr.x + rr.w - 84,
                p.base(*rr, p.m.type_.tiny),
                &child.date,
                if selected {
                    th::SEL_TEXT
                } else {
                    th::TEXT_FAINT
                },
            );
            if !child.is_dir {
                p.text_right(
                    p.m.type_.tiny,
                    false,
                    rr.right() - 8,
                    p.base(*rr, p.m.type_.tiny),
                    &fmt_size(child.size),
                    if selected {
                        th::SEL_TEXT
                    } else {
                        th::TEXT_FAINT
                    },
                );
            }
        }
        p.text(
            p.m.type_.tiny,
            false,
            r.x + 16,
            r.bottom() - 58,
            if state.truncated {
                "Listing truncated at 10,000 entries"
            } else {
                "Enter opens a folder · Backspace goes up · E extracts"
            },
            th::TEXT_FAINT,
        );
        // Preview panel.
        p.round(preview, th::RADIUS_SMALL, th::WINDOW);
        p.stroke_round(preview, th::RADIUS_SMALL, th::BORDER, 1);
        if state.preview_loading {
            p.text_center(
                p.m.type_.small,
                false,
                preview.x + preview.w / 2,
                preview.y + preview.h / 2,
                "Loading preview…",
                th::TEXT_DIM,
            );
        } else {
            match &state.preview {
                Some(crate::ops::ArchivePreview::Text {
                    lines,
                    truncated,
                    bytes,
                }) => {
                    p.text_fit(
                        p.m.type_.tiny,
                        false,
                        preview.x + 10,
                        preview.y + 20,
                        &format!(
                            "Text · {} · {}",
                            fmt_size(*bytes),
                            if *truncated { "truncated" } else { "complete" }
                        ),
                        preview.w - 20,
                        th::TEXT_FAINT,
                    );
                    let row_h = 13;
                    let count = ((preview.h - 34) / row_h).max(1) as usize;
                    for (i, line) in lines.iter().take(count).enumerate() {
                        p.text_fit(
                            p.m.type_.tiny,
                            false,
                            preview.x + 10,
                            preview.y + 34 + i as i32 * row_h,
                            line,
                            preview.w - 20,
                            th::TEXT,
                        );
                    }
                }
                Some(crate::ops::ArchivePreview::Image { width, height, px }) => {
                    let avail_w = preview.w - 20;
                    let avail_h = preview.h - 34;
                    let scale = (avail_w as f32 / *width as f32)
                        .min(avail_h as f32 / *height as f32)
                        .min(1.0);
                    let dw = (*width as f32 * scale).max(1.0) as i32;
                    let dh = (*height as f32 * scale).max(1.0) as i32;
                    let x = preview.x + (preview.w - dw) / 2;
                    let y = preview.y + 28 + (avail_h - dh) / 2;
                    p.blit_scaled(x, y, dw, dh, px, *width, *height);
                    p.text(
                        p.m.type_.tiny,
                        false,
                        preview.x + 10,
                        preview.y + 20,
                        &format!("Image · {width}×{height}"),
                        th::TEXT_FAINT,
                    );
                }
                Some(crate::ops::ArchivePreview::Binary { size }) => {
                    p.text_center(
                        p.m.type_.small,
                        false,
                        preview.x + preview.w / 2,
                        preview.y + preview.h / 2,
                        &format!("Binary file · {} · no preview", fmt_size(*size)),
                        th::TEXT_DIM,
                    );
                }
                Some(crate::ops::ArchivePreview::Unavailable { reason }) => {
                    p.text_fit(
                        p.m.type_.small,
                        false,
                        preview.x + 10,
                        preview.y + 30,
                        reason,
                        preview.w - 20,
                        th::WARN,
                    );
                }
                None => {
                    p.text_center(
                        p.m.type_.small,
                        false,
                        preview.x + preview.w / 2,
                        preview.y + preview.h / 2,
                        "Select a file to preview",
                        th::TEXT_DIM,
                    );
                }
            }
        }
    }
    let extract = app.archive_extract_button(r);
    let close = app.archive_close_button(r);
    dialog_button(
        p,
        close,
        "Close",
        app.hover == Hover::DialogButton(0),
        false,
    );
    dialog_button(
        p,
        extract,
        "Extract…",
        app.hover == Hover::DialogButton(1),
        true,
    );
}

fn draw_action_pick(app: &App, p: &mut Pen) {
    scrim(p, app.x.w as i32, app.x.h as i32);
    let r = app.action_pick_rect();
    dialog_head(app, p, r, Icon::Terminal, "Run custom action");
    let list = app.action_pick_list();
    if list.is_empty() {
        p.text_center(
            p.m.type_.body,
            false,
            r.x + r.w / 2,
            r.y + 120,
            "No custom actions are configured",
            th::TEXT_DIM,
        );
        return;
    }
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.y + 58,
        "Actions come from the configuration; they run argv directly, never a shell.",
        th::TEXT_FAINT,
    );
    let Some(state) = &app.action_pick else {
        return;
    };
    for (i, rr) in app.action_pick_rows(r).iter().enumerate() {
        let idx = state.scroll + i;
        let Some(name) = list.get(idx) else {
            break;
        };
        let selected = idx == state.sel;
        if selected {
            p.round(*rr, th::RADIUS_SMALL, th::SEL_ROW);
        } else if app.hover == Hover::ArchiveRow(i) {
            p.round(*rr, th::RADIUS_SMALL, th::HOVER);
        }
        let fg = if selected { th::SEL_TEXT } else { th::TEXT };
        p.text_fit(
            p.m.type_.small,
            selected,
            rr.x + 8,
            p.base(*rr, p.m.type_.small),
            name,
            rr.w - 16,
            fg,
        );
    }
}

fn open_with_button(p: &mut Pen, r: Rect, label: &str, active: bool, enabled: bool) {
    let fill = if active {
        th::ORANGE_SOFT
    } else if enabled {
        th::PANE
    } else {
        th::WINDOW
    };
    let stroke = if active { th::ORANGE } else { th::BORDER };
    p.round(r, th::RADIUS_SMALL, fill);
    p.stroke_round(r, th::RADIUS_SMALL, stroke, 1);
    p.text_center(
        p.m.type_.small,
        active,
        r.x + r.w / 2,
        p.base(r, p.m.type_.small),
        label,
        if active {
            th::ORANGE_TEXT
        } else if enabled {
            th::TEXT
        } else {
            th::TEXT_FAINT
        },
    );
}

fn open_with_search_field(app: &App, p: &mut Pen, r: Rect, placeholder: &str) {
    p.round(r, th::RADIUS, th::WINDOW);
    p.stroke_round(r, th::RADIUS, th::ORANGE, 1);
    p.icon(
        Icon::Search,
        r.x + 12,
        r.y + (r.h - 18) / 2,
        18,
        th::TEXT_DIM,
    );
    let base = p.base(r, p.m.type_.body);
    let tx = r.x + 40;
    let maxw = (r.w - 56).max(1);
    if let Some(e) = app
        .edit
        .as_ref()
        .filter(|e| e.target == EditTarget::OpenWithSearch)
    {
        let (shown, before) = ellipsize_around(p, p.m.type_.body, &e.text, e.cursor, maxw);
        if shown.is_empty() {
            p.text(p.m.type_.body, false, tx, base, placeholder, th::TEXT_FAINT);
        } else {
            p.text(p.m.type_.body, false, tx, base, &shown, th::TEXT);
        }
        let caret = tx + p.width(p.m.type_.body, false, &before) + 1;
        p.fill(caret, r.y + 8, 1, r.h - 16, th::FOCUS);
    } else {
        p.text(p.m.type_.body, false, tx, base, placeholder, th::TEXT_FAINT);
    }
}

fn open_with_editor_field(
    app: &App,
    p: &mut Pen,
    r: Rect,
    target: EditTarget,
    text: &str,
    placeholder: &str,
) {
    p.round(r, th::RADIUS_SMALL, th::WINDOW);
    p.stroke_round(
        r,
        th::RADIUS_SMALL,
        if app.edit.as_ref().is_some_and(|e| e.target == target) {
            th::ORANGE
        } else {
            th::BORDER
        },
        1,
    );
    let base = p.base(r, p.m.type_.body);
    let tx = r.x + 10;
    let maxw = (r.w - 20).max(1);
    if let Some(e) = app.edit.as_ref().filter(|e| e.target == target) {
        let (shown, before) = ellipsize_around(p, p.m.type_.body, &e.text, e.cursor, maxw);
        if shown.is_empty() {
            p.text(p.m.type_.body, false, tx, base, placeholder, th::TEXT_FAINT);
        } else {
            p.text(p.m.type_.body, false, tx, base, &shown, th::TEXT);
        }
        let caret = tx + p.width(p.m.type_.body, false, &before) + 1;
        p.fill(caret, r.y + 7, 1, r.h - 14, th::FOCUS);
    } else if text.is_empty() {
        p.text(p.m.type_.body, false, tx, base, placeholder, th::TEXT_FAINT);
    } else {
        p.text_fit(p.m.type_.body, false, tx, base, text, maxw, th::TEXT);
    }
}

fn draw_open_with_chooser(app: &App, p: &mut Pen, r: Rect, st: &OpenWithState) {
    let target = st
        .paths
        .first()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let extra = st.paths.len().saturating_sub(1);
    let subject = if extra == 0 {
        target
    } else {
        format!("{target} and {extra} more")
    };
    let mime = if st.mime.is_empty() {
        "detecting file type…".to_string()
    } else {
        st.mime.clone()
    };
    p.text_fit(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.y + 56,
        &format!("{subject}  ·  {mime}"),
        r.w - 32,
        th::TEXT_DIM,
    );
    open_with_search_field(
        app,
        p,
        app.open_with_search_rect(r),
        "Search applications and custom items…",
    );
    if st.loading {
        p.text_center(
            p.m.type_.body,
            false,
            r.x + r.w / 2,
            r.y + 190,
            "Loading installed applications…",
            th::TEXT_DIM,
        );
    } else if let Some(e) = &st.error {
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 16,
            r.y + 168,
            e,
            r.w - 32,
            th::WARN,
        );
    } else if st.rows.is_empty() {
        let empty = if app
            .edit
            .as_ref()
            .filter(|e| e.target == EditTarget::OpenWithSearch)
            .is_some_and(|e| !e.text.is_empty())
        {
            "No application or custom item matches the search"
        } else {
            "No applications are installed"
        };
        p.text_center(
            p.m.type_.body,
            false,
            r.x + r.w / 2,
            r.y + 190,
            empty,
            th::TEXT_DIM,
        );
    }
    let rows = app.open_with_rows(r);
    let start = st.scroll;
    for (vis, rr) in rows.iter().enumerate() {
        let idx = start + vis;
        let Some(row) = st.rows.get(idx) else { break };
        let sel = idx == st.sel;
        let hot = app.hover == Hover::PaletteRow(vis);
        if sel {
            p.round(*rr, th::RADIUS, th::ORANGE_SOFT);
            p.rect(Rect::new(rr.x, rr.y + 4, 3, rr.h - 8), th::ORANGE);
        } else if hot {
            p.round(*rr, th::RADIUS, th::HOVER);
        }
        match row {
            OpenWithRow::App { app: app_idx, pin } => {
                let Some(a) = st.apps.get(*app_idx) else {
                    continue;
                };
                p.round(
                    Rect::new(rr.x + 12, rr.y + 7, 30, 30),
                    th::RADIUS_SMALL,
                    if sel { th::ORANGE_SOFT } else { th::PANE },
                );
                p.icon(
                    Icon::File,
                    rr.x + 18,
                    rr.y + 13,
                    18,
                    if sel { th::ORANGE_TEXT } else { th::TEXT_DIM },
                );
                p.text_fit(
                    p.m.type_.body,
                    true,
                    rr.x + 52,
                    rr.y + 18,
                    &a.name,
                    rr.w - 270,
                    if sel { th::TEXT } else { th::TEXT_DIM },
                );
                let generic = a.generic_name.clone().unwrap_or_default();
                p.text_fit(
                    p.m.type_.tiny,
                    false,
                    rr.x + 52,
                    rr.y + 34,
                    &format!("{} · {}", generic, a.id),
                    rr.w - 270,
                    th::TEXT_FAINT,
                );
                let mut badge_x = rr.right() - 12;
                let mut badge = |p: &mut Pen, label: &str, strong: bool| {
                    let w = p.width(p.m.type_.tiny, true, label) + 14;
                    badge_x -= w;
                    p.round(
                        Rect::new(badge_x, rr.y + 12, w, 20),
                        th::RADIUS_SMALL,
                        if strong { th::ORANGE_SOFT } else { th::PANE },
                    );
                    p.text(
                        p.m.type_.tiny,
                        true,
                        badge_x + 7,
                        rr.y + 26,
                        label,
                        if strong {
                            th::ORANGE_TEXT
                        } else {
                            th::TEXT_DIM
                        },
                    );
                    badge_x -= 6;
                };
                if Some(a.id.as_str()) == st.default_id.as_deref() {
                    badge(p, "Default", true);
                }
                if a.supports(&st.mime) {
                    badge(p, "Recommended", false);
                }
                if pin.is_some() {
                    badge(p, "Custom", false);
                }
            }
            OpenWithRow::Command { item } => {
                let Some(entry) = st.custom.iter().find(|i| i.id == *item) else {
                    continue;
                };
                p.round(
                    Rect::new(rr.x + 12, rr.y + 7, 30, 30),
                    th::RADIUS_SMALL,
                    if sel { th::ORANGE_SOFT } else { th::PANE },
                );
                p.icon(
                    Icon::Move,
                    rr.x + 18,
                    rr.y + 13,
                    18,
                    if sel { th::ORANGE_TEXT } else { th::TEXT_DIM },
                );
                p.text_fit(
                    p.m.type_.body,
                    true,
                    rr.x + 52,
                    rr.y + 18,
                    &entry.label(&st.apps),
                    rr.w - 180,
                    if sel { th::TEXT } else { th::TEXT_DIM },
                );
                p.text_fit(
                    p.m.type_.tiny,
                    false,
                    rr.x + 52,
                    rr.y + 34,
                    &format!("Custom command · {}", entry.scope.label()),
                    rr.w - 180,
                    th::TEXT_FAINT,
                );
                let label = "Custom";
                let w = p.width(p.m.type_.tiny, true, label) + 14;
                let bx = rr.right() - 12 - w;
                p.round(Rect::new(bx, rr.y + 12, w, 20), th::RADIUS_SMALL, th::PANE);
                p.text(p.m.type_.tiny, true, bx + 7, rr.y + 26, label, th::TEXT_DIM);
            }
        }
    }
    let buttons = app.open_with_footer_buttons(r, 2);
    open_with_button(p, buttons[0], "Add custom…  Ctrl+N", false, !st.loading);
    open_with_button(p, buttons[1], "Manage…  Ctrl+M", false, !st.loading);
}

fn draw_open_with_manager(
    app: &App,
    p: &mut Pen,
    r: Rect,
    st: &OpenWithState,
    m: &OpenWithManager,
) {
    p.text_fit(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.y + 58,
        "Millscale-local items · system defaults and desktop menus are unchanged",
        r.w - 32,
        th::TEXT_DIM,
    );
    if st.loading {
        p.text_center(
            p.m.type_.body,
            false,
            r.x + r.w / 2,
            r.y + 190,
            "Loading custom Open With items…",
            th::TEXT_DIM,
        );
        return;
    }
    if !st.custom_diagnostics.is_empty() {
        p.text_fit(
            p.m.type_.tiny,
            false,
            r.x + 16,
            r.y + 82,
            &format!(
                "Read-only until repaired: {}",
                st.custom_diagnostics.join("; ")
            ),
            r.w - 32,
            th::WARN,
        );
    }
    if st.custom.is_empty() {
        p.text_center(
            p.m.type_.body,
            false,
            r.x + r.w / 2,
            r.y + 190,
            "No custom Open With items",
            th::TEXT_DIM,
        );
    }
    let rows = app.open_with_rows(r);
    let start = m.scroll;
    for (vis, rr) in rows.iter().enumerate() {
        let idx = start + vis;
        let Some(item) = st.custom.get(idx) else {
            break;
        };
        let sel = idx == m.sel;
        if sel {
            p.round(*rr, th::RADIUS, th::ORANGE_SOFT);
            p.rect(Rect::new(rr.x, rr.y + 4, 3, rr.h - 8), th::ORANGE);
        }
        let unavailable = item.unavailable_reason(&st.apps);
        p.round(
            Rect::new(rr.x + 12, rr.y + 7, 30, 30),
            th::RADIUS_SMALL,
            if sel { th::ORANGE_SOFT } else { th::PANE },
        );
        p.icon(
            Icon::Move,
            rr.x + 18,
            rr.y + 13,
            18,
            if unavailable.is_some() {
                th::WARN
            } else if sel {
                th::ORANGE_TEXT
            } else {
                th::TEXT_DIM
            },
        );
        p.text_fit(
            p.m.type_.body,
            true,
            rr.x + 52,
            rr.y + 18,
            &item.label(&st.apps),
            rr.w - 200,
            if sel { th::TEXT } else { th::TEXT_DIM },
        );
        let detail = match &item.source {
            crate::openwith_custom::Source::Application { desktop_id } => {
                format!("Application · {desktop_id} · {}", item.scope.label())
            }
            crate::openwith_custom::Source::Command { command, .. } => {
                format!("Command · {} · {}", item.scope.label(), command)
            }
        };
        p.text_fit(
            p.m.type_.tiny,
            false,
            rr.x + 52,
            rr.y + 34,
            &unavailable.clone().unwrap_or(detail),
            rr.w - 64,
            if unavailable.is_some() {
                th::WARN
            } else {
                th::TEXT_FAINT
            },
        );
    }
    if let Some(error) = &m.error {
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 16,
            r.y + 80,
            error,
            r.w - 32,
            th::WARN,
        );
    }
    if m.confirm_remove {
        let name = st
            .custom
            .get(m.sel)
            .map(|i| i.label(&st.apps))
            .unwrap_or_default();
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 16,
            r.bottom() - 58,
            &format!(
                "Remove “{name}”? The application is not uninstalled and system defaults are not changed."
            ),
            r.w - 32,
            th::WARN,
        );
        let buttons = app.open_with_footer_buttons(r, 2);
        open_with_button(p, buttons[0], "Remove", true, !m.pending);
        open_with_button(p, buttons[1], "Cancel", false, !m.pending);
    } else {
        let buttons = app.open_with_footer_buttons(r, 4);
        open_with_button(p, buttons[0], "Add  Ctrl+N", false, !m.pending);
        open_with_button(p, buttons[1], "Edit  Enter", false, !m.pending);
        open_with_button(p, buttons[2], "Remove  Del", false, !m.pending);
        open_with_button(p, buttons[3], "Back", false, !m.pending);
    }
    if m.pending {
        p.text_fit(
            p.m.type_.tiny,
            false,
            r.x + 16,
            r.y + 104,
            "Saving the catalogue…",
            r.w - 32,
            th::TEXT_DIM,
        );
    }
}

fn draw_open_with_picker(
    app: &App,
    p: &mut Pen,
    r: Rect,
    st: &OpenWithState,
    picker: &OpenWithAppPicker,
) {
    p.text_fit(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.y + 58,
        "Installed applications, including entries hidden from ordinary menus",
        r.w - 32,
        th::TEXT_DIM,
    );
    open_with_search_field(
        app,
        p,
        app.open_with_search_rect(r),
        "Search installed applications…",
    );
    if picker.matches.is_empty() {
        p.text_center(
            p.m.type_.body,
            false,
            r.x + r.w / 2,
            r.y + 190,
            "No application matches the search",
            th::TEXT_DIM,
        );
    }
    let rows = app.open_with_rows(r);
    let start = picker.scroll;
    for (vis, rr) in rows.iter().enumerate() {
        let idx = start + vis;
        let Some(&app_idx) = picker.matches.get(idx) else {
            break;
        };
        let Some(a) = st.apps.get(app_idx) else {
            continue;
        };
        let sel = idx == picker.sel;
        if sel {
            p.round(*rr, th::RADIUS, th::ORANGE_SOFT);
            p.rect(Rect::new(rr.x, rr.y + 4, 3, rr.h - 8), th::ORANGE);
        }
        p.text_fit(
            p.m.type_.body,
            true,
            rr.x + 52,
            rr.y + 18,
            &a.name,
            rr.w - 180,
            if sel { th::TEXT } else { th::TEXT_DIM },
        );
        let mut sub = format!("{} · {}", a.generic_name.clone().unwrap_or_default(), a.id);
        if a.no_display {
            sub.push_str(" · Hidden from menus");
        }
        p.text_fit(
            p.m.type_.tiny,
            false,
            rr.x + 52,
            rr.y + 34,
            &sub,
            rr.w - 64,
            th::TEXT_FAINT,
        );
    }
    let buttons = app.open_with_footer_buttons(r, 1);
    open_with_button(p, buttons[0], "Back", false, true);
}

fn draw_open_with_editor(app: &App, p: &mut Pen, r: Rect, editor: &OpenWithEditor) {
    let title = if editor.id.is_some() {
        "Edit custom Open With item"
    } else {
        "Add custom Open With item"
    };
    p.text_fit(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.y + 58,
        title,
        r.w - 32,
        th::TEXT_DIM,
    );
    let source = app.open_with_source_buttons(r);
    open_with_button(
        p,
        source[0],
        "Application",
        matches!(editor.source_kind, OpenWithEditorSource::Application),
        !editor.pending,
    );
    open_with_button(
        p,
        source[1],
        "Command",
        matches!(editor.source_kind, OpenWithEditorSource::Command),
        !editor.pending,
    );
    if matches!(editor.source_kind, OpenWithEditorSource::Application) {
        p.text(
            p.m.type_.tiny,
            false,
            r.x + 16,
            r.y + 132,
            "Application",
            th::TEXT_FAINT,
        );
        let name = match &editor.app_id {
            Some(id) => app
                .open_with
                .as_ref()
                .and_then(|st| st.apps.iter().find(|a| a.id == *id))
                .map(|a| format!("{}  ·  {}", a.name, a.id))
                .unwrap_or_else(|| format!("Unavailable application · {id}")),
            None => "No application selected".to_string(),
        };
        p.round(
            Rect::new(r.x + 16, r.y + 144, r.w - 32, 38),
            th::RADIUS_SMALL,
            th::WINDOW,
        );
        p.stroke_round(
            Rect::new(r.x + 16, r.y + 144, r.w - 32, 38),
            th::RADIUS_SMALL,
            th::BORDER,
            1,
        );
        p.text_fit(
            p.m.type_.body,
            false,
            r.x + 26,
            r.y + 168,
            &name,
            r.w - 52,
            if editor.app_id.is_some() {
                th::TEXT
            } else {
                th::TEXT_FAINT
            },
        );
        open_with_button(
            p,
            app.open_with_choose_app_button(r),
            "Choose application…  Ctrl+O",
            false,
            !editor.pending,
        );
        p.text_fit(
            p.m.type_.tiny,
            false,
            r.x + 16,
            r.y + 242,
            "The item follows this installed application and uses its current launcher command.",
            r.w - 32,
            th::TEXT_FAINT,
        );
    } else {
        p.text(
            p.m.type_.tiny,
            false,
            r.x + 16,
            r.y + 132,
            "Name",
            th::TEXT_FAINT,
        );
        open_with_editor_field(
            app,
            p,
            app.open_with_name_field(r),
            EditTarget::OpenWithName,
            &editor.name,
            "Name shown in Open With",
        );
        p.text(
            p.m.type_.tiny,
            false,
            r.x + 16,
            r.y + 198,
            "Command",
            th::TEXT_FAINT,
        );
        open_with_editor_field(
            app,
            p,
            app.open_with_command_field(r),
            EditTarget::OpenWithCommand,
            &editor.command,
            "e.g. viewer --file=%f",
        );
        p.text_fit(
            p.m.type_.tiny,
            false,
            r.x + 16,
            r.y + 266,
            "No shell: quote arguments; %f/%u = first path/URI, %F/%U = every path/URI, %% = %.",
            r.w - 32,
            th::TEXT_FAINT,
        );
    }
    let scope = app.open_with_scope_buttons(r);
    if editor.id.is_none()
        && let Some(mime) = &editor.allow_mime
    {
        open_with_button(
            p,
            scope[0],
            "Any file",
            matches!(editor.scope, crate::openwith_custom::Scope::Any),
            !editor.pending,
        );
        open_with_button(
            p,
            scope[1],
            &format!("Only {mime}"),
            matches!(&editor.scope, crate::openwith_custom::Scope::Mime(m) if m == mime),
            !editor.pending,
        );
    } else {
        p.text_fit(
            p.m.type_.tiny,
            false,
            r.x + 16,
            r.y + 306,
            &format!("Applies to: {}", editor.scope.label()),
            r.w - 32,
            th::TEXT_DIM,
        );
    }
    if let Some(error) = &editor.error {
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 16,
            r.y + 342,
            error,
            r.w - 32,
            th::WARN,
        );
    }
    if editor.pending {
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 16,
            r.y + 372,
            "Saving…",
            r.w - 32,
            th::TEXT_DIM,
        );
    }
    if editor.confirm_leave {
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 16,
            r.bottom() - 58,
            "Discard this unfinished item?",
            r.w - 32,
            th::WARN,
        );
        let buttons = app.open_with_footer_buttons(r, 2);
        open_with_button(p, buttons[0], "Discard changes", true, true);
        open_with_button(p, buttons[1], "Keep editing", false, true);
    } else {
        let buttons = app.open_with_footer_buttons(r, 2);
        open_with_button(p, buttons[0], "Save  Ctrl+S", true, !editor.pending);
        open_with_button(p, buttons[1], "Cancel", false, !editor.pending);
    }
}

fn draw_open_with(app: &App, p: &mut Pen) {
    scrim(p, app.x.w as i32, app.x.h as i32);
    let r = app.open_with_rect();
    dialog_head(app, p, r, Icon::Move, "Open with");
    let Some(st) = &app.open_with else {
        return;
    };
    match &st.page {
        OpenWithPage::Chooser => draw_open_with_chooser(app, p, r, st),
        OpenWithPage::Manager(manager) => draw_open_with_manager(app, p, r, st, manager),
        OpenWithPage::AppPicker(picker) => draw_open_with_picker(app, p, r, st, picker),
        OpenWithPage::Editor(editor) => draw_open_with_editor(app, p, r, editor),
    }
}

fn draw_search(app: &App, p: &mut Pen) {
    scrim(p, app.x.w as i32, app.x.h as i32);
    let layout = app.search_layout();
    let r = layout.dialog;
    dialog_head(app, p, r, Icon::Search, "Find files");
    let Some(st) = &app.search else {
        return;
    };
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 52,
        r.y + 31,
        "On demand · no index · symlinks not followed",
        th::TEXT_FAINT,
    );
    for (rect, mode, label) in [
        (layout.simple_tab, SearchMode::Simple, "Simple"),
        (layout.advanced_tab, SearchMode::Advanced, "Advanced"),
    ] {
        let active = st.mode == mode;
        p.round(
            rect,
            th::RADIUS_SMALL,
            if active { th::ORANGE_SOFT } else { th::PANE },
        );
        p.stroke_round(
            rect,
            th::RADIUS_SMALL,
            if active { th::ORANGE } else { th::BORDER },
            1,
        );
        p.text_center(
            p.m.type_.small,
            active,
            rect.x + rect.w / 2,
            p.base(rect, p.m.type_.small),
            label,
            if active {
                th::ORANGE_TEXT
            } else {
                th::TEXT_DIM
            },
        );
    }

    if let Some(rect) = layout.simple_query {
        search_field(
            app,
            p,
            rect,
            SearchField::Simple,
            "Find",
            "Name or path contains… (Enter searches subfolders)",
            "Enter",
        );
    }
    if let Some(rect) = layout.name {
        search_field(
            app,
            p,
            rect,
            SearchField::Name,
            "Name",
            "*.rs, report, notes*",
            "",
        );
    }
    if let Some(rect) = layout.content {
        search_field(
            app,
            p,
            rect,
            SearchField::Content,
            "Inside",
            "text to find inside files",
            "",
        );
    }
    if let Some(rect) = layout.types {
        search_field(app, p, rect, SearchField::Types, "Types", "rs, md, txt", "");
    }
    if let Some(rect) = layout.min {
        search_field(app, p, rect, SearchField::Min, "Min", "KiB", "");
    }
    if let Some(rect) = layout.max {
        search_field(app, p, rect, SearchField::Max, "Max", "KiB", "");
    }
    for (focus, rect) in &layout.options {
        search_check(app, p, *rect, *focus);
    }

    let rows = &layout.result_rows;
    p.clip(layout.results);
    let start = st.scroll;
    for (vis, rr) in rows.iter().enumerate() {
        let idx = start + vis;
        let Some(hit) = st.hits.get(idx) else {
            break;
        };
        let selected = idx == st.sel;
        let marked = st.selected.get(idx).copied().unwrap_or(false);
        if selected {
            p.round(*rr, th::RADIUS, th::ORANGE_SOFT);
            p.rect(Rect::new(rr.x, rr.y + 5, 3, rr.h - 10), th::ORANGE);
        } else if marked {
            p.round(*rr, th::RADIUS, th::SEL_ROW);
            p.rect(Rect::new(rr.x, rr.y + 5, 3, rr.h - 10), th::FOCUS);
        }
        let icon = if hit.is_dir { Icon::Folder } else { Icon::File };
        p.icon(
            icon,
            rr.x + 12,
            rr.y + 12,
            17,
            if selected {
                th::ORANGE_TEXT
            } else {
                th::TEXT_DIM
            },
        );
        let name = hit.file_name();
        let badge = if hit.is_dir {
            "folder"
        } else if hit.content.is_some() {
            "content"
        } else if hit.path_match {
            "path"
        } else {
            "name"
        };
        let meta = if hit.is_dir {
            badge.to_string()
        } else {
            format!("{badge} · {}", fmt_size(hit.size))
        };
        let meta_w = p.width(p.m.type_.tiny, false, &meta) + 12;
        p.text_fit(
            p.m.type_.body,
            true,
            rr.x + 38,
            rr.y + 20,
            &name,
            rr.w - 48 - meta_w,
            if selected { th::TEXT } else { th::TEXT_DIM },
        );
        p.text_right(
            p.m.type_.tiny,
            false,
            rr.right() - 10,
            rr.y + 18,
            &meta,
            th::TEXT_FAINT,
        );
        let relative = hit
            .path
            .strip_prefix(&st.root)
            .map(|p| crate::search::escape_bytes(p.as_os_str().as_bytes()))
            .unwrap_or_else(|_| hit.display_path());
        let sub = match &hit.content {
            Some(m) => format!("{relative} · L{} · {}", m.line, m.snippet),
            None => relative,
        };
        p.text_fit(
            p.m.type_.tiny,
            false,
            rr.x + 38,
            rr.y + 37,
            &sub,
            rr.w - 48,
            th::TEXT_DIM,
        );
    }
    if st.show_saved {
        p.fill(
            layout.results.x,
            layout.results.y,
            layout.results.w,
            layout.results.h,
            th::PANE,
        );
        for (i, rr) in rows.iter().enumerate() {
            let Some(record) = st.saved.get(i) else { break };
            if i == st.saved_sel {
                p.round(*rr, th::RADIUS, th::ORANGE_SOFT);
                p.rect(Rect::new(rr.x, rr.y + 5, 3, rr.h - 10), th::ORANGE);
            }
            p.text_fit(
                p.m.type_.body,
                true,
                rr.x + 14,
                rr.y + 20,
                &record.name,
                rr.w - 28,
                if i == st.saved_sel {
                    th::TEXT
                } else {
                    th::TEXT_DIM
                },
            );
        }
        p.text(
            p.m.type_.tiny,
            false,
            layout.results.x + 12,
            layout.results.bottom() - 8,
            "Enter apply · Esc close · Ctrl+S save current query",
            th::TEXT_FAINT,
        );
    }
    p.unclip();
    if st.hits.is_empty() && !st.show_saved {
        let message = if let Some(error) = &st.error {
            format!("Search failed: {error}")
        } else if st.running {
            "Searching…".into()
        } else if st.dirty {
            "Query changed — press Enter to search".into()
        } else if st.summary.is_some() {
            "No matches".into()
        } else {
            "Enter a name or content term, then press Enter".into()
        };
        p.text_center(
            p.m.type_.body,
            false,
            layout.results.x + layout.results.w / 2,
            layout.results.y + 40,
            &message,
            th::TEXT_DIM,
        );
    }
    if st.hits.len() > rows.len().max(1) {
        let track = Rect::new(
            layout.results.right() - 6,
            layout.results.y + 4,
            3,
            layout.results.h - 8,
        );
        p.round(track, 2, th::PANE);
        let visible = rows.len().max(1) as i32;
        let size = ((track.h * visible) / st.hits.len() as i32).max(18);
        let max_scroll = st.hits.len().saturating_sub(rows.len().max(1)).max(1) as i32;
        let pos = (track.h - size) * st.scroll.min(max_scroll as usize) as i32 / max_scroll;
        p.round(
            Rect::new(track.x, track.y + pos, track.w, size),
            2,
            th::ORANGE,
        );
    }

    // Footer: live status, Close and Start/Stop.
    p.text_fit(
        p.m.type_.tiny,
        false,
        layout.status.x,
        layout.status.y + 16,
        &app.search_status(),
        layout.status.w,
        if st.error.is_some() {
            th::ORANGE_TEXT
        } else {
            th::TEXT_DIM
        },
    );
    p.round(layout.close, th::RADIUS_SMALL, th::PANE);
    p.stroke_round(layout.close, th::RADIUS_SMALL, th::BORDER, 1);
    p.text_center(
        p.m.type_.small,
        false,
        layout.close.x + layout.close.w / 2,
        p.base(layout.close, p.m.type_.small),
        "Close",
        th::TEXT_DIM,
    );
    p.round(layout.run, th::RADIUS_SMALL, th::ORANGE);
    p.text_center(
        p.m.type_.small,
        true,
        layout.run.x + layout.run.w / 2,
        p.base(layout.run, p.m.type_.small),
        if st.running { "Stop" } else { "Search" },
        th::WINDOW,
    );
}

fn search_field(
    app: &App,
    p: &mut Pen,
    rect: Rect,
    field: SearchField,
    label: &str,
    placeholder: &str,
    hint: &str,
) {
    let Some(st) = &app.search else { return };
    let focused = st.focus.text_field() == Some(field);
    p.round(rect, th::RADIUS_SMALL, th::WINDOW);
    p.stroke_round(
        rect,
        th::RADIUS_SMALL,
        if focused { th::ORANGE } else { th::BORDER },
        1,
    );
    p.text(
        p.m.type_.tiny,
        true,
        rect.x + 8,
        p.base(rect, p.m.type_.tiny),
        label,
        if focused {
            th::ORANGE_TEXT
        } else {
            th::TEXT_FAINT
        },
    );
    let tx = rect.x + 62;
    let maxw = (rect.right() - tx - 8).max(1);
    let value = st.field_text(field);
    if let Some(edit) = app
        .edit
        .as_ref()
        .filter(|e| e.target == EditTarget::Search(field))
    {
        let rtl = crate::model::rtl_only(&edit.text);
        let (shown, before) = if rtl {
            (edit.text.clone(), String::new())
        } else {
            ellipsize_around(p, p.m.type_.small, &edit.text, edit.cursor, maxw)
        };
        if shown.is_empty() {
            p.text_fit(
                p.m.type_.small,
                false,
                tx,
                p.base(rect, p.m.type_.small),
                placeholder,
                maxw,
                th::TEXT_FAINT,
            );
        } else if rtl {
            p.text_shaped_right(
                p.m.type_.small,
                rect.right() - 8,
                p.base(rect, p.m.type_.small),
                &shown,
                th::TEXT,
            );
        } else {
            p.text(
                p.m.type_.small,
                false,
                tx,
                p.base(rect, p.m.type_.small),
                &shown,
                th::TEXT,
            );
        }
        let caret = if rtl {
            p.rtl_caret_x(p.m.type_.small, rect.right() - 8, &edit.text, edit.cursor)
        } else {
            tx + p.width(p.m.type_.small, false, &before) + 1
        };
        p.fill(caret, rect.y + 8, 1, rect.h - 16, th::FOCUS);
    } else if value.is_empty() {
        p.text_fit(
            p.m.type_.small,
            false,
            tx,
            p.base(rect, p.m.type_.small),
            placeholder,
            maxw,
            th::TEXT_FAINT,
        );
    } else {
        p.text_fit(
            p.m.type_.small,
            false,
            tx,
            p.base(rect, p.m.type_.small),
            value,
            maxw,
            th::TEXT,
        );
    }
    if !hint.is_empty() && value.is_empty() {
        p.text_right(
            p.m.type_.tiny,
            false,
            rect.right() - 8,
            p.base(rect, p.m.type_.tiny),
            hint,
            th::TEXT_FAINT,
        );
    }
}

fn search_check(app: &App, p: &mut Pen, rect: Rect, focus: SearchFocus) {
    let Some(st) = &app.search else { return };
    let Some(on) = st.is_checked(focus) else {
        return;
    };
    let focused = st.focus == focus;
    if focused {
        p.round(rect, th::RADIUS_SMALL, th::ORANGE_SOFT);
    }
    let bx = Rect::new(rect.x + 4, rect.y + (rect.h - 16) / 2, 16, 16);
    p.round(bx, 4, if on { th::ORANGE } else { th::PANE });
    p.stroke_round(
        bx,
        4,
        if focused {
            th::ORANGE
        } else {
            th::BORDER_STRONG
        },
        1,
    );
    if on {
        p.icon(Icon::Check, bx.x + 2, bx.y + 2, 12, th::WINDOW);
    }
    let label = match focus {
        SearchFocus::SimpleRecursive | SearchFocus::AdvRecursive => "Subfolders",
        SearchFocus::SimpleContents => "Search inside files",
        SearchFocus::SimpleHidden | SearchFocus::AdvHidden => "Include hidden",
        SearchFocus::AdvCase => "Case sensitive",
        SearchFocus::AdvWord => "Whole word",
        SearchFocus::AdvPath => "Match full path",
        SearchFocus::AdvDirs => "Include folders",
        SearchFocus::AdvSameFilesystem => "Stay on this filesystem",
        _ => "",
    };
    p.text_fit(
        p.m.type_.small,
        focused,
        rect.x + 28,
        p.base(rect, p.m.type_.small),
        label,
        rect.w - 32,
        if focused { th::TEXT } else { th::TEXT_DIM },
    );
}

fn draw_discovery(app: &App, p: &mut Pen) {
    scrim(p, app.x.w as i32, app.x.h as i32);
    let r = app.discovery_rect();
    dialog_head(app, p, r, Icon::Search, "Discover network shares");
    let Some(st) = &app.discovery else {
        return;
    };
    p.text_fit(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.y + 56,
        "User-initiated · local SMB announcements and known NFS servers only · no credentials stored",
        r.w - 32,
        th::TEXT_DIM,
    );
    if st.loading {
        p.text_center(
            p.m.type_.body,
            false,
            r.x + r.w / 2,
            r.y + 180,
            "Browsing local SMB announcements and known NFS servers…",
            th::TEXT_DIM,
        );
        p.text_center(
            p.m.type_.tiny,
            false,
            r.x + r.w / 2,
            r.y + 204,
            "Escape cancels the query",
            th::TEXT_FAINT,
        );
        return;
    }
    if st.shares.is_empty() {
        let note = st
            .notes
            .first()
            .cloned()
            .unwrap_or_else(|| "No SMB or NFS endpoints were found.".into());
        p.text_center(
            p.m.type_.body,
            false,
            r.x + r.w / 2,
            r.y + 180,
            &note,
            th::TEXT_DIM,
        );
        return;
    }
    let rows = app.discovery_rows(r);
    let start = st.scroll;
    for (vis, rr) in rows.iter().enumerate() {
        let idx = start + vis;
        let Some(share) = st.shares.get(idx) else {
            break;
        };
        let sel = idx == st.sel;
        let hot = app.hover == Hover::ArchiveRow(vis);
        if sel {
            p.round(*rr, th::RADIUS, th::ORANGE_SOFT);
            p.rect(Rect::new(rr.x, rr.y + 4, 3, rr.h - 8), th::ORANGE);
        } else if hot {
            p.round(*rr, th::RADIUS, th::HOVER);
        }
        let badge = share.kind.label();
        let bw = p.width(p.m.type_.tiny, true, badge) + 12;
        p.round(
            Rect::new(rr.x + 10, rr.y + 9, bw, 20),
            th::RADIUS_SMALL,
            if share.kind == crate::discover::Kind::Smb {
                th::PANE
            } else {
                th::ORANGE_SOFT
            },
        );
        p.text(
            p.m.type_.tiny,
            true,
            rr.x + 16,
            rr.y + 23,
            badge,
            if share.kind == crate::discover::Kind::Smb {
                th::TEXT_DIM
            } else {
                th::ORANGE_TEXT
            },
        );
        let name = if share.share.is_empty() {
            share.host.clone()
        } else if share.kind == crate::discover::Kind::Nfs {
            format!("{}:{}", share.host, share.share)
        } else {
            format!("{} / {}", share.host, share.share)
        };
        p.text_fit(
            p.m.type_.body,
            true,
            rr.x + 10 + bw + 10,
            rr.y + 18,
            &name,
            rr.w - bw - 220,
            if sel { th::TEXT } else { th::TEXT_DIM },
        );
        let sub = match &share.mounted_at {
            Some(path) => format!("mounted at {}", path.display()),
            None => share.remote_path(),
        };
        p.text_fit(
            p.m.type_.tiny,
            false,
            rr.x + 10 + bw + 10,
            rr.y + 34,
            &sub,
            rr.w - bw - 60,
            if share.mounted_at.is_some() {
                th::TEXT_DIM
            } else {
                th::TEXT_FAINT
            },
        );
        if share.mounted_at.is_some() {
            p.text_right(
                p.m.type_.tiny,
                true,
                rr.right() - 12,
                rr.y + 24,
                "Open",
                th::ORANGE_TEXT,
            );
        }
    }
    let mut footer = format!(
        "{} endpoint(s) · Enter opens a mounted share · Esc closes",
        st.shares.len()
    );
    if st.truncated {
        footer.push_str(" · results truncated at the bounded limit");
    }
    p.text_fit(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.bottom() - 18,
        &footer,
        r.w - 32,
        th::TEXT_FAINT,
    );
    if let Some(note) = st.notes.first() {
        p.text_fit(
            p.m.type_.tiny,
            false,
            r.x + 16,
            r.bottom() - 36,
            note,
            r.w - 32,
            th::TEXT_DIM,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::Pen;
    use crate::app::{EditTarget, edit_target_is_inline};
    use crate::gfx::{BG, Canvas, Fonts};
    use crate::theme as th;

    /// Every drawing coordinate is logical; text measurements must be too, or
    /// the caret drifts right of the value as the display scale grows.
    #[test]
    fn text_measurements_are_logical_at_every_display_scale() {
        let mut fonts = Fonts::load().unwrap();
        let m = th::Metrics::new(th::Density::Normal, th::TextScale::Normal);
        let mut cv = Canvas::new();
        cv.resize(240, 80);
        let mut reference = None;
        for scale in [1.0f32, 1.25, 1.5, 2.0, 2.5] {
            let mut p = Pen {
                cv: &mut cv,
                f: &mut fonts,
                ox: 0,
                oy: 0,
                scale,
                m,
            };
            let width = p.width(m.type_.body, false, "this");
            let advance = p.text(m.type_.body, false, 10, 40, "this", th::TEXT);
            assert!(
                (advance - width).abs() <= 1,
                "scale {scale}: advance {advance} and width {width} must share a unit"
            );
            match reference {
                None => reference = Some(width),
                Some(base) => assert_eq!(
                    width, base,
                    "scale {scale}: logical width must not grow with display scale"
                ),
            }
        }
    }

    /// The modal prompt paints `edit.text` and then the caret at
    /// `field.x + 10 + width(text)`. With a scaled width that gap reads as a
    /// trailing space even though the value has none.
    #[test]
    fn modal_prompt_caret_does_not_leave_a_phantom_trailing_space() {
        let mut fonts = Fonts::load().unwrap();
        let m = th::Metrics::new(th::Density::Normal, th::TextScale::Small);
        let scale = 1.25f32;
        let mut cv = Canvas::new();
        cv.resize(320, 100);
        let mut p = Pen {
            cv: &mut cv,
            f: &mut fonts,
            ox: 0,
            oy: 0,
            scale,
            m,
        };
        let x = 20;
        p.text(m.type_.body, false, x, 40, "this", th::TEXT);
        let caret = x + p.width(m.type_.body, false, "this");
        let mut ink_right = 0;
        for yy in 0..cv.h {
            for xx in 0..cv.w {
                if cv.px[(yy * cv.w + xx) as usize] != BG {
                    ink_right = ink_right.max(xx as i32);
                }
            }
        }
        let ink_right_logical = ink_right as f32 / scale;
        let gap = caret as f32 - ink_right_logical;
        assert!(
            gap <= 2.0,
            "scale {scale}: caret at {caret} trails the glyphs at {ink_right_logical} by {gap} logical px"
        );
    }

    #[test]
    fn file_operation_name_prompts_are_modal_and_visible() {
        for target in [
            EditTarget::Rename,
            EditTarget::NewFolder,
            EditTarget::CompressZip,
            EditTarget::CompressTarGz,
            EditTarget::CompressTarZst,
            EditTarget::ExtractName,
            EditTarget::TrashRestoreTo,
            EditTarget::AddNetwork,
            EditTarget::BookmarkLabel(0),
            EditTarget::WorkspaceSave,
        ] {
            assert!(
                !edit_target_is_inline(target),
                "{target:?} must render a visible prompt"
            );
        }
        for target in [
            EditTarget::Path,
            EditTarget::Palette,
            EditTarget::HelpSearch,
            EditTarget::KeyboardSearch,
            EditTarget::OpenWithSearch,
        ] {
            assert!(
                edit_target_is_inline(target),
                "{target:?} is drawn inline by its surface"
            );
        }
        // Filter is inline while the toolbar has the full box and modal once
        // it collapses to an icon. `App::uses_modal_edit_prompt` owns that
        // width-dependent decision and is covered by the app tests.
        assert!(!edit_target_is_inline(EditTarget::Filter));
    }
}
