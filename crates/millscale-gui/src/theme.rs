//! Design tokens for the Millscale shell.
//!
//! The values here are the single source of truth for the palette and metrics
//! described in `design/ui/DESIGN-SYSTEM.md`. The renderer never hard-codes a
//! colour outside this module. Every spacing value is a multiple of four at
//! 100% display scale; font sizes are in logical pixels.

use crate::gfx::{Px, rgb};

// ------------------------------------------------------------------ palette
//
// Graphite-blue surfaces with an orange accent. The blue tint (rather than a
// neutral grey) matches the approved references and keeps the orange legible
// without raising overall brightness.

pub const WINDOW: Px = rgb(0x15, 0x18, 0x1c);
/// Deliberate dark presentation tile behind the outline brand mark. The mark's
/// silver outline is part of the approved asset, so it keeps a dark ground on
/// every theme (including Light) instead of disappearing into a light surface.
pub const LOGO_PLATE: Px = rgb(0x14, 0x19, 0x1d);
pub const PANE: Px = rgb(0x1c, 0x21, 0x27);
pub const PANE_ALT: Px = rgb(0x1e, 0x24, 0x2b);
pub const ELEVATED: Px = rgb(0x25, 0x2c, 0x34);
pub const HOVER: Px = rgb(0x2c, 0x34, 0x3d);
pub const BORDER: Px = rgb(0x39, 0x41, 0x4a);
pub const BORDER_STRONG: Px = rgb(0x4a, 0x54, 0x5f);
pub const TEXT: Px = rgb(0xe8, 0xec, 0xf0);
/// Approved logo-pack silver, used for the compact wordmark.
pub const BRAND_SILVER: Px = rgb(0xd8, 0xde, 0xe3);
pub const TEXT_DIM: Px = rgb(0xa6, 0xb0, 0xbc);
/// Decorative/disabled-only text. Raised from `0x6e7885` during the
/// accessibility review so it stays at or above 3:1 on every surface, including
/// selected rows; essential secondary text uses `TEXT_DIM` (>= 4.5:1).
pub const TEXT_FAINT: Px = rgb(0x8b, 0x95, 0xa2);
pub const ORANGE: Px = rgb(0xf2, 0x8c, 0x28);
pub const ORANGE_HOVER: Px = rgb(0xff, 0xa3, 0x4a);
pub const ORANGE_SOFT: Px = rgb(0x33, 0x26, 0x1a);
pub const ORANGE_TEXT: Px = rgb(0xff, 0xaa, 0x5c);
pub const FOCUS: Px = rgb(0xff, 0xb0, 0x60);
pub const SEL_ROW: Px = rgb(0x50, 0x37, 0x1f);
pub const SEL_TEXT: Px = rgb(0xf7, 0xeb, 0xdd);
pub const SEL_MUTED: Px = rgb(0x39, 0x30, 0x27);
pub const SEL_MUTED_TEXT: Px = rgb(0xdc, 0xdc, 0xe1);
pub const ERR: Px = rgb(0xe8, 0x77, 0x66);
pub const WARN: Px = rgb(0xe0, 0xb1, 0x52);
pub const OK: Px = rgb(0x7f, 0xca, 0x99);
pub const SCRIM: Px = 0x000000;

// File-kind colours. Decoration only: shape and the type column carry meaning.
pub const C_DIR: Px = rgb(0xe8, 0xa8, 0x55);
pub const C_IMAGE: Px = rgb(0x82, 0xba, 0xe4);
pub const C_VIDEO: Px = rgb(0xc9, 0x91, 0xe6);
pub const C_AUDIO: Px = rgb(0x84, 0xcf, 0xaf);
pub const C_ARCHIVE: Px = rgb(0xd1, 0xb1, 0x73);
pub const C_DOC: Px = rgb(0xae, 0xb6, 0xc3);
pub const C_LINK: Px = rgb(0x92, 0xdc, 0xcf);

// ---------------------------------------------------------------- geometry
//
// Compact / normal / comfortable list rows, a 44 px toolbar and 32 px standard
// controls. Four-pixel spacing steps keep the hierarchy predictable.

pub const TOOLBAR_H: i32 = 44;
pub const TAB_H: i32 = 36;
pub const CRUMB_H: i32 = 40;
pub const COLHDR_H: i32 = 28;
pub const STATUS_H: i32 = 28;
pub const FKEY_H: i32 = 48;
pub const SIDEBAR_W: i32 = 208;
pub const SIDEBAR_RAIL_W: i32 = 56;
pub const GAP: i32 = 4;
pub const RADIUS: i32 = 4;
pub const RADIUS_SMALL: i32 = 4;
pub const CONTROL_H: i32 = 32;
pub const ICON: i32 = 18;
pub const MIN_PANE_W: i32 = 320;
pub const MIN_PANE_H: i32 = 220;
pub const FOOTER_H: i32 = 26;
pub const SCROLLBAR_W: i32 = 12;
pub const DIVIDER_HIT: i32 = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Density {
    Compact,
    Normal,
    Comfortable,
}

