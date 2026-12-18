//! Multipane state: tabs own listings, panes own tabs, the layout owns panes.
//!
//! Nothing here performs I/O or draws. Identity (`PaneId`, `TabId`, tab worker
//! key) is stable and monotonic; asynchronous results are routed by identity and
//! generation, never by array position.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use millscale_io::NameTable;

use crate::config::LayoutPreset;
use crate::geom::Rect;
use crate::gfx::Px;
use crate::ipc::VirtualLocation;
use crate::theme::ThumbSize;

pub type PaneId = u64;
pub type TabId = u64;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortKey {
    Name,
    Size,
    Mtime,
    Type,
}

impl SortKey {
    pub fn label(self) -> &'static str {
        match self {
            SortKey::Name => "name",
            SortKey::Size => "size",
            SortKey::Mtime => "date",
            SortKey::Type => "type",
        }
    }
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => SortKey::Size,
            2 => SortKey::Mtime,
            3 => SortKey::Type,
            _ => SortKey::Name,
        }
    }
    pub fn as_u8(self) -> u8 {
        match self {
            SortKey::Name => 0,
            SortKey::Size => 1,
            SortKey::Mtime => 2,
            SortKey::Type => 3,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Detailed,
    Thumbs,
    Column,
    Tree,
}

impl Mode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Mode::Thumbs,
            2 => Mode::Column,
            3 => Mode::Tree,
            _ => Mode::Detailed,
        }
    }
    pub fn as_u8(self) -> u8 {
        match self {
            Mode::Detailed => 0,
            Mode::Thumbs => 1,
            Mode::Column => 2,
            Mode::Tree => 3,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Meta {
    pub size: u64,
    pub mtime: i64,
    pub loaded: bool,
    /// True when statx failed (deleted/inaccessible). `size`/`mtime` are then
    /// unknown, never zero bytes.
    pub err: bool,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    /// Device and inode identity from `statx`; 0 when unknown.
    pub dev: u64,
    pub ino: u64,
}

/// Identity and action payload for one row of a non-local listing
/// (ADR-0032). Virtual rows never masquerade as paths under a synthetic cwd.
#[derive(Clone, Debug)]
pub enum VirtualItem {
    Recent {
        path: PathBuf,
        exists: bool,
    },
    Computer {
        path: Option<PathBuf>,
        device: Option<String>,
        ejectable: bool,
    },
    Network {
        path: Option<PathBuf>,
    },
    Trash(crate::ops::TrashEntry),
    ConnectServer,
}

/// One typed row in a virtual-location tab. `name`, `detail`, `date`, `size`
/// and `kind_label` are the display fields; `item` carries the identity and
/// action target. The table arena still owns the raw name identity.
#[derive(Clone, Debug)]
pub struct VirtualRow {
    pub item: VirtualItem,
    pub name: String,
    pub detail: String,
    pub date: String,
    pub date_key: i64,
    pub size: u64,
    pub kind_label: String,
    pub is_dir: bool,
}

impl VirtualRow {
    /// A local file or directory this virtual row can reveal or open, when one
    /// exists. Trash rows expose the trashed file; remote/mount rows expose
    /// their local mount directory.
    pub fn local_path(&self) -> Option<&PathBuf> {
        match &self.item {
            VirtualItem::Recent { path, .. } => Some(path),
            VirtualItem::Computer { path, .. } => path.as_ref(),
            VirtualItem::Network { path, .. } => path.as_ref(),
            VirtualItem::Trash(entry) => Some(&entry.path),
            VirtualItem::ConnectServer => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThumbState {
    None,
    Queued,
    Ready,
    /// Terminal: the source cannot be decoded (unsupported, malformed,
    /// oversized). Never resubmitted at idle.
    Failed,
}

pub type ThumbPx = (Arc<Vec<Px>>, u32, u32);

#[derive(Clone, Debug)]
pub struct History {
    pub entries: Vec<PathBuf>,
    pub pos: usize,
}

impl History {
    pub fn new(path: PathBuf) -> Self {
        Self {
            entries: vec![path],
            pos: 0,
        }
    }
    pub fn current(&self) -> &PathBuf {
        &self.entries[self.pos.min(self.entries.len().saturating_sub(1))]
    }
    pub fn push(&mut self, path: PathBuf) {
        if self.current() == &path {
            return;
        }
        self.entries.truncate(self.pos + 1);
        self.entries.push(path);
        self.pos = self.entries.len() - 1;
        if self.entries.len() > 256 {
            self.entries.remove(0);
            self.pos = self.pos.saturating_sub(1);
        }
    }
    pub fn can_back(&self) -> bool {
        self.pos > 0
    }
    pub fn can_forward(&self) -> bool {
        self.pos + 1 < self.entries.len()
    }
    pub fn back(&mut self) -> Option<PathBuf> {
        if self.can_back() {
            self.pos -= 1;
            Some(self.entries[self.pos].clone())
        } else {
            None
        }
    }
    pub fn forward(&mut self) -> Option<PathBuf> {
        if self.can_forward() {
            self.pos += 1;
            Some(self.entries[self.pos].clone())
        } else {
            None
        }
    }
}

/// Per-entry media state, allocated only when an entry acquires media
/// information. Keeping this sparse avoids nine vectors over every entry in a
/// million-entry directory that contains no media at all.
#[derive(Clone, Default)]
pub struct EntryMedia {
    pub thumb: Option<ThumbPx>,
    pub retry_at: Option<Instant>,
    pub attempts: u8,
    pub decode_path: &'static str,
    pub kind: u8,
    pub duration_ms: u32,
    pub codec: String,
    pub reason: u16,
    pub src_dims: (u32, u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum GroupBy {
    #[default]
    None,
    Type,
    Date,
    Size,
}

impl GroupBy {
    pub fn as_u8(self) -> u8 {
        match self {
            GroupBy::None => 0,
            GroupBy::Type => 1,
            GroupBy::Date => 2,
            GroupBy::Size => 3,
        }
    }
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => GroupBy::Type,
            2 => GroupBy::Date,
            3 => GroupBy::Size,
            _ => GroupBy::None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            GroupBy::None => "no grouping",
            GroupBy::Type => "type",
            GroupBy::Date => "date",
            GroupBy::Size => "size",
        }
    }
    pub fn next(self) -> Self {
        match self {
            GroupBy::None => GroupBy::Type,
            GroupBy::Type => GroupBy::Date,
            GroupBy::Date => GroupBy::Size,
            GroupBy::Size => GroupBy::None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TreeRow {
    pub path: PathBuf,
    pub name: String,
    pub dtype: u8,
    pub depth: u8,
}

pub struct Tab {
    pub key: TabId,
    pub cwd: PathBuf,
    pub history: History,

    pub table: NameTable,
    /// Sorted entry indices over the whole listing.
    pub order: Vec<u32>,
    /// Display order: `order` filtered by hidden files and the filter text.
    pub view: Vec<u32>,
    pub meta: Vec<Meta>,
    pub thumbs: Vec<ThumbState>,
    /// Sparse per-entry media state; absent entries use defaults.
    pub media: std::collections::HashMap<u32, EntryMedia>,
    pub preview_img: Option<ThumbPx>,
    pub preview_entry: Option<usize>,
    /// Next entry index the metadata batch scheduler will inspect.
    pub meta_cursor: usize,
    /// Number of entries whose metadata has arrived.
    pub loaded_meta_count: usize,
    /// Number of full resort passes, observable in tests.
    pub resort_count: u64,
    /// Last incremental metadata-dependent resort, for throttling.
    pub last_meta_resort: Instant,

    pub sort: SortKey,
    pub desc: bool,
    pub folders_first: bool,
    /// A metadata-dependent sort is waiting for the first full stat pass so
    /// the initial paint already has the requested order.
    pub sort_pending: bool,
    pub mode: Mode,
    pub show_hidden: bool,
    pub filter: String,
    pub group_by: GroupBy,
    /// `(label, start, len)` sections for the grouped display.
    pub groups: Vec<(String, usize, usize)>,
    /// Persistent preview side panel for this tab.
    pub preview_pane: bool,
    /// Parent-folder rows for column view; `None` until the worker replies.
    pub parent_rows: Option<Vec<(String, u8)>>,
    pub parent_nonce: u64,
    /// Ancestor columns for column view: `(path, rows)`, root first.
    pub ancestors: Vec<(PathBuf, Vec<(String, u8)>)>,
    /// Loaded children for expanded tree directories.
    pub tree_children: std::collections::HashMap<PathBuf, Vec<(String, u8)>>,
    pub tree_expanded: std::collections::BTreeSet<PathBuf>,
    /// Flattened visible tree rows: `(path, name, dtype, depth)`.
    pub tree_rows: Vec<TreeRow>,
    pub tree_sel: usize,
    pub scroll: i64,
    /// Optional detailed-list name-column width in pixels.
    pub name_w: Option<i32>,
    /// Optional widths for the Size, Type and Modified columns.
    pub col_w: [Option<i32>; 3],
    /// Cursor position in `view`.
    pub sel: usize,
    /// Entry indices with a selection marker. The cursor is always included.
    pub selected: BTreeSet<u32>,
    pub anchor: Option<u32>,
    /// Cached sum of selected sizes; cleared whenever selection or metadata
    /// changes. `Cell` keeps `selected_bytes(&self)` O(1) after the first read.
    selected_bytes_cached: std::cell::Cell<Option<u64>>,

    pub generation: u64,
    pub err: Option<String>,
    pub scanning: bool,
    pub full_meta: bool,
    /// Nearest preset label for the footer and menus. The authoritative size
    /// is `thumb_w` × `thumb_h` in logical pixels.
    pub thumb: ThumbSize,
    pub thumb_w: i32,
    pub thumb_h: i32,
    /// Selection debounce for preview requests.
    pub last_sel: Instant,
    /// Last preview request id, to avoid re-submitting every tick.
    pub last_preview: u64,
    /// Last time metadata was requested for this tab (backpressure).
    pub last_meta_tick: Instant,
    /// Thumbnail pixel width of the current gallery layout. A change requeues
    /// thumbnails at the new size (the old image stays visible meanwhile).
    pub last_thumb_w: i32,
    /// True while the next scan result is the first one for a newly loaded
    /// directory. That scan selects the first sorted row; later watcher rescans
    /// preserve the user's cursor and multi-selection.
    pub fresh_load: bool,
    /// Opened by a desktop/activation request. Ephemeral tabs are not written
    /// to the saved session (ADR-0027).
    pub external: bool,
    /// A non-local location, or `None` for an ordinary directory (ADR-0032).
    pub virtual_kind: Option<VirtualLocation>,
    /// Typed rows aligned with the name table's entry indices.
    pub virtual_rows: Vec<VirtualRow>,
}

impl Tab {
    pub fn new(key: TabId, cwd: PathBuf, show_hidden: bool, thumb: ThumbSize) -> Self {
        Self {
            key,
            history: History::new(cwd.clone()),
            cwd,
            table: NameTable::default(),
            order: Vec::new(),
            view: Vec::new(),
            meta: Vec::new(),
            thumbs: Vec::new(),
            media: std::collections::HashMap::new(),
            preview_img: None,
            preview_entry: None,
            meta_cursor: 0,
            loaded_meta_count: 0,
            resort_count: 0,
            last_meta_resort: Instant::now(),

            sort: SortKey::Name,
            desc: false,
            folders_first: true,
            sort_pending: false,
            mode: Mode::Detailed,
            show_hidden,
            filter: String::new(),
            group_by: GroupBy::None,
            groups: Vec::new(),
            preview_pane: false,
            parent_rows: None,
            parent_nonce: 0,
            ancestors: Vec::new(),
            tree_children: std::collections::HashMap::new(),
            tree_expanded: std::collections::BTreeSet::new(),
            tree_rows: Vec::new(),
            tree_sel: 0,
            scroll: 0,
            name_w: None,
            col_w: [None; 3],
            sel: 0,
            selected: BTreeSet::new(),
            anchor: None,
            selected_bytes_cached: std::cell::Cell::new(Some(0)),
            generation: 0,
            err: None,
            scanning: false,
            full_meta: false,
            thumb,
            thumb_w: thumb.default_box().0,
            thumb_h: thumb.default_box().1,
            last_sel: Instant::now() - std::time::Duration::from_secs(1),
            last_preview: 0,
            last_meta_tick: Instant::now() - std::time::Duration::from_secs(1),
            last_thumb_w: 0,
            fresh_load: false,
            external: false,
            virtual_kind: None,
            virtual_rows: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.view.len()
    }

    #[inline]
    pub fn entry(&self, item: usize) -> u32 {
        self.view[item]
    }

    #[inline]
    pub fn dtype(&self, item: usize) -> u8 {
        self.table.ents[self.entry(item) as usize].dtype
    }

    #[inline]
    pub fn raw_name(&self, item: usize) -> &[u8] {
        let e = &self.table.ents[self.entry(item) as usize];
        e.name(&self.table)
    }

    #[inline]
    pub fn name(&self, item: usize) -> &str {
        std::str::from_utf8(self.raw_name(item)).unwrap_or("�")
    }

    /// Path for an entry index (the identity stored in `selected`).
    pub fn path_of_entry(&self, e: u32) -> PathBuf {
        use std::os::unix::ffi::OsStrExt;
        match self.table.ents.get(e as usize) {
            Some(ent) => self
                .cwd
                .join(std::ffi::OsStr::from_bytes(ent.name(&self.table))),
            None => self.cwd.clone(),
        }
    }

    pub fn name_of_entry(&self, e: u32) -> &[u8] {
        self.table
            .ents
            .get(e as usize)
            .map(|ent| ent.name(&self.table))
            .unwrap_or(b"")
    }

    /// Path built from the raw entry bytes. Display text is never identity.
    pub fn path(&self, item: usize) -> PathBuf {
        use std::os::unix::ffi::OsStrExt;
        self.cwd
            .join(std::ffi::OsStr::from_bytes(self.raw_name(item)))
    }

    /// Display text that never hides an undecodable byte: invalid UTF-8 bytes
    /// are rendered as `\xNN` instead of a replacement character.
    pub fn display_name(&self, item: usize) -> String {
        let raw = self.raw_name(item);
        let mut out = String::with_capacity(raw.len());
        let mut rest = raw;
        while !rest.is_empty() {
            match std::str::from_utf8(rest) {
                Ok(s) => {
                    out.push_str(s);
                    break;
                }
                Err(e) => {
                    let (valid, bad) = rest.split_at(e.valid_up_to());
                    out.push_str(std::str::from_utf8(valid).unwrap_or(""));
                    let n = e.error_len().unwrap_or(bad.len()).min(bad.len()).max(1);
                    for b in &bad[..n] {
                        out.push_str(&format!("\\x{b:02x}"));
                    }
                    rest = &bad[n..];
                }
            }
        }
        out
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

    /// Install a fresh scan. Selection is preserved by raw entry name, so a
    /// refresh cannot silently drop a multi-selection (and a later clipboard
    /// copy cannot act on a stale subset).
    pub fn install(&mut self, table: NameTable, order: Vec<u32>) {
        let cursor_name = self
            .view
            .get(self.sel)
            .map(|&e| self.table.ents[e as usize].name(&self.table).to_vec());
        let selected_names: std::collections::HashSet<Vec<u8>> = self
            .selected
            .iter()
            .filter(|&&e| (e as usize) < self.table.ents.len())
            .map(|&e| self.table.ents[e as usize].name(&self.table).to_vec())
            .collect();
        let n = table.len();
        self.table = table;
        self.order = order;
        self.virtual_kind = None;
        self.virtual_rows.clear();
        // A rescan reuses this Tab; stale "all metadata loaded" state would
        // make the scheduler request only visible rows and a metadata-dependent
        // sort could wait forever for entries it never asks about.
        self.full_meta = false;
        self.sort_pending = false;
        self.meta.clear();
        self.meta.resize(n, Meta::default());
        self.thumbs.clear();
        self.thumbs.resize(n, ThumbState::None);
        self.media.clear();
        self.meta_cursor = 0;
        self.loaded_meta_count = 0;
        self.last_meta_resort = Instant::now();
        self.selected.clear();
        self.anchor = None;
        self.view.clear();
        self.sel = 0;
        self.scanning = false;
        self.rebuild_view();
        self.selected.clear();
        for pos in 0..self.view.len() {
            let name = self.table.ents[self.view[pos] as usize].name(&self.table);
            if selected_names.contains(name) {
                self.selected.insert(self.entry(pos));
            }
        }
        if let Some(name) = cursor_name
            && let Some(pos) = (0..self.view.len()).find(|&i| {
                self.table.ents[self.view[i] as usize].name(&self.table) == name.as_slice()
            })
        {
            self.sel = pos;
        }
        self.sel = self.sel.min(self.len().saturating_sub(1));
        if self.len() > 0 {
            self.selected.insert(self.entry(self.sel));
            self.anchor = Some(self.entry(self.sel));
        }
        self.invalidate_selected_bytes();
    }

    /// Install a virtual-location listing. The table and view machinery is the
    /// same as a local scan, but rows carry typed identity/display fields and
    /// the tab no longer pretends to be a directory under `cwd`.
    pub fn install_virtual(&mut self, kind: VirtualLocation, rows: Vec<VirtualRow>) {
        let mut table = NameTable::with_capacity(rows.len());
        for row in &rows {
            let start = table.names.len();
            let name = row.name.as_bytes();
            table.names.extend_from_slice(name);
            table.names.push(0);
            table.ents.push(millscale_io::Ent {
                off: start as u32,
                len: name.len() as u32,
                dtype: if row.is_dir {
                    millscale_io::DT_DIR
                } else {
                    millscale_io::DT_REG
                },
            });
        }
        let order: Vec<u32> = (0..rows.len() as u32).collect();
        self.install(table, order);
        self.virtual_kind = Some(kind);
        self.virtual_rows = rows;
        let n = self.virtual_rows.len();
        for (i, row) in self.virtual_rows.iter().enumerate() {
            if let Some(meta) = self.meta.get_mut(i) {
                meta.loaded = true;
                meta.size = row.size;
                meta.mtime = row.date_key;
            }
        }
        self.loaded_meta_count = n;
        self.meta_cursor = n;
        self.full_meta = true;
        self.scanning = false;
        self.err = None;
        self.sort_pending = false;
        self.resort();
    }

    /// Reset a tab for a virtual location that is waiting for its worker
    /// listing. The previous local listing is discarded; the caller bumps the
    /// generation so an in-flight scan cannot repopulate this tab.
    pub fn begin_virtual(&mut self, kind: VirtualLocation) {
        self.cwd = PathBuf::new();
        self.virtual_kind = Some(kind);
        self.virtual_rows.clear();
        self.table = NameTable::default();
        self.order.clear();
        self.view.clear();
        self.meta.clear();
        self.thumbs.clear();
        self.media.clear();
        self.preview_img = None;
        self.preview_entry = None;
        self.meta_cursor = 0;
        self.loaded_meta_count = 0;
        self.full_meta = false;
        self.sort_pending = false;
        self.scanning = true;
        self.err = None;
        self.fresh_load = true;
        self.sel = 0;
        self.selected.clear();
        self.anchor = None;
        self.scroll = 0;
        self.mode = Mode::Detailed;
        self.group_by = GroupBy::None;
        self.parent_rows = None;
        self.ancestors.clear();
        self.tree_children.clear();
        self.tree_rows.clear();
        self.invalidate_selected_bytes();
    }

    pub fn is_virtual(&self) -> bool {
        self.virtual_kind.is_some()
    }

    /// The typed row behind a visible item, if this is a virtual listing.
    pub fn virtual_row(&self, item: usize) -> Option<&VirtualRow> {
        let e = *self.view.get(item)? as usize;
        self.virtual_rows.get(e)
    }

    /// Local file that Quick Look/Properties may inspect for a virtual row.
    pub fn preview_path(&self, item: usize) -> Option<PathBuf> {
        self.virtual_row(item)?.local_path().cloned()
    }

    /// The local path a read-only preview may inspect: the virtual row's typed
    /// target for a virtual tab, or the ordinary entry path for a local one.
    pub fn source_path(&self, item: usize) -> Option<PathBuf> {
        if self.is_virtual() {
            self.preview_path(item)
        } else {
            Some(self.path(item))
        }
    }

    /// Apply the tab sort immediately after a scan. The worker's index is
    /// already name-ascending; for the default name/folders-first state a
    /// stable partition is enough and avoids a full comparison sort of large
    /// directories on the critical first-paint path.
    pub fn apply_scan_sort(&mut self) {
        if self.sort == SortKey::Name && !self.desc {
            if self.folders_first {
                let dirs: Vec<bool> = self
                    .table
                    .ents
                    .iter()
                    .map(|e| e.dtype == millscale_io::DT_DIR)
                    .collect();
                let mut front = Vec::with_capacity(self.order.len());
                let mut rest = Vec::with_capacity(self.order.len());
                for &e in &self.order {
                    if dirs[e as usize] {
                        front.push(e);
                    } else {
                        rest.push(e);
                    }
                }
                front.extend(rest);
                self.order = front;
            }
            self.rebuild_view();
        } else {
            self.resort();
        }
    }

    /// Rebuild the filtered/sorted display order. The sort pass runs over
    /// entries; the filter pass is a cheap linear scan.
    pub fn resort(&mut self) {
        self.resort_count = self.resort_count.saturating_add(1);
        let n = self.order.len();
        if n == 0 {
            self.view.clear();
            return;
        }
        if self.virtual_kind.is_some() && self.virtual_rows.len() == n {
            let rows = &self.virtual_rows;
            let key = self.sort;
            let desc = self.desc;
            let folders_first = self.folders_first;
            let order = &mut self.order;
            order.sort_unstable_by(|&a, &b| {
                let ra = &rows[a as usize];
                let rb = &rows[b as usize];
                if folders_first && ra.is_dir != rb.is_dir {
                    return rb.is_dir.cmp(&ra.is_dir);
                }
                let ord = match key {
                    SortKey::Name => cmp_ci(ra.name.as_bytes(), rb.name.as_bytes()),
                    SortKey::Size => ra.size.cmp(&rb.size),
                    SortKey::Mtime => ra.date_key.cmp(&rb.date_key),
                    SortKey::Type => cmp_ci(ra.kind_label.as_bytes(), rb.kind_label.as_bytes()),
                };
                let ord = ord.then_with(|| cmp_ci(ra.name.as_bytes(), rb.name.as_bytes()));
                if desc { ord.reverse() } else { ord }
            });
            self.rebuild_view();
            return;
        }
        let dirs: Vec<bool> = self
            .table
            .ents
            .iter()
            .map(|e| e.dtype == millscale_io::DT_DIR)
            .collect();
        let key = self.sort;
        let desc = self.desc;
        let folders_first = self.folders_first;
        let meta = &self.meta;
        let table = &self.table;
        let order = &mut self.order;
        order.sort_unstable_by(|&a, &b| {
            let da = dirs[a as usize];
            let db = dirs[b as usize];
            if folders_first && da != db {
                return db.cmp(&da);
            }
            let ord = match key {
                SortKey::Name => cmp_ci(
                    table.ents[a as usize].name(table),
                    table.ents[b as usize].name(table),
                ),
                SortKey::Size => match (
                    meta[a as usize].loaded && !meta[a as usize].err,
                    meta[b as usize].loaded && !meta[b as usize].err,
                ) {
                    (true, true) => meta[a as usize].size.cmp(&meta[b as usize].size),
                    (true, false) => std::cmp::Ordering::Less,
                    (false, true) => std::cmp::Ordering::Greater,
                    (false, false) => std::cmp::Ordering::Equal,
                },
                SortKey::Mtime => match (
                    meta[a as usize].loaded && !meta[a as usize].err,
                    meta[b as usize].loaded && !meta[b as usize].err,
                ) {
                    (true, true) => meta[a as usize].mtime.cmp(&meta[b as usize].mtime),
                    (true, false) => std::cmp::Ordering::Less,
                    (false, true) => std::cmp::Ordering::Greater,
                    (false, false) => std::cmp::Ordering::Equal,
                },
                SortKey::Type => cmp_ci(
                    extension(table.ents[a as usize].name(table)),
                    extension(table.ents[b as usize].name(table)),
                ),
            };
            let ord = ord.then_with(|| {
                cmp_ci(
                    table.ents[a as usize].name(table),
                    table.ents[b as usize].name(table),
                )
            });
            if desc { ord.reverse() } else { ord }
        });
        self.rebuild_view();
    }

    pub fn rebuild_view(&mut self) {
        let selected_name = self
            .view
            .get(self.sel)
            .map(|&e| self.table.ents[e as usize].name(&self.table).to_vec());
        let filter = self.filter.to_lowercase();
        let f = filter.as_bytes();
        let show_hidden = self.show_hidden;
        let table = &self.table;
        self.view.clear();
        self.view.reserve(self.order.len());
        for &e in &self.order {
            let name = table.ents[e as usize].name(table);
            if !show_hidden && name.first() == Some(&b'.') {
                continue;
            }
            if !f.is_empty() && !contains_ci(name, f) {
                continue;
            }
            self.view.push(e);
        }
        if self.group_by != GroupBy::None && !self.view.is_empty() {
            // Stable by group rank so the active name/size/date order is kept
            // inside each section.
            let mut keyed: Vec<(u8, u32)> =
                self.view.iter().map(|&e| (self.group_rank(e), e)).collect();
            keyed.sort_by_key(|&(rank, _)| rank);
            self.view = keyed.into_iter().map(|(_, e)| e).collect();
        }
        self.rebuild_groups();
        // Keep multi-selection only for entries that are still visible under the
        // current filter; a filtered-out entry must not inflate the selected
        // count or be silently acted on later.
        let visible: std::collections::HashSet<u32> = self.view.iter().copied().collect();
        self.selected.retain(|e| visible.contains(e));
        if let Some(name) = selected_name
            && let Some(pos) = (0..self.view.len()).find(|&i| {
                self.table.ents[self.view[i] as usize].name(&self.table) == name.as_slice()
            })
        {
            self.sel = pos;
        }
        if self.view.is_empty() {
            self.sel = 0;
            self.selected.clear();
            self.anchor = None;
        } else {
            self.sel = self.sel.min(self.view.len() - 1);
            let e = self.entry(self.sel);
            self.selected.insert(e);
            if self.anchor.is_none() {
                self.anchor = Some(e);
            }
        }
        self.invalidate_selected_bytes();
    }

    fn collect_tree(&self, dir: &std::path::Path, depth: u8, rows: &mut Vec<TreeRow>) {
        if depth > 8 {
            return;
        }
        let Some(children) = self.tree_children.get(dir) else {
            return;
        };
        for (name, dtype) in children {
            let path = dir.join(name);
            rows.push(TreeRow {
                path: path.clone(),
                name: name.clone(),
                dtype: *dtype,
                depth,
            });
            if *dtype == millscale_io::DT_DIR && self.tree_expanded.contains(&path) {
                self.collect_tree(&path, depth + 1, rows);
            }
        }
    }

    /// Rebuild the flattened tree from the visible top-level entries and any
    /// expanded, already-loaded child directories.
    pub fn rebuild_tree(&mut self) {
        self.tree_rows.clear();
        if self.mode != Mode::Tree {
            return;
        }
        let cwd = self.cwd.clone();
        let mut rows = Vec::new();
        for &e in &self.view {
            let i = e as usize;
            let name = std::str::from_utf8(self.table.ents[i].name(&self.table))
                .map(str::to_string)
                .unwrap_or_else(|_| {
                    String::from_utf8_lossy(self.table.ents[i].name(&self.table)).into_owned()
                });
            let dtype = self.table.ents[i].dtype;
            let path = cwd.join(&name);
            rows.push(TreeRow {
                path: path.clone(),
                name,
                dtype,
                depth: 0,
            });
            if dtype == millscale_io::DT_DIR && self.tree_expanded.contains(&path) {
                self.collect_tree(&path, 1, &mut rows);
            }
        }
        self.tree_rows = rows;
        self.tree_sel = self.tree_sel.min(self.tree_rows.len().saturating_sub(1));
    }

    /// Synchronise a single-selection cursor (used by plain navigation).
    pub fn select_cursor(&mut self) {
        if self.view.is_empty() {
            return;
        }
        let e = self.entry(self.sel.min(self.view.len() - 1));
        self.selected.clear();
        self.selected.insert(e);
        if self.anchor.is_none() {
            self.anchor = Some(e);
        }
        self.invalidate_selected_bytes();
    }

    /// Group rank for the current group-key mode. Lower ranks sort first.
    fn group_rank(&self, e: u32) -> u8 {
        let i = e as usize;
        let is_dir = self.table.ents[i].dtype == millscale_io::DT_DIR;
        match self.group_by {
            GroupBy::None => 0,
            GroupBy::Type => {
                if is_dir {
                    0
                } else {
                    let ext =
                        String::from_utf8_lossy(extension(self.table.ents[i].name(&self.table)))
                            .to_ascii_lowercase();
                    if matches!(
                        ext.as_str(),
                        "jpg"
                            | "jpeg"
                            | "png"
                            | "webp"
                            | "gif"
                            | "bmp"
                            | "tif"
                            | "tiff"
                            | "svg"
                            | "jxl"
                            | "avif"
                            | "heic"
                            | "heif"
                    ) {
                        1
                    } else if matches!(
                        ext.as_str(),
                        "mp4" | "mkv" | "avi" | "webm" | "mov" | "wmv" | "mpg" | "mpeg" | "ts"
                    ) {
                        2
                    } else if matches!(
                        ext.as_str(),
                        "mp3"
                            | "flac"
                            | "ogg"
                            | "opus"
                            | "m4a"
                            | "aac"
                            | "wav"
                            | "wv"
                            | "ape"
                            | "mpc"
                            | "aiff"
                    ) {
                        3
                    } else if matches!(
                        ext.as_str(),
                        "zip" | "tar" | "gz" | "bz2" | "xz" | "zst" | "7z" | "rar"
                    ) {
                        4
                    } else if matches!(
                        ext.as_str(),
                        "txt"
                            | "md"
                            | "pdf"
                            | "docx"
                            | "xlsx"
                            | "pptx"
                            | "rs"
                            | "py"
                            | "js"
                            | "ts"
                            | "sh"
                            | "c"
                            | "h"
                            | "toml"
                            | "yaml"
                            | "css"
                            | "html"
                            | "json"
                    ) {
                        5
                    } else {
                        6
                    }
                }
            }
            GroupBy::Date => {
                let m = self.meta.get(i).copied().unwrap_or_default();
                if !m.loaded {
                    5
                } else {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    let age = now.saturating_sub(m.mtime);
                    if age < 86_400 {
                        0
                    } else if age < 172_800 {
                        1
                    } else if age < 604_800 {
                        2
                    } else if age < 2_592_000 {
                        3
                    } else {
                        4
                    }
                }
            }
            GroupBy::Size => {
                let m = self.meta.get(i).copied().unwrap_or_default();
                if is_dir || !m.loaded {
                    5
                } else if m.size == 0 {
                    0
                } else if m.size < 1 << 20 {
                    1
                } else if m.size < 100 << 20 {
                    2
                } else if m.size < 1 << 30 {
                    3
                } else {
                    4
                }
            }
        }
    }

    fn group_label(&self, rank: u8) -> String {
        let s = match self.group_by {
            GroupBy::None => "All",
            GroupBy::Type => match rank {
                0 => "Folders",
                1 => "Images",
                2 => "Video",
                3 => "Audio",
                4 => "Archives",
                5 => "Documents/text",
                _ => "Other",
            },
            GroupBy::Date => match rank {
                0 => "Today",
                1 => "Yesterday",
                2 => "This week",
                3 => "This month",
                4 => "Earlier",
                _ => "Unknown",
            },
            GroupBy::Size => match rank {
                0 => "Empty",
                1 => "Small (<1 MiB)",
                2 => "Medium (<100 MiB)",
                3 => "Large (<1 GiB)",
                4 => "Huge (>=1 GiB)",
                _ => "Unknown",
            },
        };
        s.to_string()
    }

    fn rebuild_groups(&mut self) {
        self.groups.clear();
        if self.group_by == GroupBy::None {
            return;
        }
        let mut start = 0usize;
        let mut last: Option<(u8, String)> = None;
        for (i, &e) in self.view.iter().enumerate() {
            let rank = self.group_rank(e);
            let label = self.group_label(rank);
            if let Some((lr, ll)) = &last
                && (*lr != rank || *ll != label)
            {
                self.groups.push((ll.clone(), start, i - start));
                start = i;
            }
            last = Some((rank, label));
        }
        if let Some((_, ll)) = last {
            self.groups.push((ll, start, self.view.len() - start));
        }
    }

    /// Label for a group header row, or `None` when the item is inside a group.
    pub fn group_at(&self, item: usize) -> Option<&str> {
        self.groups
            .iter()
            .find(|(_, start, _)| *start == item)
            .map(|(label, _, _)| label.as_str())
    }

    pub fn invalidate_selected_bytes(&self) {
        self.selected_bytes_cached.set(None);
    }

    pub fn selected_bytes(&self) -> u64 {
        if let Some(v) = self.selected_bytes_cached.get() {
            return v;
        }
        let sum: u64 = self
            .selected
            .iter()
            .map(|&e| self.meta.get(e as usize).map(|m| m.size).unwrap_or(0))
            .sum();
        self.selected_bytes_cached.set(Some(sum));
        sum
    }

    /// Live drag preview: change the display box without touching decoded
    /// pixels or scheduling state. Existing thumbnails scale smoothly in place
    /// and no decode is submitted until the drag ends.
    pub fn set_thumb_box_preview(&mut self, w: i32, h: i32, preset: ThumbSize) {
        let w = w.clamp(crate::theme::THUMB_MIN, crate::theme::THUMB_MAX);
        let h = h.clamp(crate::theme::THUMB_MIN, crate::theme::THUMB_MAX);
        self.thumb_w = w;
        self.thumb_h = h;
        self.thumb = preset;
    }

    /// Set the settled logical image box. The nearest preset is only a label.
    /// Decoded pixels stay visible in their slots until each replacement
    /// decodes at the new native size; only the scheduling state is reset.
    pub fn set_thumb_box(&mut self, w: i32, h: i32, preset: ThumbSize) {
        let w = w.clamp(crate::theme::THUMB_MIN, crate::theme::THUMB_MAX);
        let h = h.clamp(crate::theme::THUMB_MIN, crate::theme::THUMB_MAX);
        if self.thumb_w != w || self.thumb_h != h {
            self.thumb_w = w;
            self.thumb_h = h;
            self.last_thumb_w = 0;
            self.thumbs.iter_mut().for_each(|s| *s = ThumbState::None);
            for m in self.media.values_mut() {
                m.retry_at = None;
                m.attempts = 0;
            }
        }
        self.thumb = preset;
    }

    pub fn thumb_cell(&self) -> (i32, i32) {
        ThumbSize::cell_for(self.thumb_w, self.thumb_h)
    }

    #[inline]
    pub fn media(&self, e: usize) -> Option<&EntryMedia> {
        self.media.get(&(e as u32))
    }

    /// Mutable media record, created on first use.
    pub fn media_mut(&mut self, e: usize) -> &mut EntryMedia {
        self.media.entry(e as u32).or_default()
    }

    pub fn thumb_px(&self, e: usize) -> Option<&ThumbPx> {
        self.media(e).and_then(|m| m.thumb.as_ref())
    }

    pub fn kind(&self, e: usize) -> u8 {
        self.media(e).map(|m| m.kind).unwrap_or(0)
    }

    pub fn duration_ms(&self, e: usize) -> u32 {
        self.media(e).map(|m| m.duration_ms).unwrap_or(0)
    }

    pub fn codec(&self, e: usize) -> &str {
        self.media(e).map(|m| m.codec.as_str()).unwrap_or("")
    }

    pub fn reason(&self, e: usize) -> u16 {
        self.media(e).map(|m| m.reason).unwrap_or(0)
    }

    pub fn src_dims(&self, e: usize) -> (u32, u32) {
        self.media(e).map(|m| m.src_dims).unwrap_or((0, 0))
    }
}

pub struct Pane {
    pub id: PaneId,
    pub tabs: Vec<Tab>,
    pub active: usize,
}

impl Pane {
    pub fn new(id: PaneId, tab: Tab) -> Self {
        Self {
            id,
            tabs: vec![tab],
            active: 0,
        }
    }
    #[inline]
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    #[inline]
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }
}

// ---------------------------------------------------------------- layout

#[derive(Clone, Debug)]
pub enum LayoutNode {
    Leaf(PaneId),
    H {
        a: Box<LayoutNode>,
        b: Box<LayoutNode>,
        ratio: f32,
    },
    V {
        a: Box<LayoutNode>,
        b: Box<LayoutNode>,
        ratio: f32,
    },
}

impl LayoutNode {
    pub fn from_preset(preset: LayoutPreset, ids: &[PaneId]) -> Self {
        let leaf = |i: usize| LayoutNode::Leaf(ids[i.min(ids.len() - 1)]);
        match preset {
            LayoutPreset::Single => leaf(0),
            LayoutPreset::DualH => LayoutNode::H {
                a: Box::new(leaf(0)),
                b: Box::new(leaf(1)),
                ratio: 0.5,
            },
            LayoutPreset::DualV => LayoutNode::V {
                a: Box::new(leaf(0)),
                b: Box::new(leaf(1)),
                ratio: 0.5,
            },
            LayoutPreset::Triple => LayoutNode::H {
                a: Box::new(leaf(0)),
                b: Box::new(LayoutNode::V {
                    a: Box::new(leaf(1)),
                    b: Box::new(leaf(2)),
                    ratio: 0.5,
                }),
                ratio: 0.5,
            },
            // Two rows of two. `leaves()` then yields reading order:
            // top-left, top-right, bottom-left, bottom-right.
            LayoutPreset::Quad => LayoutNode::V {
                a: Box::new(LayoutNode::H {
                    a: Box::new(leaf(0)),
                    b: Box::new(leaf(1)),
                    ratio: 0.5,
                }),
                b: Box::new(LayoutNode::H {
                    a: Box::new(leaf(2)),
                    b: Box::new(leaf(3)),
                    ratio: 0.5,
                }),
                ratio: 0.5,
            },
        }
    }

    pub fn leaves(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }
    fn collect(&self, out: &mut Vec<PaneId>) {
        match self {
            LayoutNode::Leaf(id) => out.push(*id),
            LayoutNode::H { a, b, .. } | LayoutNode::V { a, b, .. } => {
                a.collect(out);
                b.collect(out);
            }
        }
    }

    /// Arrange panes inside `area`; also returns divider hit rectangles with the
    /// path used to identify the split while dragging.
    pub fn arrange(
        &self,
        area: Rect,
        out: &mut Vec<(PaneId, Rect)>,
        divs: &mut Vec<(Rect, Vec<u8>)>,
        path: &mut Vec<u8>,
    ) {
        match self {
            LayoutNode::Leaf(id) => out.push((*id, area)),
            LayoutNode::H { a, b, ratio } => {
                // On a tiny logical area a full MIN_PANE_W floor would starve
                // the second pane (or invert the clamp). Split the available
                // width in half at worst so both panes stay positive.
                let eff_min_w = crate::theme::MIN_PANE_W.min(area.w / 2).max(1);
                let split = ((area.w as f32 * ratio).round() as i32)
                    .clamp(eff_min_w, (area.w - eff_min_w).max(eff_min_w));
                path.push(0);
                a.arrange(
                    Rect {
                        x: area.x,
                        y: area.y,
                        w: split,
                        h: area.h,
                    },
                    out,
                    divs,
                    path,
                );
                path.pop();
                path.push(1);
                b.arrange(
                    Rect {
                        x: area.x + split,
                        y: area.y,
                        w: area.w - split,
                        h: area.h,
                    },
                    out,
                    divs,
                    path,
                );
                path.pop();
                divs.push((
                    Rect {
                        x: area.x + split - 5,
                        y: area.y,
                        w: 10,
                        h: area.h,
                    },
                    path.clone(),
                ));
            }
            LayoutNode::V { a, b, ratio } => {
                let eff_min_h = crate::theme::MIN_PANE_H.min(area.h / 2).max(1);
                let split = ((area.h as f32 * ratio).round() as i32)
                    .clamp(eff_min_h, (area.h - eff_min_h).max(eff_min_h));
                path.push(0);
                a.arrange(
                    Rect {
                        x: area.x,
                        y: area.y,
                        w: area.w,
                        h: split,
                    },
                    out,
                    divs,
                    path,
                );
                path.pop();
                path.push(1);
                b.arrange(
                    Rect {
                        x: area.x,
                        y: area.y + split,
                        w: area.w,
                        h: area.h - split,
                    },
                    out,
                    divs,
                    path,
                );
                path.pop();
                divs.push((
                    Rect {
                        x: area.x,
                        y: area.y + split - 5,
                        w: area.w,
                        h: 10,
                    },
                    path.clone(),
                ));
            }
        }
    }

    pub fn apply_ratios(&mut self, ratios: &[f32], i: &mut usize) {
        match self {
            LayoutNode::Leaf(_) => {}
            LayoutNode::H { a, b, ratio } | LayoutNode::V { a, b, ratio } => {
                if let Some(r) = ratios.get(*i) {
                    *ratio = r.clamp(0.12, 0.88);
                }
                *i += 1;
                a.apply_ratios(ratios, i);
                b.apply_ratios(ratios, i);
            }
        }
    }

    pub fn collect_ratios(&self, out: &mut Vec<f32>) {
        match self {
            LayoutNode::Leaf(_) => {}
            LayoutNode::H { a, b, ratio } | LayoutNode::V { a, b, ratio } => {
                out.push(*ratio);
                a.collect_ratios(out);
                b.collect_ratios(out);
            }
        }
    }

    /// Adjust the ratio of the split at `path` given a pointer coordinate.
    pub fn drag(&mut self, path: &[u8], area: Rect, (mx, my): (i32, i32)) {
        match self {
            LayoutNode::Leaf(_) => {}
            LayoutNode::H { a, b, ratio } => {
                let eff_min_w = crate::theme::MIN_PANE_W.min(area.w / 2).max(1);
                let split = ((area.w as f32 * *ratio).round() as i32)
                    .clamp(eff_min_w, (area.w - eff_min_w).max(eff_min_w));
                if path.is_empty() {
                    let r = (mx - area.x) as f32 / area.w.max(1) as f32;
                    let lo = eff_min_w as f32 / area.w.max(1) as f32;
                    *ratio = r.clamp(lo, 1.0 - lo);
                } else if path[0] == 0 {
                    a.drag(
                        &path[1..],
                        Rect {
                            x: area.x,
                            y: area.y,
                            w: split,
                            h: area.h,
                        },
                        (mx, my),
                    );
                } else {
                    b.drag(
                        &path[1..],
                        Rect {
                            x: area.x + split,
                            y: area.y,
                            w: area.w - split,
                            h: area.h,
                        },
                        (mx, my),
                    );
                }
            }
            LayoutNode::V { a, b, ratio } => {
                let eff_min_h = crate::theme::MIN_PANE_H.min(area.h / 2).max(1);
                let split = ((area.h as f32 * *ratio).round() as i32)
                    .clamp(eff_min_h, (area.h - eff_min_h).max(eff_min_h));
                if path.is_empty() {
                    let r = (my - area.y) as f32 / area.h.max(1) as f32;
                    let lo = eff_min_h as f32 / area.h.max(1) as f32;
                    *ratio = r.clamp(lo, 1.0 - lo);
                } else if path[0] == 0 {
                    a.drag(
                        &path[1..],
                        Rect {
                            x: area.x,
                            y: area.y,
                            w: area.w,
                            h: split,
                        },
                        (mx, my),
                    );
                } else {
                    b.drag(
                        &path[1..],
                        Rect {
                            x: area.x,
                            y: area.y + split,
                            w: area.w,
                            h: area.h - split,
                        },
                        (mx, my),
                    );
                }
            }
        }
    }
}

/// Case-insensitive byte compare without allocating a folded copy.
#[inline]
/// Visual-order text for a filename/list label. Pure LTR text is returned
/// unchanged; text with RTL characters is reordered with the Unicode Bidi
/// Algorithm. Shaping (Arabic joining) is a separate step.
pub fn visual_text(text: &str) -> String {
    let bidi = unicode_bidi::BidiInfo::new(text, None);
    if !bidi.has_rtl() {
        return text.to_string();
    }
    let Some(para) = bidi.paragraphs.first() else {
        return text.to_string();
    };
    bidi.reorder_line(para, para.range.clone()).into_owned()
}

/// True when every letter in `text` is Arabic/Hebrew, so the shaped RTL path
/// can be used without mixing directional runs.
pub fn rtl_only(text: &str) -> bool {
    let mut any = false;
    for c in text.chars() {
        let u = c as u32;
        let rtl = (0x0590..=0x05FF).contains(&u) || (0x0600..=0x06FF).contains(&u);
        if rtl {
            any = true;
        } else if c.is_alphabetic() {
            return false;
        }
    }
    any
}

pub fn cmp_ci(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    // Valid UTF-8 names compare by Unicode simple lowercase, so Cyrillic,
    // Greek, accented Latin and CJK names order sensibly. Invalid UTF-8 falls
    // back to the byte-wise ASCII fold.
    if let (Ok(x), Ok(y)) = (std::str::from_utf8(a), std::str::from_utf8(b)) {
        let mut xi = x.chars().flat_map(char::to_lowercase);
        let mut yi = y.chars().flat_map(char::to_lowercase);
        loop {
            match (xi.next(), yi.next()) {
                (Some(xc), Some(yc)) => match xc.cmp(&yc) {
                    std::cmp::Ordering::Equal => {}
                    ord => return ord,
                },
                (None, None) => return std::cmp::Ordering::Equal,
                (None, Some(_)) => return std::cmp::Ordering::Less,
                (Some(_), None) => return std::cmp::Ordering::Greater,
            }
        }
    }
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

fn extension(name: &[u8]) -> &[u8] {
    match name.iter().rposition(|&b| b == b'.') {
        Some(p) if p + 1 < name.len() && p > 0 => &name[p + 1..],
        _ => b"",
    }
}

#[inline]
fn contains_ci(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > hay.len() {
        return false;
    }
    if (!hay.is_ascii() || !needle.is_ascii())
        && let (Ok(h), Ok(n)) = (std::str::from_utf8(hay), std::str::from_utf8(needle))
    {
        return h.to_lowercase().contains(&n.to_lowercase());
    }
    for i in 0..=hay.len() - needle.len() {
        if hay[i..i + needle.len()]
            .iter()
            .zip(needle)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_leaves_follow_visual_reading_order() {
        let ids = [1u64, 2, 3, 4];
        // Five presets share the pane vector; the visible pane order must be
        // deterministic for Tab cycling and destination defaults.
        assert_eq!(
            LayoutNode::from_preset(LayoutPreset::Single, &ids).leaves(),
            vec![1]
        );
        assert_eq!(
            LayoutNode::from_preset(LayoutPreset::DualH, &ids).leaves(),
            vec![1, 2]
        );
        assert_eq!(
            LayoutNode::from_preset(LayoutPreset::DualV, &ids).leaves(),
            vec![1, 2]
        );
        assert_eq!(
            LayoutNode::from_preset(LayoutPreset::Triple, &ids).leaves(),
            vec![1, 2, 3]
        );
        // Top-left, top-right, bottom-left, bottom-right.
        assert_eq!(
            LayoutNode::from_preset(LayoutPreset::Quad, &ids).leaves(),
            vec![1, 2, 3, 4]
        );
    }

    #[test]
    fn install_leaves_sparse_media_map_empty() {
        use millscale_io::dirent::Ent;
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        let n = 10_000usize;
        let mut table = NameTable::with_capacity(n);
        let mut off = 0u32;
        for i in 0..n {
            let name = format!("file{i:05}.txt");
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: millscale_io::DT_REG,
            });
            off += name.len() as u32 + 1;
        }
        t.install(table, (0..n as u32).collect());
        assert!(t.media.is_empty(), "no per-entry media may be allocated");
        assert_eq!(t.media.capacity(), 0);
        assert_eq!(t.thumbs.len(), n, "thumbnail state stays dense at 1 byte");
    }

    #[test]
    fn layout_arrange_never_produces_negative_or_overlapping_panes_on_tiny_areas() {
        let ids = [1u64, 2, 3, 4];
        for preset in [
            LayoutPreset::DualH,
            LayoutPreset::DualV,
            LayoutPreset::Triple,
            LayoutPreset::Quad,
        ] {
            for (aw, ah) in [(428, 300), (200, 150), (64, 64)] {
                let area = Rect::new(7, 11, aw, ah);
                let node = LayoutNode::from_preset(preset, &ids);
                let mut out = Vec::new();
                let mut divs = Vec::new();
                let mut path = Vec::new();
                node.arrange(area, &mut out, &mut divs, &mut path);
                assert!(!out.is_empty(), "{preset:?} {aw}x{ah}");
                let mut covered = 0;
                for (i, (_, a)) in out.iter().enumerate() {
                    assert!(a.w >= 1 && a.h >= 1, "{preset:?} {aw}x{ah}: {a:?}");
                    assert!(
                        a.x >= area.x
                            && a.y >= area.y
                            && a.right() <= area.right()
                            && a.bottom() <= area.bottom(),
                        "{preset:?} {aw}x{ah}: {a:?} escapes {area:?}"
                    );
                    covered += a.w * a.h;
                    for (_, b) in out.iter().skip(i + 1) {
                        let overlap = a.intersect(*b);
                        assert!(
                            overlap.w == 0 || overlap.h == 0,
                            "{preset:?} {aw}x{ah}: {a:?} and {b:?} overlap"
                        );
                    }
                }
                assert_eq!(
                    covered,
                    area.w * area.h,
                    "{preset:?} {aw}x{ah}: panes must partition the area"
                );
            }
        }
    }

    #[test]
    fn history_truncates_forward_entries() {
        let mut h = History::new(PathBuf::from("/a"));
        h.push(PathBuf::from("/b"));
        h.push(PathBuf::from("/c"));
        assert_eq!(h.back(), Some(PathBuf::from("/b")));
        h.push(PathBuf::from("/d"));
        assert!(!h.can_forward());
        assert_eq!(
            h.entries,
            vec![
                PathBuf::from("/a"),
                PathBuf::from("/b"),
                PathBuf::from("/d")
            ]
        );
    }

    #[test]
    fn layout_arrangement_keeps_minimums_and_paths() {
        let ids = [1u64, 2, 3, 4];
        let tree = LayoutNode::from_preset(LayoutPreset::Quad, &ids);
        let area = Rect {
            x: 0,
            y: 0,
            w: 1600,
            h: 900,
        };
        let mut panes = Vec::new();
        let mut divs = Vec::new();
        let mut path = Vec::new();
        tree.arrange(area, &mut panes, &mut divs, &mut path);
        assert_eq!(panes.len(), 4);
        assert_eq!(divs.len(), 3);
        assert_eq!(panes.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ids);
        for (_, r) in &panes {
            assert!(r.w >= crate::theme::MIN_PANE_W);
            assert!(r.h >= crate::theme::MIN_PANE_H);
        }
        assert!(divs.iter().any(|(_, p)| p.is_empty()));
        assert!(divs.iter().any(|(_, p)| p == &vec![0]));
    }

    #[test]
    fn layout_drag_clamps_ratio() {
        let ids = [1u64, 2];
        let mut tree = LayoutNode::from_preset(LayoutPreset::DualH, &ids);
        let area = Rect {
            x: 0,
            y: 0,
            w: 1000,
            h: 500,
        };
        tree.drag(&[], area, (-500, 0));
        let mut ratios = Vec::new();
        tree.collect_ratios(&mut ratios);
        assert!(ratios[0] >= 0.32 - f32::EPSILON);
        tree.drag(&[], area, (5000, 0));
        let mut ratios = Vec::new();
        tree.collect_ratios(&mut ratios);
        assert!(ratios[0] <= 0.68 + f32::EPSILON);
    }

    #[test]
    fn filter_and_hidden_are_applied_to_view_not_identity() {
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        // Build a synthetic table through the public parser-independent fields.
        use millscale_io::dirent::Ent;
        let names = ["alpha.txt", ".hidden", "beta.rs"];
        let mut off = 0u32;
        for n in names {
            t.table.names.extend_from_slice(n.as_bytes());
            t.table.names.push(0);
            t.table.ents.push(Ent {
                off,
                len: n.len() as u32,
                dtype: millscale_io::DT_REG,
            });
            off += n.len() as u32 + 1;
        }
        t.order = vec![0, 1, 2];
        t.rebuild_view();
        assert_eq!(t.len(), 2);
        assert_eq!(t.name(0), "alpha.txt");
        t.filter = "BETA".into();
        t.rebuild_view();
        assert_eq!(t.len(), 1);
        assert_eq!(t.name(0), "beta.rs");
        t.filter.clear();
        t.show_hidden = true;
        t.rebuild_view();
        assert_eq!(t.len(), 3);
    }

    #[test]
    fn selection_is_preserved_across_sort() {
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        use millscale_io::dirent::Ent;
        let names = ["c", "a", "b"];
        let mut off = 0u32;
        for n in names {
            t.table.names.extend_from_slice(n.as_bytes());
            t.table.names.push(0);
            t.table.ents.push(Ent {
                off,
                len: 1,
                dtype: millscale_io::DT_REG,
            });
            off += 2;
        }
        t.order = vec![0, 1, 2];
        t.meta = vec![Meta::default(); 3];
        t.rebuild_view();
        t.sel = 0;
        t.select_cursor();
        let selected = t.entry(0);
        t.sort = SortKey::Name;
        t.resort();
        assert_eq!(t.entry(t.sel), selected);
        assert_eq!(t.name(t.sel), "c");
        t.desc = true;
        t.resort();
        assert_eq!(t.entry(t.sel), selected);
    }

    fn table_of(names: &[&str]) -> NameTable {
        use millscale_io::dirent::Ent;
        let mut table = NameTable::default();
        let mut off = 0u32;
        for n in names {
            table.names.extend_from_slice(n.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: n.len() as u32,
                dtype: millscale_io::DT_REG,
            });
            off += n.len() as u32 + 1;
        }
        table
    }

    #[test]
    fn scan_sort_partitions_folders_while_keeping_the_worker_name_order() {
        use millscale_io::dirent::Ent;
        let mut table = NameTable::default();
        let mut off = 0u32;
        for (name, dtype) in [
            ("a-file", millscale_io::DT_REG),
            ("b-dir", millscale_io::DT_DIR),
            ("c-file", millscale_io::DT_REG),
            ("d-dir", millscale_io::DT_DIR),
        ] {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype,
            });
            off += name.len() as u32 + 1;
        }
        // Worker index is already name-ascending.
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        t.install(table, vec![0, 1, 2, 3]);
        t.apply_scan_sort();
        let names: Vec<&[u8]> = t
            .view
            .iter()
            .map(|&e| t.table.ents[e as usize].name(&t.table))
            .collect();
        assert_eq!(
            names,
            vec![
                b"b-dir".as_slice(),
                b"d-dir".as_slice(),
                b"a-file".as_slice(),
                b"c-file".as_slice()
            ]
        );
    }

    #[test]
    fn tree_view_flattens_expanded_cached_children() {
        use millscale_io::dirent::Ent;
        let mut t = Tab::new(1, PathBuf::from("/root"), false, ThumbSize::Medium);
        let mut table = NameTable::with_capacity(2);
        let mut off = 0u32;
        for (name, dtype) in [
            ("dir", millscale_io::DT_DIR),
            ("file.txt", millscale_io::DT_REG),
        ] {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype,
            });
            off += name.len() as u32 + 1;
        }
        t.install(table, (0..2).collect());
        t.meta = vec![Meta::default(); 2];
        t.mode = Mode::Tree;
        let dir = PathBuf::from("/root/dir");
        t.tree_children.insert(
            dir.clone(),
            vec![("child.txt".into(), millscale_io::DT_REG)],
        );
        t.tree_expanded.insert(dir);
        t.rebuild_tree();
        assert_eq!(t.tree_rows.len(), 3);
        assert_eq!(t.tree_rows[0].depth, 0);
        assert_eq!(t.tree_rows[1].name, "child.txt");
        assert_eq!(t.tree_rows[1].depth, 1);
    }

    #[test]
    fn pane_filter_is_unicode_case_insensitive() {
        use millscale_io::dirent::Ent;
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        let mut table = NameTable::with_capacity(3);
        let mut off = 0u32;
        for name in ["Яблоко.txt", "ёж", "plain"] {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: millscale_io::DT_REG,
            });
            off += name.len() as u32 + 1;
        }
        t.install(table, (0..3).collect());
        t.filter = "яБЛОКО".into();
        t.rebuild_view();
        assert_eq!(t.view.len(), 1);
        assert_eq!(t.display_name(0), "Яблоко.txt");
        t.filter = "ЁЖ".into();
        t.rebuild_view();
        assert_eq!(t.view.len(), 1);
        assert_eq!(t.display_name(0), "ёж");
    }

    #[test]
    fn rtl_only_distinguishes_pure_rtl_from_mixed_text() {
        assert!(rtl_only("مرحبا"));
        assert!(rtl_only("שלום"));
        assert!(!rtl_only("مرحبا.txt"));
        assert!(!rtl_only("plain"));
    }

    #[test]
    fn rtl_names_are_reordered_for_display() {
        assert_eq!(visual_text("plain.txt"), "plain.txt");
        assert_eq!(visual_text("abc שלום"), "abc םולש");
        let hebrew = visual_text("שלום.txt");
        assert_ne!(hebrew, "שלום.txt");
        assert!(hebrew.contains("txt"));
    }

    #[test]
    fn unicode_names_sort_case_insensitively() {
        use millscale_io::dirent::Ent;
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        let mut table = NameTable::with_capacity(4);
        let mut off = 0u32;
        for name in ["яблоко", "Ёлка", "ёж", "Apple"] {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: millscale_io::DT_REG,
            });
            off += name.len() as u32 + 1;
        }
        t.install(table, (0..4).collect());
        t.meta = vec![Meta::default(); 4];
        t.sort = SortKey::Name;
        t.desc = false;
        t.folders_first = false;
        t.resort();
        let names: Vec<String> = (0..t.len()).map(|i| t.display_name(i)).collect();
        assert_eq!(names, vec!["Apple", "яблоко", "ёж", "Ёлка"], "{names:?}");
    }

    #[test]
    fn folders_first_can_be_disabled_and_is_part_of_sorting() {
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        use millscale_io::dirent::Ent;
        let mut table = NameTable::default();
        let mut off = 0u32;
        for (name, dtype) in [
            ("dir", millscale_io::DT_DIR),
            ("file", millscale_io::DT_REG),
        ] {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype,
            });
            off += name.len() as u32 + 1;
        }
        t.install(table, vec![0, 1]);
        t.folders_first = true;
        t.sort = SortKey::Name;
        t.desc = false;
        t.resort();
        assert_eq!(t.name(0), "dir");
        t.folders_first = false;
        t.resort();
        assert_eq!(t.name(0), "dir"); // name order still puts dir first
        t.desc = true;
        t.resort();
        assert_eq!(t.name(0), "file");
    }

    #[test]
    fn set_thumb_box_keeps_existing_pixels_until_replacement_and_resets_state_to_none() {
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        t.install(table_of(&["a"]), vec![0]);
        {
            let m = t.media_mut(0);
            m.thumb = Some((Arc::new(vec![0xff00_0000]), 1, 1));
            m.attempts = 3;
            m.retry_at = Some(Instant::now());
        }
        t.thumbs[0] = ThumbState::Ready;
        t.set_thumb_box(240, 180, ThumbSize::Xxl);
        assert_eq!(t.thumbs[0], ThumbState::None, "decode state is requeued");
        assert!(
            t.media(0).and_then(|m| m.thumb.as_ref()).is_some(),
            "the old thumbnail stays visible until replaced"
        );
        assert_eq!((t.thumb_w, t.thumb_h), (240, 180));
        assert_eq!(t.media(0).map(|m| m.attempts), Some(0));
        assert!(t.media(0).and_then(|m| m.retry_at).is_none());
    }

    #[test]
    fn set_thumb_box_preview_leaves_thumb_states_untouched_during_drag() {
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        t.install(table_of(&["a"]), vec![0]);
        t.media_mut(0).thumb = Some((Arc::new(vec![0xff00_0000]), 1, 1));
        t.thumbs[0] = ThumbState::Ready;
        t.set_thumb_box_preview(200, 150, ThumbSize::Large);
        assert_eq!((t.thumb_w, t.thumb_h), (200, 150));
        assert_eq!(t.thumbs[0], ThumbState::Ready, "drag must not requeue");
        assert!(t.media(0).and_then(|m| m.thumb.as_ref()).is_some());
    }

    #[test]
    fn selected_bytes_cache_stays_exact_across_selection_and_meta_updates() {
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        t.install(table_of(&["a", "b", "c"]), vec![0, 1, 2]);
        for (i, m) in t.meta.iter_mut().enumerate() {
            m.loaded = true;
            m.size = (i as u64 + 1) * 10;
        }
        t.selected.clear();
        t.selected.insert(0);
        t.selected.insert(2);
        t.invalidate_selected_bytes();
        assert_eq!(t.selected_bytes(), 40);
        // Repeated reads are cached: a silent meta change is invisible until
        // something invalidates the cache.
        t.meta[0].size = 1_000;
        assert_eq!(t.selected_bytes(), 40);
        t.invalidate_selected_bytes();
        assert_eq!(t.selected_bytes(), 1_030);
        // Selection rebuilds and cursor moves keep the total exact.
        t.selected.clear();
        t.selected.insert(1);
        t.invalidate_selected_bytes();
        assert_eq!(t.selected_bytes(), 20);
        t.select_cursor();
        assert_eq!(t.selected_bytes(), t.meta[t.entry(t.sel) as usize].size);
        t.rebuild_view();
        let expected: u64 = t.selected.iter().map(|&e| t.meta[e as usize].size).sum();
        assert_eq!(t.selected_bytes(), expected);
    }

    #[test]
    fn install_to_empty_directory_clears_stale_view_without_panicking() {
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        t.install(table_of(&["a", "b"]), vec![0, 1]);
        t.sel = 1;
        t.install(NameTable::default(), Vec::new());
        assert_eq!(t.len(), 0);
        assert!(t.order.is_empty());
    }

    #[test]
    fn install_resets_metadata_sort_state_for_a_rescan() {
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        t.full_meta = true;
        t.sort_pending = true;
        t.install(table_of(&["b", "a"]), vec![0, 1]);
        assert!(!t.full_meta, "a rescan must request metadata again");
        assert!(!t.sort_pending, "a rescan clears the previous sort gate");
    }

    #[test]
    fn resort_applies_direction_and_folders_first_immediately() {
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        t.sort = SortKey::Name;
        t.desc = true;
        t.folders_first = false;
        t.install(table_of(&["a", "b"]), vec![0, 1]);
        t.resort();
        let names: Vec<&[u8]> = t
            .view
            .iter()
            .map(|&e| t.table.ents[e as usize].name(&t.table))
            .collect();
        assert_eq!(names, vec![b"b".as_slice(), b"a".as_slice()]);
    }

    #[test]
    fn install_preserves_multi_selection_by_raw_name() {
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        t.install(table_of(&["a", "b", "c"]), vec![0, 1, 2]);
        // Select b and c by entry identity.
        t.selected.clear();
        t.selected.insert(1);
        t.selected.insert(2);
        // A refresh with a different physical entry order must keep both.
        t.install(table_of(&["c", "a", "b"]), vec![0, 1, 2]);
        let mut names: Vec<String> = t
            .selected
            .iter()
            .map(|&e| String::from_utf8_lossy(t.name_of_entry(e)).to_string())
            .collect();
        names.sort();
        assert!(names.contains(&"b".to_string()));
        assert!(names.contains(&"c".to_string()));
    }

    #[test]
    fn sorting_matrix_covers_fields_directions_and_unknown_metadata() {
        use millscale_io::dirent::Ent;
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        let mut table = NameTable::default();
        let mut off = 0u32;
        let entries = [
            ("b.txt", millscale_io::DT_REG),
            ("a", millscale_io::DT_DIR),
            ("c.jpg", millscale_io::DT_REG),
            ("z", millscale_io::DT_DIR),
        ];
        for (name, dtype) in entries {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype,
            });
            off += name.len() as u32 + 1;
        }
        t.install(table, vec![0, 1, 2, 3]);
        t.meta = vec![Meta::default(); 4];
        t.meta[0] = Meta {
            loaded: true,
            size: 30,
            mtime: 3,
            ..Meta::default()
        };
        t.meta[2] = Meta {
            loaded: true,
            size: 10,
            mtime: 1,
            ..Meta::default()
        };
        // b.txt (entry 0) and c.jpg (entry 2) load; a/z metadata unknown.
        for field in [SortKey::Name, SortKey::Size, SortKey::Type, SortKey::Mtime] {
            for desc in [false, true] {
                for folders_first in [false, true] {
                    t.sort = field;
                    t.desc = desc;
                    t.folders_first = folders_first;
                    t.resort();
                    assert_eq!(t.view.len(), 4);
                    if folders_first {
                        assert_eq!(t.dtype(0), millscale_io::DT_DIR);
                        // Directories precede files regardless of direction.
                        let first_file = (0..t.len()).find(|&i| !t.is_dir(i)).unwrap();
                        assert!((0..first_file).all(|i| t.is_dir(i)));
                        assert!((first_file..t.len()).all(|i| !t.is_dir(i)));
                    }
                }
            }
        }
    }

    #[test]
    fn group_by_respects_filter_and_sort_direction() {
        use millscale_io::dirent::Ent;
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        let mut table = NameTable::with_capacity(6);
        let mut off = 0u32;
        for name in ["a.png", "b.png", "c.txt", "d.zip", "e.txt", "f.png"] {
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: millscale_io::DT_REG,
            });
            off += name.len() as u32 + 1;
        }
        t.install(table, (0..6).collect());
        t.meta = vec![Meta::default(); 6];
        t.group_by = GroupBy::Type;
        t.sort = SortKey::Name;
        t.desc = true;
        t.resort();
        let images = t.groups.iter().find(|(l, _, _)| l == "Images").unwrap();
        let names: Vec<String> = (images.1..images.1 + images.2)
            .map(|i| t.display_name(i))
            .collect();
        assert_eq!(names, vec!["f.png", "b.png", "a.png"], "{names:?}");

        t.filter = "b.png".into();
        t.rebuild_view();
        assert_eq!(t.view.len(), 1);
        assert_eq!(t.groups.len(), 1);
        assert_eq!(t.groups[0].0, "Images");
        assert_eq!(t.group_at(0), Some("Images"));

        t.filter = "missing".into();
        t.rebuild_view();
        assert!(t.view.is_empty());
        assert!(t.groups.is_empty());
    }

    #[test]
    fn groups_one_hundred_thousand_entries_by_type_and_size() {
        use millscale_io::dirent::Ent;
        use std::time::Instant;
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        let mut table = NameTable::with_capacity(100_000);
        let mut off = 0u32;
        let exts = ["txt", "png", "mp3", "zip"];
        for i in 0..100_000u32 {
            let name = format!("file{i:06}.{}", exts[i as usize % exts.len()]);
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: millscale_io::DT_REG,
            });
            off += name.len() as u32 + 1;
        }
        t.install(table, (0..100_000).collect());
        t.meta = vec![Meta::default(); 100_000];
        t.sort = SortKey::Name;
        t.group_by = GroupBy::Type;
        let start = Instant::now();
        t.resort();
        let elapsed = start.elapsed();
        assert_eq!(t.view.len(), 100_000);
        assert!(t.groups.len() >= 4, "{:?}", t.groups);
        assert!(elapsed.as_secs_f64() < 5.0, "group-by took {elapsed:?}");
        // Within the Images section the Name sort is preserved.
        let images = t.groups.iter().find(|(l, _, _)| l == "Images").unwrap();
        assert!(t.display_name(images.1) < t.display_name(images.1 + 1));
        t.group_by = GroupBy::Size;
        t.resort();
        assert_eq!(t.view.len(), 100_000);
        assert_eq!(
            t.groups.len(),
            1,
            "unloaded size metadata is one Unknown section"
        );
    }

    #[test]
    fn sorts_one_hundred_thousand_synthetic_entries() {
        use millscale_io::dirent::Ent;
        let mut t = Tab::new(1, PathBuf::from("/"), false, ThumbSize::Medium);
        let mut table = NameTable::with_capacity(100_000);
        let mut off = 0u32;
        for i in 0..100_000u32 {
            let name = format!("file{i:06}.txt");
            table.names.extend_from_slice(name.as_bytes());
            table.names.push(0);
            table.ents.push(Ent {
                off,
                len: name.len() as u32,
                dtype: millscale_io::DT_REG,
            });
            off += name.len() as u32 + 1;
        }
        let order: Vec<u32> = (0..100_000).collect();
        t.install(table, order);
        t.meta = vec![Meta::default(); 100_000];
        // Force metadata-independent sorting over the entire listing.
        for field in [SortKey::Name, SortKey::Size, SortKey::Type, SortKey::Mtime] {
            t.sort = field;
            t.desc = field == SortKey::Size;
            t.folders_first = field != SortKey::Type;
            t.resort();
            assert_eq!(t.view.len(), 100_000);
        }
    }
}
