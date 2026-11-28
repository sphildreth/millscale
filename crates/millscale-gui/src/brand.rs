//! Bundled brand mark.
//!
//! The approved fast-folder artwork is compiled into the binary from
//! `assets/icons/png/01-primary/millscale-512.png`; no runtime asset path, no
//! network fetch. It is box-filtered to the requested size once at startup.

const PNG: &[u8] = include_bytes!("../../../assets/icons/png/01-primary/millscale-512.png");

pub struct BrandMark {
    /// RGBA, `w * h * 4` bytes.
    pub px: Vec<u8>,
    pub w: u32,
    pub h: u32,
}

impl BrandMark {
    pub fn load(size: u32) -> Option<Self> {
        let img = image::load_from_memory_with_format(PNG, image::ImageFormat::Png)
            .ok()?
            .to_rgba8();
        let (sw, sh) = (img.width(), img.height());
        if sw == 0 || sh == 0 || size == 0 {
            return None;
        }
        // Preserve aspect: the mark is square today, but do not assume it.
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
        Some(Self {
            px: out,
            w: dw,
            h: dh,
        })
    }
}