impl Density {
    pub fn row_h(self) -> i32 {
        match self {
            Density::Compact => 24,
            Density::Normal => 30,
            Density::Comfortable => 36,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Density::Compact => "Compact",
            Density::Normal => "Normal",
            Density::Comfortable => "Comfortable",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Density::Compact => Density::Normal,
            Density::Normal => Density::Comfortable,
            Density::Comfortable => Density::Compact,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextScale {
    Small,
    Normal,
    Large,
}

impl TextScale {
    pub fn factor(self) -> f32 {
        match self {
            TextScale::Small => 0.92,
            TextScale::Normal => 1.0,
            TextScale::Large => 1.12,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            TextScale::Small => "Small",
            TextScale::Normal => "Normal",
            TextScale::Large => "Large",
        }
    }
    pub fn next(self) -> Self {
        match self {
            TextScale::Small => TextScale::Normal,
            TextScale::Normal => TextScale::Large,
            TextScale::Large => TextScale::Small,
        }
    }
}

/// Named thumbnail presets. The stored size is a logical image box in
/// device-independent pixels; the preset is only a label and a source of
/// default dimensions. Users can edit every preset.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThumbSize {
    Small,
    Medium,
    Large,
    ExtraLarge,
    Xxl,
}

/// Logical thumbnail box bounds. Physical decode requests multiply this by
/// the display scale and are separately clamped by the content worker.
pub const THUMB_MIN: i32 = 48;
pub const THUMB_MAX: i32 = 512;

impl ThumbSize {
    pub const ALL: [ThumbSize; 5] = [
        ThumbSize::Small,
        ThumbSize::Medium,
        ThumbSize::Large,
        ThumbSize::ExtraLarge,
        ThumbSize::Xxl,
    ];

    /// Default logical image box (width, height), 4:3.
    pub fn default_box(self) -> (i32, i32) {
        match self {
            ThumbSize::Small => (112, 84),
            ThumbSize::Medium => (150, 112),
            ThumbSize::Large => (186, 140),
            ThumbSize::ExtraLarge => (221, 166),
            ThumbSize::Xxl => (320, 240),
        }
    }
    /// Gallery cell dimensions for a logical image box. The 32 px width and
    /// 48 px height allowances cover padding and the two caption lines.
    pub fn cell_for(box_w: i32, box_h: i32) -> (i32, i32) {
        (
            box_w.clamp(THUMB_MIN, THUMB_MAX) + 32,
            box_h.clamp(THUMB_MIN, THUMB_MAX) + 48,
        )
    }
    pub fn label(self) -> &'static str {
        match self {
            ThumbSize::Small => "Small",
            ThumbSize::Medium => "Medium",
            ThumbSize::Large => "Large",
            ThumbSize::ExtraLarge => "Extra large",
            ThumbSize::Xxl => "XXL",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            ThumbSize::Small => "S",
            ThumbSize::Medium => "M",
            ThumbSize::Large => "L",
            ThumbSize::ExtraLarge => "XL",
            ThumbSize::Xxl => "XXL",
        }
    }
    pub fn next(self) -> Self {
        match self {
            ThumbSize::Small => ThumbSize::Medium,
            ThumbSize::Medium => ThumbSize::Large,
            ThumbSize::Large => ThumbSize::ExtraLarge,
            ThumbSize::ExtraLarge => ThumbSize::Xxl,
            ThumbSize::Xxl => ThumbSize::Small,
        }
    }
    pub fn index(self) -> usize {
        match self {
            ThumbSize::Small => 0,
            ThumbSize::Medium => 1,
            ThumbSize::Large => 2,
            ThumbSize::ExtraLarge => 3,
            ThumbSize::Xxl => 4,
        }
    }
    pub fn as_u8(self) -> u8 {
        self.index() as u8
    }
    /// Legacy session value (0..=3) maps small/medium/large/extra-large.
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => ThumbSize::Small,
            2 => ThumbSize::Large,
            3 => ThumbSize::ExtraLarge,
            4 => ThumbSize::Xxl,
            _ => ThumbSize::Medium,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            ThumbSize::Small => "small",
            ThumbSize::Medium => "medium",
            ThumbSize::Large => "large",
            ThumbSize::ExtraLarge => "x-large",
            ThumbSize::Xxl => "xx-large",
        }
    }
    pub fn from_key(v: &str) -> Option<Self> {
        match v {
            "small" => Some(ThumbSize::Small),
            "medium" => Some(ThumbSize::Medium),
            "large" => Some(ThumbSize::Large),
            "extra-large" | "xlarge" | "x-large" => Some(ThumbSize::ExtraLarge),
            "xxl" | "xx-large" => Some(ThumbSize::Xxl),
            _ => None,
        }
    }
}

