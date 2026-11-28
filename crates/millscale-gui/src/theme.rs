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
pub const TEXT_FAINT: Px = rgb(0x6e, 0x78, 0x85);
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

/// Grid cell and image-box sizes. The image box is 4:3 so portrait and
/// landscape sources letterbox without changing the caption baseline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThumbSize {
    Small,
    Medium,
    Large,
    ExtraLarge,
}

impl ThumbSize {
    pub fn cell(self) -> (i32, i32) {
        match self {
            ThumbSize::Small => (144, 132),
            ThumbSize::Medium => (184, 170),
            ThumbSize::Large => (232, 202),
            ThumbSize::ExtraLarge => (288, 240),
        }
    }
    pub fn image_h(self) -> i32 {
        match self {
            ThumbSize::Small => 84,
            ThumbSize::Medium => 112,
            ThumbSize::Large => 140,
            ThumbSize::ExtraLarge => 166,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ThumbSize::Small => "Small",
            ThumbSize::Medium => "Medium",
            ThumbSize::Large => "Large",
            ThumbSize::ExtraLarge => "Extra large",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            ThumbSize::Small => "S",
            ThumbSize::Medium => "M",
            ThumbSize::Large => "L",
            ThumbSize::ExtraLarge => "XL",
        }
    }
    pub fn next(self) -> Self {
        match self {
            ThumbSize::Small => ThumbSize::Medium,
            ThumbSize::Medium => ThumbSize::Large,
            ThumbSize::Large => ThumbSize::ExtraLarge,
            ThumbSize::ExtraLarge => ThumbSize::Small,
        }
    }
    pub fn as_u8(self) -> u8 {
        match self {
            ThumbSize::Small => 0,
            ThumbSize::Medium => 1,
            ThumbSize::Large => 2,
            ThumbSize::ExtraLarge => 3,
        }
    }
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => ThumbSize::Small,
            2 => ThumbSize::Large,
            3 => ThumbSize::ExtraLarge,
            _ => ThumbSize::Medium,
        }
    }
    /// Fractional stop for the per-pane slider (0..=3).
    pub fn from_stop(stop: f32) -> Self {
        match stop.round().clamp(0.0, 3.0) as u8 {
            0 => ThumbSize::Small,
            1 => ThumbSize::Medium,
            2 => ThumbSize::Large,
            _ => ThumbSize::ExtraLarge,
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
