//! Pixel format, canvas, fonts and glyph cache.
//!
//! Everything is composed in a plain `0x00RRGGBB` canvas and uploaded with a
//! single `PutImage` per damage rectangle. On a standard depth-24 TrueColor
//! server the canvas bytes are already in the wire format, so upload is a
//! zero-copy cast. If the visual has unusual masks we convert per pixel.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::theme;

pub type Px = u32;

#[inline(always)]
pub const fn rgb(r: u8, g: u8, b: u8) -> Px {
    ((r as u32) << 16) | ((g as u32) << 8) | b as u32
}

pub const BG: Px = rgb(0x18, 0x18, 0x1b);

/// How to turn a `0x00RRGGBB` canvas into server pixels.
pub struct PixelFormat {
    /// True when the visual is exactly 0x00RRGGBB and needs no conversion.
    pub identity: bool,
    lut: [u32; 768],
}

static FMT: OnceLock<PixelFormat> = OnceLock::new();

pub fn set_pixel_format(depth: u8, red: u32, green: u32, blue: u32) {
    let identity = depth == 24 && red == 0x00ff_0000 && green == 0x0000_ff00 && blue == 0x0000_00ff;
    let mut lut = [0u32; 768];
    let chan = |mask: u32| -> (u32, u32) {
        if mask == 0 {
            return (0, 0);
        }
        let shift = mask.trailing_zeros();
        let max = mask >> shift;
        (shift, max)
    };
    let (rs, rm) = chan(red);
    let (gs, gm) = chan(green);
    let (bs, bm) = chan(blue);
    for i in 0..256u32 {
        lut[i as usize] = ((i * rm / 255) << rs) & red;
        lut[256 + i as usize] = ((i * gm / 255) << gs) & green;
        lut[512 + i as usize] = ((i * bm / 255) << bs) & blue;
    }
    let _ = depth;
    let _ = FMT.set(PixelFormat { identity, lut });
}

pub fn pixel_format() -> &'static PixelFormat {
    FMT.get_or_init(|| PixelFormat {
        identity: true,
        lut: [0; 768],
    })
}

/// Convert a canvas to raw server bytes.
pub fn to_wire(canvas: &[Px], out: &mut Vec<u8>) {
    let f = pixel_format();
    out.clear();
    if f.identity {
        out.reserve(canvas.len() * 4);
        // LSB-first image order on a little-endian host: the u32 already has the
        // right byte layout.
        for &p in canvas {
            out.extend_from_slice(&p.to_ne_bytes());
        }
    } else {
        out.reserve(canvas.len() * 4);
        for &p in canvas {
            let r = (p >> 16) & 0xff;
            let g = (p >> 8) & 0xff;
            let b = p & 0xff;
            let v = f.lut[r as usize] | f.lut[256 + g as usize] | f.lut[512 + b as usize];
            out.extend_from_slice(&v.to_ne_bytes());
        }
    }
}

// ---------------------------------------------------------------- canvas

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

/// Subpixel samples per axis for corner/circle antialiasing. Kept as a
/// compile-time constant so the primitive never allocates a coverage buffer.
const AA: i32 = 8;

pub struct Canvas {
    pub w: u32,
    pub h: u32,
    pub px: Vec<Px>,
    /// Inclusive-exclusive physical clip rectangle. Every primitive intersects
    /// with it so scrolling content cannot paint over neighbouring chrome.
    pub clip: (i32, i32, i32, i32),
    /// Theme palette snapshotted once per frame. Primitive colours are mapped
    /// through this snapshot, never through the global lock per call.
    pub palette: theme::Palette,
}

impl Canvas {
    pub fn new() -> Self {
        Self {
            w: 0,
            h: 0,
            px: Vec::new(),
            clip: (0, 0, 0, 0),
            palette: theme::current(),
        }
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        self.w = w;
        self.h = h;
        let n = (w as usize) * (h as usize);
        self.px.resize(n, BG);
        self.reset_clip();
    }

    #[inline]
    pub fn reset_clip(&mut self) {
        self.clip = (0, 0, self.w as i32, self.h as i32);
    }

    /// Intersect the current clip with a physical rectangle.
    pub fn set_clip(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let x0 = x.max(self.clip.0).max(0);
        let y0 = y.max(self.clip.1).max(0);
        let x1 = (x + w).min(self.clip.2).min(self.w as i32);
        let y1 = (y + h).min(self.clip.3).min(self.h as i32);
        self.clip = if x0 < x1 && y0 < y1 {
            (x0, y0, x1, y1)
        } else {
            (0, 0, 0, 0)
        };
    }

    #[inline]
    pub fn fill(&mut self, c: Px) {
        let c = self.palette.map(c);
        self.px.iter_mut().for_each(|p| *p = c);
    }