/// Font sizes derived from the user's text scale. Kept as a plain value so the
/// draw path never recomputes them. 14/12/11 logical pixels at 100%.
#[derive(Clone, Copy)]
pub struct Type {
    pub body: f32,
    pub small: f32,
    pub tiny: f32,
    pub title: f32,
    pub dialog: f32,
}

impl Type {
    pub fn new(scale: TextScale) -> Self {
        let f = scale.factor();
        Self {
            body: 14.0 * f,
            small: 12.0 * f,
            tiny: 11.0 * f,
            title: 15.0 * f,
            dialog: 18.0 * f,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Metrics {
    pub row_h: i32,
    pub type_: Type,
}

impl Metrics {
    pub fn new(density: Density, scale: TextScale) -> Self {
        Self {
            row_h: density.row_h(),
            type_: Type::new(scale),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear(v: u8) -> f64 {
        let c = v as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(c: Px) -> f64 {
        let r = ((c >> 16) & 0xff) as u8;
        let g = ((c >> 8) & 0xff) as u8;
        let b = (c & 0xff) as u8;
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    fn contrast(a: Px, b: Px) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    const SURFACES: &[(&str, Px)] = &[
        ("window", WINDOW),
        ("pane", PANE),
        ("pane-alt", PANE_ALT),
        ("elevated", ELEVATED),
        ("hover", HOVER),
        ("selected", SEL_ROW),
        ("selected-muted", SEL_MUTED),
        ("orange-soft", ORANGE_SOFT),
    ];

    #[test]
    fn essential_text_meets_wcag_aa_contrast() {
        for &(fg_name, fg) in &[
            ("text", TEXT),
            ("dim", TEXT_DIM),
            ("orange-text", ORANGE_TEXT),
            ("warn", WARN),
            ("dir", C_DIR),
            ("image", C_IMAGE),
            ("video", C_VIDEO),
            ("audio", C_AUDIO),
            ("archive", C_ARCHIVE),
            ("doc", C_DOC),
            ("link", C_LINK),
        ] {
            for &(bg_name, bg) in SURFACES {
                let ratio = contrast(fg, bg);
                assert!(
                    ratio >= 4.5,
                    "{fg_name} on {bg_name} is {ratio:.2}:1, below the 4.5:1 AA target"
                );
            }
        }
    }

    #[test]
    fn faint_text_meets_non_text_and_large_text_contrast() {
        // TEXT_FAINT is restricted to disabled controls and decorative text; it
        // must still reach 3:1 so it remains perceivable on every surface.
        for &(bg_name, bg) in SURFACES {
            let ratio = contrast(TEXT_FAINT, bg);
            assert!(
                ratio >= 3.0,
                "faint text on {bg_name} is {ratio:.2}:1, below 3:1"
            );
        }
    }

    #[test]
    fn logo_plate_keeps_the_approved_silver_mark_legible_on_every_theme() {
        // #D8DEE3 is the logo pack's silver outline, not a theme text token.
        let silver = rgb(0xd8, 0xde, 0xe3);
        for id in ThemeId::ALL {
            let plate = id.palette().logo_plate;
            let ratio = contrast(silver, plate);
            assert!(
                ratio >= 4.5,
                "{id:?} logo plate is {ratio:.2}:1 against the silver mark"
            );
        }
    }

    #[test]
    fn focus_and_selection_indicators_are_visible() {
        // The orange focus ring and selection bar must stand out from the
        // surfaces they are drawn on (WCAG 1.4.11 non-text contrast).
        for &(bg_name, bg) in SURFACES {
            assert!(
                contrast(ORANGE, bg) >= 3.0,
                "focus ring on {bg_name} is {:.2}:1",
                contrast(ORANGE, bg)
            );
        }
    }
}

// --------------------------------------------------------------- runtime themes
//
// Renderers keep using the semantic constants above so the hot paths stay
// allocation-free. `map()` translates those exact Graphite tokens to the
// selected palette at the last drawing boundary (Canvas/Fonts). Anti-aliased
// text is mapped before blending, so no Graphite fringes survive a switch.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ThemeId {
    #[default]
    Graphite,
    Light,
    MidnightCommander,
    BreezeDark,
    CommanderClassic,
    Nordic,
    HighContrast,
}

impl ThemeId {
    pub const ALL: [ThemeId; 7] = [
        ThemeId::Graphite,
        ThemeId::Light,
        ThemeId::MidnightCommander,
        ThemeId::BreezeDark,
        ThemeId::CommanderClassic,
        ThemeId::Nordic,
        ThemeId::HighContrast,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ThemeId::Graphite => "graphite",
            ThemeId::Light => "light",
            ThemeId::MidnightCommander => "midnight-commander",
            ThemeId::BreezeDark => "breeze-dark",
            ThemeId::CommanderClassic => "commander-classic",
            ThemeId::Nordic => "nordic",
            ThemeId::HighContrast => "high-contrast",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeId::Graphite => "Graphite",
            ThemeId::Light => "Light",
            ThemeId::MidnightCommander => "Midnight Commander Classic",
            ThemeId::BreezeDark => "Breeze-inspired Dark",
            ThemeId::CommanderClassic => "Commander Classic",
            ThemeId::Nordic => "Nordic",
            ThemeId::HighContrast => "High Contrast",
        }
    }

    pub fn from_key(v: &str) -> Option<Self> {
        match v.trim().to_ascii_lowercase().as_str() {
            "graphite" | "default" => Some(ThemeId::Graphite),
            "light" => Some(ThemeId::Light),
            "midnight-commander" | "midnight" | "mc" => Some(ThemeId::MidnightCommander),
            "breeze-dark" | "breeze" => Some(ThemeId::BreezeDark),
            "commander-classic" | "commander" => Some(ThemeId::CommanderClassic),
            "nordic" | "nord" => Some(ThemeId::Nordic),
            "high-contrast" | "highcontrast" | "hc" => Some(ThemeId::HighContrast),
            _ => None,
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            ThemeId::Graphite => Palette::graphite(),
            ThemeId::Light => Palette::light(),
            ThemeId::MidnightCommander => Palette::midnight(),
            ThemeId::BreezeDark => Palette::breeze_dark(),
            ThemeId::CommanderClassic => Palette::commander(),
            ThemeId::Nordic => Palette::nordic(),
            ThemeId::HighContrast => Palette::high_contrast(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub window: Px,
    pub logo_plate: Px,
    pub pane: Px,
    pub pane_alt: Px,
    pub elevated: Px,
    pub hover: Px,
    pub border: Px,
    pub border_strong: Px,
    pub text: Px,
    pub brand_silver: Px,
    pub text_dim: Px,
    pub text_faint: Px,
    pub orange: Px,
    pub orange_hover: Px,
    pub orange_soft: Px,
    pub orange_text: Px,
    pub focus: Px,
    pub sel_row: Px,
    pub sel_text: Px,
    pub sel_muted: Px,
    pub sel_muted_text: Px,
    pub err: Px,
    pub warn: Px,
    pub ok: Px,
    pub c_dir: Px,
    pub c_image: Px,
    pub c_video: Px,
    pub c_audio: Px,
    pub c_archive: Px,
    pub c_doc: Px,
    pub c_link: Px,
}

impl Palette {
    fn graphite() -> Self {
        Self {
            window: WINDOW,
            logo_plate: LOGO_PLATE,
            pane: PANE,
            pane_alt: PANE_ALT,
            elevated: ELEVATED,
            hover: HOVER,
            border: BORDER,
            border_strong: BORDER_STRONG,
            text: TEXT,
            brand_silver: BRAND_SILVER,
            text_dim: TEXT_DIM,
            text_faint: TEXT_FAINT,
            orange: ORANGE,
            orange_hover: ORANGE_HOVER,
            orange_soft: ORANGE_SOFT,
            orange_text: ORANGE_TEXT,
            focus: FOCUS,
            sel_row: SEL_ROW,
            sel_text: SEL_TEXT,
            sel_muted: SEL_MUTED,
            sel_muted_text: SEL_MUTED_TEXT,
            err: ERR,
            warn: WARN,
            ok: OK,
            c_dir: C_DIR,
            c_image: C_IMAGE,
            c_video: C_VIDEO,
            c_audio: C_AUDIO,
            c_archive: C_ARCHIVE,
            c_doc: C_DOC,
            c_link: C_LINK,
        }
    }
    fn light() -> Self {
        Self {
            window: rgb(0xf3, 0xf5, 0xf7),
            logo_plate: LOGO_PLATE,
            pane: rgb(0xff, 0xff, 0xff),
            pane_alt: rgb(0xf7, 0xf8, 0xfa),
            elevated: rgb(0xe9, 0xed, 0xf2),
            hover: rgb(0xe3, 0xe8, 0xee),
            border: rgb(0xc9, 0xd2, 0xdc),
            border_strong: rgb(0xaa, 0xb6, 0xc3),
            text: rgb(0x1c, 0x25, 0x2e),
            brand_silver: rgb(0x4a, 0x55, 0x60),
            text_dim: rgb(0x53, 0x62, 0x73),
            text_faint: rgb(0x6e, 0x7d, 0x8d),
            orange: rgb(0xc7, 0x6a, 0x12),
            orange_hover: rgb(0xa9, 0x56, 0x09),
            orange_soft: rgb(0xfb, 0xe6, 0xd1),
            orange_text: rgb(0x8f, 0x43, 0x04),
            focus: rgb(0xb3, 0x5d, 0x0a),
            sel_row: rgb(0xf6, 0xd8, 0xb8),
            sel_text: rgb(0x2b, 0x1a, 0x0c),
            sel_muted: rgb(0xef, 0xe1, 0xd1),
            sel_muted_text: rgb(0x3a, 0x2a, 0x1d),
            err: rgb(0xb3, 0x26, 0x1e),
            warn: rgb(0x75, 0x4b, 0x00),
            ok: rgb(0x17, 0x68, 0x3a),
            c_dir: rgb(0x92, 0x4e, 0x00),
            c_image: rgb(0x1d, 0x5f, 0x9e),
            c_video: rgb(0x75, 0x3b, 0x9a),
            c_audio: rgb(0x17, 0x68, 0x3a),
            c_archive: rgb(0x75, 0x4b, 0x00),
            c_doc: rgb(0x53, 0x62, 0x73),
            c_link: rgb(0x0c, 0x5f, 0x69),
        }
    }
    fn midnight() -> Self {
        Self {
            window: rgb(0x00, 0x1b, 0x3a),
            logo_plate: rgb(0x00, 0x12, 0x28),
            pane: rgb(0x00, 0x2b, 0x5c),
            pane_alt: rgb(0x00, 0x33, 0x66),
            elevated: rgb(0x00, 0x3d, 0x73),
            hover: rgb(0x00, 0x50, 0x8f),
            border: rgb(0x6b, 0x8c, 0xae),
            border_strong: rgb(0x8f, 0xb3, 0xd1),
            text: rgb(0xd7, 0xe4, 0xf2),
            brand_silver: rgb(0xbf, 0xd4, 0xe6),
            text_dim: rgb(0xb5, 0xcd, 0xe2),
            text_faint: rgb(0x8c, 0xaa, 0xc5),
            orange: rgb(0xf2, 0xc1, 0x4e),
            orange_hover: rgb(0xff, 0xdb, 0x70),
            orange_soft: rgb(0x12, 0x3f, 0x63),
            orange_text: rgb(0xff, 0xe0, 0x8a),
            focus: rgb(0x80, 0xe0, 0xff),
            sel_row: rgb(0x18, 0x4e, 0x77),
            sel_text: rgb(0xff, 0xff, 0xff),
            sel_muted: rgb(0x16, 0x4b, 0x72),
            sel_muted_text: rgb(0xd9, 0xe6, 0xf2),
            err: rgb(0xff, 0x6b, 0x6b),
            warn: rgb(0xff, 0xd1, 0x66),
            ok: rgb(0x7e, 0xe7, 0x87),
            c_dir: rgb(0xff, 0xd1, 0x66),
            c_image: rgb(0x9e, 0xc8, 0xff),
            c_video: rgb(0xe4, 0xbc, 0xff),
            c_audio: rgb(0x7e, 0xe7, 0x87),
            c_archive: rgb(0xff, 0xd1, 0x66),
            c_doc: rgb(0xc9, 0xd7, 0xe8),
            c_link: rgb(0x80, 0xe0, 0xff),
        }
    }
    fn breeze_dark() -> Self {
        Self {
            window: rgb(0x23, 0x26, 0x29),
            logo_plate: rgb(0x1b, 0x1e, 0x20),
            pane: rgb(0x2a, 0x2e, 0x32),
            pane_alt: rgb(0x31, 0x36, 0x3b),
            elevated: rgb(0x35, 0x3a, 0x3f),
            hover: rgb(0x3b, 0x40, 0x45),
            border: rgb(0x4a, 0x4f, 0x55),
            border_strong: rgb(0x5c, 0x63, 0x6a),
            text: rgb(0xef, 0xf0, 0xf1),
            brand_silver: rgb(0xbd, 0xc3, 0xc7),
            text_dim: rgb(0xbd, 0xc3, 0xc7),
            text_faint: rgb(0x96, 0xa4, 0xa6),
            orange: rgb(0x3d, 0xae, 0xe9),
            orange_hover: rgb(0x4f, 0xc3, 0xf7),
            orange_soft: rgb(0x1f, 0x3a, 0x4a),
            orange_text: rgb(0x7f, 0xd6, 0xff),
            focus: rgb(0x3d, 0xae, 0xe9),
            sel_row: rgb(0x24, 0x4b, 0x62),
            sel_text: rgb(0xff, 0xff, 0xff),
            sel_muted: rgb(0x29, 0x45, 0x58),
            sel_muted_text: rgb(0xdd, 0xe8, 0xf0),
            err: rgb(0xda, 0x44, 0x53),
            warn: rgb(0xeb, 0xcb, 0x8b),
            ok: rgb(0x60, 0xd8, 0x90),
            c_dir: rgb(0xff, 0xaa, 0x4d),
            c_image: rgb(0x68, 0xc8, 0xf5),
            c_video: rgb(0xd2, 0xa4, 0xff),
            c_audio: rgb(0x60, 0xd8, 0x90),
            c_archive: rgb(0xff, 0xaa, 0x4d),
            c_doc: rgb(0xbd, 0xc3, 0xc7),
            c_link: rgb(0x68, 0xc8, 0xf5),
        }
    }
    fn commander() -> Self {
        Self {
            window: rgb(0x00, 0x00, 0x00),
            logo_plate: rgb(0x00, 0x00, 0x00),
            pane: rgb(0x12, 0x12, 0x12),
            pane_alt: rgb(0x1a, 0x1a, 0x1a),
            elevated: rgb(0x22, 0x22, 0x22),
            hover: rgb(0x2b, 0x2b, 0x2b),
            border: rgb(0x5f, 0x5f, 0x5f),
            border_strong: rgb(0x8a, 0x8a, 0x8a),
            text: rgb(0xdc, 0xdc, 0xdc),
            brand_silver: rgb(0xc0, 0xc0, 0xc0),
            text_dim: rgb(0xa8, 0xa8, 0xa8),
            text_faint: rgb(0x9a, 0x9a, 0x9a),
            orange: rgb(0xff, 0xd7, 0x00),
            orange_hover: rgb(0xff, 0xe6, 0x66),
            orange_soft: rgb(0x2a, 0x2a, 0x0a),
            orange_text: rgb(0xff, 0xe6, 0x66),
            focus: rgb(0x00, 0xff, 0xff),
            sel_row: rgb(0x00, 0x3f, 0x5f),
            sel_text: rgb(0xff, 0xff, 0xff),
            sel_muted: rgb(0x00, 0x2f, 0x47),
            sel_muted_text: rgb(0xe0, 0xf7, 0xff),
            err: rgb(0xff, 0x5f, 0x5f),
            warn: rgb(0xff, 0xd7, 0x00),
            ok: rgb(0x00, 0xff, 0x5f),
            c_dir: rgb(0xff, 0xff, 0x00),
            c_image: rgb(0x00, 0xff, 0xff),
            c_video: rgb(0xff, 0x9d, 0xff),
            c_audio: rgb(0x00, 0xff, 0x5f),
            c_archive: rgb(0xff, 0xd7, 0x00),
            c_doc: rgb(0xdc, 0xdc, 0xdc),
            c_link: rgb(0x00, 0xff, 0xff),
        }
    }
    fn high_contrast() -> Self {
        Self {
            window: rgb(0x00, 0x00, 0x00),
            logo_plate: rgb(0x00, 0x00, 0x00),
            pane: rgb(0x00, 0x00, 0x00),
            pane_alt: rgb(0x0a, 0x0a, 0x0a),
            elevated: rgb(0x1a, 0x1a, 0x1a),
            hover: rgb(0x33, 0x33, 0x33),
            border: rgb(0xff, 0xff, 0xff),
            border_strong: rgb(0xff, 0xff, 0xff),
            text: rgb(0xff, 0xff, 0xff),
            brand_silver: rgb(0xff, 0xff, 0xff),
            text_dim: rgb(0xff, 0xff, 0xff),
            text_faint: rgb(0xff, 0xff, 0xff),
            orange: rgb(0xff, 0xff, 0x00),
            orange_hover: rgb(0xff, 0xff, 0x66),
            orange_soft: rgb(0x33, 0x33, 0x00),
            orange_text: rgb(0xff, 0xff, 0x66),
            focus: rgb(0xff, 0xff, 0x00),
            sel_row: rgb(0x00, 0x00, 0xaa),
            sel_text: rgb(0xff, 0xff, 0xff),
            sel_muted: rgb(0x00, 0x00, 0x55),
            sel_muted_text: rgb(0xff, 0xff, 0xff),
            err: rgb(0xff, 0x55, 0x55),
            warn: rgb(0xff, 0xff, 0x00),
            ok: rgb(0x00, 0xff, 0x88),
            c_dir: rgb(0xff, 0xff, 0x00),
            c_image: rgb(0x66, 0xcc, 0xff),
            c_video: rgb(0xff, 0x99, 0xff),
            c_audio: rgb(0x00, 0xff, 0x88),
            c_archive: rgb(0xff, 0xcc, 0x66),
            c_doc: rgb(0xff, 0xff, 0xff),
            c_link: rgb(0x66, 0xff, 0xff),
        }
    }
    fn nordic() -> Self {
        Self {
            window: rgb(0x2e, 0x34, 0x40),
            logo_plate: rgb(0x24, 0x29, 0x33),
            pane: rgb(0x3b, 0x42, 0x52),
            pane_alt: rgb(0x40, 0x48, 0x5a),
            elevated: rgb(0x43, 0x4c, 0x5e),
            hover: rgb(0x4c, 0x56, 0x6a),
            border: rgb(0x4c, 0x56, 0x6a),
            border_strong: rgb(0x61, 0x6e, 0x88),
            text: rgb(0xec, 0xef, 0xf4),
            brand_silver: rgb(0xd8, 0xde, 0xe9),
            text_dim: rgb(0xc4, 0xce, 0xde),
            text_faint: rgb(0x9c, 0xa8, 0xbc),
            orange: rgb(0x88, 0xc0, 0xd0),
            orange_hover: rgb(0x8f, 0xbc, 0xbb),
            orange_soft: rgb(0x3b, 0x4a, 0x5a),
            orange_text: rgb(0x9f, 0xd6, 0xe3),
            focus: rgb(0x88, 0xc0, 0xd0),
            sel_row: rgb(0x4c, 0x56, 0x6a),
            sel_text: rgb(0xec, 0xef, 0xf4),
            sel_muted: rgb(0x43, 0x4c, 0x5e),
            sel_muted_text: rgb(0xd8, 0xde, 0xe9),
            err: rgb(0xbf, 0x61, 0x6a),
            warn: rgb(0xeb, 0xcb, 0x8b),
            ok: rgb(0xc8, 0xe2, 0xb4),
            c_dir: rgb(0xeb, 0xcb, 0x8b),
            c_image: rgb(0xa6, 0xd8, 0xe5),
            c_video: rgb(0xf2, 0xda, 0xee),
            c_audio: rgb(0xc8, 0xe2, 0xb4),
            c_archive: rgb(0xff, 0xd2, 0xc2),
            c_doc: rgb(0xd8, 0xde, 0xe9),
            c_link: rgb(0xac, 0xdb, 0xda),
        }
    }
}

static ACTIVE: std::sync::OnceLock<std::sync::RwLock<(ThemeId, Palette)>> =
    std::sync::OnceLock::new();

fn active_slot() -> &'static std::sync::RwLock<(ThemeId, Palette)> {
    ACTIVE.get_or_init(|| std::sync::RwLock::new((ThemeId::Graphite, ThemeId::Graphite.palette())))
}

pub fn active() -> ThemeId {
    active_slot().read().map(|s| s.0).unwrap_or_default()
}

pub fn set_theme(id: ThemeId) {
    if let Ok(mut s) = active_slot().write() {
        *s = (id, id.palette());
    }
}

pub fn current() -> Palette {
    active_slot()
        .read()
        .map(|s| s.1)
        .unwrap_or_else(|_| ThemeId::Graphite.palette())
}

impl Palette {
    /// Translate a semantic Graphite token to this palette. Non-token colours
    /// (including the black scrim and untrusted image pixels) are unchanged.
    /// Taking `&self` lets a caller map a whole frame against one snapshot
    /// instead of taking the global read lock per primitive.
    pub fn map(&self, c: Px) -> Px {
        match c {
            WINDOW => self.window,
            LOGO_PLATE => self.logo_plate,
            PANE => self.pane,
            PANE_ALT => self.pane_alt,
            ELEVATED => self.elevated,
            HOVER => self.hover,
            BORDER => self.border,
            BORDER_STRONG => self.border_strong,
            TEXT => self.text,
            BRAND_SILVER => self.brand_silver,
            TEXT_DIM => self.text_dim,
            TEXT_FAINT => self.text_faint,
            ORANGE => self.orange,
            ORANGE_HOVER => self.orange_hover,
            ORANGE_SOFT => self.orange_soft,
            ORANGE_TEXT => self.orange_text,
            FOCUS => self.focus,
            SEL_ROW => self.sel_row,
            SEL_TEXT => self.sel_text,
            SEL_MUTED => self.sel_muted,
            SEL_MUTED_TEXT => self.sel_muted_text,
            ERR => self.err,
            WARN => self.warn,
            OK => self.ok,
            C_DIR => self.c_dir,
            C_IMAGE => self.c_image,
            C_VIDEO => self.c_video,
            C_AUDIO => self.c_audio,
            C_ARCHIVE => self.c_archive,
            C_DOC => self.c_doc,
            C_LINK => self.c_link,
            other => other,
        }
    }
}

/// Translate a semantic Graphite token to the active palette. Prefer a
/// per-frame `Canvas::palette` snapshot inside drawing code; this convenience
/// keeps the historical call shape for non-canvas callers and tests.
#[allow(dead_code)]
pub fn map(c: Px) -> Px {
    current().map(c)
}

#[cfg(test)]
mod theme_tests {
    use super::*;

    fn test_contrast(a: Px, b: Px) -> f64 {
        fn linear(c: u8) -> f64 {
            let c = c as f64 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        fn lum(c: Px) -> f64 {
            0.2126 * linear(((c >> 16) & 0xff) as u8)
                + 0.7152 * linear(((c >> 8) & 0xff) as u8)
                + 0.0722 * linear((c & 0xff) as u8)
        }
        let (la, lb) = (lum(a), lum(b));
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// The active palette is process-global (`ACTIVE`), and the test harness
    /// runs `#[test]`s in threads inside one process. `map()` and `current()`
    /// each take their own read lock, so a concurrent `set_theme` from the
    /// sibling palette test could land between the two halves of an
    /// `assert_eq!(map(a), b)` and compare one theme's mapping against another
    /// theme's field. Observed as a flake:
    /// `assertion left == right failed: CommanderClassic, left: 6970, right: 0`.
    /// Every test that swaps the active theme holds this lock.
    static THEME_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Swap the active theme for the duration of a test, then put back
    /// whatever was active rather than assuming Graphite.
    fn with_theme<T>(id: ThemeId, f: impl FnOnce() -> T) -> T {
        let guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let previous = active();
        set_theme(id);
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        set_theme(previous);
        drop(guard);
        out.expect("theme assertion failed")
    }

    #[test]
    fn every_theme_maps_all_semantic_tokens_away_from_graphite() {
        for id in ThemeId::ALL {
            with_theme(id, || {
                if id == ThemeId::Graphite {
                    assert_eq!(map(TEXT), TEXT);
                    return;
                }
                // Snapshot once: reading the palette per field would re-enter
                // the global even inside the guard.
                let p = current();
                for (a, b) in [
                    (WINDOW, p.window),
                    (PANE, p.pane),
                    (TEXT, p.text),
                    (TEXT_DIM, p.text_dim),
                    (ORANGE, p.orange),
                    (ORANGE_TEXT, p.orange_text),
                    (SEL_ROW, p.sel_row),
                    (ERR, p.err),
                    (C_DIR, p.c_dir),
                ] {
                    assert_eq!(map(a), b, "{:?}", id);
                }
                assert_eq!(active(), id, "the theme under test must be the active one");
            });
        }
    }

    #[test]
    fn every_runtime_palette_meets_contrast_targets() {
        fn check(name: &str, fg: Px, bg: Px, min: f64) {
            let ratio = test_contrast(fg, bg);
            assert!(
                ratio >= min,
                "{name}: {ratio:.2}:1 below {min}:1 ({fg:06x} on {bg:06x})"
            );
        }
        for id in ThemeId::ALL {
            with_theme(id, || {
                let p = current();
                let surfaces = [
                    ("window", p.window),
                    ("pane", p.pane),
                    ("pane-alt", p.pane_alt),
                    ("elevated", p.elevated),
                    ("hover", p.hover),
                    ("selected", p.sel_row),
                    ("selected-muted", p.sel_muted),
                    ("accent-soft", p.orange_soft),
                ];
                for (bg_name, bg) in surfaces {
                    for (fg_name, fg) in [
                        ("text", p.text),
                        ("dim", p.text_dim),
                        ("orange-text", p.orange_text),
                        ("dir", p.c_dir),
                        ("image", p.c_image),
                        ("video", p.c_video),
                        ("audio", p.c_audio),
                        ("archive", p.c_archive),
                        ("doc", p.c_doc),
                        ("link", p.c_link),
                    ] {
                        check(&format!("{id:?} {fg_name} on {bg_name}"), fg, bg, 4.5);
                    }
                    check(&format!("{id:?} faint on {bg_name}"), p.text_faint, bg, 3.0);
                    check(&format!("{id:?} focus on {bg_name}"), p.focus, bg, 3.0);
                }
                check(&format!("{id:?} selected text"), p.sel_text, p.sel_row, 4.5);
                check(
                    &format!("{id:?} selected muted text"),
                    p.sel_muted_text,
                    p.sel_muted,
                    4.5,
                );
                assert_eq!(active(), id, "the theme under test must be the active one");
            });
        }
    }

    #[test]
    fn theme_keys_round_trip() {
        for id in ThemeId::ALL {
            assert_eq!(ThemeId::from_key(id.key()), Some(id));
        }
        assert_eq!(ThemeId::from_key("nonsense"), None);
    }
}
