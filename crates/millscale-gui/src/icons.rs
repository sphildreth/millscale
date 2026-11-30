//! Crisp vector icons drawn with the renderer's primitives.
//!
//! Every glyph is authored on a 16×16 grid and scaled to the requested pixel
//! size. Strokes are 1.5 px at 16 px so the set stays legible on a dark surface
//! without depending on a font or an SVG runtime.

use crate::gfx::{Canvas, Px};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Back,
    Forward,
    Up,
    Home,
    Refresh,
    Search,
    Filter,
    List,
    Grid,
    Columns,
    SplitH,
    SplitV,
    Palette,
    Settings,
    Menu,
    ChevronRight,
    ChevronDown,
    Close,
    Plus,
    Folder,
    FolderOpen,
    File,
    Image,
    Video,
    Music,
    Archive,
    Text,
    Link,
    External,
    Drive,
    Star,
    Bookmark,
    Info,
    Eye,
    Trash,
    Edit,
    Copy,
    Move,
    Help,
    Check,
    Sort,
    Terminal,
}

struct G {
    x: i32,
    y: i32,
    s: f32,
    t: i32,
    c: Px,
}

impl G {
    #[inline]
    fn px(&self, v: f32) -> i32 {
        self.x + (v * self.s / 16.0).round() as i32
    }
    #[inline]
    fn py(&self, v: f32) -> i32 {
        self.y + (v * self.s / 16.0).round() as i32
    }
    fn line(&self, cv: &mut Canvas, a: f32, b: f32, c: f32, d: f32) {
        cv.line(
            self.px(a),
            self.py(b),
            self.px(c),
            self.py(d),
            self.t,
            self.c,
        );
    }
    fn rect(&self, cv: &mut Canvas, a: f32, b: f32, w: f32, h: f32) {
        cv.stroke_round_rect(
            self.px(a),
            self.py(b),
            self.px(a + w) - self.px(a),
            self.py(b + h) - self.py(b),
            (self.s / 8.0) as i32,
            self.t,
            self.c,
        );
    }
    fn fill(&self, cv: &mut Canvas, a: f32, b: f32, w: f32, h: f32) {
        cv.fill_rect(
            self.px(a),
            self.py(b),
            self.px(a + w) - self.px(a),
            self.py(b + h) - self.py(b),
            self.c,
        );
    }
    fn ring(&self, cv: &mut Canvas, a: f32, b: f32, r: f32) {
        cv.ring(
            self.px(a),
            self.py(b),
            (r * self.s / 16.0) as i32,
            self.t,
            self.c,
        );
    }
    fn dot(&self, cv: &mut Canvas, a: f32, b: f32, r: f32) {
        cv.fill_circle(
            self.px(a),
            self.py(b),
            (r * self.s / 16.0).max(1.0) as i32,
            self.c,
        );
    }
    fn arc(&self, cv: &mut Canvas, a: f32, b: f32, r: f32, from: f32, to: f32) {
        let steps = 14;
        let mut prev = (self.px(a + r * from.cos()), self.py(b + r * from.sin()));
        for i in 1..=steps {
            let ang = from + (to - from) * i as f32 / steps as f32;
            let p = (self.px(a + r * ang.cos()), self.py(b + r * ang.sin()));
            cv.line(prev.0, prev.1, p.0, p.1, self.t, self.c);
            prev = p;
        }
    }
    fn tri(&self, cv: &mut Canvas, a: f32, b: f32, w: f32, h: f32, dir: u8) {
        cv.fill_tri(
            self.px(a),
            self.py(b),
            self.px(a + w) - self.px(a),
            self.py(b + h) - self.py(b),
            dir,
            self.c,
        );
    }
}

