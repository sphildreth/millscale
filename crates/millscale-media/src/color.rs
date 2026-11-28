//! YUV → RGB with an explicit, documented matrix and range policy.
//!
//! Policy when metadata is absent: **BT.601 limited range**, matching the
//! de-facto convention followed by reference implementations for the formats in
//! scope. This was established by measurement, not assumption: converting the same
//! WMV2 frame with BT.709 gives 24.5 dB PSNR against the reference, BT.601 gives
//! 48.9 dB.

use crate::resize;
use crate::{DecodedYuv, MediaError, Result};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Matrix {
    Bt601,
    Bt709,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Range {
    Limited,
    Full,
}

/// Choose a matrix. Explicit container/codec metadata wins; otherwise BT.601.
pub fn matrix_for(declared: Option<Matrix>, _height: u32) -> Matrix {
    declared.unwrap_or(Matrix::Bt601)
}

#[inline]
fn clamp(x: f32) -> u8 {
    if x <= 0.0 {
        0
    } else if x >= 255.0 {
        255
    } else {
        x as u8
    }
}

#[inline]
pub fn pixel(y: u8, cb: u8, cr: u8, m: Matrix, r: Range) -> [u8; 3] {
    let y = y as f32;
    let u = cb as f32 - 128.0;
    let v = cr as f32 - 128.0;
    let (kr, kb, kg) = match m {
        Matrix::Bt601 => (0.299f32, 0.114f32, 0.587f32),
        Matrix::Bt709 => (0.2126f32, 0.0722f32, 0.7152f32),
    };
    let (yv, scale) = match r {
        // 219 / 255 luma excursion, 224 / 255 chroma excursion
        Range::Limited => (y - 16.0, 255.0 / 219.0),
        Range::Full => (y, 1.0),
    };
    let cscale = match r {
        Range::Limited => 255.0 / 224.0,
        Range::Full => 1.0,
    };
    let yy = yv * scale;
    let uu = u * cscale;
    let vv = v * cscale;
    let r_ = yy + 2.0 * (1.0 - kr) * vv;
    let b_ = yy + 2.0 * (1.0 - kb) * uu;
    let g_ = yy - 2.0 * (1.0 - kb) * kb / kg * uu - 2.0 * (1.0 - kr) * kr / kg * vv;
    [clamp(r_), clamp(g_), clamp(b_)]
}

/// Convert at native resolution (no scaling).
pub fn yuv420_to_rgb(f: &DecodedYuv, m: Matrix) -> Result<Vec<u8>> {
    let rg = f.range;
    let (w, h) = (f.width as usize, f.height as usize);
    if f.y.len() < w * h || f.cb.len() < (w / 2) * (h / 2) || f.cr.len() < (w / 2) * (h / 2) {
        return Err(MediaError::Decode("plane size mismatch".into()));
    }
    let cw = w / 2;
    let mut out = vec![0u8; w * h * 3];
    for yy in 0..h {
        for xx in 0..w {
            let ci = (yy / 2) * cw + xx / 2;
            let p = pixel(f.y[yy * w + xx], f.cb[ci], f.cr[ci], m, rg);
            let o = (yy * w + xx) * 3;
            out[o] = p[0];
            out[o + 1] = p[1];
            out[o + 2] = p[2];
        }
    }
    Ok(out)
}

/// Scale planes to `tw`×`th`, then convert. This is the fast path.
pub fn yuv420_to_rgb_scaled(
    f: &DecodedYuv,
    tw: u32,
    th: u32,
    m: Matrix,
    rg: Range,
) -> Result<Vec<u8>> {
    let (w, h) = (f.width, f.height);
    if w == 0 || h == 0 || tw == 0 || th == 0 {
        return Err(MediaError::Decode("zero dimension".into()));
    }
    let cw = w.div_ceil(2);
    let ch = h.div_ceil(2);
    if f.y.len() < (w as usize) * (h as usize)
        || f.cb.len() < (cw as usize) * (ch as usize)
        || f.cr.len() < (cw as usize) * (ch as usize)
    {
        return Err(MediaError::Decode("plane size mismatch".into()));
    }
    let (tcw, tch) = (tw.div_ceil(2), th.div_ceil(2));
    let y = resize::plane(&f.y, w, h, tw, th);
    let cb = resize::plane(&f.cb, cw, ch, tcw, tch);
    let cr = resize::plane(&f.cr, cw, ch, tcw, tch);
    let mut out = vec![0u8; (tw as usize) * (th as usize) * 3];
    // After independent plane scaling the chroma planes are already at
    // (tw/2, th/2), so the sample for target pixel (xx, yy) is (xx/2, yy/2).
    // Measured against the reference, nearest here beats explicit bilinear
    // chroma interpolation (SSIM 0.844 vs 0.789 on saturated synthetic content):
    // the scaled chroma plane already carries the low-pass, and interpolating a
    // second time over-smooths relative to the reference's single pass.
    for yy in 0..th {
        for xx in 0..tw {
            let ci = ((yy as usize / 2).min(tch as usize - 1)) * tcw as usize
                + (xx as usize / 2).min(tcw as usize - 1);
            let p = pixel(
                y[(yy as usize) * (tw as usize) + xx as usize],
                cb[ci],
                cr[ci],
                m,
                rg,
            );
            let o = ((yy as usize) * (tw as usize) + xx as usize) * 3;
            out[o] = p[0];
            out[o + 1] = p[1];
            out[o + 2] = p[2];
        }
    }
    Ok(out)
}