    /// Fill an already-mapped colour. Internal callers map exactly once.
    #[inline]
    fn fill_rect_raw(&mut self, x: i32, y: i32, w: i32, h: i32, c: Px) {
        let x0 = x.max(self.clip.0) as u32;
        let y0 = y.max(self.clip.1) as u32;
        let x1 = (x + w).max(0).min(self.clip.2) as u32;
        let y1 = (y + h).max(0).min(self.clip.3) as u32;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let row = (yy as usize) * (self.w as usize);
            self.px[row + x0 as usize..row + x1 as usize].fill(c);
        }
    }

    #[inline]
    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Px) {
        let c = self.palette.map(c);
        self.fill_rect_raw(x, y, w, h, c);
    }

    #[inline]
    pub fn blend_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: Px, a: u8) {
        let c = self.palette.map(c);
        let x0 = x.max(self.clip.0) as u32;
        let y0 = y.max(self.clip.1) as u32;
        let x1 = (x + w).max(0).min(self.clip.2) as u32;
        let y1 = (y + h).max(0).min(self.clip.3) as u32;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let row = (yy as usize) * (self.w as usize);
            for xx in x0..x1 {
                let d = self.px[row + xx as usize];
                self.px[row + xx as usize] = blend(d, c, a);
            }
        }
    }

    #[inline]
    fn blend_at(&mut self, x: i32, y: i32, c: Px, a: u8) {
        if a == 0 || x < self.clip.0 || y < self.clip.1 || x >= self.clip.2 || y >= self.clip.3 {
            return;
        }
        let i = y as usize * self.w as usize + x as usize;
        self.px[i] = blend(self.px[i], c, a);
    }

    /// Nearest-neighbour scaled blit, used by Quick Look when a decoded preview
    /// is larger than the available viewport. Source bounds are validated first.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_scaled(&mut self, x: i32, y: i32, dw: i32, dh: i32, src: &[Px], sw: u32, sh: u32) {
        if sw == 0 || sh == 0 || dw <= 0 || dh <= 0 {
            return;
        }
        if src.len() < (sw as usize) * (sh as usize) {
            return;
        }
        let x0 = x.max(self.clip.0);
        let y0 = y.max(self.clip.1);
        let x1 = (x + dw).min(self.clip.2);
        let y1 = (y + dh).min(self.clip.3);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let sy = ((yy - y) as i64 * sh as i64 / dh as i64).clamp(0, sh as i64 - 1) as usize;
            let srow = sy * sw as usize;
            let drow = yy as usize * self.w as usize;
            for xx in x0..x1 {
                let sx = ((xx - x) as i64 * sw as i64 / dw as i64).clamp(0, sw as i64 - 1) as usize;
                let sp = src[srow + sx];
                // Bits 24..32 carry straight alpha; 0x00 is fully transparent
                // and 0xff is opaque. Composite live so transparent PNG/WebP/GIF
                // thumbnails follow the active theme instead of a baked black.
                let a = (sp >> 24) as u8;
                if a == 255 {
                    self.px[drow + xx as usize] = sp & 0x00ff_ffff;
                } else if a != 0 {
                    let dst = self.px[drow + xx as usize];
                    self.px[drow + xx as usize] = blend(dst, sp & 0x00ff_ffff, a);
                }
            }
        }
    }

    /// Alpha-blended blit of an RGBA source (used for the bundled brand mark).
    pub fn blit_rgba(&mut self, x: i32, y: i32, src: &[u8], sw: u32, sh: u32) {
        if sw == 0 || sh == 0 || src.len() < (sw as usize) * (sh as usize) * 4 {
            return;
        }
        for yy in 0..sh as i32 {
            let dy = y + yy;
            if dy < self.clip.1 || dy >= self.clip.3 {
                continue;
            }
            for xx in 0..sw as i32 {
                let dx = x + xx;
                if dx < self.clip.0 || dx >= self.clip.2 {
                    continue;
                }
                let s = ((yy as usize) * (sw as usize) + xx as usize) * 4;
                let a = src[s + 3];
                if a == 0 {
                    continue;
                }
                let c = ((src[s] as u32) << 16) | ((src[s + 1] as u32) << 8) | src[s + 2] as u32;
                let i = dy as usize * self.w as usize + dx as usize;
                self.px[i] = blend(self.px[i], c, a);
            }
        }
    }

    /// Thick line on an integer grid (Bresenham with square caps).
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, t: i32, c: Px) {
        let c = self.palette.map(c);
        let t = t.max(1);
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let (mut x, mut y) = (x0, y0);
        loop {
            self.fill_rect_raw(x - t / 2, y - t / 2, t, t, c);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    #[inline]
    fn stroke_rect_raw(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, c: Px) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect_raw(x, y, w, t, c);
        self.fill_rect_raw(x, y + h - t, w, t, c);
        self.fill_rect_raw(x, y + t, t, h - 2 * t, c);
        self.fill_rect_raw(x + w - t, y + t, t, h - 2 * t, c);
    }

    #[inline]
    pub fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, c: Px) {
        let c = self.palette.map(c);
        self.stroke_rect_raw(x, y, w, h, t, c);
    }

    /// Anti-aliased filled circle. Four-by-four coverage samples per edge pixel;
    /// no allocation and no per-frame supersampling buffer.
    pub fn fill_circle(&mut self, cx: i32, cy: i32, r: i32, c: Px) {
        let c = self.palette.map(c);
        if r <= 0 {
            return;
        }
        if cx + r < self.clip.0
            || cy + r < self.clip.1
            || cx - r >= self.clip.2
            || cy - r >= self.clip.3
        {
            return;
        }
        let rr = r as f32;
        let r2 = rr * rr;
        for yy in -r..=r {
            for xx in -r..=r {
                let mut cov = 0u32;
                for sy in 0..AA {
                    for sx in 0..AA {
                        let dx = xx as f32 + (sx as f32 + 0.5) / AA as f32;
                        let dy = yy as f32 + (sy as f32 + 0.5) / AA as f32;
                        if dx * dx + dy * dy <= r2 {
                            cov += 1;
                        }
                    }
                }
                if cov > 0 {
                    self.blend_at(cx + xx, cy + yy, c, (cov * 255 / (AA * AA) as u32) as u8);
                }
            }
        }
    }

    /// Ring with a 1.5 px stroke, drawn antialiased on the outer edge only.
    pub fn ring(&mut self, cx: i32, cy: i32, r: i32, t: i32, c: Px) {
        let c = self.palette.map(c);
        if r <= 0 {
            return;
        }
        if cx + r + 1 < self.clip.0
            || cy + r + 1 < self.clip.1
            || cx - r > self.clip.2
            || cy - r > self.clip.3
        {
            return;
        }
        let t = t.max(1);
        let ro = r as f32 + 0.5;
        let ri = (r - t) as f32 - 0.5;
        for yy in -r - 1..=r + 1 {
            for xx in -r - 1..=r + 1 {
                let d = ((xx * xx + yy * yy) as f32).sqrt();
                let a = if d <= ri - 0.5 {
                    0.0f32
                } else if d <= ri + 0.5 {
                    (d - (ri - 0.5)) * 255.0
                } else if d <= ro - 0.5 {
                    255.0
                } else if d <= ro + 0.5 {
                    ((ro + 0.5) - d) * 255.0
                } else {
                    0.0
                };
                if a > 0.0 {
                    let px = cx + xx;
                    let py = cy + yy;
                    if px >= self.clip.0
                        && py >= self.clip.1
                        && px < self.clip.2
                        && py < self.clip.3
                    {
                        let i = py as usize * self.w as usize + px as usize;
                        self.px[i] = blend(self.px[i], c, a.clamp(0.0, 255.0) as u8);
                    }
                }
            }
        }
    }

    /// Anti-aliased rounded rectangle fill. The interior is painted with hard
    /// rectangles; only the four corner squares use coverage samples. This keeps
    /// the common control surfaces cheap while eliminating stepped corners.
    pub fn fill_round_rect(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: Px) {
        let c = self.palette.map(c);
        if w <= 0 || h <= 0 {
            return;
        }
        if x + w <= self.clip.0 || y + h <= self.clip.1 || x >= self.clip.2 || y >= self.clip.3 {
            return;
        }
        let r = r.min(w / 2).min(h / 2).max(0);
        if r == 0 {
            self.fill_rect_raw(x, y, w, h, c);
            return;
        }
        self.fill_rect_raw(x + r, y, w - 2 * r, h, c);
        self.fill_rect_raw(x, y + r, r, h - 2 * r, c);
        self.fill_rect_raw(x + w - r, y + r, r, h - 2 * r, c);
        let rf = r as f32;
        let r2 = rf * rf;
        let corners = [
            (x, y, x + r, y + r),
            (x + w - r, y, x + w - r, y + r),
            (x, y + h - r, x + r, y + h - r),
            (x + w - r, y + h - r, x + w - r, y + h - r),
        ];
        for (ox, oy, cx, cy) in corners {
            if ox + r <= self.clip.0
                || oy + r <= self.clip.1
                || ox >= self.clip.2
                || oy >= self.clip.3
            {
                continue;
            }
            for py in 0..r {
                for px in 0..r {
                    let mut cov = 0u32;
                    for sy in 0..AA {
                        for sx in 0..AA {
                            let wx = ox as f32 + px as f32 + (sx as f32 + 0.5) / AA as f32;
                            let wy = oy as f32 + py as f32 + (sy as f32 + 0.5) / AA as f32;
                            let dx = wx - cx as f32;
                            let dy = wy - cy as f32;
                            if dx * dx + dy * dy <= r2 {
                                cov += 1;
                            }
                        }
                    }
                    if cov > 0 {
                        self.blend_at(ox + px, oy + py, c, (cov * 255 / (AA * AA) as u32) as u8);
                    }
                }
            }
        }
    }

    /// Anti-aliased rounded-rectangle border. Straight runs are opaque; the four
    /// corner arcs use the same radius and coverage sampling as the fill, so the
    /// fill and border share one geometry and never leave disconnected segments.
    #[allow(clippy::too_many_arguments)]
    pub fn stroke_round_rect(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, t: i32, c: Px) {
        let c = self.palette.map(c);
        if w <= 0 || h <= 0 {
            return;
        }
        if x + w <= self.clip.0 || y + h <= self.clip.1 || x >= self.clip.2 || y >= self.clip.3 {
            return;
        }
        let t = t.max(1);
        let r = r.min(w / 2).min(h / 2).max(0);
        if r == 0 {
            self.stroke_rect_raw(x, y, w, h, t, c);
            return;
        }
        let t = t.min(r);
        let ri = (r - t) as f32;
        let ro = r as f32;
        let ri2 = ri * ri;
        let ro2 = ro * ro;
        self.fill_rect_raw(x + r, y, w - 2 * r, t, c);
        self.fill_rect_raw(x + r, y + h - t, w - 2 * r, t, c);
        self.fill_rect_raw(x, y + r, t, h - 2 * r, c);
        self.fill_rect_raw(x + w - t, y + r, t, h - 2 * r, c);
        let corners = [
            (x, y, x + r, y + r),
            (x + w - r, y, x + w - r, y + r),
            (x, y + h - r, x + r, y + h - r),
            (x + w - r, y + h - r, x + w - r, y + h - r),
        ];
        for (ox, oy, cx, cy) in corners {
            if ox + r <= self.clip.0
                || oy + r <= self.clip.1
                || ox >= self.clip.2
                || oy >= self.clip.3
            {
                continue;
            }
            for py in 0..r {
                for px in 0..r {
                    let mut cov = 0u32;
                    for sy in 0..AA {
                        for sx in 0..AA {
                            let wx = ox as f32 + px as f32 + (sx as f32 + 0.5) / AA as f32;
                            let wy = oy as f32 + py as f32 + (sy as f32 + 0.5) / AA as f32;
                            let dx = wx - cx as f32;
                            let dy = wy - cy as f32;
                            let d2 = dx * dx + dy * dy;
                            if d2 <= ro2 && d2 >= ri2 {
                                cov += 1;
                            }
                        }
                    }
                    if cov > 0 {
                        self.blend_at(ox + px, oy + py, c, (cov * 255 / (AA * AA) as u32) as u8);
                    }
                }
            }
        }
    }

    /// Filled triangle, used for chevrons and sort arrows.
    pub fn fill_tri(&mut self, x: i32, y: i32, w: i32, h: i32, dir: u8, c: Px) {
        let c = self.palette.map(c);
        // dir: 0 up, 1 down, 2 right, 3 left
        for i in 0..h {
            let span = if dir == 0 || dir == 1 {
                (w * i / h.max(1)).max(1)
            } else {
                (h * i / w.max(1)).max(1)
            };
            match dir {
                0 => self.fill_rect_raw(x + (w - span) / 2, y + i, span, 1, c),
                1 => self.fill_rect_raw(x + (w - span) / 2, y + h - 1 - i, span, 1, c),
                2 => self.fill_rect_raw(x + i, y + (h - span) / 2, 1, span, c),
                _ => self.fill_rect_raw(x + w - 1 - i, y + (h - span) / 2, 1, span, c),
            }
        }
    }
}