pub fn draw(cv: &mut Canvas, icon: Icon, x: i32, y: i32, size: i32, c: Px) {
    let g = G {
        x,
        y,
        s: size as f32,
        t: (size / 11).max(1),
        c,
    };
    use Icon::*;
    match icon {
        Back => {
            g.line(cv, 9.5, 3.0, 4.0, 8.0);
            g.line(cv, 4.0, 8.0, 9.5, 13.0);
            g.line(cv, 4.5, 8.0, 13.0, 8.0);
        }
        Forward => {
            g.line(cv, 6.5, 3.0, 12.0, 8.0);
            g.line(cv, 12.0, 8.0, 6.5, 13.0);
            g.line(cv, 3.0, 8.0, 11.5, 8.0);
        }
        Up => {
            g.line(cv, 8.0, 13.0, 8.0, 3.0);
            g.line(cv, 3.5, 7.0, 8.0, 2.5);
            g.line(cv, 12.5, 7.0, 8.0, 2.5);
        }
        Home => {
            g.line(cv, 2.5, 7.5, 8.0, 2.5);
            g.line(cv, 8.0, 2.5, 13.5, 7.5);
            g.line(cv, 4.0, 7.0, 4.0, 13.0);
            g.line(cv, 12.0, 7.0, 12.0, 13.0);
            g.line(cv, 4.0, 13.0, 12.0, 13.0);
            g.line(cv, 7.0, 13.0, 7.0, 9.5);
            g.line(cv, 7.0, 9.5, 9.0, 9.5);
            g.line(cv, 9.0, 9.5, 9.0, 13.0);
        }
        Refresh => {
            g.arc(cv, 8.0, 8.0, 4.8, -2.6, 1.8);
            g.tri(cv, 9.4, 1.6, 4.2, 3.4, 0);
        }
        Search => {
            g.ring(cv, 6.8, 6.8, 4.2);
            g.line(cv, 9.9, 9.9, 14.0, 14.0);
        }
        Filter => {
            g.line(cv, 2.0, 3.0, 14.0, 3.0);
            g.line(cv, 3.0, 3.0, 7.2, 8.0);
            g.line(cv, 13.0, 3.0, 8.8, 8.0);
            g.line(cv, 7.2, 8.0, 7.2, 13.5);
            g.line(cv, 8.8, 8.0, 8.8, 13.5);
            g.line(cv, 7.2, 13.5, 8.8, 13.5);
        }
        List => {
            for i in 0..3 {
                let yv = 3.5 + i as f32 * 4.5;
                g.dot(cv, 2.5, yv, 0.8);
                g.line(cv, 5.5, yv, 13.5, yv);
            }
        }
        Grid => {
            for (a, b) in [(2.0, 2.0), (9.0, 2.0), (2.0, 9.0), (9.0, 9.0)] {
                g.rect(cv, a, b, 5.0, 5.0);
            }
        }
        Columns => {
            g.rect(cv, 2.0, 3.0, 12.0, 10.0);
            g.line(cv, 8.0, 3.0, 8.0, 13.0);
        }
        SplitH => {
            g.rect(cv, 2.0, 3.0, 12.0, 10.0);
            g.line(cv, 8.0, 3.0, 8.0, 13.0);
            g.fill(cv, 7.5, 3.0, 1.0, 10.0);
        }
        SplitV => {
            g.rect(cv, 2.0, 3.0, 12.0, 10.0);
            g.line(cv, 2.0, 8.0, 14.0, 8.0);
        }
        Palette => {
            g.line(cv, 3.0, 3.5, 7.5, 8.0);
            g.line(cv, 7.5, 8.0, 3.0, 12.5);
            g.line(cv, 9.5, 13.0, 13.5, 13.0);
        }
        Settings => {
            g.ring(cv, 8.0, 8.0, 2.2);
            for i in 0..6 {
                let a = i as f32 * std::f32::consts::PI / 3.0;
                g.line(
                    cv,
                    8.0 + 3.4 * a.cos(),
                    8.0 + 3.4 * a.sin(),
                    8.0 + 5.4 * a.cos(),
                    8.0 + 5.4 * a.sin(),
                );
            }
        }
        Menu => {
            g.line(cv, 2.5, 4.0, 13.5, 4.0);
            g.line(cv, 2.5, 8.0, 13.5, 8.0);
            g.line(cv, 2.5, 12.0, 13.5, 12.0);
        }
        ChevronRight => {
            g.line(cv, 6.0, 3.5, 10.5, 8.0);
            g.line(cv, 10.5, 8.0, 6.0, 12.5);
        }
        ChevronDown => {
            g.line(cv, 3.5, 6.0, 8.0, 10.5);
            g.line(cv, 8.0, 10.5, 12.5, 6.0);
        }
        Close => {
            g.line(cv, 4.0, 4.0, 12.0, 12.0);
            g.line(cv, 12.0, 4.0, 4.0, 12.0);
        }
        Plus => {
            g.line(cv, 8.0, 3.0, 8.0, 13.0);
            g.line(cv, 3.0, 8.0, 13.0, 8.0);
        }
        Folder | FolderOpen => {
            g.line(cv, 2.0, 4.0, 6.2, 4.0);
            g.line(cv, 6.2, 4.0, 7.6, 6.0);
            g.line(cv, 7.6, 6.0, 14.0, 6.0);
            g.line(cv, 14.0, 6.0, 14.0, 13.0);
            g.line(cv, 14.0, 13.0, 2.0, 13.0);
            g.line(cv, 2.0, 13.0, 2.0, 4.0);
        }
        File => {
            g.line(cv, 4.0, 2.0, 9.5, 2.0);
            g.line(cv, 9.5, 2.0, 12.5, 5.0);
            g.line(cv, 12.5, 5.0, 12.5, 14.0);
            g.line(cv, 12.5, 14.0, 4.0, 14.0);
            g.line(cv, 4.0, 14.0, 4.0, 2.0);
            g.line(cv, 9.5, 2.0, 9.5, 5.0);
            g.line(cv, 9.5, 5.0, 12.5, 5.0);
        }
        Image => {
            g.rect(cv, 2.0, 3.0, 12.0, 10.0);
            g.dot(cv, 5.6, 6.4, 1.1);
            g.line(cv, 3.0, 12.0, 6.5, 8.5);
            g.line(cv, 6.5, 8.5, 9.0, 11.0);
            g.line(cv, 8.3, 10.2, 10.5, 8.0);
            g.line(cv, 10.5, 8.0, 13.0, 11.5);
        }
        Video => {
            g.rect(cv, 2.0, 3.0, 12.0, 10.0);
            g.tri(cv, 6.5, 5.4, 4.2, 5.2, 2);
        }
        Music => {
            g.line(cv, 6.0, 12.0, 6.0, 4.0);
            g.line(cv, 6.0, 4.0, 12.5, 2.8);
            g.line(cv, 12.5, 2.8, 12.5, 10.6);
            g.ring(cv, 4.4, 12.0, 1.7);
            g.ring(cv, 10.9, 10.6, 1.7);
        }
        Archive => {
            g.rect(cv, 2.0, 3.0, 12.0, 10.0);
            g.line(cv, 2.0, 6.0, 14.0, 6.0);
            g.fill(cv, 7.0, 3.0, 2.0, 3.0);
        }
        Text => {
            g.line(cv, 4.0, 2.0, 9.5, 2.0);
            g.line(cv, 9.5, 2.0, 12.5, 5.0);
            g.line(cv, 12.5, 5.0, 12.5, 14.0);
            g.line(cv, 12.5, 14.0, 4.0, 14.0);
            g.line(cv, 4.0, 14.0, 4.0, 2.0);
            g.line(cv, 6.0, 8.0, 10.5, 8.0);
            g.line(cv, 6.0, 10.5, 10.5, 10.5);
            g.line(cv, 6.0, 5.2, 8.0, 5.2);
        }
        Link => {
            g.line(cv, 6.3, 9.7, 9.7, 6.3);
            g.arc(cv, 4.6, 11.4, 2.6, -0.8, 2.4);
            g.arc(cv, 11.4, 4.6, 2.6, 2.4, 5.6);
        }
        External => {
            // Open-in-browser affordance: box with a top-right arrow.
            g.line(cv, 12.5, 8.5, 12.5, 13.0);
            g.line(cv, 12.5, 13.0, 3.0, 13.0);
            g.line(cv, 3.0, 13.0, 3.0, 3.0);
            g.line(cv, 3.0, 3.0, 7.5, 3.0);
            g.line(cv, 8.5, 7.5, 13.0, 3.0);
            g.line(cv, 9.5, 3.0, 13.0, 3.0);
            g.line(cv, 13.0, 3.0, 13.0, 6.5);
        }
        Drive => {
            g.rect(cv, 2.0, 4.0, 12.0, 8.0);
            g.line(cv, 2.5, 9.5, 13.5, 9.5);
            g.dot(cv, 11.6, 7.0, 0.7);
        }
        Star => {
            let pts = [
                (8.0, 2.2),
                (9.8, 6.0),
                (13.9, 6.4),
                (10.8, 9.2),
                (11.8, 13.3),
                (8.0, 11.1),
                (4.2, 13.3),
                (5.2, 9.2),
                (2.1, 6.4),
                (6.2, 6.0),
            ];
            for i in 0..pts.len() {
                let a = pts[i];
                let b = pts[(i + 1) % pts.len()];
                g.line(cv, a.0, a.1, b.0, b.1);
            }
        }
        Bookmark => {
            g.line(cv, 4.0, 2.5, 12.0, 2.5);
            g.line(cv, 12.0, 2.5, 12.0, 13.5);
            g.line(cv, 12.0, 13.5, 8.0, 10.5);
            g.line(cv, 8.0, 10.5, 4.0, 13.5);
            g.line(cv, 4.0, 13.5, 4.0, 2.5);
        }
        Info => {
            g.ring(cv, 8.0, 8.0, 5.8);
            g.dot(cv, 8.0, 5.1, 0.8);
            g.line(cv, 8.0, 7.4, 8.0, 11.4);
        }
        Eye => {
            g.arc(cv, 8.0, 9.2, 6.2, 3.6, 5.8);
            g.arc(cv, 8.0, 9.2, 6.2, 0.5, 2.6);
            g.ring(cv, 8.0, 8.8, 2.2);
        }
        Trash => {
            g.line(cv, 2.5, 4.5, 13.5, 4.5);
            g.line(cv, 6.0, 4.5, 6.0, 2.5);
            g.line(cv, 6.0, 2.5, 10.0, 2.5);
            g.line(cv, 10.0, 2.5, 10.0, 4.5);
            g.line(cv, 3.8, 4.5, 4.8, 13.5);
            g.line(cv, 4.8, 13.5, 11.2, 13.5);
            g.line(cv, 11.2, 13.5, 12.2, 4.5);
            g.line(cv, 6.5, 7.0, 6.9, 11.5);
            g.line(cv, 9.5, 7.0, 9.1, 11.5);
        }
        Edit => {
            g.line(cv, 3.0, 13.0, 4.0, 10.0);
            g.line(cv, 4.0, 10.0, 11.5, 2.5);
            g.line(cv, 11.5, 2.5, 13.5, 4.5);
            g.line(cv, 13.5, 4.5, 6.0, 12.0);
            g.line(cv, 6.0, 12.0, 3.0, 13.0);
        }
        Copy => {
            g.rect(cv, 5.0, 2.0, 9.0, 9.0);
            g.line(cv, 2.0, 5.0, 2.0, 14.0);
            g.line(cv, 2.0, 14.0, 11.0, 14.0);
            g.line(cv, 2.0, 5.0, 5.0, 5.0);
        }
        Move => {
            g.line(cv, 2.0, 8.0, 13.0, 8.0);
            g.line(cv, 9.0, 4.0, 13.0, 8.0);
            g.line(cv, 13.0, 8.0, 9.0, 12.0);
        }
        Help => {
            g.ring(cv, 8.0, 8.0, 5.8);
            g.arc(cv, 8.0, 6.2, 2.2, 3.3, 5.0);
            g.line(cv, 8.0, 6.2, 8.0, 8.4);
            g.dot(cv, 8.0, 11.0, 0.8);
        }
        Check => {
            g.line(cv, 3.0, 8.5, 6.5, 12.0);
            g.line(cv, 6.5, 12.0, 13.0, 4.5);
        }
        Sort => {
            g.line(cv, 5.0, 3.0, 5.0, 13.0);
            g.line(cv, 2.5, 5.5, 5.0, 3.0);
            g.line(cv, 7.5, 5.5, 5.0, 3.0);
            g.line(cv, 11.0, 13.0, 11.0, 3.0);
            g.line(cv, 8.5, 10.5, 11.0, 13.0);
            g.line(cv, 13.5, 10.5, 11.0, 13.0);
        }
        Terminal => {
            g.rect(cv, 2.0, 3.0, 12.0, 10.0);
            g.line(cv, 4.5, 6.0, 6.5, 8.0);
            g.line(cv, 6.5, 8.0, 4.5, 10.0);
            g.line(cv, 8.0, 10.5, 11.0, 10.5);
        }
    }
}

/// File-kind icon and colour for a directory entry.
pub fn kind_icon(is_dir: bool, is_link: bool, ext: &str) -> (Icon, Px) {
    use crate::theme as th;
    if is_link {
        return (Icon::Link, th::C_LINK);
    }
    if is_dir {
        return (Icon::Folder, th::C_DIR);
    }
    let e = ext.to_ascii_lowercase();
    match e.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "avif" => {
            (Icon::Image, th::C_IMAGE)
        }
        "mp4" | "m4v" | "wmv" | "avi" | "mkv" | "mov" | "webm" | "mpg" | "mpeg" => {
            (Icon::Video, th::C_VIDEO)
        }
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" | "aac" => (Icon::Music, th::C_AUDIO),
        "zip" | "tar" | "gz" | "xz" | "bz2" | "zst" | "7z" | "rar" => {
            (Icon::Archive, th::C_ARCHIVE)
        }
        "txt" | "md" | "rs" | "toml" | "json" | "c" | "h" | "py" | "sh" | "yml" | "yaml"
        | "lock" | "cfg" | "conf" | "log" => (Icon::Text, th::C_DOC),
        _ => (Icon::File, th::C_DOC),
    }
}
