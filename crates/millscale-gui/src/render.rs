//! Adaptive Commander renderer.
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

pub struct Pen<'a> {
    pub cv: &'a mut Canvas,
    pub f: &'a mut Fonts,
    pub ox: i32,
    pub oy: i32,
    pub m: crate::theme::Metrics,
}

impl<'a> Pen<'a> {
    #[inline]
    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: Px) {
        self.cv.fill_rect(x - self.ox, y - self.oy, w, h, c);
    }
    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, w: i32, h: i32, c: Px, a: u8) {
        self.cv.blend_rect(x - self.ox, y - self.oy, w, h, c, a);
    }
    #[inline]
    pub fn rect(&mut self, r: Rect, c: Px) {
        self.fill(r.x, r.y, r.w, r.h, c);
    }
    #[inline]
    pub fn round(&mut self, r: Rect, radius: i32, c: Px) {
        self.cv
            .fill_round_rect(r.x - self.ox, r.y - self.oy, r.w, r.h, radius, c);
    }
    #[inline]
    pub fn stroke(&mut self, r: Rect, c: Px, t: i32) {
        self.cv
            .stroke_rect(r.x - self.ox, r.y - self.oy, r.w, r.h, t, c);
    }
    #[inline]
    pub fn stroke_round(&mut self, r: Rect, radius: i32, c: Px, t: i32) {
        self.cv
            .stroke_round_rect(r.x - self.ox, r.y - self.oy, r.w, r.h, radius, t, c);
    }
    #[inline]
    pub fn hline(&mut self, x: i32, y: i32, w: i32, c: Px) {
        self.fill(x, y, w, 1, c);
    }
    #[inline]
    pub fn vline(&mut self, x: i32, y: i32, h: i32, c: Px) {
        self.fill(x, y, 1, h, c);
    }
    #[inline]
    pub fn text(&mut self, size: f32, bold: bool, x: i32, base: i32, s: &str, c: Px) -> i32 {
        self.f
            .draw(self.cv, size, bold, x - self.ox, base - self.oy, s, c)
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
        self.f.draw_fit(
            self.cv,
            size,
            bold,
            x - self.ox,
            base - self.oy,
            s,
            max_w.max(1),
            c,
        )
    }
    #[inline]
    pub fn width(&mut self, size: f32, bold: bool, s: &str) -> i32 {
        if bold {
            self.f.width_bold(size, s) as i32
        } else {
            self.f.width(size, s) as i32
        }
    }
    #[inline]
    pub fn text_right(&mut self, size: f32, bold: bool, right: i32, base: i32, s: &str, c: Px) {
        let w = self.width(size, bold, s);
        self.text(size, bold, right - w, base, s, c);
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
        self.cv.fill_circle(cx - self.ox, cy - self.oy, r, c);
    }
    #[inline]
    pub fn icon(&mut self, icon: Icon, x: i32, y: i32, size: i32, c: Px) {
        ic::draw(self.cv, icon, x - self.ox, y - self.oy, size, c);
    }
    #[inline]
    pub fn blit(&mut self, x: i32, y: i32, px: &[Px], w: u32, h: u32) {
        self.cv.blit(x - self.ox, y - self.oy, px, w, h);
    }
    #[inline]
    pub fn blit_rgba(&mut self, x: i32, y: i32, px: &[u8], w: u32, h: u32) {
        self.cv.blit_rgba(x - self.ox, y - self.oy, px, w, h);
    }
}

// ---------------------------------------------------------------- scene

pub fn scene(app: &App, p: &mut Pen) {
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    p.fill(0, 0, w, h, th::WINDOW);
    draw_toolbar(app, p);
    let chrome = app.chrome();
    if chrome.sidebar.w > 0 {
        draw_sidebar(app, p);
    }
    let (rects, divs) = app.pane_rects();
    for (id, r) in &rects {
        draw_pane(app, p, *id, *r);
    }
    for (r, _) in &divs {
        let hot = app.drag.is_some();
        p.fill(
            r.x + r.w / 2 - 1,
            r.y,
            2,
            r.h,
            if hot { th::ORANGE } else { th::WINDOW },
        );
    }
    if app.cfg.fkey_strip {
        draw_fkeys(app, p);
    }
    draw_status(app, p);
    match app.overlay {
        Overlay::None => {}
        Overlay::Palette => draw_palette(app, p),
        Overlay::Settings => draw_settings(app, p),
        Overlay::Quick => draw_quick(app, p),
        Overlay::Props => draw_props(app, p),
        Overlay::Menu => draw_menu(app, p),
        Overlay::Help => draw_help(app, p),
        Overlay::Diagnostics => draw_diagnostics(app, p),
    }
}

// ---------------------------------------------------------------- toolbar