#[inline(always)]
pub fn blend(dst: Px, src: Px, a: u8) -> Px {
    if a == 0 {
        return dst;
    }
    if a == 255 {
        return src;
    }
    let ia = 255 - a as u32;
    let a = a as u32;
    let r = (((dst >> 16) & 0xff) * ia + ((src >> 16) & 0xff) * a) >> 8;
    let g = (((dst >> 8) & 0xff) * ia + ((src >> 8) & 0xff) * a) >> 8;
    let b = ((dst & 0xff) * ia + (src & 0xff) * a) >> 8;
    (r << 16) | (g << 8) | b
}

// ---------------------------------------------------------------- fonts

pub struct Glyph {
    pub w: u32,
    pub h: u32,
    pub xmin: i32,
    pub ymin: i32,
    pub advance: f32,
    pub cov: Vec<u8>,
}

/// Rasterised face. The numeric values are part of the glyph-cache key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face {
    Regular = 0,
    Bold = 1,
    Mono = 2,
}

/// Upper bound on cached glyph bitmaps. Fractional text scales can produce many
/// distinct sizes; clearing on overflow bounds memory without unbounded growth.
const MAX_GLYPH_CACHE: usize = 8192;

pub struct Fonts {
    pub regular: fontdue::Font,
    pub bold: fontdue::Font,
    pub mono: fontdue::Font,
    cjk: Option<fontdue::Font>,
    emoji: Option<fontdue::Font>,
    arabic: Option<harfrust::Font>,
    devanagari: Option<harfrust::Font>,
    bengali: Option<harfrust::Font>,
    tamil: Option<harfrust::Font>,
    thai: Option<harfrust::Font>,
    shape_cache: HashMap<(u8, String, u16), Vec<ShapedGlyph>>,
    cache: HashMap<(u16, u8, u32), Glyph>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ComplexScript {
    Devanagari,
    Bengali,
    Tamil,
    Thai,
}

impl ComplexScript {
    fn index(self) -> u8 {
        match self {
            Self::Devanagari => 1,
            Self::Bengali => 2,
            Self::Tamil => 3,
            Self::Thai => 4,
        }
    }

