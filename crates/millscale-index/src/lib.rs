//! Sorting and lookup without `strcoll` and without per-comparison allocation.
//!
//! `strcoll` is locale-aware and, on the C library's UTF-8 path, brutally slow:
//! sorting 100k entries with it costs hundreds of milliseconds and reloads locale
//! tables per call. MillScale folds each name once into a plain byte key in an
//! arena, then sorts indices with a `memcmp`-equivalent comparison.
//!
//! `fold_name` lowercases valid UTF-8 names with the standard library's Unicode
//! lowercase mapping and falls back to the ASCII fast path for pure-ASCII or
//! non-UTF-8 names. The sort key is still bytewise, not locale-tailored
//! (`strcoll`) collation; that distinction is documented in `design/SPEC.md`.

use millscale_io::{NameTable, SysResult};

/// ASCII-lowercase fold. Bytes >= 0x80 pass through untouched.
#[inline]
pub fn fold_ascii(name: &[u8], out: &mut Vec<u8>) {
    out.reserve(name.len());
    for &b in name {
        out.push(if b.is_ascii_uppercase() { b | 0x20 } else { b });
    }
}

/// Unicode-aware case fold for matching and sorting. Pure ASCII takes the
/// allocation-free fast path; valid UTF-8 is lowercased with `char::to_lowercase`
/// (so `Ä` and `ä` share a key); non-UTF-8 bytes keep the ASCII fold.
pub fn fold_name(name: &[u8], out: &mut Vec<u8>) {
    if name.is_ascii() {
        return fold_ascii(name, out);
    }
    let Ok(text) = std::str::from_utf8(name) else {
        return fold_ascii(name, out);
    };
    out.reserve(name.len());
    let mut buf = [0u8; 4];
    for ch in text.chars() {
        for lower in ch.to_lowercase() {
            out.extend_from_slice(lower.encode_utf8(&mut buf).as_bytes());
        }
    }
}

/// A name table plus folded sort keys and a permutation sorted by those keys.
///
/// Memory: 4 bytes of key + 4 offset + 4 order per entry, plus the folded name.
pub struct SortedIndex {
    pub key_arena: Vec<u8>,
    pub key_off: Vec<u32>,
    pub key_len: Vec<u32>,
    /// Entry indices in sorted order.
    pub order: Vec<u32>,
}

impl SortedIndex {
    pub fn build(table: &NameTable) -> Self {
        let n = table.ents.len();
        let mut idx = Self {
            key_arena: Vec::with_capacity(table.names.len()),
            key_off: Vec::with_capacity(n),
            key_len: Vec::with_capacity(n),
            order: Vec::with_capacity(n),
        };

        for e in &table.ents {
            let start = idx.key_arena.len();
            fold_name(e.name(table), &mut idx.key_arena);
            idx.key_off.push(start as u32);
            idx.key_len.push((idx.key_arena.len() - start) as u32);
        }

        idx.order.extend(0..n as u32);
        {
            // Borrow the key storage separately so the comparator does not need
            // to alias the struct being mutated.
            let arena = &idx.key_arena;
            let offs = &idx.key_off;
            let lens = &idx.key_len;
            let key = |i: u32| -> &[u8] {
                let i = i as usize;
                let o = offs[i] as usize;
                &arena[o..o + lens[i] as usize]
            };
            idx.order.sort_unstable_by(|&a, &b| key(a).cmp(key(b)));
        }
        idx
    }

    #[inline(always)]
    pub fn key(&self, i: u32) -> &[u8] {
        let i = i as usize;
        let off = self.key_off[i] as usize;
        &self.key_arena[off..off + self.key_len[i] as usize]
    }

    /// Binary search by an already-folded needle.
    #[inline]
    pub fn lookup(&self, needle: &[u8]) -> Option<u32> {
        self.order
            .binary_search_by(|&i| self.key(i).cmp(needle))
            .ok()
            .map(|pos| self.order[pos])
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

/// Rows that can be painted without any `statx` at all.
///
/// A row is `(entry index, height)`. With a fixed row height, the row at the top
/// of the viewport is `scroll / height`, so the visible window is a slice — not a
/// layout pass. This is why a 200k-entry directory can scroll at full rate.
#[derive(Clone, Copy, Debug)]
pub struct Viewport {
    pub scroll_px: u64,
    pub height_px: u64,
    pub row_px: u64,
    pub total_rows: usize,
}

impl Viewport {
    #[inline(always)]
    pub fn first_row(&self) -> usize {
        (self.scroll_px / self.row_px) as usize
    }

    #[inline(always)]
    pub fn visible_rows(&self) -> usize {
        (self.height_px / self.row_px) as usize + 2
    }

    /// The slice of rows that must be painted this frame.
    #[inline(always)]
    pub fn window(&self) -> core::ops::Range<usize> {
        let first = self.first_row();
        let end = (first + self.visible_rows()).min(self.total_rows);
        first..end
    }

    /// Vertical offset of row `i`, in pixels.
    #[inline(always)]
    pub fn row_y(&self, i: usize) -> i64 {
        i as i64 * self.row_px as i64 - self.scroll_px as i64
    }
}

/// Convenience so the shell can build an index in one call.
pub fn build(table: &NameTable) -> SysResult<SortedIndex> {
    Ok(SortedIndex::build(table))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_name_lowercases_unicode_and_preserves_non_utf8() {
        let mut out = Vec::new();
        fold_name("ÄPFEL".as_bytes(), &mut out);
        assert_eq!(out, "äpfel".as_bytes());
        out.clear();
        fold_name("ΣΊΓΜΑ".as_bytes(), &mut out);
        assert_eq!(out, "σίγμα".as_bytes());
        out.clear();
        fold_name(b"ABC\xff", &mut out);
        assert_eq!(out, b"abc\xff");
    }

    #[test]
    fn fold_name_is_stable_for_ascii() {
        let mut a = Vec::new();
        let mut b = Vec::new();
        fold_name(b"README.TXT", &mut a);
        fold_ascii(b"README.TXT", &mut b);
        assert_eq!(a, b);
    }
}
