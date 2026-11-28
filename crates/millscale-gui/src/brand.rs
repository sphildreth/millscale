//! Bundled brand marks.
//!
//! The approved fast-folder artwork is compiled into the binary; no runtime
//! asset path and no network fetch. The in-window mark uses the primary
//! treatment, while the X11 window/taskbar icon uses the orange application
//! icon. Both are box-filtered from the embedded 512 px PNGs.

const PRIMARY_PNG: &[u8] = include_bytes!("../../../assets/icons/png/01-primary/millscale-512.png");
const APP_ICON_PNG: &[u8] =
    include_bytes!("../../../assets/icons/png/06-app-orange/millscale-512.png");

/// Sizes advertised through `_NET_WM_ICON`, smallest first.
const WINDOW_ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 96, 128];

pub struct BrandMark {
    /// RGBA, `w * h * 4` bytes.
    pub px: Vec<u8>,
    pub w: u32,
    pub h: u32,
}

impl BrandMark {
    pub fn load(size: u32) -> Option<Self> {
        let img = decode(PRIMARY_PNG)?;
        let (px, w, h) = resize_rgba(&img, size)?;
        Some(Self { px, w, h })
    }
}

/// Packed non-premultiplied ARGB pixels for the EWMH `_NET_WM_ICON` property.
///
/// Each entry is `width, height, pixels...` with the pixel count implied by
/// the dimensions. Sizes stay below the classic 256 KiB X request limit.
pub fn window_icon() -> Option<Vec<u32>> {
    let img = decode(APP_ICON_PNG)?;
    let mut data = Vec::new();
    for size in WINDOW_ICON_SIZES {
        let (px, w, h) = resize_rgba(&img, size)?;
        data.push(w);
        data.push(h);
        let (pixels, _) = px.as_chunks::<4>();
        data.extend(pixels.iter().map(|p| {
            ((p[3] as u32) << 24) | ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32
        }));
    }
    Some(data)
}

fn decode(png: &[u8]) -> Option<image::RgbaImage> {
    image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()
        .map(|img| img.to_rgba8())
}

fn resize_rgba(img: &image::RgbaImage, size: u32) -> Option<(Vec<u8>, u32, u32)> {
    let (sw, sh) = (img.width(), img.height());
    if sw == 0 || sh == 0 || size == 0 {
        return None;
    }
    // Preserve aspect: the marks are square today, but do not assume it.
    let scale = size as f64 / sw.max(sh) as f64;
    let dw = ((sw as f64 * scale).round() as u32).max(1);
    let dh = ((sh as f64 * scale).round() as u32).max(1);
    let src = img.as_raw();
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for dy in 0..dh {
        for dx in 0..dw {
            let x0 = (dx as u64 * sw as u64 / dw as u64) as u32;
            let x1 = (((dx + 1) as u64 * sw as u64 / dw as u64) as u32).max(x0 + 1);
            let y0 = (dy as u64 * sh as u64 / dh as u64) as u32;
            let y1 = (((dy + 1) as u64 * sh as u64 / dh as u64) as u32).max(y0 + 1);
            let (mut r, mut g, mut b, mut a, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32);
            for sy in y0..y1.min(sh) {
                for sx in x0..x1.min(sw) {
                    let i = ((sy * sw + sx) * 4) as usize;
                    let al = src[i + 3] as u32;
                    // Weight colour by alpha so transparent pixels do not
                    // darken the edges of the mark.
                    r += src[i] as u32 * al;
                    g += src[i + 1] as u32 * al;
                    b += src[i + 2] as u32 * al;
                    a += al;
                    n += 1;
                }
            }
            let o = ((dy * dw + dx) * 4) as usize;
            if a == 0 {
                continue;
            }
            out[o] = (r / a) as u8;
            out[o + 1] = (g / a) as u8;
            out[o + 2] = (b / a) as u8;
            out[o + 3] = (a / n) as u8;
        }
    }
    Some((out, dw, dh))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_icon_contains_declared_sizes() {
        let icon = window_icon().expect("window icon decodes");
        let mut i = 0usize;
        let mut sizes = Vec::new();
        while i < icon.len() {
            let w = icon[i] as usize;
            let h = icon[i + 1] as usize;
            assert!(w > 0 && h > 0);
            assert_eq!(w, h, "brand icons are square");
            sizes.push(w);
            i += 2 + w * h;
        }
        assert_eq!(
            i,
            icon.len(),
            "pixel payloads must exactly fill the property"
        );
        assert_eq!(sizes, WINDOW_ICON_SIZES.map(|s| s as usize));
        assert!(
            icon.len() * 4 < 240 * 1024,
            "one X request must stay below the classic 256 KiB limit"
        );
    }

    #[test]
    fn window_icon_has_opaque_pixels() {
        let icon = window_icon().expect("window icon decodes");
        let pixels = &icon[2..2 + 16 * 16];
        assert!(pixels.iter().any(|p| (p >> 24) > 0));
    }
}
