//! Pane model: entries, sort order, mode, scroll and selection.
//!
//! The pane owns no OS resources and never performs I/O. It is the pure state the
//! renderer reads and the event loop mutates.

use std::path::PathBuf;
use std::sync::Arc;

use millscale_io::NameTable;

use crate::gfx::Px;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortKey {
    Name,
    Size,
    Mtime,
}

impl SortKey {
    pub fn label(self) -> &'static str {
        match self {
            SortKey::Name => "name",
            SortKey::Size => "size",
            SortKey::Mtime => "date",
        }
    }
    pub fn next(self) -> Self {
        match self {
            SortKey::Name => SortKey::Size,
            SortKey::Size => SortKey::Mtime,
            SortKey::Mtime => SortKey::Name,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Detailed,
    Thumbs,
    Preview,
}

impl Mode {
    pub fn cycle(self) -> Self {
        match self {
            Mode::Detailed => Mode::Thumbs,
            Mode::Thumbs => Mode::Preview,
            Mode::Preview => Mode::Detailed,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Mode::Detailed => "detail",
            Mode::Thumbs => "thumbs",
            Mode::Preview => "preview",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Meta {
    pub size: u64,
    pub mtime: i64,
    pub loaded: bool,
}

impl Default for Meta {
    fn default() -> Self {
        Self {
            size: 0,
            mtime: 0,
            loaded: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThumbState {
    None,
    Queued,
    Ready,
    Failed,
}

pub struct Pane {
    pub cwd: PathBuf,
    pub table: NameTable,
    /// Permuted entry indices in display order.
    pub order: Vec<u32>,
    pub meta: Vec<Meta>,
    pub thumbs: Vec<ThumbState>,
    /// Decoded thumbnail per *entry* index, shared with the cache.
    pub thumb_img: Vec<Option<(Arc<Vec<Px>>, u32, u32)>>,
    /// Earliest time this entry may be retried after a transient failure.
    pub retry_at: Vec<Option<std::time::Instant>>,
    /// Consecutive failures, used to grow the backoff.
    pub attempts: Vec<u8>,
    /// Last decode path and source dimensions, for the preview caption.
    /// The current preview (decoded at pane size), and which entry it belongs to.
    pub preview_img: Option<(Arc<Vec<Px>>, u32, u32)>,
    pub preview_entry: Option<usize>,
    pub decode_path: Vec<&'static str>,
    /// 0 = still image, 1 = video.
    pub kind: Vec<u8>,
    /// Duration in ms for videos, 0 otherwise.
    pub duration_ms: Vec<u32>,
    /// Interned failure reason index (0 = no failure). See `App::reason_table`.
    pub reason: Vec<u16>,
    pub src_dims: Vec<(u32, u32)>,
    pub sort: SortKey,
    pub desc: bool,
    pub mode: Mode,
    pub scroll: i64,
    pub sel: usize,
    pub generation: u64,
    pub enum_ms: f64,
    pub err: Option<String>,
    pub scanning: bool,
    /// True when a full-directory metadata pass is in flight (needed for
    /// size/date sorting).
    pub full_meta: bool,
}

impl Pane {
    pub fn new(cwd: PathBuf) -> Self {
        Self {
            cwd,
            table: NameTable::default(),
            order: Vec::new(),
            meta: Vec::new(),
            thumbs: Vec::new(),
            thumb_img: Vec::new(),
            retry_at: Vec::new(),
            attempts: Vec::new(),
            preview_img: None,
            preview_entry: None,
            decode_path: Vec::new(),
            kind: Vec::new(),
            duration_ms: Vec::new(),
            reason: Vec::new(),
            src_dims: Vec::new(),
            sort: SortKey::Name,
            desc: false,
            mode: Mode::Detailed,
            scroll: 0,
            sel: 0,
            generation: 0,
            enum_ms: 0.0,
            err: None,
            scanning: false,
            full_meta: false,
        }
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn install(&mut self, table: NameTable, order: Vec<u32>) {
        let n = table.len();
        self.table = table;
        self.order = order;
        self.meta.clear();
        self.meta.resize(n, Meta::default());
        self.thumbs.clear();
        self.thumbs.resize(n, ThumbState::None);
        self.thumb_img.clear();
        self.thumb_img.resize_with(n, || None);
        self.retry_at.clear();
        self.retry_at.resize(n, None);
        self.attempts.clear();
        self.attempts.resize(n, 0);
        self.decode_path.clear();
        self.decode_path.resize(n, "");
        self.kind.clear();
        self.kind.resize(n, 0);
        self.duration_ms.clear();
        self.duration_ms.resize(n, 0);
        self.reason.clear();
        self.reason.resize(n, 0);
        self.src_dims.clear();
        self.src_dims.resize(n, (0, 0));
        self.scanning = false;
        if self.sel >= n {
            self.sel = n.saturating_sub(1);
        }
    }

    /// Frame position of the decoded still, in ms (0 when unknown).
    pub fn pts_ms_of(&self, _entry: usize) -> u32 {
        0
    }

    #[inline]
    pub fn dtype(&self, item: usize) -> u8 {
        let idx = self.order[item] as usize;
        self.table.ents[idx].dtype
    }

    #[inline]
    pub fn name(&self, item: usize) -> &str {
        let idx = self.order[item] as usize;
        let b = self.table.ents[idx].name(&self.table);
        std::str::from_utf8(b).unwrap_or("?")
    }

    #[inline]
    pub fn ext(&self, item: usize) -> &str {
        let n = self.name(item);
        match n.rfind('.') {
            Some(p) if p > 0 && p + 1 < n.len() => &n[p + 1..],
            _ => "",
        }
    }

    pub fn is_dir(&self, item: usize) -> bool {
        self.dtype(item) == millscale_io::DT_DIR
    }

    /// Recompute display order. Directories always come first, as in every
    /// dual-pane manager ever made.
    pub fn resort(&mut self) {
        let n = self.order.len();
        if n == 0 {
            return;
        }
        // Indexed by *entry* index, not display position, because the values
        // inside `order` are entry indices.
        let dirs: Vec<bool> = self
            .table
            .ents
            .iter()
            .map(|e| e.dtype == millscale_io::DT_DIR)
            .collect();
        let key = self.sort;
        let desc = self.desc;
        let meta = &self.meta;
        let table = &self.table;
        let order = &mut self.order;

        order.sort_unstable_by(|&a, &b| {
            let da = dirs[a as usize];
            let db = dirs[b as usize];
            if da != db {
                return db.cmp(&da);
            }
            let ord = match key {
                SortKey::Name => {
                    let na = table.ents[a as usize].name(table);
                    let nb = table.ents[b as usize].name(table);
                    cmp_ci(na, nb)
                }
                SortKey::Size => {
                    let ma = &meta[a as usize];
                    let mb = &meta[b as usize];
                    // Unloaded entries sort after loaded ones, never as zero bytes.
                    match (ma.loaded, mb.loaded) {
                        (true, true) => ma.size.cmp(&mb.size),
                        (true, false) => std::cmp::Ordering::Less,
                        (false, true) => std::cmp::Ordering::Greater,
                        (false, false) => std::cmp::Ordering::Equal,
                    }
                }
                SortKey::Mtime => {
                    let ma = &meta[a as usize];
                    let mb = &meta[b as usize];
                    match (ma.loaded, mb.loaded) {
                        (true, true) => ma.mtime.cmp(&mb.mtime),
                        (true, false) => std::cmp::Ordering::Less,
                        (false, true) => std::cmp::Ordering::Greater,
                        (false, false) => std::cmp::Ordering::Equal,
                    }
                }
            };
            // Stable tie-break on name keeps the list from jittering as metadata
            // streams in.
            let ord = ord.then_with(|| {
                let na = table.ents[a as usize].name(table);
                let nb = table.ents[b as usize].name(table);
                cmp_ci(na, nb)
            });
            if desc { ord.reverse() } else { ord }
        });
    }
}

/// Case-insensitive byte compare without allocating a folded copy.
#[inline]
pub fn cmp_ci(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    let n = a.len().min(b.len());
    for i in 0..n {
        let x = a[i].to_ascii_lowercase();
        let y = b[i].to_ascii_lowercase();
        if x != y {
            return x.cmp(&y);
        }
    }
    a.len().cmp(&b.len())
}

// ---------------------------------------------------------------- layout

pub const ROW_H: i32 = 21;
pub const CELL_W: i32 = 152;
pub const CELL_H: i32 = 136;
pub const THUMB_H: i32 = 98;

/// Columns of items per visual row for a given pane width and mode.
#[inline]
pub fn cols_for(mode: Mode, width: i32) -> i32 {
    match mode {
        Mode::Detailed | Mode::Preview => 1,
        Mode::Thumbs => (width / CELL_W).max(1),
    }
}

#[inline]
pub fn row_h_for(mode: Mode) -> i32 {
    match mode {
        Mode::Detailed => ROW_H,
        Mode::Thumbs => CELL_H,
        Mode::Preview => ROW_H,
    }
}