fn draw_toolbar(app: &App, p: &mut Pen) {
    let c = app.chrome();
    let r = c.toolbar;
    p.rect(r, th::WINDOW);
    p.hline(r.x, r.bottom() - 1, r.w, th::BORDER);

    // Brand block.
    if let Some(b) = &app.brand {
        let by = r.y + (r.h - b.h as i32) / 2;
        p.blit_rgba(14, by, &b.px, b.w, b.h);
    }
    p.text(17.0, true, 47, r.y + 32, "Millscale", th::TEXT);
    p.text(
        p.m.type_.small,
        false,
        143,
        r.y + 32,
        "Adaptive Commander",
        th::TEXT_DIM,
    );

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

    // Breadcrumb / path editor.
    if tab.is_some() {
        let edited = app
            .edit
            .as_ref()
            .filter(|e| e.target == EditTarget::Path)
            .map(|e| (e.text.clone(), e.cursor))
            .or_else(|| {
                app.edit
                    .as_ref()
                    .filter(|e| e.target == EditTarget::Filter)
                    .map(|_| (String::new(), 0))
            });
        if let Some((text, cursor)) = edited.filter(|_| {
            app.edit
                .as_ref()
                .map(|e| e.target == EditTarget::Path)
                .unwrap_or(false)
        }) {
            let boxr = tr.crumb.inset_lrtb(0, 4, 3, 3);
            p.round(boxr, th::RADIUS, th::ELEVATED);
            p.stroke_round(boxr, th::RADIUS, th::FOCUS, 1);
            p.icon(
                Icon::Folder,
                boxr.x + 8,
                boxr.y + (boxr.h - 16) / 2,
                16,
                th::TEXT_DIM,
            );
            let base = p.base(boxr, p.m.type_.body);
            let tx = boxr.x + 30;
            let maxw = boxr.w - 42;
            let body_size = p.m.type_.body;
            if app.edit.as_ref().map(|e| e.select_all).unwrap_or(false) {
                let w = p.width(body_size, false, &text).min(maxw);
                p.round(
                    Rect::new(tx - 2, boxr.y + 4, w + 4, boxr.h - 8),
                    3,
                    th::ORANGE_SOFT,
                );
            }
            let shown = ellipsize_around(p, body_size, &text, cursor, maxw);
            p.text(body_size, false, tx, base, &shown.0, th::TEXT);
            let caret = tx + p.width(p.m.type_.body, false, &shown.1) + 1;
            p.fill(caret, boxr.y + 6, 1, boxr.h - 12, th::FOCUS);
        } else {
            if let Some(id) = Some(app.active) {
                draw_crumbs(app, p, tr.crumb, id);
            }
        }
    } else {
        p.text(
            p.m.type_.small,
            false,
            tr.crumb.x + 8,
            p.base(tr.crumb, p.m.type_.small),
            "No pane",
            th::TEXT_FAINT,
        );
    }

    // Filter field.
    if let Some(r) = tr.filter {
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
            r.x + 9,
            r.y + (r.h - 15) / 2,
            15,
            th::TEXT_DIM,
        );
        let base = p.base(r, p.m.type_.body);
        let filter = app.active_tab().map(|t| t.filter.as_str()).unwrap_or("");
        if editing {
            let e = app.edit.as_ref().unwrap();
            let tx = r.x + 32;
            p.text(p.m.type_.body, false, tx, base, &e.text, th::TEXT);
            let caret =
                tx + p.width(
                    p.m.type_.body,
                    false,
                    &e.text[..char_index(&e.text, e.cursor)],
                ) + 1;
            p.fill(caret, r.y + 6, 1, r.h - 12, th::FOCUS);
        } else if filter.is_empty() {
            p.text_fit(
                p.m.type_.body,
                false,
                r.x + 32,
                base,
                "Filter files…",
                r.w - 80,
                th::TEXT_FAINT,
            );
            p.text(
                p.m.type_.tiny,
                false,
                r.right() - 46,
                base,
                "Ctrl+F",
                th::TEXT_FAINT,
            );
        } else {
            p.text_fit(
                p.m.type_.body,
                false,
                r.x + 32,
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

    let mode = tab.map(|t| t.mode).unwrap_or(Mode::Detailed);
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
            r.y + (r.h - 15) / 2,
            15,
            th::TEXT_DIM,
        );
        if r.w > 70 {
            p.text(
                p.m.type_.small,
                false,
                r.x + 30,
                p.base(r, p.m.type_.small),
                "Ctrl+K",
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
    p.icon(icon, r.x + (r.w - 18) / 2, r.y + (r.h - 18) / 2, 18, col);
}

fn view_btn(p: &mut Pen, r: Option<Rect>, icon: Icon, hot: bool, active: bool) {
    let Some(r) = r else { return };
    let bg = if active {
        th::ORANGE_SOFT
    } else if hot {
        th::HOVER
    } else {
        th::WINDOW
    };
    p.round(r, th::RADIUS, bg);
    if active {
        p.stroke_round(r, th::RADIUS, th::ORANGE, 1);
    }
    p.icon(
        icon,
        r.x + (r.w - 18) / 2,
        r.y + (r.h - 18) / 2,
        18,
        if active {
            th::ORANGE_TEXT
        } else {
            th::TEXT_DIM
        },
    );
}

fn draw_crumbs(app: &App, p: &mut Pen, crumb: Rect, id: PaneId) {
    p.icon(
        Icon::Folder,
        crumb.x + 8,
        crumb.y + (crumb.h - 17) / 2,
        17,
        th::C_DOC,
    );
    let plan = app.crumb_plan_with(id, crumb, p.f);
    let base = p.base(crumb, p.m.type_.small);
    for (i, r) in plan.items.iter() {
        if *i == usize::MAX {
            p.round(*r, 4, th::PANE);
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
            p.round(*r, 4, th::HOVER);
        }
        let last = *i + 1 == plan.segs.len();
        let col = if last { th::TEXT } else { th::TEXT_DIM };
        p.text_fit(p.m.type_.small, last, r.x + 2, base, label, r.w - 4, col);
        if !last {
            let cx = r.right() + 6;
            p.icon(
                Icon::ChevronRight,
                cx,
                crumb.y + (crumb.h - 12) / 2,
                12,
                th::TEXT_FAINT,
            );
        }
    }
    // Right-side buttons.
    let (refresh, sort) = app.crumb_buttons(id, crumb);
    if app.hover == Hover::Refresh(id) {
        p.round(refresh, 4, th::HOVER);
    }
    p.icon(
        Icon::Refresh,
        refresh.x + (refresh.w - 16) / 2,
        refresh.y + (refresh.h - 16) / 2,
        16,
        th::TEXT_DIM,
    );
    if app.hover == Hover::SortLabel(id) {
        p.round(sort, 4, th::HOVER);
    }
    if let Some(t) = app.pane(id).map(|p| p.tab()) {
        let label = format!("{} {}", t.sort.label(), if t.desc { "↓" } else { "↑" });
        p.text(
            p.m.type_.small,
            false,
            sort.x + 4,
            p.base(sort, p.m.type_.small),
            &label,
            th::TEXT_DIM,
        );
        p.icon(
            Icon::ChevronDown,
            sort.right() - 18,
            sort.y + (sort.h - 12) / 2,
            12,
            th::TEXT_FAINT,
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
    for (i, (r, item)) in items.iter().enumerate() {
        if item.header {
            p.text(
                p.m.type_.tiny,
                true,
                r.x + 6,
                r.y + r.h - 4,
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
            p.fill(r.x - 6, r.y + 4, 3, r.h - 8, th::ORANGE);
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
        let icon_col = if active { th::ORANGE_TEXT } else { th::C_DOC };
        if rail {
            p.icon(
                item.icon,
                r.x + (r.w - 18) / 2,
                r.y + (r.h - 18) / 2,
                18,
                icon_col,
            );
        } else {
            p.icon(item.icon, r.x + 8, r.y + (r.h - 18) / 2, 18, icon_col);
            p.text_fit(
                p.m.type_.body,
                active,
                r.x + 32,
                p.base(*r, p.m.type_.body),
                &item.label,
                r.w - 40,
                col,
            );
        }
    }
}

// ---------------------------------------------------------------- pane

fn draw_pane(app: &App, p: &mut Pen, id: PaneId, pr: Rect) {
    let Some(pane) = app.pane(id) else { return };
    let tab = pane.tab();
    let active = id == app.active;
    let is_target = id == app.target && id != app.active;
    p.rect(pr, th::PANE);
    p.stroke(pr, if active { th::ORANGE } else { th::BORDER }, 1);

    // Tab strip.
    let strip = app.tab_strip_rect(pr);
    p.rect(strip, th::WINDOW);
    let (tabs, plus) = app.tab_layout_with(id, p.f);
    for (i, (r, close)) in tabs.iter().enumerate() {
        let is_active = i == pane.active;
        let hot = app.hover == Hover::Tab(id, i);
        if is_active {
            p.rect(*r, th::PANE);
            p.fill(r.x, r.bottom() - 2, r.w, 2, th::ORANGE);
        } else if hot {
            p.round(*r, 4, th::HOVER);
        }
        let col = if is_active { th::TEXT } else { th::TEXT_DIM };
        p.icon(
            Icon::Folder,
            r.x + 9,
            r.y + (r.h - 16) / 2,
            16,
            if is_active {
                th::C_IMAGE
            } else {
                th::TEXT_FAINT
            },
        );
        let close_w = 22;
        p.text_fit(
            p.m.type_.body,
            is_active,
            r.x + 30,
            p.base(*r, p.m.type_.body),
            &tab_title(&pane.tabs[i]),
            r.w - 34 - close_w,
            col,
        );
        let show_close = is_active || app.hover == Hover::Tab(id, i);
        if show_close {
            p.icon(
                Icon::Close,
                close.x + 2,
                close.y + 2,
                12,
                if app.hover == Hover::TabClose(id, i) {
                    th::TEXT
                } else {
                    th::TEXT_DIM
                },
            );
        }
    }
    let hot_plus = app.hover == Hover::NewTab(id);
    p.round(plus, 4, if hot_plus { th::HOVER } else { th::WINDOW });
    p.icon(
        Icon::Plus,
        plus.x + (plus.w - 14) / 2,
        plus.y + (plus.h - 14) / 2,
        14,
        if hot_plus { th::TEXT } else { th::TEXT_DIM },
    );
    if is_target {
        let chip = Rect::new(pr.right() - 82, strip.y + 8, 74, 20);
        p.round(chip, 10, th::ORANGE_SOFT);
        p.text(
            p.m.type_.tiny,
            true,
            chip.x + 9,
            p.base(chip, p.m.type_.tiny),
            "→ target",
            th::ORANGE_TEXT,
        );
    }

    // Breadcrumb bar.
    let crumb = app.crumb_rect(pr);
    p.rect(crumb, th::PANE);
    draw_crumbs(app, p, crumb, id);
    p.hline(crumb.x, crumb.bottom() - 1, crumb.w, th::BORDER);

    let lr = app.list_rect(id);
    p.rect(lr, th::PANE);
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
    } else if tab.len() == 0 {
        let (icon, title, sub) = if !tab.filter.is_empty() {
            (
                Icon::Filter,
                "No items match the filter",
                "Clear the filter with Escape",
            )
        } else if !tab.show_hidden {
            (
                Icon::FolderOpen,
                "This folder is empty",
                "Hidden files may be filtered — press Ctrl+H",
            )
        } else {
            (
                Icon::FolderOpen,
                "This folder is empty",
                "There is nothing here",
            )
        };
        draw_state_message(p, lr, icon, title, sub, th::TEXT_DIM);
    } else {
        match tab.mode {
            Mode::Detailed => draw_detailed(app, p, id, lr),
            Mode::Thumbs => draw_grid(app, p, id, lr),
        }
    }

    draw_scrollbar(app, p, id, lr);
    draw_pane_footer(app, p, id, pr);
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

fn draw_detailed(app: &App, p: &mut Pen, id: PaneId, lr: Rect) {
    let Some(tab) = app.pane(id).map(|p| p.tab()) else {
        return;
    };
    let hdr_h = th::COLHDR_H;
    let hdr = Rect::new(lr.x, lr.y, lr.w, hdr_h);
    p.rect(hdr, th::PANE_ALT);
    p.hline(hdr.x, hdr.bottom() - 1, hdr.w, th::BORDER);
    let sort = tab.sort;
    let arrow = if tab.desc { "↓" } else { "↑" };
    let name_label = if sort == SortKey::Name {
        format!("Name {arrow}")
    } else {
        "Name".into()
    };
    let base = p.base(hdr, p.m.type_.small);
    p.text(
        p.m.type_.small,
        sort == SortKey::Name,
        hdr.x + 34,
        base,
        &name_label,
        if sort == SortKey::Name {
            th::TEXT
        } else {
            th::TEXT_DIM
        },
    );
    let size_label = if sort == SortKey::Size {
        format!("Size {arrow}")
    } else {
        "Size".into()
    };
    p.text_right(
        p.m.type_.small,
        sort == SortKey::Size,
        hdr.right() - 300,
        base,
        &size_label,
        if sort == SortKey::Size {
            th::TEXT
        } else {
            th::TEXT_DIM
        },
    );
    let type_label_s = if sort == SortKey::Mtime {
        format!("Modified {arrow}")
    } else {
        "Modified".into()
    };
    let _ = type_label_s;
    p.text(
        p.m.type_.small,
        false,
        hdr.right() - 214,
        base,
        "Type",
        th::TEXT_DIM,
    );
    let m_label = if sort == SortKey::Mtime {
        format!("Modified {arrow}")
    } else {
        "Modified".into()
    };
    p.text_right(
        p.m.type_.small,
        sort == SortKey::Mtime,
        hdr.right() - 12,
        base,
        &m_label,
        if sort == SortKey::Mtime {
            th::TEXT
        } else {
            th::TEXT_DIM
        },
    );

    let body = Rect::new(lr.x, lr.y + hdr_h, lr.w, lr.h - hdr_h);
    let pane_active = id == app.active;
    let row_h = p.m.row_h;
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
        if cursor {
            p.rect(
                Rect::new(body.x, y, body.w, row_h),
                if pane_active {
                    th::SEL_ROW
                } else {
                    th::SEL_MUTED
                },
            );
        } else if selected {
            p.rect(Rect::new(body.x, y, body.w, row_h), th::ORANGE_SOFT);
            p.fill(body.x, y, 2, row_h, th::ORANGE);
        } else if hovered {
            p.rect(Rect::new(body.x, y, body.w, row_h), th::HOVER);
        } else if row % 2 == 1 {
            p.rect(Rect::new(body.x, y, body.w, row_h), th::PANE_ALT);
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
        let ib = y + (row_h - 17) / 2;
        p.icon(icon, body.x + 9, ib, 17, icon_col);
        let base = y + (row_h as f32 + p.m.type_.body * 0.72) as i32 / 2;
        p.text_fit(
            p.m.type_.body,
            cursor,
            body.x + 34,
            base,
            &tab.display_name(item),
            app.detail_name_w(tab, lr) - 42,
            fg,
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
        p.text_right(
            p.m.type_.small,
            false,
            body.right() - 300,
            base,
            &size_s,
            dim,
        );
        let tl = type_label(tab.dtype(item), tab.ext(item));
        p.text_fit(
            p.m.type_.small,
            false,
            body.right() - 214,
            base,
            &tl,
            96,
            dim,
        );
        let date = if m.loaded {
            fmt_time(m.mtime)
        } else {
            "…".into()
        };
        p.text_right(p.m.type_.small, false, body.right() - 12, base, &date, dim);
    }
}

fn draw_grid(app: &App, p: &mut Pen, id: PaneId, lr: Rect) {
    let Some(tab) = app.pane(id).map(|p| p.tab()) else {
        return;
    };
    let (cols, cell_w, cell_h) = app.cell_metrics(tab, lr);
    let img_h = p.m.thumb.image_h();
    let first = (tab.scroll / cell_h.max(1) as i64).max(0) as i32;
    let rows = (lr.h / cell_h.max(1)) + 2;
    p.rect(lr, th::PANE);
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
            let e = tab.entry(item) as usize;
            let m = tab.meta.get(e).copied().unwrap_or_default();
            let x = lr.x + col as i32 * cell_w;
            let cell = Rect::new(x + 3, y + 2, cell_w - 6, cell_h - 4);
            let pane_active = id == app.active;
            let cursor = item == tab.sel;
            let selected = tab.selected.contains(&(e as u32));
            let hovered = app.hover == Hover::Cell(tab.key, item);
            if cursor {
                p.round(cell, th::RADIUS, th::ORANGE_SOFT);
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
            } else if hovered {
                p.round(cell, th::RADIUS, th::HOVER);
            }
            let img = Rect::new(cell.x + 5, cell.y + 5, cell.w - 10, img_h);
            p.round(img, 4, th::WINDOW);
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
                    let bx = img.x + (img.w - *w as i32) / 2;
                    let by = img.y + (img.h - *h as i32) / 2;
                    p.blit(bx, by, px, *w, *h);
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
                                let r = tab.reason.get(e).copied().unwrap_or(0);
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
                            img.x + (img.w - 52) / 2,
                            img.y + (img.h - 52) / 2,
                            52,
                            th::C_DIR,
                        );
                    } else if kind.is_none() {
                        p.icon(
                            Icon::File,
                            img.x + (img.w - 44) / 2,
                            img.y + (img.h - 44) / 2,
                            44,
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
                            img.y + (img.h - 34) / 2 - 8,
                            34,
                            ic_col,
                        );
                        if !label.is_empty() && label != "Unsupported" && label != "Unavailable" {
                            p.text_center(
                                p.m.type_.tiny,
                                false,
                                img.x + img.w / 2,
                                img.y + img.h / 2 + 26,
                                label,
                                col,
                            );
                        } else {
                            p.text_center(
                                p.m.type_.tiny,
                                true,
                                img.x + img.w / 2,
                                img.y + img.h / 2 + 26,
                                label,
                                col,
                            );
                        }
                    }
                }
            }
            // Duration badge.
            let dur = tab.duration_ms.get(e).copied().unwrap_or(0);
            if dur > 0 {
                let label = fmt_duration(dur);
                let tw = p.width(p.m.type_.tiny, true, &label) + 24;
                let bad = Rect::new(img.x + 6, img.bottom() - 22, tw, 17);
                p.round(bad, 4, th::WINDOW);
                p.icon(Icon::Video, bad.x + 4, bad.y + 3, 11, th::TEXT);
                p.text(
                    p.m.type_.tiny,
                    true,
                    bad.x + 18,
                    bad.y + 13,
                    &label,
                    th::TEXT,
                );
            }
            let name_base = cell.y + img_h + 20;
            let fg = if cursor {
                th::TEXT
            } else if is_link {
                th::C_LINK
            } else if is_dir {
                th::C_DIR
            } else {
                th::TEXT
            };
            p.text_fit(
                p.m.type_.small,
                cursor,
                cell.x + 6,
                name_base,
                &tab.display_name(item),
                cell.w - 12,
                fg,
            );
            if m.loaded && !m.err && !is_dir {
                p.text_fit(
                    p.m.type_.tiny,
                    false,
                    cell.x + 6,
                    name_base + 16,
                    &fmt_size(m.size),
                    cell.w - 12,
                    th::TEXT_DIM,
                );
            } else if is_dir {
                p.text(
                    p.m.type_.tiny,
                    false,
                    cell.x + 6,
                    name_base + 16,
                    "folder",
                    th::TEXT_FAINT,
                );
            }
        }
    }
}

fn draw_scrollbar(app: &App, p: &mut Pen, id: PaneId, lr: Rect) {
    let Some(tab) = app.pane(id).map(|p| p.tab()) else {
        return;
    };
    let content_rows = app.total_rows(tab, lr);
    let (_, _, row_h) = app.cell_metrics(tab, lr);
    let content = content_rows as i64 * row_h as i64;
    if content <= lr.h as i64 {
        return;
    }
    let track_h = lr.h - 4;
    let thumb_h = ((lr.h as i64 * lr.h as i64) / content).clamp(24, lr.h as i64) as i32;
    let maxs = app.max_scroll(tab, lr).max(1);
    let pos = ((track_h - thumb_h) as i64 * tab.scroll / maxs) as i32;
    p.round(
        Rect::new(lr.right() - 7, lr.y + 2, 5, track_h),
        2,
        th::PANE_ALT,
    );
    p.round(
        Rect::new(lr.right() - 7, lr.y + 2 + pos, 5, thumb_h),
        2,
        th::BORDER_STRONG,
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
    let mut left = format!("{} items", tab.len());
    if !tab.filter.is_empty() {
        left.push_str(&format!(" · filter \"{}\"", tab.filter));
    }
    if !tab.selected.is_empty() {
        let n = tab.selected.len();
        if n == 1 {
            left.push_str(&format!(
                " · 1 selected ({})",
                fmt_size(tab.selected_bytes())
            ));
        } else {
            left.push_str(&format!(
                " · {n} selected ({})",
                fmt_size(tab.selected_bytes())
            ));
        }
    }
    p.text_fit(
        p.m.type_.small,
        false,
        f.x + 10,
        base,
        &left,
        f.w - 120,
        th::TEXT_DIM,
    );
    if tab.scanning {
        p.text_right(
            p.m.type_.small,
            false,
            f.right() - 10,
            base,
            "scanning…",
            th::TEXT_FAINT,
        );
    } else if tab.mode == Mode::Thumbs {
        let zoom = format!("{} thumbnails", p.m.thumb.label());
        p.text_right(
            p.m.type_.small,
            false,
            f.right() - 10,
            base,
            &zoom,
            th::TEXT_FAINT,
        );
    }
    let _ = pr;
}

// ---------------------------------------------------------------- status / fkeys

fn draw_status(app: &App, p: &mut Pen) {
    let c = app.chrome();
    let r = c.status;
    p.rect(r, th::WINDOW);
    p.hline(r.x, r.y, r.w, th::BORDER);
    let base = p.base(r, p.m.type_.small);
    if let Some((text, err)) = app.status_text() {
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 12,
            base,
            &text,
            r.w - 420,
            if err { th::ERR } else { th::TEXT },
        );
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
        } else {
            tab.cwd.display().to_string()
        };
        p.text_fit(
            p.m.type_.small,
            false,
            r.x + 12,
            base,
            &info,
            r.w - 460,
            th::TEXT_DIM,
        );
    }
    let target = app
        .pane(app.target)
        .map(|p| tab_title(p.tab()))
        .unwrap_or_default();
    let tchip = if app.target != app.active {
        format!("target: {target}")
    } else {
        format!("target: {target} (single pane)")
    };
    let tpack_w = p.width(p.m.type_.small, false, &tchip);
    p.text(
        p.m.type_.small,
        false,
        r.right() - tpack_w - 130,
        base,
        &tchip,
        th::TEXT_FAINT,
    );
    let diag = format!("diagnostics  {}", app.content.queue_len());
    let dw = p.width(p.m.type_.small, false, &diag) + 18;
    let dr = Rect::new(r.right() - dw - 10, r.y + 3, dw, r.h - 6);
    if app.hover == Hover::Diagnostics {
        p.round(dr, 4, th::HOVER);
    }
    p.text(p.m.type_.small, false, dr.x + 9, base, &diag, th::TEXT_DIM);
}

fn draw_fkeys(app: &App, p: &mut Pen) {
    let c = app.chrome();
    let r = c.fkeys;
    p.rect(r, th::WINDOW);
    p.hline(r.x, r.y, r.w, th::BORDER);
    let n = if r.w >= 1220 { 10usize } else { 8 };
    let gap = 6;
    let bw = (r.w - 16 - gap * (n as i32 - 1)) / n as i32;
    for i in 0..n {
        let x = r.x + 8 + i as i32 * (bw + gap);
        let br = Rect::new(x, r.y + 6, bw, r.h - 12);
        let num = i as u8 + 1;
        let Some(cmd) = commands::by_fkey(num) else {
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
        let icon = command_icon(cmd);
        p.icon(
            icon,
            br.x + 10,
            br.y + (br.h - 18) / 2,
            18,
            if disabled {
                th::TEXT_FAINT
            } else {
                th::TEXT_DIM
            },
        );
        let label_col = if disabled { th::TEXT_FAINT } else { th::TEXT };
        let key = format!("F{num}");
        p.text(
            p.m.type_.small,
            true,
            br.x + 36,
            p.base(br, p.m.type_.small),
            &key,
            if disabled {
                th::TEXT_FAINT
            } else {
                th::ORANGE_TEXT
            },
        );
        let key_w = p.width(p.m.type_.small, true, &key);
        p.text_fit(
            p.m.type_.small,
            false,
            br.x + 36 + key_w + 7,
            p.base(br, p.m.type_.small),
            meta.label,
            br.w - 60,
            label_col,
        );
    }
}

fn command_icon(cmd: commands::Cmd) -> Icon {
    use commands::Cmd::*;
    match cmd {
        Help => Icon::Help,
        Rename => Icon::Edit,
        Viewer | QuickLook => Icon::Eye,
        Edit => Icon::Edit,
        Copy | CopyPath => Icon::Copy,
        Move => Icon::Move,
        NewFolder => Icon::Plus,
        Trash => Icon::Trash,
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
        Settings => Icon::Settings,
        NewTab => Icon::Plus,
        CloseTab | Dismiss => Icon::Close,
        SelectAll => Icon::Check,
        ToggleHidden => Icon::Eye,
        Refresh => Icon::Refresh,
        Properties | ToggleDiagnostics => Icon::Info,
        ToggleSidebar => Icon::Columns,
        AddBookmark => Icon::Star,
        OpenExternal => Icon::Move,
        SortName | SortSize | SortDate => Icon::Sort,
        LayoutSingle => Icon::Columns,
        LayoutDualV | LayoutTriple => Icon::SplitV,
        ToggleFkeys => Icon::Menu,
    }
}

// ---------------------------------------------------------------- dialogs

fn scrim(p: &mut Pen, w: i32, h: i32) {
    p.blend(0, 0, w, h, 0x000000, 150);
}

fn dialog_head(app: &App, p: &mut Pen, r: Rect, icon: Icon, title: &str) {
    p.round(r, 8, th::ELEVATED);
    p.stroke_round(r, 8, th::BORDER_STRONG, 1);
    p.fill(r.x + 1, r.y + 1, r.w - 2, 1, th::BORDER_STRONG);
    p.icon(icon, r.x + 16, r.y + 14, 20, th::ORANGE_TEXT);
    p.text(p.m.type_.dialog, true, r.x + 46, r.y + 31, title, th::TEXT);
    // Close affordance.
    let close = Rect::new(r.right() - 40, r.y + 8, 28, 28);
    let hot = app.hover == Hover::CloseDialog;
    if hot {
        p.round(close, 4, th::HOVER);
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
    let r = app.dialog_rect(0.42, 0.62);
    dialog_head(app, p, r, Icon::Palette, "Command palette");
    p.text_right(
        p.m.type_.small,
        false,
        r.right() - 52,
        r.y + 31,
        "Ctrl+K",
        th::TEXT_FAINT,
    );
    // Query field.
    let q = Rect::new(r.x + 16, r.y + 58, r.w - 32, 36);
    p.round(q, th::RADIUS, th::PANE);
    p.stroke_round(q, th::RADIUS, th::ORANGE, 1);
    p.icon(
        Icon::Search,
        q.x + 10,
        q.y + (q.h - 16) / 2,
        16,
        th::TEXT_DIM,
    );
    let base = p.base(q, p.m.type_.body);
    let text = app
        .edit
        .as_ref()
        .map(|e| e.text.as_str())
        .unwrap_or_default();
    if text.is_empty() {
        p.text(
            p.m.type_.body,
            false,
            q.x + 34,
            base,
            "Type a command or setting…",
            th::TEXT_FAINT,
        );
    } else {
        p.text(p.m.type_.body, false, q.x + 34, base, text, th::TEXT);
    }
    if let Some(e) = &app.edit {
        let caret = q.x
            + 34
            + p.width(
                p.m.type_.body,
                false,
                &e.text[..char_index(&e.text, e.cursor)],
            )
            + 1;
        p.fill(caret, q.y + 7, 1, q.h - 14, th::FOCUS);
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
            p.round(*rr, 5, th::ORANGE);
        } else if hot {
            p.round(*rr, 5, th::HOVER);
        }
        let fg = if sel { th::SEL_TEXT } else { th::TEXT };
        let dim = if sel { th::SEL_TEXT } else { th::TEXT_DIM };
        p.icon(
            command_icon(cmd.id),
            rr.x + 12,
            rr.y + 14,
            18,
            if sel { th::SEL_TEXT } else { th::TEXT_DIM },
        );
        p.text(p.m.type_.body, true, rr.x + 42, rr.y + 22, cmd.label, fg);
        let reason = app.command_reason(cmd.id);
        let desc = match reason {
            Some(r) => format!("{} — {r}", cmd.desc),
            None => cmd.desc.to_string(),
        };
        p.text_fit(
            p.m.type_.tiny,
            false,
            rr.x + 42,
            rr.y + 39,
            &desc,
            rr.w - 150,
            dim,
        );
        if !cmd.shortcut.is_empty() {
            let label = cmd.shortcut;
            let cw = p.width(p.m.type_.tiny, false, label) + 12;
            let chip = Rect::new(rr.right() - cw - 10, rr.y + 16, cw, 18);
            p.round(chip, 3, if sel { th::SEL_TEXT } else { th::PANE });
            p.text(
                p.m.type_.tiny,
                false,
                chip.x + 6,
                chip.y + 13,
                label,
                if sel { th::ORANGE_TEXT } else { th::TEXT_DIM },
            );
        }
    }
    if app.palette.matches.is_empty() {
        p.text_center(
            p.m.type_.body,
            false,
            r.x + r.w / 2,
            r.y + 140,
            "No matching commands",
            th::TEXT_DIM,
        );
    }
}

fn draw_settings(app: &App, p: &mut Pen) {
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    scrim(p, w, h);
    let r = app.dialog_rect(0.62, 0.72);
    dialog_head(app, p, r, Icon::Settings, "Settings");
    p.text_right(
        p.m.type_.tiny,
        false,
        r.right() - 70,
        r.y + 31,
        "saved automatically",
        th::TEXT_FAINT,
    );
    let (cats, rows, body) = app.settings_geometry(r);
    p.rect(Rect::new(r.x + 1, r.y + 49, 212, r.h - 50), th::PANE);
    p.vline(r.x + 213, r.y + 49, r.h - 50, th::BORDER);
    let cats_list = settings_categories();
    for (i, cr) in cats.iter().enumerate() {
        let active = i == app.settings_ui.cat;
        let label = cats_list[i];
        if active {
            p.round(*cr, 4, th::ORANGE_SOFT);
            p.fill(cr.x - 6, cr.y + 6, 3, cr.h - 12, th::ORANGE);
        } else if app.hover == Hover::SettingsRow(i) {
            p.round(*cr, 4, th::HOVER);
        }
        p.text_fit(
            p.m.type_.body,
            active,
            cr.x + 8,
            p.base(*cr, p.m.type_.body),
            label,
            cr.w - 16,
            if active { th::ORANGE_TEXT } else { th::TEXT },
        );
    }
    p.text(
        p.m.type_.tiny,
        true,
        body.x,
        r.y + 68,
        "SETTINGS",
        th::TEXT_FAINT,
    );
    let items = settings_rows(app.settings_ui.cat);
    for (i, rr) in rows.iter().enumerate() {
        let item = &items[i];
        let focused = i == app.settings_ui.focus;
        if app.hover == Hover::SettingsRow(i) {
            p.round(*rr, 5, th::HOVER);
        }
        if focused {
            p.stroke_round(*rr, 5, th::FOCUS, 1);
        }
        p.text(
            p.m.type_.body,
            true,
            rr.x + 12,
            rr.y + 21,
            item.label,
            th::TEXT,
        );
        p.text_fit(
            p.m.type_.tiny,
            false,
            rr.x + 12,
            rr.y + 39,
            item.desc,
            rr.w - 200,
            th::TEXT_DIM,
        );
        let value = app.setting_value(item.key);
        let is_toggle = matches!(
            item.key,
            SettingKey::RestoreSession
                | SettingKey::ShowHidden
                | SettingKey::FkeyStrip
                | SettingKey::Images
                | SettingKey::Videos
                | SettingKey::Diagnostics
        );
        if is_toggle {
            let on = value == "On";
            let tr = Rect::new(rr.right() - 62, rr.y + 14, 42, 22);
            p.round(tr, 11, if on { th::ORANGE } else { th::BORDER_STRONG });
            let knob_x = if on { tr.right() - 19 } else { tr.x + 3 };
            p.circle(
                knob_x + 8,
                tr.y + 11,
                8,
                if on { th::TEXT } else { th::TEXT_DIM },
            );
        } else {
            let chip = Rect::new(rr.right() - 172, rr.y + 13, 122, 24);
            p.round(chip, 4, th::PANE);
            p.stroke_round(chip, 4, th::BORDER, 1);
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
                chip.right() + 4,
                chip.y + 7,
                10,
                th::TEXT_FAINT,
            );
        }
    }
    // Footer with live cache usage.
    p.hline(r.x, r.bottom() - 44, r.w, th::BORDER);
    let cache = format!(
        "thumbnail cache {:.0}/{:.0} MiB · {} entries",
        app.cache_snap.bytes as f64 / 1048576.0,
        app.cache_snap.budget as f64 / 1048576.0,
        app.cache_snap.entries
    );
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 16,
        r.bottom() - 20,
        &cache,
        th::TEXT_FAINT,
    );
    let close = Rect::new(r.right() - 108, r.bottom() - 36, 92, 26);
    let hot = app.hover == Hover::CloseDialog;
    p.round(close, 4, if hot { th::ORANGE_HOVER } else { th::ORANGE });
    p.text_center(
        p.m.type_.small,
        true,
        close.x + close.w / 2,
        p.base(close, p.m.type_.small),
        "Close",
        th::SEL_TEXT,
    );
}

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
    p.text_fit(
        p.m.type_.small,
        false,
        r.x + 150,
        r.y + 31,
        &name,
        r.w - 220,
        th::TEXT_DIM,
    );

    let footer = Rect::new(r.x + 16, r.bottom() - 54, r.w - 32, 38);
    let body = Rect::new(r.x + 16, r.y + 62, r.w - 32, footer.y - r.y - 74);
    let split = if q.viewer {
        body.w
    } else {
        (body.w * 6 / 10).max(240)
    };
    let img_area = Rect::new(body.x, body.y, split, body.h);
    p.round(img_area, 4, th::WINDOW);
    p.stroke_round(img_area, 4, th::BORDER, 1);

    let is_media = media_kind(&tab.ext(pos).to_ascii_lowercase());
    let e = q.entry as usize;
    let thumb = if tab.preview_entry == Some(e) {
        tab.preview_img.as_ref()
    } else {
        tab.thumb_px(e)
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
        let scale = (img_area.w as f64 / *tw as f64)
            .min(img_area.h as f64 / *th as f64)
            .min(1.0);
        let dw = (*tw as f64 * scale).round().max(1.0) as i32;
        let dh = (*th as f64 * scale).round().max(1.0) as i32;
        let bx = img_area.x + (img_area.w - dw) / 2;
        let by = img_area.y + (img_area.h - dh) / 2;
        p.blit(bx, by, px, *tw, *th);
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
            Some(Ok((text, _))) => {
                let line_h = 17;
                let max_lines = ((img_area.h - 20) / line_h).max(1) as usize;
                let mut y = img_area.y + 16;
                for line in text.lines().take(max_lines) {
                    p.text_fit(
                        p.m.type_.small,
                        false,
                        img_area.x + 12,
                        y,
                        line.replace('\t', "    ").as_str(),
                        img_area.w - 24,
                        th::TEXT,
                    );
                    y += line_h;
                }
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

    // Metadata column (or overlay strip for the full viewer).
    let meta_base_x = if q.viewer {
        body.x
    } else {
        img_area.right() + 20
    };
    if !q.viewer {
        let meta = Rect::new(meta_base_x, body.y, body.right() - meta_base_x, body.h);
        p.round(meta, 4, th::PANE);
        p.stroke_round(meta, 4, th::BORDER, 1);
        let m = tab.meta.get(e).copied().unwrap_or_default();
        let (icon, _) = ic::kind_icon(
            tab.is_dir(pos),
            tab.dtype(pos) == millscale_io::DT_LNK,
            tab.ext(pos),
        );
        p.icon(icon, meta.x + 16, meta.y + 16, 26, th::TEXT_DIM);
        p.text_fit(
            p.m.type_.title,
            true,
            meta.x + 52,
            meta.y + 36,
            &name,
            meta.w - 70,
            th::TEXT,
        );
        let mut y = meta.y + 70;
        let dims = tab.src_dims.get(e).copied().unwrap_or((0, 0));
        let rows: Vec<(String, String)> = vec![
            ("Type".into(), type_label(tab.dtype(pos), tab.ext(pos))),
            (
                "Size".into(),
                if m.loaded {
                    fmt_size(m.size)
                } else {
                    "…".into()
                },
            ),
            (
                "Resolution".into(),
                if dims.0 > 0 {
                    format!("{} × {}", dims.0, dims.1)
                } else {
                    "—".into()
                },
            ),
            (
                "Modified".into(),
                if m.loaded {
                    fmt_time(m.mtime)
                } else {
                    "…".into()
                },
            ),
        ];
        for (k, v) in &rows {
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
            y += 24;
        }
        if tab.kind.get(e).copied() == Some(1) {
            let dur = tab.duration_ms.get(e).copied().unwrap_or(0);
            p.text(
                p.m.type_.tiny,
                false,
                meta.x + 16,
                y,
                "Duration",
                th::TEXT_FAINT,
            );
            p.text(
                p.m.type_.small,
                false,
                meta.x + 104,
                y,
                &fmt_duration(dur),
                th::TEXT,
            );
            y += 24;
            p.text(
                p.m.type_.tiny,
                false,
                meta.x + 16,
                y,
                "Frame",
                th::TEXT_FAINT,
            );
            p.text(
                p.m.type_.small,
                false,
                meta.x + 104,
                y,
                &format!("representative still ({}%)", app.cfg.frame_pct),
                th::TEXT_DIM,
            );
            y += 24;
            let codec = tab.codec.get(e).cloned().unwrap_or_default();
            if !codec.is_empty() {
                p.text(
                    p.m.type_.tiny,
                    false,
                    meta.x + 16,
                    y,
                    "Codec",
                    th::TEXT_FAINT,
                );
                p.text_fit(
                    p.m.type_.small,
                    false,
                    meta.x + 104,
                    y,
                    &codec,
                    meta.w - 120,
                    th::TEXT,
                );
            }
        }
        // Path.
        let path = tab.path(pos);
        let pr = Rect::new(meta.x + 12, meta.bottom() - 66, meta.w - 24, 46);
        p.text(
            p.m.type_.tiny,
            false,
            pr.x,
            pr.y - 4,
            "Path",
            th::TEXT_FAINT,
        );
        p.round(pr, 3, th::BORDER);
        p.text_fit(
            p.m.type_.small,
            false,
            pr.x + 8,
            pr.y + 20,
            &path.display().to_string(),
            pr.w - 16,
            th::TEXT_DIM,
        );
        if let Some(r) = tab.reason.get(e).copied().filter(|&r| r != 0) {
            p.text_fit(
                p.m.type_.tiny,
                false,
                meta.x + 12,
                meta.bottom() - 8,
                &format!("No preview: {}", app.reason_text(r)),
                meta.w - 24,
                th::WARN,
            );
        } else if is_media.is_some() && thumb.is_none() {
            p.text_fit(
                p.m.type_.tiny,
                false,
                meta.x + 12,
                meta.bottom() - 8,
                "Native decoder · no external thumbnailer",
                meta.w - 24,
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
            4,
            if primary {
                if hot { th::ORANGE_HOVER } else { th::ORANGE }
            } else if hot {
                th::HOVER
            } else {
                th::PANE
            },
        );
        if !primary {
            p.stroke_round(br, 4, th::BORDER, 1);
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

fn draw_props(app: &App, p: &mut Pen) {
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    scrim(p, w, h);
    let r = app.dialog_rect(0.4, 0.52);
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
        // The entry may be filtered out; resolve by name for the dialog.
        let name = tab.table.ents[e].name(&tab.table);
        use std::os::unix::ffi::OsStrExt;
        let path = tab.cwd.join(std::ffi::OsStr::from_bytes(name));
        draw_props_generic(p, r, &path, None);
        return;
    };
    let name = tab.display_name(pos).to_string();
    let path = tab.path(pos);
    let m = tab.meta.get(e).copied().unwrap_or_default();
    let dims = tab.src_dims.get(e).copied().unwrap_or((0, 0));
    let thumb = tab.thumb_px(e);
    let mut y = r.y + 66;
    let thumb_r = Rect::new(r.x + 16, y, 150, 112);
    p.round(thumb_r, 4, th::WINDOW);
    p.stroke_round(thumb_r, 4, th::BORDER, 1);
    if let Some((px, tw, th)) = thumb {
        let scale = (thumb_r.w as f64 / *tw as f64)
            .min(thumb_r.h as f64 / *th as f64)
            .min(1.0);
        let dw = (*tw as f64 * scale) as i32;
        let dh = (*th as f64 * scale) as i32;
        p.blit(
            thumb_r.x + (thumb_r.w - dw) / 2,
            thumb_r.y + (thumb_r.h - dh) / 2,
            px,
            *tw,
            *th,
        );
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
            if tab.kind.get(e).copied() == Some(1) {
                "video".into()
            } else if tab.is_dir(pos) {
                "folder".into()
            } else {
                "file".into()
            },
        ),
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
            if m.loaded {
                format!("uid {} · gid {}", m.uid, m.gid)
            } else {
                "…".into()
            },
        ),
        (
            "Entries",
            if tab.is_dir(pos) {
                "not counted automatically".into()
            } else {
                "—".into()
            },
        ),
        ("Checksum", "not computed".into()),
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
    p.round(path_r, 3, th::BORDER);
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
        ("Checksum", "not computed".into()),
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

fn draw_menu(app: &App, p: &mut Pen) {
    let r = app.menu_rect();
    p.blend(0, 0, app.x.w as i32, app.x.h as i32, 0, 20);
    p.round(r, 6, th::ELEVATED);
    p.stroke_round(r, 6, th::BORDER_STRONG, 1);
    let rows = app.menu_rows(r);
    let entries = app.menu_entries();
    for (i, rr) in rows.iter().enumerate() {
        let (cmd, label) = entries[i];
        let hot = i == app.menu.sel || app.hover == Hover::MenuRow(i);
        if hot {
            p.round(*rr, 4, th::HOVER);
        }
        let disabled = app.command_reason(cmd).is_some();
        p.text_fit(
            p.m.type_.body,
            false,
            rr.x + 12,
            p.base(*rr, p.m.type_.body),
            label,
            rr.w - 60,
            if disabled { th::TEXT_FAINT } else { th::TEXT },
        );
        if let Some(sc) =
            (!commands::command(cmd).shortcut.is_empty()).then(|| commands::command(cmd).shortcut)
        {
            p.text_right(
                p.m.type_.tiny,
                false,
                rr.right() - 10,
                p.base(*rr, p.m.type_.tiny),
                sc,
                th::TEXT_FAINT,
            );
        }
    }
}

fn draw_help(app: &App, p: &mut Pen) {
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    scrim(p, w, h);
    let r = app.dialog_rect(0.5, 0.7);
    dialog_head(app, p, r, Icon::Help, "Keyboard & mouse");
    let mut y = r.y + 74;
    let col_w = (r.w - 48) / 2;
    let half = commands::COMMANDS.len().div_ceil(2);
    for (i, c) in commands::COMMANDS.iter().enumerate() {
        let col = i / half;
        let row = i % half;
        if row >= ((r.bottom() - y - 24) / 22) as usize {
            continue;
        }
        let x = r.x + 20 + col as i32 * (col_w + 8);
        let yy = y + row as i32 * 22;
        let disabled = app.command_reason(c.id).is_some();
        p.text_fit(
            p.m.type_.small,
            false,
            x,
            yy,
            c.label,
            col_w - 120,
            if disabled { th::TEXT_FAINT } else { th::TEXT },
        );
        if !c.shortcut.is_empty() {
            p.text_right(
                p.m.type_.tiny,
                false,
                x + col_w - 6,
                yy,
                c.shortcut,
                th::TEXT_DIM,
            );
        }
    }
    let _ = &mut y;
    p.text(
        p.m.type_.tiny,
        false,
        r.x + 20,
        r.bottom() - 18,
        "Mouse: click to select, double-click to open, Ctrl/Shift click for multi-selection, drag dividers to resize.",
        th::TEXT_FAINT,
    );
}

fn draw_diagnostics(app: &App, p: &mut Pen) {
    let w = app.x.w as i32;
    let h = app.x.h as i32;
    scrim(p, w, h);
    let r = app.dialog_rect(0.42, 0.5);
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
            "memory          rss {:.1} MB   peak {:.1} MB   cpu {:.1}%",
            t.rss_kb as f64 / 1024.0,
            t.rss_peak_kb as f64 / 1024.0,
            t.cpu_pct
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
        "Ctrl+Shift+D or the status-bar chip closes this panel. No idle sampling.",
        th::TEXT_FAINT,
    );
}

// ---------------------------------------------------------------- helpers

fn char_index(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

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
