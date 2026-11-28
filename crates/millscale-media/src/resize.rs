//! Plane scaling and thumbnail geometry.
//!
//! Scaling the YUV planes before converting is the single largest cost saving in
//! the pipeline: a 1920×1080 conversion touches 2.07 M pixels, a 160×90 one
//! touches 14.4 K.

use fast_image_resize::images::Image;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

/// Fit `w`×`h` inside `tw`×`th`, preserving aspect ratio.
pub fn fit(w: u32, h: u32, tw: u32, th: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (1, 1);
    }
    // Never upscale: a 320x180 still in a large preview stays 320x180.
    let s = (tw as f64 / w as f64).min(th as f64 / h as f64).min(1.0);
    (
        ((w as f64 * s).round() as u32).max(1).min(tw.max(1)),
        ((h as f64 * s).round() as u32).max(1).min(th.max(1)),
    )
}

/// Resize a single 8-bit plane.
pub fn plane(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    if dw == 0 || dh == 0 {
        return Vec::new();
    }
    if sw == dw && sh == dh {
        return src.to_vec();
    }
    let need = (sw as usize) * (sh as usize);
    if src.len() < need {
        return vec![0; (dw as usize) * (dh as usize)];
    }
    let s = match Image::from_vec_u8(sw, sh, src[..need].to_vec(), PixelType::U8) {
        Ok(i) => i,
        Err(_) => return vec![0; (dw as usize) * (dh as usize)],
    };
    let mut d = Image::new(dw, dh, PixelType::U8);
    let opt = ResizeOptions {
        algorithm: ResizeAlg::Convolution(FilterType::Bilinear),
        ..Default::default()
    };
    if Resizer::new().resize(&s, &mut d, Some(&opt)).is_err() {
        return vec![0; (dw as usize) * (dh as usize)];
    }
    d.into_vec()
}