    fn script(self) -> harfrust::Script {
        match self {
            Self::Devanagari => harfrust::Script::DEVANAGARI,
            Self::Bengali => harfrust::Script::BENGALI,
            Self::Tamil => harfrust::Script::TAMIL,
            Self::Thai => harfrust::Script::THAI,
        }
    }
}

/// First strong complex-script codepoint in `text`.
pub fn complex_script(text: &str) -> Option<ComplexScript> {
    for c in text.chars() {
        let u = c as u32;
        if (0x0900..=0x097f).contains(&u) {
            return Some(ComplexScript::Devanagari);
        }
        if (0x0980..=0x09ff).contains(&u) {
            return Some(ComplexScript::Bengali);
        }
        if (0x0b80..=0x0bff).contains(&u) {
            return Some(ComplexScript::Tamil);
        }
        if (0x0e00..=0x0e7f).contains(&u) {
            return Some(ComplexScript::Thai);
        }
    }
    None
}

#[derive(Clone, Copy)]
struct ShapedGlyph {
    gid: u16,
    advance: f32,
    x_offset: f32,
    y_offset: f32,
    /// Byte offset in the logical string (HarfBuzz cluster).
    cluster: u32,
}

/// Well-known font locations, checked before any directory walking.
const KNOWN: &[&str] = &[
    "/usr/share/fonts/dejavu-sans-fonts/",
    "/usr/share/fonts/truetype/dejavu/",
    "/usr/share/fonts/TTF/",
    "/usr/share/fonts/liberation-sans-fonts/",
    "/usr/share/fonts/truetype/liberation/",
    "/usr/share/fonts/google-noto/",
    "/usr/share/fonts/noto/",
    "/usr/share/fonts/dejavu-sans-mono-fonts/",
    "/usr/share/fonts/liberation-mono-fonts/",
    "/usr/share/fonts/truetype/liberation2/",
];

fn find_font(candidates: &[&str]) -> Option<(Vec<u8>, String)> {
    // Fast path: a handful of known directories. Walking all of /usr/share/fonts
    // and calling `is_dir()` on every entry costs thousands of statx calls at
    // startup — measurable, and exactly the kind of thing this project exists to
    // not do.
    for want in candidates {
        for dir in KNOWN {
            let p = std::path::Path::new(dir).join(want);
            if let Ok(b) = std::fs::read(&p) {
                return Some((b, p.display().to_string()));
            }
        }
    }
    // Slow path: walk, but with getdents64 and d_type so that classifying an
    // entry never costs a syscall. The file manager's own engine is used to find
    // the file manager's font.
    let mut roots = vec![
        std::path::PathBuf::from("/usr/share/fonts"),
        std::path::PathBuf::from("/usr/local/share/fonts"),
    ];
    if let Some(data) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        roots.push(std::path::PathBuf::from(data).join("fonts"));
    } else if let Some(home) = std::env::var_os("HOME") {
        roots.push(std::path::PathBuf::from(home).join(".local/share/fonts"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(std::path::PathBuf::from(home).join(".fonts"));
    }
    for want in candidates {
        for root in &roots {
            if let Some(p) = walk_find(root, want, 6)
                && let Ok(b) = std::fs::read(&p)
                && fontdue::Font::from_bytes(b.clone(), fontdue::FontSettings::default()).is_ok()
            {
                return Some((b, p.display().to_string()));
            }
        }
    }
    None
}

fn walk_find(dir: &std::path::Path, name: &str, depth: usize) -> Option<std::path::PathBuf> {
    use millscale_io::{consts::*, dirent, fs};
    if depth == 0 {
        return None;
    }
    let mut c = dir.as_os_str().as_encoded_bytes().to_vec();
    c.push(0);
    let fd =
        unsafe { fs::openat(AT_FDCWD, c.as_ptr(), O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0) }.ok()?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut table = millscale_io::NameTable::with_capacity(64);
    let ok = dirent::scan(fd, &mut buf, &mut table).is_ok();
    let _ = fs::close(fd);
    if !ok {
        return None;
    }

    let mut subdirs = Vec::new();
    for e in &table.ents {
        let n = e.name(&table);
        if n == b"." || n == b".." {
            continue;
        }
        // Skip undecodable names rather than abandoning the whole search: a
        // single non-UTF-8 entry in a font directory must not disable font
        // lookup. Font filenames we match are ASCII.
        let Ok(nm) = std::str::from_utf8(n) else {
            continue;
        };
        if nm == name {
            return Some(dir.join(nm));
        }
        if e.is_dir() {
            subdirs.push(dir.join(nm));
        }
    }
    for d in subdirs {
        if let Some(p) = walk_find(&d, name, depth - 1) {
            return Some(p);
        }
    }
    None
}

impl Fonts {
    /// Load a usable face, or report a start-up error. A corrupt candidate is
    /// skipped by `find_font`; no font at all is a normal, printable failure
    /// rather than a panic.
    pub fn load() -> Result<Self, String> {
        let (regular_bytes, regular_path) = find_font(&[
            "DejaVuSans.ttf",
            "LiberationSans-Regular.ttf",
            "NotoSans-Regular.ttf",
            "FreeSans.ttf",
        ])
        .or_else(|| find_font(&["Inter-Regular.ttf", "OpenSans-Regular.ttf"]))
        .ok_or_else(|| "no usable TTF font found in /usr/share/fonts".to_string())?;

        let bold = find_font(&[
            "DejaVuSans-Bold.ttf",
            "LiberationSans-Bold.ttf",
            "NotoSans-Bold.ttf",
        ])
        .map(|(b, _)| b)
        .unwrap_or_else(|| regular_bytes.clone());

        // Monospace keeps Mermaid box-drawing and source code aligned. Fall
        // back to the proportional face rather than failing to start.
        let mono = find_font(&[
            "DejaVuSansMono.ttf",
            "LiberationMono-Regular.ttf",
            "NotoSansMono-Regular.ttf",
            "FreeMono.ttf",
        ])
        .map(|(b, _)| b)
        .unwrap_or_else(|| regular_bytes.clone());

        let settings = fontdue::FontSettings::default();
        let regular = fontdue::Font::from_bytes(regular_bytes, settings)
            .map_err(|e| format!("cannot parse {regular_path}: {e}"))?;
        let bold = fontdue::Font::from_bytes(bold, settings)
            .map_err(|e| format!("cannot parse bold face: {e}"))?;
        let mono = fontdue::Font::from_bytes(mono, settings)
            .map_err(|e| format!("cannot parse monospace face: {e}"))?;
        let cjk = find_font(&[
            "NotoSansCJK-VF.ttc",
            "NotoSansCJK-Regular.ttc",
            "NotoSansCJKsc-Regular.otf",
        ])
        .and_then(|(b, _)| fontdue::Font::from_bytes(b, fontdue::FontSettings::default()).ok());
        let emoji = find_font(&[
            "NotoEmoji-Regular.ttf",
            "NotoColorEmoji.ttf",
            "NotoColorEmoji.ttf",
        ])
        .and_then(|(b, _)| fontdue::Font::from_bytes(b, fontdue::FontSettings::default()).ok());
        let arabic = find_font(&[
            "NotoSansArabic-Regular.ttf",
            "NotoSansArabicUI-Regular.ttf",
            "NotoSansArabic[wght].ttf",
        ])
        .and_then(|(bytes, _)| harfrust::Font::new(bytes, 0));
        let devanagari = find_font(&["NotoSansDevanagari-Regular.ttf"])
            .and_then(|(bytes, _)| harfrust::Font::new(bytes, 0));
        let bengali = find_font(&["NotoSansBengali-Regular.ttf"])
            .and_then(|(bytes, _)| harfrust::Font::new(bytes, 0));
        let tamil = find_font(&["NotoSansTamil-Regular.ttf"])
            .and_then(|(bytes, _)| harfrust::Font::new(bytes, 0));
        let thai = find_font(&["NotoSansThai-Regular.ttf", "NotoSansThaiUI-Regular.ttf"])
            .and_then(|(bytes, _)| harfrust::Font::new(bytes, 0));
        Ok(Self {
            regular,
            bold,
            mono,
            cjk,
            emoji,
            arabic,
            devanagari,
            bengali,
            tamil,
            thai,
            shape_cache: HashMap::with_capacity(128),
            cache: HashMap::with_capacity(1024),
        })
    }

    fn glyph(&mut self, face: Face, size_px: f32, ch: char) -> &Glyph {
        // 1/16 px quantization keeps fractional scaled sizes distinct instead
        // of aliasing 13.20 and 13.75 onto the same bitmap.
        let key = (
            (size_px.clamp(1.0, 2048.0) * 16.0).round() as u16,
            face as u8,
            ch as u32,
        );
        if !self.cache.contains_key(&key) {
            if self.cache.len() >= MAX_GLYPH_CACHE {
                self.cache.clear();
            }
            let mut font = match face {
                Face::Regular => &self.regular,
                Face::Bold => &self.bold,
                Face::Mono => &self.mono,
            };
            if font.lookup_glyph_index(ch) == 0 {
                if let Some(f) = self.cjk.as_ref().filter(|f| f.lookup_glyph_index(ch) != 0) {
                    font = f;
                } else if let Some(f) = self
                    .emoji
                    .as_ref()
                    .filter(|f| f.lookup_glyph_index(ch) != 0)
                {
                    font = f;
                }
            }
            // A tab is whitespace, not a glyph: expanding it before rasterizing
            // avoids a missing-glyph box and gives the expected 4-column advance.
            let (m, cov) = font.rasterize(ch, size_px);
            self.cache.insert(
                key,
                Glyph {
                    w: m.width as u32,
                    h: m.height as u32,
                    xmin: m.xmin,
                    ymin: m.ymin,
                    advance: m.advance_width,
                    cov,
                },
            );
        }
        self.cache.get(&key).unwrap()
    }

    /// Expand tabs to four spaces without allocating when none are present.
    fn expand_tabs<'a>(s: &'a str) -> std::borrow::Cow<'a, str> {
        if !s.contains('\t') {
            return std::borrow::Cow::Borrowed(s);
        }
        std::borrow::Cow::Owned(s.replace('\t', "    "))
    }

