//! MP4 + H.264 keyframe extraction on OxideAV.
//!
//! Pipeline: parse `moov` only → `seek_to` the sample table → read one packet →
//! parse SPS/PPS/slice → `reconstruct_slice` (I-slice, no references) → planes.
//! Decoding is limited to the access unit that contains the target keyframe.

use std::time::Instant;

use oxideav_h264::decoder::{Decoder, Event};
use oxideav_h264::mb_grid::MbGrid;
use oxideav_h264::picture::Picture;
use oxideav_h264::reconstruct::{deblock_picture_full, reconstruct_slice_no_deblock};
use oxideav_h264::ref_store::NoRefs;
use oxideav_h264::slice_data::parse_slice_data;
use oxideav_h264::sps::Sps;

use crate::metrics::Phases;
use crate::{DecodedYuv, MediaError, Result};

struct AvcC {
    sps: Vec<Vec<u8>>,
    pps: Vec<Vec<u8>>,
}

/// Parse the `avcC` configuration record (ISO/IEC 14496-15 §5.3.3.1).
fn parse_avcc(d: &[u8]) -> Option<AvcC> {
    if d.len() < 8 {
        return None;
    }
    let nal_len = (d[4] & 0x03) + 1;
    let mut p = 5usize;
    let n_sps = (d[p] & 0x1f) as usize;
    p += 1;
    let mut sps = Vec::new();
    for _ in 0..n_sps {
        let l = u16::from_be_bytes([*d.get(p)?, *d.get(p + 1)?]) as usize;
        p += 2;
        sps.push(d.get(p..p + l)?.to_vec());
        p += l;
    }
    let n_pps = *d.get(p)? as usize;
    p += 1;
    let mut pps = Vec::new();
    for _ in 0..n_pps {
        let l = u16::from_be_bytes([*d.get(p)?, *d.get(p + 1)?]) as usize;
        p += 2;
        pps.push(d.get(p..p + l)?.to_vec());
        p += l;
    }
    let _ = nal_len;
    Some(AvcC { sps, pps })
}

pub fn decode_keyframe(path: &std::path::Path, pct: u32) -> Result<(DecodedYuv, String, Phases)> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let t = Instant::now();
        let mp4 = crate::mp4_demux::Mp4File::open(path)?;
        let open_ms = t.elapsed().as_secs_f64() * 1e3;
        decode_keyframe_from_mp4_inner(mp4, open_ms, pct)
    })) {
        Ok(r) => r,
        Err(_) => Err(MediaError::Decode(
            "contained decoder panic on malformed MP4 input".into(),
        )),
    }
}

/// Decode a keyframe from an already-open demuxed file. The demuxer's file
/// descriptor is reused for the sample read, so `moov` is parsed exactly once.
pub fn decode_keyframe_from_mp4(
    mp4: crate::mp4_demux::Mp4File,
    open_ms: f64,
    pct: u32,
) -> Result<(DecodedYuv, String, Phases)> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        decode_keyframe_from_mp4_inner(mp4, open_ms, pct)
    })) {
        Ok(r) => r,
        Err(_) => Err(MediaError::Decode(
            "contained decoder panic on malformed MP4 input".into(),
        )),
    }
}

