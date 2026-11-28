//! Design tokens for the Adaptive Commander shell.
//!
//! The values here are the single source of truth for the palette and metrics
//! described in `design/ui/DESIGN-SYSTEM.md`. The renderer never hard-codes a
//! colour outside this module.

use crate::gfx::{Px, rgb};

// ------------------------------------------------------------------ palette

pub const WINDOW: Px = rgb(0x14, 0x14, 0x16);
pub const PANE: Px = rgb(0x1b, 0x1b, 0x1e);
pub const PANE_ALT: Px = rgb(0x1f, 0x1f, 0x23);
pub const ELEVATED: Px = rgb(0x23, 0x23, 0x27);
pub const HOVER: Px = rgb(0x2a, 0x2a, 0x30);
pub const BORDER: Px = rgb(0x2c, 0x2c, 0x31);
pub const BORDER_STRONG: Px = rgb(0x3a, 0x3a, 0x41);
pub const TEXT: Px = rgb(0xe6, 0xe6, 0xe9);
pub const TEXT_DIM: Px = rgb(0x9a, 0x9a, 0xa3);
pub const TEXT_FAINT: Px = rgb(0x6c, 0x6c, 0x75);
pub const ORANGE: Px = rgb(0xd9, 0x7a, 0x2b);
pub const ORANGE_HOVER: Px = rgb(0xe6, 0x8b, 0x3c);
pub const ORANGE_SOFT: Px = rgb(0x3a, 0x2a, 0x1d);
pub const ORANGE_TEXT: Px = rgb(0xf0, 0xa4, 0x5e);
pub const FOCUS: Px = rgb(0xf2, 0xb0, 0x71);
pub const SEL_ROW: Px = rgb(0xc9, 0x6f, 0x2e);
pub const SEL_TEXT: Px = rgb(0x1a, 0x14, 0x10);
pub const SEL_MUTED: Px = rgb(0x46, 0x38, 0x2c);
pub const SEL_MUTED_TEXT: Px = rgb(0xdc, 0xdc, 0xe1);
pub const ERR: Px = rgb(0xe0, 0x6a, 0x5a);
pub const WARN: Px = rgb(0xd9, 0xa4, 0x41);
pub const OK: Px = rgb(0x6f, 0xbf, 0x8f);
pub const SHADOW: Px = rgb(0x00, 0x00, 0x00);

// File-kind colours. Decoration only: shape and the type column carry meaning.
pub const C_DIR: Px = rgb(0xe0, 0xa0, 0x4a);
pub const C_IMAGE: Px = rgb(0x7f, 0xb6, 0xdf);
pub const C_VIDEO: Px = rgb(0xc5, 0x8a, 0xe0);
pub const C_AUDIO: Px = rgb(0x7f, 0xc7, 0xa8);
pub const C_ARCHIVE: Px = rgb(0xc9, 0xa8, 0x6a);
pub const C_DOC: Px = rgb(0xa9, 0xb0, 0xbd);
pub const C_LINK: Px = rgb(0x8f, 0xd6, 0xc8);

// ---------------------------------------------------------------- geometry

pub const TOOLBAR_H: i32 = 52;
pub const TAB_H: i32 = 34;
pub const CRUMB_H: i32 = 40;
pub const COLHDR_H: i32 = 28;
pub const STATUS_H: i32 = 26;
pub const FKEY_H: i32 = 46;
pub const SIDEBAR_W: i32 = 196;
pub const SIDEBAR_RAIL_W: i32 = 52;
pub const GAP: i32 = 6;
pub const RADIUS: i32 = 5;
pub const MIN_PANE_W: i32 = 320;
pub const MIN_PANE_H: i32 = 220;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Density {
    Compact,
    Comfortable,
}

impl Density {
    pub fn row_h(self) -> i32 {
        match self {
            Density::Compact => 24,
            Density::Comfortable => 28,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Density::Compact => "Compact",
            Density::Comfortable => "Comfortable",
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
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThumbSize {
    Small,
    Medium,
    Large,
}

impl ThumbSize {
    pub fn cell(self) -> (i32, i32) {
        match self {
            ThumbSize::Small => (132, 118),
            ThumbSize::Medium => (168, 150),
            ThumbSize::Large => (228, 196),
        }
    }
    pub fn image_h(self) -> i32 {
        match self {
            ThumbSize::Small => 78,
            ThumbSize::Medium => 100,
            ThumbSize::Large => 142,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ThumbSize::Small => "Small",
            ThumbSize::Medium => "Medium",
            ThumbSize::Large => "Large",
        }
    }
    pub fn next(self) -> Self {
        match self {
            ThumbSize::Small => ThumbSize::Medium,
            ThumbSize::Medium => ThumbSize::Large,
            ThumbSize::Large => ThumbSize::Small,
        }
    }
}

/// Font sizes derived from the user's text scale. Kept as a plain value so the
/// draw path never recomputes them.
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
            body: 12.5 * f,
            small: 11.0 * f,
            tiny: 10.0 * f,
            title: 13.5 * f,
            dialog: 16.0 * f,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Metrics {
    pub row_h: i32,
    pub type_: Type,
    pub thumb: ThumbSize,
}

impl Metrics {
    pub fn new(density: Density, scale: TextScale, thumb: ThumbSize) -> Self {
        Self {
            row_h: density.row_h(),
            type_: Type::new(scale),
            thumb,
        }
    }
}