    pub fn width_face(&mut self, size_px: f32, face: Face, s: &str) -> f32 {
        let s = Self::expand_tabs(s);
        let mut w = 0.0;
        for ch in s.chars() {
            w += self.glyph(face, size_px, ch).advance;
        }
        w
    }

    pub fn width(&mut self, size_px: f32, s: &str) -> f32 {
        self.width_face(size_px, Face::Regular, s)
    }

    pub fn width_bold(&mut self, size_px: f32, s: &str) -> f32 {
        self.width_face(size_px, Face::Bold, s)
    }

    /// Draw at (x, baseline). Returns the advance width.
    // Flat, by-value arguments keep the innermost glyph loop free of indirection.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_face(
        &mut self,
        cv: &mut Canvas,
        size_px: f32,
        face: Face,
        x: i32,
        baseline: i32,
        s: &str,
        color: Px,
    ) -> i32 {
        let s = Self::expand_tabs(s);
        let color = cv.palette.map(color);
        let mut pen = x as f32;
        for ch in s.chars() {
            let g = self.glyph(face, size_px, ch);
            let gx = pen.round() as i32 + g.xmin;
            let gy = baseline - g.ymin - g.h as i32;
            if g.w > 0 && g.h > 0 {
                let gx0 = gx.max(cv.clip.0).max(0) as u32;
                let gy0 = gy.max(cv.clip.1).max(0) as u32;
                let gx1 = (gx + g.w as i32).max(0).min(cv.clip.2) as u32;
                let gy1 = (gy + g.h as i32).max(0).min(cv.clip.3) as u32;
                if gx0 < gx1 && gy0 < gy1 {
                    for yy in gy0..gy1 {
                        let srow = ((yy as i32 - gy) as usize) * (g.w as usize);
                        let drow = (yy as usize) * (cv.w as usize);
                        for xx in gx0..gx1 {
                            let a = g.cov[srow + (xx as i32 - gx) as usize];
                            if a != 0 {
                                let i = drow + xx as usize;
                                cv.px[i] = blend(cv.px[i], color, a);
                            }
                        }
                    }
                }
            }
            pen += g.advance;
        }
        pen.round() as i32 - x
    }

    fn shape_impl(
        &mut self,
        idx: u8,
        s: &str,
        size_px: f32,
        direction: harfrust::Direction,
        script: harfrust::Script,
    ) -> &[ShapedGlyph] {
        let key = (
            idx,
            s.to_string(),
            (size_px.clamp(1.0, 2048.0) * 16.0).round() as u16,
        );
        if !self.shape_cache.contains_key(&key) {
            let font = match idx {
                0 => self.arabic.as_ref(),
                1 => self.devanagari.as_ref(),
                2 => self.bengali.as_ref(),
                3 => self.tamil.as_ref(),
                4 => self.thai.as_ref(),
                _ => None,
            };
            let Some(font) = font else {
                return &[];
            };
            let shaper = harfrust::ShaperFont::new(font);
            let mut buf = harfrust::Buffer::new();
            buf.push_str(s);
            buf.set_direction(direction);
            buf.set_script(Some(script));
            if harfrust::shape(&shaper, &mut buf, harfrust::ShapeOptions::new()).is_err() {
                return &[];
            }
            let upem = shaper.units_per_em() as f32;
            let scale = size_px / upem.max(1.0);
            let mut glyphs = Vec::new();
            for (info, pos) in buf.glyph_infos().iter().zip(buf.glyph_positions().iter()) {
                glyphs.push(ShapedGlyph {
                    gid: info.glyph_id as u16,
                    advance: pos.x_advance as f32 * scale,
                    x_offset: pos.x_offset as f32 * scale,
                    y_offset: pos.y_offset as f32 * scale,
                    cluster: info.cluster,
                });
            }
            self.shape_cache.insert(key.clone(), glyphs);
        }
        self.shape_cache
            .get(&key)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    fn shaped(&mut self, s: &str, size_px: f32) -> &[ShapedGlyph] {
        self.shape_impl(
            0,
            s,
            size_px,
            harfrust::Direction::RightToLeft,
            harfrust::Script::ARABIC,
        )
    }

    pub fn shaped_width(&mut self, s: &str, size_px: f32) -> f32 {
        self.shaped(s, size_px).iter().map(|g| g.advance).sum()
    }

    /// Caret offset from the left edge for a logical byte offset in a
    /// right-to-left run. Earlier logical characters are further right.
    pub fn rtl_caret_from_left(&mut self, s: &str, size_px: f32, byte: usize) -> f32 {
        self.shaped(s, size_px)
            .iter()
            .filter(|g| g.cluster as usize >= byte)
            .map(|g| g.advance)
            .sum()
    }

    fn shaped_complex(&mut self, s: &str, size_px: f32, script: ComplexScript) -> &[ShapedGlyph] {
        self.shape_impl(
            script.index(),
            s,
            size_px,
            harfrust::Direction::LeftToRight,
            script.script(),
        )
    }

    fn blit_shaped(
        &self,
        cv: &mut Canvas,
        size_px: f32,
        x: i32,
        baseline: i32,
        glyphs: &[ShapedGlyph],
        color: Px,
    ) -> i32 {
        let color = cv.palette.map(color);
        let mut pen = x as f32;
        for g in glyphs {
            let (metrics, bitmap) = self.regular.rasterize_indexed(g.gid, size_px);
            let gx = (pen + g.x_offset).round() as i32 + metrics.xmin;
            let gy = baseline - g.y_offset.round() as i32 - metrics.ymin - metrics.height as i32;
            if metrics.width > 0 && metrics.height > 0 {
                let gx0 = gx.max(cv.clip.0).max(0) as u32;
                let gy0 = gy.max(cv.clip.1).max(0) as u32;
                let gx1 = (gx + metrics.width as i32).max(0).min(cv.clip.2) as u32;
                let gy1 = (gy + metrics.height as i32).max(0).min(cv.clip.3) as u32;
                if gx0 < gx1 && gy0 < gy1 {
                    for yy in gy0..gy1 {
                        let srow = ((yy as i32 - gy) as usize) * metrics.width;
                        let drow = (yy as usize) * (cv.w as usize);
                        for xx in gx0..gx1 {
                            let a = bitmap[srow + (xx as i32 - gx) as usize];
                            if a != 0 {
                                let i = drow + xx as usize;
                                cv.px[i] = blend(cv.px[i], color, a);
                            }
                        }
                    }
                }
            }
            pen += g.advance;
        }
        pen.round() as i32 - x
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_shaped(
        &mut self,
        cv: &mut Canvas,
        size_px: f32,
        x: i32,
        baseline: i32,
        s: &str,
        color: Px,
    ) -> i32 {
        let glyphs = self.shaped(s, size_px).to_vec();
        self.blit_shaped(cv, size_px, x, baseline, &glyphs, color)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_shaped_complex(
        &mut self,
        cv: &mut Canvas,
        size_px: f32,
        x: i32,
        baseline: i32,
        s: &str,
        color: Px,
        script: ComplexScript,
    ) -> i32 {
        let glyphs = self.shaped_complex(s, size_px, script).to_vec();
        self.blit_shaped(cv, size_px, x, baseline, &glyphs, color)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        cv: &mut Canvas,
        size_px: f32,
        bold: bool,
        x: i32,
        baseline: i32,
        s: &str,
        color: Px,
    ) -> i32 {
        let face = if bold { Face::Bold } else { Face::Regular };
        self.draw_face(cv, size_px, face, x, baseline, s, color)
    }

    /// Draw, truncating with an ellipsis to fit `max_w` pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_fit_face(
        &mut self,
        cv: &mut Canvas,
        size_px: f32,
        face: Face,
        x: i32,
        baseline: i32,
        s: &str,
        max_w: i32,
        color: Px,
    ) -> i32 {
        let s = Self::expand_tabs(s);
        let s = s.as_ref();
        let full = self.width_face(size_px, face, s);
        if full <= max_w as f32 {
            return self.draw_face(cv, size_px, face, x, baseline, s, color);
        }
        let ell = "…";
        let ell_w = self.width_face(size_px, face, ell);
        let mut out = String::with_capacity(s.len());
        let mut w = 0.0f32;
        for ch in s.chars() {
            let a = self.glyph(face, size_px, ch).advance;
            if w + a + ell_w > max_w as f32 {
                break;
            }
            w += a;
            out.push(ch);
        }
        out.push_str(ell);
        self.draw_face(cv, size_px, face, x, baseline, &out, color)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_fit(
        &mut self,
        cv: &mut Canvas,
        size_px: f32,
        bold: bool,
        x: i32,
        baseline: i32,
        s: &str,
        max_w: i32,
        color: Px,
    ) -> i32 {
        let face = if bold { Face::Bold } else { Face::Regular };
        self.draw_fit_face(cv, size_px, face, x, baseline, s, max_w, color)
    }
}

// ---------------------------------------------------------------- formatting

fn locale_decimal_sep() -> char {
    let loc = std::env::var("LC_ALL")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("LC_NUMERIC").ok().filter(|s| !s.is_empty()))
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default();
    match loc.split(['_', '.', '@']).next().unwrap_or("") {
        "de" | "fr" | "es" | "it" | "pt" | "nl" | "pl" | "ru" | "uk" | "cs" | "fi" | "sv"
        | "da" | "no" => ',',
        _ => '.',
    }
}

pub fn fmt_size_with(b: u64, decimal_sep: char) -> String {
    const U: [&str; 6] = ["B", "K", "M", "G", "T", "P"];
    if b < 1024 {
        return format!("{b} B");
    }
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let s = if v >= 100.0 {
        format!("{v:.0}")
    } else if v >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    };
    if decimal_sep == '.' {
        format!("{s} {}", U[i])
    } else {
        format!("{} {}", s.replace('.', &decimal_sep.to_string()), U[i])
    }
}