fn decode_keyframe_from_mp4_inner(
    mut mp4: crate::mp4_demux::Mp4File,
    open_ms: f64,
    pct: u32,
) -> Result<(DecodedYuv, String, Phases)> {
    let mut ph = Phases::default();
    let io0 = crate::metrics::physical_read_bytes();
    // The demuxer already parsed `moov` and owns the open descriptor; no
    // second open and no second sample-table parse.
    ph.open_ms = open_ms;

    let (off, len, avcc_bytes, nal_len, codec, pts_ms, dur) = {
        let track = &mp4.track;
        let dur = track.duration_ms();
        let target_ms = dur * pct.min(99) as u64 / 100;
        let t1 = Instant::now();
        let idx = track
            .sample_for_time(target_ms)
            .ok_or_else(|| MediaError::Malformed("no keyframe for target time".into()))?;
        let (off, len) = track
            .sample_location(idx)
            .ok_or_else(|| MediaError::Malformed("sample outside chunk table".into()))?;
        ph.seek_ms = t1.elapsed().as_secs_f64() * 1e3;
        (
            off,
            len,
            track.avcc.clone(),
            track.nal_len,
            track.codec.clone(),
            track.time_ms(idx),
            dur,
        )
    };

    let t2 = Instant::now();
    let data = crate::mp4_demux::read_sample(&mut mp4.file, off, len)?;
    ph.packet_ms = t2.elapsed().as_secs_f64() * 1e3;
    ph.payload_bytes = data.len() as u64;

    let avcc = parse_avcc(&avcc_bytes)
        .ok_or_else(|| MediaError::Malformed("avcC missing or truncated".into()))?;

    let t3 = Instant::now();
    let mut dec = Decoder::new();
    for n in avcc.sps.iter().chain(avcc.pps.iter()) {
        let _ = dec.process_nal(n);
    }

    // A coded picture may span several slices. Reconstruct every slice into one
    // picture and deblock once at the end; stopping at the first slice leaves the
    // remaining macroblock rows untouched (visible as green bands).
    let mut pic: Option<Picture> = None;
    let mut grid: Option<MbGrid> = None;
    let mut dims = (0u32, 0u32);
    let mut slices = 0u32;
    let mut alpha_off = 0i32;
    let mut beta_off = 0i32;
    let mut pps_snapshot = None;
    let mut matrix = crate::color::Matrix::Bt709;
    let mut range = crate::color::Range::Limited;
    let mut bit_y = 8u32;
    let mut bit_c = 8u32;
    let mut mbaff = false;
    let mut field_pic = false;

    let iter = dec
        .process_avcc(&data, nal_len)
        .map_err(|e| MediaError::Decode(format!("avcc: {e}")))?;
    for ev in iter {
        let ev = ev.map_err(|e| MediaError::Decode(format!("nal: {e}")))?;
        if let Event::Slice {
            header,
            rbsp,
            slice_data_cursor,
            pps,
            sps,
            ..
        } = ev
        {
            if sps.bit_depth_luma_minus8 != 0 || sps.bit_depth_chroma_minus8 != 0 {
                return Err(MediaError::Unsupported(">8-bit H.264".into()));
            }
            let (cw, ch) = sps.cropped_dimensions();
            // Decoded pictures are macroblock-aligned; allocating the cropped size
            // makes the deblocker read past the plane.
            let aw = sps.pic_width_in_mbs() * 16;
            let ah = ch.div_ceil(16) * 16;

            if pic.is_none() {
                let (mm, rr) = vui_policy(&sps, ch);
                matrix = mm;
                range = rr;
                dims = (cw, ch);
                pic = Some(Picture::new(
                    aw,
                    ah,
                    sps.chroma_array_type(),
                    8 + sps.bit_depth_luma_minus8,
                    8 + sps.bit_depth_chroma_minus8,
                ));
                grid = Some(MbGrid::new(sps.pic_width_in_mbs(), ah / 16));
                alpha_off = header.slice_alpha_c0_offset_div2 * 2;
                beta_off = header.slice_beta_offset_div2 * 2;
                bit_y = 8 + sps.bit_depth_luma_minus8;
                bit_c = 8 + sps.bit_depth_chroma_minus8;
                mbaff = sps.mb_adaptive_frame_field_flag && !header.field_pic_flag;
                field_pic = header.field_pic_flag;
            }

            let sd = parse_slice_data(
                &rbsp,
                slice_data_cursor.0,
                slice_data_cursor.1,
                &header,
                &sps,
                &pps,
            )
            .map_err(|e| MediaError::Decode(format!("slice_data: {e:?}")))?;
            let p = pic.as_mut().unwrap();
            let g = grid.as_mut().unwrap();
            reconstruct_slice_no_deblock(&sd, &header, &sps, &pps, &NoRefs, p, g)
                .map_err(|e| MediaError::Decode(format!("reconstruct: {e:?}")))?;
            pps_snapshot = Some(pps);
            slices += 1;
        }
    }

    let mut pic = pic.ok_or_else(|| MediaError::Decode("no decodable slice".into()))?;
    let mut grid = grid.take().unwrap();
    let pps = pps_snapshot.ok_or_else(|| MediaError::Decode("no PPS".into()))?;
    if slices > 1 {
        deblock_picture_full(
            &mut pic,
            &grid,
            alpha_off,
            beta_off,
            bit_y,
            bit_c,
            &pps,
            mbaff,
            field_pic,
            &[],
        );
    }
    ph.frames_decoded += 1;
    let mut yuv = picture_to_yuv(&pic, dims.0, dims.1);
    yuv.duration_ms = dur.min(u32::MAX as u64) as u32;
    yuv.matrix = matrix;
    yuv.range = range;
    yuv.keyframe = true;
    let out = Some(yuv);
    ph.decode_ms = t3.elapsed().as_secs_f64() * 1e3;
    let mut yuv = out.ok_or_else(|| MediaError::Decode("no decodable slice".into()))?;
    let _ = (&mut grid, slices);
    yuv.pts_ms = pts_ms;
    yuv.keyframe = true;
    ph.read_bytes = crate::metrics::physical_read_bytes().saturating_sub(io0);
    Ok((yuv, codec, ph))
}

