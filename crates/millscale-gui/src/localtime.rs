//! Local wall-clock conversion for freedesktop Trash records.
//!
//! `.trashinfo` defines `DeletionDate` in the user's local time. Millscale
//! cannot ask libc (the sys crate is deliberately libc-free) and a full
//! time-zone dependency is not justified for one timestamp, so this module
//! reads the system TZif file and applies the offset in force at that instant.
//!
//! It is bounded and total: a missing, truncated or malformed zone file falls
//! back to UTC rather than failing the Trash move. TZif v1/v2/v3 are supported;
//! a POSIX TZ rule such as `CST6CDT` is not parsed, and also falls back to UTC.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// A zone file is normally a few KiB. Refuse anything that is not plainly a
/// TZif payload instead of reading a user-controlled path without a bound.
const MAX_TZ_BYTES: u64 = 1 << 20;

/// The current instant as `YYYY-MM-DDThh:mm:ss` in local time.
pub fn now_local() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_local(secs)
}

/// Format `unix_secs` using the system zone, falling back to UTC.
pub fn format_local(unix_secs: i64) -> String {
    let offset = utc_offset_at(unix_secs).unwrap_or(0);
    format_with_offset(unix_secs, offset)
}

/// Format `unix_secs` shifted by `offset_secs` (east of UTC is positive).
pub fn format_with_offset(unix_secs: i64, offset_secs: i64) -> String {
    let local = unix_secs.saturating_add(offset_secs);
    let days = local.div_euclid(86_400);
    let sod = local.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    )
}

fn utc_offset_at(unix_secs: i64) -> Option<i64> {
    let path = tzif_path()?;
    let data = read_bounded(&path)?;
    let zone = parse_tzif(&data).ok()?;
    Some(i64::from(zone.offset_at(unix_secs)))
}

fn tzif_path() -> Option<PathBuf> {
    if let Some(raw) = std::env::var_os("TZ") {
        let tz = raw.to_string_lossy();
        // POSIX says an empty TZ means UTC.
        if tz.is_empty() {
            return None;
        }
        let name = tz.strip_prefix(':').unwrap_or(&tz);
        let direct = PathBuf::from(name);
        if direct.is_absolute() {
            return direct.is_file().then_some(direct);
        }
        if name.contains('/') || name == "UTC" {
            let candidate = Path::new("/usr/share/zoneinfo").join(name);
            return candidate.is_file().then_some(candidate);
        }
        // A POSIX rule. Parsing the full rule grammar is out of scope; UTC is
        // the honest fallback rather than silently using a different zone.
        return None;
    }
    let candidate = PathBuf::from("/etc/localtime");
    candidate.is_file().then_some(candidate)
}

fn read_bounded(path: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_TZ_BYTES {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    (data.len() as u64 <= MAX_TZ_BYTES).then_some(data)
}

struct Zone {
    /// `(transition instant, local-time-type index)` in ascending order.
    transitions: Vec<(i64, usize)>,
    /// Seconds east of UTC for each local-time type.
    offsets: Vec<i32>,
}

impl Zone {
    fn offset_at(&self, unix_secs: i64) -> i32 {
        if self.transitions.is_empty() {
            return self.offsets.first().copied().unwrap_or(0);
        }
        let position = self
            .transitions
            .partition_point(|(instant, _)| *instant <= unix_secs);
        let index = if position == 0 {
            0
        } else {
            self.transitions[position - 1].1
        };
        self.offsets.get(index).copied().unwrap_or(0)
    }
}

#[derive(Clone, Copy)]
struct Counts {
    isut: usize,
    isstd: usize,
    leap: usize,
    time: usize,
    type_: usize,
    char_: usize,
}

impl Counts {
    fn read(data: &[u8], base: usize) -> Option<Self> {
        if data.len() < base.checked_add(44)? {
            return None;
        }
        Some(Self {
            isut: read_u32(data, base + 20)? as usize,
            isstd: read_u32(data, base + 24)? as usize,
            leap: read_u32(data, base + 28)? as usize,
            time: read_u32(data, base + 32)? as usize,
            type_: read_u32(data, base + 36)? as usize,
            char_: read_u32(data, base + 40)? as usize,
        })
    }

    /// Bytes in one data block. `leap` records are `time_size + 4` bytes.
    fn block_len(self, time_size: usize, leap_size: usize) -> Option<usize> {
        self.time
            .checked_mul(time_size.checked_add(1)?)?
            .checked_add(self.type_.checked_mul(6)?)?
            .checked_add(self.char_)?
            .checked_add(self.leap.checked_mul(leap_size)?)?
            .checked_add(self.isstd)?
            .checked_add(self.isut)
    }
}

fn parse_tzif(data: &[u8]) -> Result<Zone, String> {
    if data.len() < 44 || &data[..4] != b"TZif" {
        return Err("not a TZif file".into());
    }
    let version = data[4];
    let first = Counts::read(data, 0).ok_or("truncated TZif header")?;
    let first_len = first.block_len(4, 8).ok_or("TZif counts overflow")?;
    let after_first = 44usize
        .checked_add(first_len)
        .ok_or("TZif counts overflow")?;
    if version >= b'2' {
        // The second block is 64-bit and is authoritative for current dates.
        let second = Counts::read(data, after_first).ok_or("truncated TZif v2 header")?;
        let second_len = second.block_len(8, 12).ok_or("TZif counts overflow")?;
        let start = after_first.checked_add(44).ok_or("TZif counts overflow")?;
        let end = start
            .checked_add(second_len)
            .ok_or("TZif counts overflow")?;
        if end > data.len() {
            return Err("truncated TZif v2 data".into());
        }
        parse_block(&data[start..end], second, 8)
    } else {
        let end = 44usize
            .checked_add(first_len)
            .ok_or("TZif counts overflow")?;
        if end > data.len() {
            return Err("truncated TZif data".into());
        }
        parse_block(&data[44..end], first, 4)
    }
}

fn parse_block(block: &[u8], counts: Counts, time_size: usize) -> Result<Zone, String> {
    let time_bytes = counts
        .time
        .checked_mul(time_size)
        .ok_or("TZif counts overflow")?;
    let index_start = time_bytes;
    let type_start = index_start
        .checked_add(counts.time)
        .ok_or("TZif counts overflow")?;
    let info_end = type_start
        .checked_add(counts.type_.checked_mul(6).ok_or("TZif counts overflow")?)
        .ok_or("TZif counts overflow")?;
    if info_end > block.len() {
        return Err("truncated TZif block".into());
    }

    let mut offsets = Vec::with_capacity(counts.type_);
    for i in 0..counts.type_ {
        let at = type_start + i * 6;
        offsets.push(read_i32(block, at).ok_or("truncated TZif type")?);
    }

    let mut transitions = Vec::with_capacity(counts.time);
    for i in 0..counts.time {
        let instant = if time_size == 8 {
            read_i64(block, i * 8).ok_or("truncated TZif transition")?
        } else {
            i64::from(read_i32(block, i * 4).ok_or("truncated TZif transition")?)
        };
        let index = block[index_start + i] as usize;
        if index >= offsets.len() {
            return Err("TZif transition points at a missing type".into());
        }
        transitions.push((instant, index));
    }

    Ok(Zone {
        transitions,
        offsets,
    })
}

fn read_u32(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at + 4)
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .map(u32::from_be_bytes)
}