pub fn fmt_size(b: u64) -> String {
    fmt_size_with(b, locale_decimal_sep())
}

/// `YYYY-MM-DD HH:MM` from a Unix timestamp, UTC (deliberately TZ-free here).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DateOrder {
    YearMonthDay,
    DayMonthYear,
    MonthDayYear,
}

/// Read `LC_ALL`/`LC_TIME`/`LANG` for the display date order. This is a small
/// formatting choice, not a full locale database.
pub fn date_order() -> DateOrder {
    let loc = std::env::var("LC_ALL")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("LC_TIME").ok().filter(|s| !s.is_empty()))
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default();
    date_order_for(&loc)
}

fn date_order_for(loc: &str) -> DateOrder {
    let lang = loc.split(['_', '.', '@']).next().unwrap_or("");
    match lang {
        "en" if loc.contains("US") => DateOrder::MonthDayYear,
        "en" | "ja" | "ko" | "zh" | "sv" | "lt" => DateOrder::YearMonthDay,
        "de" | "fr" | "es" | "it" | "pt" | "nl" | "pl" | "ru" | "uk" | "cs" | "fi" => {
            DateOrder::DayMonthYear
        }
        _ => DateOrder::YearMonthDay,
    }
}

#[cfg(test)]
pub fn fmt_time_with(secs: i64, order: DateOrder) -> String {
    fmt_time_clock(secs, order, false)
}

