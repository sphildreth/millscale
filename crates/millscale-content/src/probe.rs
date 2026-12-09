//! Header inspection: format, dimensions, EXIF orientation, embedded thumbnail.
//!
//! This never decodes pixels. It reads a bounded head of the file (128 KiB) and
//! parses just enough to answer: what is this, how big is it, which way up is it,
//! and is there a pre-rendered thumbnail already sitting inside it?
//!
//! The EXIF parser is deliberately small and paranoid: it needs two tags
//! (orientation, and the IFD1 JPEG thumbnail offset/length) and it returns `None`
//! rather than guessing whenever the structure does not add up. A wrong
//! orientation is better than a wrong offset.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const HEAD_BYTES: usize = 128 * 1024;
/// An embedded thumbnail larger than this is not a thumbnail.
pub const MAX_EXIF_THUMB: u32 = 1 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Jpeg,
    Png,
    WebP,
    Gif,
    Bmp,
    Tiff,
    Svg,
    Audio,
    Jxl,
    Avif,
    Heic,
    Pdf,
    Unknown,
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Format::Jpeg => "jpeg",
            Format::Png => "png",
            Format::WebP => "webp",
            Format::Gif => "gif",
            Format::Bmp => "bmp",
            Format::Tiff => "tiff",
            Format::Svg => "svg",
            Format::Audio => "audio",
            Format::Jxl => "jxl",
            Format::Avif => "avif",
            Format::Heic => "heic",
            Format::Pdf => "pdf",
            Format::Unknown => "?",
        }
    }
    pub fn is_supported(self) -> bool {
        !matches!(self, Format::Unknown)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ThumbRef {
    /// Absolute offset of the embedded JPEG in the source file.
    pub offset: u64,
    pub len: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Probe {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub orientation: u8,
    pub exif_thumb: Option<ThumbRef>,
}

impl Probe {
    pub fn unknown() -> Self {
        Self {
            format: Format::Unknown,
            width: 0,
            height: 0,
            orientation: 1,
            exif_thumb: None,
        }
    }
    /// Orientation swaps the axes for rotated images.
    pub fn oriented_dims(&self) -> (u32, u32) {
        if (5..=8).contains(&self.orientation) {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }
}

pub fn probe_path(path: &Path) -> std::io::Result<Probe> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
        && let Some((width, height)) = crate::svg::probe(path)
    {
        return Ok(Probe {
            format: Format::Svg,
            width,
            height,
            orientation: 1,
            exif_thumb: None,
        });
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        && let Some((width, height)) = crate::pdf::probe(path)
    {
        return Ok(Probe {
            format: Format::Pdf,
            width,
            height,
            orientation: 1,
            exif_thumb: None,
        });
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("heic") || e.eq_ignore_ascii_case("heif"))
        && let Some((width, height)) = crate::heic::probe(path)
    {
        return Ok(Probe {
            format: Format::Heic,
            width,
            height,
            orientation: 1,
            exif_thumb: None,
        });
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("avif"))
        && let Some((width, height)) = crate::avif::probe(path)
    {
        return Ok(Probe {
            format: Format::Avif,
            width,
            height,
            orientation: 1,
            exif_thumb: None,
        });
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("jxl"))
        && let Some((width, height)) = crate::jxl::probe(path)
    {
        return Ok(Probe {
            format: Format::Jxl,
            width,
            height,
            orientation: 1,
            exif_thumb: None,
        });
    }
    if crate::audio::is_audio_extension(path)
        && let Ok(info) = crate::audio::probe(path)
    {
        return Ok(Probe {
            format: Format::Audio,
            width: info.cover_width,
            height: info.cover_height,
            orientation: 1,
            exif_thumb: None,
        });
    }
    let mut f = File::open(path)?;
    let mut head = vec![0u8; HEAD_BYTES];
    let n = read_up_to(&mut f, &mut head)?;
    head.truncate(n);
    Ok(probe_bytes(&head))
}

fn read_up_to(f: &mut File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        match f.read(&mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(got)
}

pub fn probe_bytes(b: &[u8]) -> Probe {
    if b.len() < 16 {
        return Probe::unknown();
    }
    let mut p = Probe {
        format: Format::Unknown,
        width: 0,
        height: 0,
        orientation: 1,
        exif_thumb: None,
    };

    if b[0] == 0xFF && b[1] == 0xD8 {
        p.format = Format::Jpeg;
        if let Some((w, h)) = jpeg_dims(b) {
            p.width = w;
            p.height = h;
        }
        if let Some(ex) = exif_in_jpeg(b) {
            p.orientation = ex.orientation;
            p.exif_thumb = ex.thumb;
        }
    } else if b.starts_with(b"\x89PNG\r\n\x1a\n") && b.len() >= 24 {
        p.format = Format::Png;
        p.width = be32(&b[16..20]);
        p.height = be32(&b[20..24]);
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        p.format = Format::Gif;
        p.width = le16(&b[6..8]) as u32;
        p.height = le16(&b[8..10]) as u32;
    } else if b.starts_with(b"BM") && b.len() >= 26 {
        p.format = Format::Bmp;
        p.width = le32(&b[18..22]) as i32 as u32;
        let h = le32(&b[22..26]) as i32;
        p.height = h.unsigned_abs();
    } else if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        p.format = Format::Tiff;
        if let Some(t) = tiff_dims(b) {
            p.width = t.0;
            p.height = t.1;
        }
        if let Some(ex) = exif_in_tiff(b, 0) {
            p.orientation = ex.orientation;
        }
    } else if b.starts_with(b"RIFF") && b.len() >= 30 && &b[8..12] == b"WEBP" {
        p.format = Format::WebP;
        if let Some((w, h)) = webp_dims(b) {
            p.width = w;
            p.height = h;
        }
    }

    p
}

// ---------------------------------------------------------------- jpeg

fn jpeg_dims(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize;
    while i + 9 < b.len() {
        if b[i] != 0xFF {
            i += 1;
            continue;
        }
        let m = b[i + 1];
        if m == 0xD8 || m == 0x01 || (0xD0..=0xD7).contains(&m) {
            i += 2;
            continue;
        }
        if m == 0xD9 || m == 0xDA {
            return None;
        }
        let len = be16(b.get(i + 2..i + 4)?) as usize;
        if len < 2 {
            return None;
        }
        // SOF0..SOF15, excluding DHT (C4), JPG (C8) and DAC (CC).
        if (0xC0..=0xCF).contains(&m) && m != 0xC4 && m != 0xC8 && m != 0xCC {
            let h = be16(b.get(i + 5..i + 7)?) as u32;
            let w = be16(b.get(i + 7..i + 9)?) as u32;
            return Some((w, h));
        }
        i += 2 + len;
    }
    None
}

struct ExifData {
    orientation: u8,
    thumb: Option<ThumbRef>,
}

/// Walk APP1 segments looking for "Exif\0\0", then parse the TIFF block in place.
fn exif_in_jpeg(b: &[u8]) -> Option<ExifData> {
    let mut i = 2usize;
    while i + 4 <= b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let m = b[i + 1];
        if m == 0xD8 || m == 0x01 || (0xD0..=0xD7).contains(&m) {
            i += 2;
            continue;
        }
        if m == 0xDA || m == 0xD9 {
            return None; // start of scan: no more metadata
        }
        let len = be16(b.get(i + 2..i + 4)?) as usize;
        if len < 2 || i + 2 + len > b.len() {
            return None;
        }
        if m == 0xE1 {
            let seg = &b[i + 4..i + 2 + len];
            if seg.len() > 6 && seg.starts_with(b"Exif\0\0") {
                // `seg` starts with the "Exif\0\0" prefix; the TIFF header follows it.
                let tiff_abs = (i + 4 + 6) as u64;
                return exif_in_tiff(&seg[6..], tiff_abs);
            }
        }
        i += 2 + len;
    }
    None
}

fn be16(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}
fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}
fn le16(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}
fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

/// Parse a TIFF/EXIF block. `abs_tiff` is the absolute file offset of `t`, used to
/// turn IFD1's relative JPEG offset into a seekable position.
fn exif_in_tiff(t: &[u8], abs_tiff: u64) -> Option<ExifData> {
    if t.len() < 8 {
        return None;
    }
    let big = match &t[0..2] {
        b"II" => false,
        b"MM" => true,
        _ => return None,
    };
    let r16 = |s: &[u8]| -> Option<u16> {
        let a = [*s.first()?, *s.get(1)?];
        Some(if big {
            u16::from_be_bytes(a)
        } else {
            u16::from_le_bytes(a)
        })
    };
    let r32 = |s: &[u8]| -> Option<u32> {
        let a = [*s.first()?, *s.get(1)?, *s.get(2)?, *s.get(3)?];
        Some(if big {
            u32::from_be_bytes(a)
        } else {
            u32::from_le_bytes(a)
        })
    };

    if r16(&t[2..4])? != 42 {
        return None;
    }
    let ifd0 = r32(&t[4..8])? as usize;
    let mut orientation = 1u8;
    let mut thumb = None;

    // IFD0: orientation.
    if let Some(next) = walk_ifd(t, ifd0, big, |tag, ty, count, val_off, val_bytes| {
        if tag == 0x0112 && ty == 3 && count >= 1 {
            let v = r16(val_bytes)?;
            if (1..=8).contains(&v) {
                orientation = v as u8;
            }
        }
        let _ = val_off;
        Some(())
    }) {
        // IFD1: the thumbnail.
        if next != 0 {
            let mut joff: Option<u32> = None;
            let mut jlen: Option<u32> = None;
            let mut comp: Option<u16> = None;
            walk_ifd(t, next as usize, big, |tag, _ty, _count, _vo, vb| {
                match tag {
                    0x0201 => joff = r32(vb),
                    0x0202 => jlen = r32(vb),
                    0x0103 => comp = r16(vb),
                    _ => {}
                }
                Some(())
            });
            if let (Some(o), Some(l)) = (joff, jlen)
                && (comp.is_none() || comp == Some(6))
                && l > 0
                && l <= MAX_EXIF_THUMB
                && o > 8
            {
                thumb = Some(ThumbRef {
                    offset: abs_tiff + o as u64,
                    len: l,
                });
            }
        }
    }

    Some(ExifData { orientation, thumb })
}

/// Iterate an IFD. Returns the offset of the next IFD (0 when none).
/// The callback receives the raw 4-byte value field, which is inline for values
/// that fit in 4 bytes and an offset otherwise.
fn walk_ifd<F>(t: &[u8], off: usize, big: bool, mut cb: F) -> Option<u32>
where
    F: FnMut(u16, u16, u32, u32, &[u8]) -> Option<()>,
{
    if off + 2 > t.len() {
        return None;
    }
    let count = if big {
        u16::from_be_bytes([t[off], t[off + 1]])
    } else {
        u16::from_le_bytes([t[off], t[off + 1]])
    } as usize;
    if count > 512 {
        return None;
    }
    let base = off + 2;
    if base + count * 12 + 4 > t.len() {
        return None;
    }
    for i in 0..count {
        let e = base + i * 12;
        let tag = if big {
            u16::from_be_bytes([t[e], t[e + 1]])
        } else {
            u16::from_le_bytes([t[e], t[e + 1]])
        };
        let ty = if big {
            u16::from_be_bytes([t[e + 2], t[e + 3]])
        } else {
            u16::from_le_bytes([t[e + 2], t[e + 3]])
        };
        let cnt = if big {
            u32::from_be_bytes([t[e + 4], t[e + 5], t[e + 6], t[e + 7]])
        } else {
            u32::from_le_bytes([t[e + 4], t[e + 5], t[e + 6], t[e + 7]])
        };
        let voff = if big {
            u32::from_be_bytes([t[e + 8], t[e + 9], t[e + 10], t[e + 11]])
        } else {
            u32::from_le_bytes([t[e + 8], t[e + 9], t[e + 10], t[e + 11]])
        };
        let size = type_size(ty).unwrap_or(0);
        let total = size * cnt as usize;
        // The 4-byte value field, resolved to real data when it points elsewhere.
        let bytes: &[u8] = if total <= 4 {
            &t[e + 8..e + 12]
        } else {
            let o = voff as usize;
            if o + total > t.len() {
                &[]
            } else {
                &t[o..o + total]
            }
        };
        cb(tag, ty, cnt, voff, bytes)?;
    }
    let n = base + count * 12;
    Some(if big {
        u32::from_be_bytes([t[n], t[n + 1], t[n + 2], t[n + 3]])
    } else {
        u32::from_le_bytes([t[n], t[n + 1], t[n + 2], t[n + 3]])
    })
}

fn type_size(ty: u16) -> Option<usize> {
    Some(match ty {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 => 4,
        5 | 10 | 12 => 8,
        _ => return None,
    })
}

fn tiff_dims(t: &[u8]) -> Option<(u32, u32)> {
    let big = match &t[0..2] {
        b"II" => false,
        b"MM" => true,
        _ => return None,
    };
    let r32 = |s: &[u8]| -> u32 {
        let a = [s[0], s[1], s[2], s[3]];
        if big {
            u32::from_be_bytes(a)
        } else {
            u32::from_le_bytes(a)
        }
    };
    let r16 = |s: &[u8]| -> u16 {
        let a = [s[0], s[1]];
        if big {
            u16::from_be_bytes(a)
        } else {
            u16::from_le_bytes(a)
        }
    };
    if r16(&t[2..4]) != 42 {
        return None;
    }
    let ifd0 = r32(&t[4..8]) as usize;
    let mut w = 0u32;
    let mut h = 0u32;
    walk_ifd(t, ifd0, big, |tag, _ty, _c, _vo, vb| {
        match tag {
            0x0100 => w = r32(vb),
            0x0101 => h = r32(vb),
            _ => {}
        }
        Some(())
    });
    if w > 0 && h > 0 { Some((w, h)) } else { None }
}

// ---------------------------------------------------------------- webp

fn webp_dims(b: &[u8]) -> Option<(u32, u32)> {
    match &b[12..16] {
        b"VP8X" => {
            let w = 1 + (b[24] as u32 | (b[25] as u32) << 8 | (b[26] as u32) << 16);
            let h = 1 + (b[27] as u32 | (b[28] as u32) << 8 | (b[29] as u32) << 16);
            Some((w, h))
        }
        b"VP8 " => {
            if b.len() < 30 {
                return None;
            }
            let w = le16(&b[26..28]) & 0x3FFF;
            let h = le16(&b[28..30]) & 0x3FFF;
            Some((w as u32, h as u32))
        }
        b"VP8L" => {
            if b.len() < 25 || b[20] != 0x2F {
                return None;
            }
            let bits = le32(&b[21..25]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            Some((w, h))
        }
        _ => None,
    }
}

/// Read exactly the embedded thumbnail bytes, bounded by `MAX_EXIF_THUMB`.
pub fn read_exif_thumb(f: &mut File, t: &ThumbRef) -> std::io::Result<Vec<u8>> {
    let mut v = vec![0u8; t.len as usize];
    f.seek(SeekFrom::Start(t.offset))?;
    let mut got = 0;
    while got < v.len() {
        match f.read(&mut v[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    v.truncate(got);
    Ok(v)
}