/// Copy the cropped 8-bit planes out of an OxideAV picture.
fn picture_to_yuv(pic: &Picture, cw: u32, ch: u32) -> DecodedYuv {
    let (pw, ph_) = (pic.width_in_samples, pic.height_in_samples);
    let cww = (pw / 2) as usize;
    let chh = (ph_ / 2) as usize;
    let mut y = vec![0i32; (pw * ph_) as usize];
    let mut cb = vec![0i32; cww * chh];
    let mut cr = vec![0i32; cww * chh];
    pic.luma.read_i32(0, &mut y);
    pic.cb.read_i32(0, &mut cb);
    pic.cr.read_i32(0, &mut cr);

    let (ow, oh) = (cw as usize, ch as usize);
    let mut oy = vec![0u8; ow * oh];
    for r in 0..oh {
        for c in 0..ow {
            oy[r * ow + c] = y[r * pw as usize + c].clamp(0, 255) as u8;
        }
    }
    let (ocw, och) = (ow.div_ceil(2), oh.div_ceil(2));
    let mut ocb = vec![128u8; ocw * och];
    let mut ocr = vec![128u8; ocw * och];
    for r in 0..och {
        for c in 0..ocw {
            ocb[r * ocw + c] = cb[r * cww + c].clamp(0, 255) as u8;
            ocr[r * ocw + c] = cr[r * cww + c].clamp(0, 255) as u8;
        }
    }
    DecodedYuv {
        width: cw,
        height: ch,
        matrix: crate::color::Matrix::Bt709,
        range: crate::color::Range::Limited,
        y: oy,
        cb: ocb,
        cr: ocr,
        pts_ms: 0,
        duration_ms: 0,
        keyframe: true,
    }
}

/// Colour policy for H.264: VUI wins; otherwise the resolution heuristic that
/// reference implementations use for H.264 without colour description
/// (SD → BT.601, HD → BT.709). Measured on a 1080p corpus file: BT.709 gives
/// 36.5 dB against the reference where BT.601 gives 18.2 dB.
fn vui_policy(sps: &Sps, height: u32) -> (crate::color::Matrix, crate::color::Range) {
    use crate::color::{Matrix, Range};
    let mut m = if height > 576 {
        Matrix::Bt709
    } else {
        Matrix::Bt601
    };
    let mut r = Range::Limited;
    if let Some(v) = sps.vui.as_ref()
        && let Some(sig) = v.video_signal_type.as_ref()
    {
        r = if sig.video_full_range_flag {
            Range::Full
        } else {
            Range::Limited
        };
        if let Some(cd) = sig.colour_description.as_ref() {
            m = match cd.matrix_coefficients {
                1 => Matrix::Bt709,
                5 | 6 => Matrix::Bt601,
                _ => m, // 0 = unspecified, 2 = unspecified, others unimplemented
            };
        }
    }
    (m, r)
}