pub fn fmt_time_clock(secs: i64, order: DateOrder, hour12: bool) -> String {
    if secs <= 0 {
        return "-".into();
    }
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (h, mi) = (rem / 3600, (rem % 3600) / 60);
    let (y, m, d) = crate::localtime::civil_from_days(days);
    let time = if hour12 {
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        let ampm = if h < 12 { "AM" } else { "PM" };
        format!("{h12}:{mi:02} {ampm}")
    } else {
        format!("{h:02}:{mi:02}")
    };
    match order {
        DateOrder::YearMonthDay => format!("{y:04}-{m:02}-{d:02} {time}"),
        DateOrder::DayMonthYear => format!("{d:02}.{m:02}.{y:04} {time}"),
        DateOrder::MonthDayYear => format!("{m:02}/{d:02}/{y:04} {time}"),
    }
}

fn locale_hour12() -> bool {
    let loc = std::env::var("LC_ALL")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("LC_TIME").ok().filter(|s| !s.is_empty()))
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default();
    let lang = loc.split(['_', '.', '@']).next().unwrap_or("");
    lang == "en" && (loc.contains("US") || loc.contains("PH"))
}

pub fn fmt_time(secs: i64) -> String {
    fmt_time_clock(secs, date_order(), locale_hour12())
}