fn read_i32(data: &[u8], at: usize) -> Option<i32> {
    read_u32(data, at).map(|v| v as i32)
}

fn read_i64(data: &[u8], at: usize) -> Option<i64> {
    data.get(at..at + 8)
        .and_then(|b| <[u8; 8]>::try_from(b).ok())
        .map(i64::from_be_bytes)
}

/// Howard Hinnant's civil-from-days algorithm. `z` is days since 1970-01-01.
pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(version: u8, counts: [u32; 6]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"TZif");
        out.push(version);
        out.extend_from_slice(&[0u8; 15]);
        for count in counts {
            out.extend_from_slice(&count.to_be_bytes());
        }
        out
    }

    fn two_types() -> Vec<u8> {
        let mut out = Vec::new();
        // type 0: UTC, type 1: UTC-5 in daylight time.
        out.extend_from_slice(&0i32.to_be_bytes());
        out.push(0);
        out.push(0);
        out.extend_from_slice(&(-18_000i32).to_be_bytes());
        out.push(1);
        out.push(4);
        out.extend_from_slice(b"UTC\0CDT\0");
        out
    }

    #[test]
    fn formats_a_positive_and_negative_offset_across_midnight() {
        assert_eq!(format_with_offset(0, 3600), "1970-01-01T01:00:00");
        assert_eq!(format_with_offset(0, -18_000), "1969-12-31T19:00:00");
        assert_eq!(format_with_offset(1_700_000_000, 0), "2023-11-14T22:13:20");
    }

    #[test]
    fn parses_a_v1_zone_and_applies_the_transition() {
        // counts: isut, isstd, leap, time, type, char
        let mut data = header(0, [0, 0, 0, 1, 2, 8]);
        data.extend_from_slice(&0i32.to_be_bytes()); // transition at epoch
        data.push(1); // ... to type 1
        data.extend_from_slice(&two_types());
        let zone = parse_tzif(&data).unwrap();
        assert_eq!(zone.offset_at(-1), 0);
        assert_eq!(zone.offset_at(0), -18_000);
        assert_eq!(zone.offset_at(1_700_000_000), -18_000);
    }

    #[test]
    fn prefers_the_64_bit_block_in_a_v2_zone() {
        let mut data = header(b'2', [0, 0, 0, 0, 0, 0]); // empty v1 block
        data.extend_from_slice(&header(b'2', [0, 0, 0, 1, 2, 8]));
        data.extend_from_slice(&0i64.to_be_bytes());
        data.push(1);
        data.extend_from_slice(&two_types());
        data.extend_from_slice(b"\nUTC0\n");
        let zone = parse_tzif(&data).unwrap();
        assert_eq!(zone.offset_at(-1), 0);
        assert_eq!(zone.offset_at(0), -18_000);
    }

    #[test]
    fn malformed_and_truncated_zones_are_rejected_without_panicking() {
        assert!(parse_tzif(b"").is_err());
        assert!(parse_tzif(b"TZif").is_err());
        let mut data = header(0, [0, 0, 0, 999_999, 2, 8]);
        data.extend_from_slice(&[0u8; 8]);
        assert!(parse_tzif(&data).is_err());
    }

    #[test]
    fn local_format_is_a_complete_timestamp() {
        let text = now_local();
        assert_eq!(text.len(), 19, "{text}");
        assert_eq!(&text[4..5], "-");
        assert_eq!(&text[7..8], "-");
        assert_eq!(&text[10..11], "T");
        assert_eq!(&text[13..14], ":");
        assert_eq!(&text[16..17], ":");
        assert!(text[..4].parse::<i32>().is_ok());
    }
}