/// `12:34` under an hour, `1:02:03` above.
pub fn fmt_duration(ms: u32) -> String {
    let s = ms / 1000;
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

pub fn type_label(dtype: u8, ext: &str) -> String {
    match dtype {
        millscale_io::DT_DIR => "dir".into(),
        millscale_io::DT_LNK => "link".into(),
        millscale_io::DT_SOCK => "sock".into(),
        millscale_io::DT_FIFO => "fifo".into(),
        millscale_io::DT_CHR => "char".into(),
        millscale_io::DT_BLK => "block".into(),
        _ => {
            let e = ext.to_ascii_lowercase();
            if e.is_empty() {
                "file".into()
            } else if e.len() > 6 {
                e[..6].to_string()
            } else {
                e
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> Canvas {
        let mut c = Canvas::new();
        c.resize(16, 16);
        c.fill(0);
        c
    }

    #[test]
    fn rounded_fill_has_clean_antialiased_corners() {
        let fg = rgb(255, 80, 0);
        let mut c = canvas();
        c.fill_round_rect(0, 0, 16, 16, 4, fg);
        assert_eq!(c.px[0], 0, "corner must be outside the rounded shape");
        assert_eq!(c.px[15 * 16 + 15], 0);
        assert_eq!(c.px[8], fg, "top edge midpoint");
        assert_eq!(c.px[8 * 16], fg, "left edge midpoint");
        assert_eq!(c.px[8 * 16 + 8], fg, "interior");
        let mut partial = 0;
        for y in 0..4 {
            for x in 0..4 {
                let p = c.px[y * 16 + x];
                if p != 0 && p != fg {
                    partial += 1;
                }
            }
        }
        assert!(partial > 0, "corner must have antialiased coverage pixels");
    }

    #[test]
    fn rounded_border_uses_the_same_geometry_and_has_no_gaps() {
        let fg = rgb(255, 80, 0);
        let mut c = canvas();
        c.stroke_round_rect(0, 0, 16, 16, 4, 1, fg);
        assert_eq!(c.px[0], 0, "outer corner must be transparent");
        assert_eq!(c.px[15 * 16 + 15], 0);
        assert_eq!(c.px[8], fg, "top border");
        assert_eq!(c.px[8 * 16], fg, "left border");
        assert_eq!(c.px[15 * 16 + 8], fg, "right border");
        assert_eq!(c.px[8 * 16 + 8], 0, "border must not fill the interior");
        assert_ne!(c.px[4], 0, "top border must reach the corner tangent");
        assert_ne!(c.px[4 * 16], 0, "left border must reach the corner tangent");
    }

    #[test]
    fn clip_restricts_every_primitive() {
        let fg = rgb(255, 80, 0);
        let mut c = canvas();
        c.set_clip(4, 4, 4, 4);
        c.fill_rect(0, 0, 16, 16, fg);
        assert_eq!(c.px[4 * 16 + 4], fg, "inside clip");
        assert_eq!(c.px[7 * 16 + 7], fg, "inside clip corner");
        assert_eq!(c.px[3 * 16 + 3], 0, "outside clip untouched");
        c.reset_clip();
        c.fill(0);
        c.set_clip(4, 4, 4, 4);
        c.blend_rect(0, 0, 16, 16, fg, 255);
        assert_eq!(c.px[4 * 16 + 4], fg);
        assert_eq!(c.px[15 * 16 + 15], 0);
        c.reset_clip();
        c.fill(0);
        c.set_clip(4, 4, 4, 4);
        c.blit_scaled(0, 0, 16, 16, &[0xff00_0000 | fg; 16], 4, 4);
        assert_eq!(c.px[4 * 16 + 4], fg);
        assert_eq!(c.px[0], 0, "scaled blit must honour the clip");
    }

    #[test]
    fn circle_edges_are_antialiased() {
        let fg = rgb(255, 80, 0);
        let mut c = canvas();
        c.fill_circle(8, 8, 5, fg);
        assert_eq!(c.px[8 * 16 + 8], fg);
        assert_eq!(c.px[0], 0);
        let partial = (0..16)
            .flat_map(|y| (0..16).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let p = c.px[y * 16 + x];
                p != 0 && p != fg
            })
            .count();
        assert!(partial > 8, "circle edge should have coverage pixels");
    }
    #[test]
    fn blit_scaled_composites_straight_alpha_over_the_destination() {
        let mut c = canvas();
        c.palette = theme::ThemeId::Graphite.palette();
        c.fill(0x00ff_ffff);
        // Opaque red, fully transparent green, half-transparent blue.
        let src = [0xffff_0000u32, 0x0000_ff00, 0x8000_00ff];
        c.blit_scaled(0, 0, 3, 1, &src, 3, 1);
        assert_eq!(c.px[0], 0x00ff_0000, "opaque source replaces the canvas");
        assert_eq!(c.px[1], 0x00ff_ffff, "fully transparent leaves the canvas");
        assert_eq!(
            c.px[2],
            blend(0x00ff_ffff, 0x0000_00ff, 128),
            "half alpha blends over the canvas"
        );
    }

    #[test]
    fn primitives_map_semantic_tokens_exactly_once() {
        // A palette where mapping once produces another token: a second map
        // would translate it again and change the colour.
        let mut pal = theme::ThemeId::Light.palette();
        pal.window = theme::PANE;
        pal.border = theme::WINDOW;
        let mut c = canvas();
        c.palette = pal;
        c.stroke_rect(0, 0, 8, 8, 1, theme::BORDER);
        assert_eq!(c.px[0], theme::WINDOW, "stroke_rect must map once");
        assert_eq!(c.px[7], theme::WINDOW);
        c.fill(0);
        c.line(0, 0, 7, 7, 1, theme::BORDER);
        assert_eq!(c.px[0], theme::WINDOW, "line must map once");
        assert_eq!(c.px[7 * 16 + 7], theme::WINDOW);
    }
    #[test]
    fn cjk_and_emoji_fall_back_to_installed_fonts() {
        let mut f = Fonts::load().expect("font");
        assert!(f.width_face(16.0, Face::Regular, "中文") > 0.0);
        assert!(f.width_face(16.0, Face::Regular, "🙂") > 0.0);
    }

    #[test]
    fn locale_byte_sizes_use_the_decimal_separator() {
        assert_eq!(fmt_size_with(1536, '.'), "1.50 K");
        assert_eq!(fmt_size_with(1536, ','), "1,50 K");
        assert_eq!(fmt_size_with(512, ','), "512 B");
    }

    #[test]
    fn locale_hour_clock_is_applied() {
        let t = 1_700_000_000;
        let twelve = fmt_time_clock(t, DateOrder::MonthDayYear, true);
        let twenty_four = fmt_time_clock(t, DateOrder::MonthDayYear, false);
        assert!(twelve.ends_with("PM") || twelve.ends_with("AM"), "{twelve}");
        assert_ne!(twelve, twenty_four);
        assert_eq!(format!("{:02}", 13 % 12), "01");
    }

    #[test]
    fn locale_date_orders_are_applied() {
        assert_eq!(date_order_for("de_DE.UTF-8"), DateOrder::DayMonthYear);
        assert_eq!(date_order_for("en_US.UTF-8"), DateOrder::MonthDayYear);
        assert_eq!(date_order_for("ja_JP.UTF-8"), DateOrder::YearMonthDay);
        let t = 1_700_000_000;
        let ymd = fmt_time_with(t, DateOrder::YearMonthDay);
        let dmy = fmt_time_with(t, DateOrder::DayMonthYear);
        let mdy = fmt_time_with(t, DateOrder::MonthDayYear);
        assert!(ymd.starts_with("2023-"));
        assert_eq!(dmy[2..3].to_string(), ".");
        assert_eq!(mdy[2..3].to_string(), "/");
    }

    #[test]
    fn complex_scripts_shape_with_harfrust() {
        assert_eq!(complex_script("नमस्ते"), Some(ComplexScript::Devanagari));
        assert_eq!(complex_script("বাংলা"), Some(ComplexScript::Bengali));
        assert_eq!(complex_script("தமிழ்"), Some(ComplexScript::Tamil));
        assert_eq!(complex_script("สวัสดี"), Some(ComplexScript::Thai));
        assert_eq!(complex_script("plain"), None);
        let mut f = Fonts::load().expect("font");
        if f.devanagari.is_some() {
            assert!(
                !f.shaped_complex("नमस्ते", 16.0, ComplexScript::Devanagari)
                    .is_empty()
            );
        }
        if f.thai.is_some() {
            assert!(
                !f.shaped_complex("สวัสดี", 16.0, ComplexScript::Thai)
                    .is_empty()
            );
        }
    }

    #[test]
    fn arabic_shaping_produces_glyphs() {
        let mut f = Fonts::load().expect("font");
        if f.arabic.is_none() {
            eprintln!("skipped: Noto Sans Arabic is not installed");
            return;
        }
        assert!(f.shaped_width("مرحبا", 16.0) >= 0.0);
        let start = f.rtl_caret_from_left("مرحبا", 16.0, 0);
        let end = f.rtl_caret_from_left("مرحبا", 16.0, "مرحبا".len());
        assert!(
            start > end,
            "caret should move left as the logical cursor advances"
        );
        assert!(f.rtl_caret_from_left("مرحبا", 16.0, "مرح".len()) <= start);
        let glyphs = f.shaped("مرحبا", 16.0);
        assert!(!glyphs.is_empty(), "Arabic shaping returned no glyphs");
        assert!(glyphs.iter().any(|g| g.advance > 0.0));
    }

    #[test]
    fn glyph_cache_distinguishes_fractional_scaled_sizes_and_bounds_capacity() {
        let mut f = Fonts::load().unwrap();
        // 13.125 * 16 and 13.75 * 16 are distinct 1/16-px keys.
        let a = f.glyph(Face::Regular, 13.125, 'M').advance;
        let b = f.glyph(Face::Regular, 13.75, 'M').advance;
        assert!(a > 0.0 && b > 0.0);
        assert!(
            f.cache
                .contains_key(&(210, Face::Regular as u8, 'M' as u32)),
            "13.125 px must be cached at its quantized key"
        );
        assert!(
            f.cache
                .contains_key(&(220, Face::Regular as u8, 'M' as u32)),
            "13.75 px must not alias onto 13.125 px"
        );

        // Tabs occupy four spaces, not a missing glyph.
        let tabbed = f.width(13.0, "a\tb");
        let spaced = f.width(13.0, "a    b");
        assert_eq!(tabbed, spaced);

        for i in 0..(MAX_GLYPH_CACHE as u16 + 10) {
            f.glyph(Face::Regular, 10.0 + i as f32 / 16.0, 'M');
        }
        assert!(
            f.cache.len() <= MAX_GLYPH_CACHE,
            "glyph cache grew to {}",
            f.cache.len()
        );
    }

    #[test]
    fn monospace_face_gives_equal_advance_to_box_drawing_and_ascii() {
        if find_font(&[
            "DejaVuSansMono.ttf",
            "LiberationMono-Regular.ttf",
            "NotoSansMono-Regular.ttf",
            "FreeMono.ttf",
        ])
        .is_none()
        {
            return; // no system monospace font on this host
        }
        let mut f = Fonts::load().unwrap();
        let first = f.glyph(Face::Mono, 13.0, '─').advance;
        assert!(first > 0.0);
        for ch in ['│', '┌', 'A', ' '] {
            let adv = f.glyph(Face::Mono, 13.0, ch).advance;
            assert!(
                (adv - first).abs() < 0.01,
                "{ch:?} advance {adv} differs from {first}"
            );
        }
    }
}
