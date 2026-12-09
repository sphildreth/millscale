//! Bounded recursive find and content search (MS-115, ADR 0016).
//!
//! One explicit user action starts one worker run. The walk is depth-first,
//! cancellable between entries and content chunks, and streams bounded batches to
//! the UI. Nothing here runs on the UI thread, nothing is persisted, and symbolic
//! links are never followed. See [`crate::app`] for the overlay that consumes
//! [`Event`]s and `design/adr/0016-bounded-recursive-search.md` for the contract.

use std::fs;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

use millscale_index::fold_name;

/// Retained hits before a run stops and reports `truncated`.
pub const MAX_HITS: usize = 5_000;
/// Entries inspected before a run stops and reports `truncated`.
pub const MAX_VISITED: u64 = 2_000_000;
/// Wall-clock budget for one run.
pub const MAX_SECS: f64 = 60.0;
/// Directory nesting depth; deeper directories are not descended.
pub const MAX_DEPTH: usize = 64;
/// Default cap for a file whose contents are read. Large files are skipped and
/// counted; the Advanced max-size filter raises this up to [`HARD_MAX_FILE`].
pub const DEFAULT_MAX_FILE: u64 = 8 * 1024 * 1024;
/// Absolute ceiling for content reads, whatever the size filter says.
pub const HARD_MAX_FILE: u64 = 64 * 1024 * 1024;
/// Read chunk size. One buffer is reused for every file.
pub const CHUNK: usize = 64 * 1024;
/// Snippet/line text shown per content hit.
pub const MAX_SNIPPET: usize = 4 * 1024;
/// Matching lines counted and reported per file; the file is then not read further.
pub const MAX_LINES_PER_FILE: u32 = 20;
/// Hits per batch.
pub const BATCH_HITS: usize = 64;
/// Maximum delay before a non-empty batch is sent.
pub const BATCH_MS: u64 = 100;
/// Progress is sent at least this often while the walk continues.
pub const PROGRESS_MS: u64 = 250;
/// Maximum length of a user-supplied pattern (matches `MAX_EDIT_CHARS`).
pub const MAX_PATTERN: usize = 4096;
/// Maximum number of extension filters honoured.
pub const MAX_TYPES: usize = 64;

/// Tunable limits. Production uses [`Limits::default`]; tests shrink them so
/// truncation, depth and cancellation are exercised quickly.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_hits: usize,
    pub max_visited: u64,
    pub max_secs: f64,
    pub max_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_hits: MAX_HITS,
            max_visited: MAX_VISITED,
            max_secs: MAX_SECS,
            max_depth: MAX_DEPTH,
        }
    }
}

/// What the user asked for. `name` is the only name/path criterion: when
/// [`Query::match_path`] is set it is matched against the full path instead of the
/// file name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub root: PathBuf,
    /// Name pattern. A pattern containing `*` or `?` is a glob over the whole name;
    /// otherwise it is a substring. Ignored when empty.
    pub name: String,
    /// Content pattern, a substring matched per line. Ignored when empty.
    pub content: String,
    /// Simple mode searches name **or** content: a name hit survives a file whose
    /// content could not be read or did not match. Advanced mode requires every
    /// supplied criterion, so a content miss excludes the file.
    pub content_optional: bool,
    /// Comma/space separated extensions, with or without a leading dot.
    pub types: String,
    /// Result size filter, KiB. Applies to files.
    pub min_kib: u64,
    /// Result size filter, KiB. `0` means unbounded (content reads still stop at
    /// [`DEFAULT_MAX_FILE`]). Also raises the content read cap up to
    /// [`HARD_MAX_FILE`] when set.
    pub max_kib: u64,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub match_path: bool,
    pub include_dirs: bool,
    pub include_hidden: bool,
    pub recursive: bool,
    /// Do not descend into directories on a different device. Default `true`.
    pub same_filesystem: bool,
}

impl Query {
    /// Cheap validation; no filesystem access (that belongs to the worker).
    pub fn validate(&self) -> Result<(), String> {
        if self.root.as_os_str().is_empty() {
            return Err("Choose a folder to search".into());
        }
        if self.name.trim().is_empty() && self.content.trim().is_empty() {
            return Err("Enter a name, path or content term".into());
        }
        if self.name.len() > MAX_PATTERN || self.content.len() > MAX_PATTERN {
            return Err(format!("Patterns are limited to {MAX_PATTERN} characters"));
        }
        if self.max_kib > 0 && self.min_kib > self.max_kib {
            return Err("Minimum size is larger than maximum size".into());
        }
        if self.whole_word && self.content.trim().is_empty() {
            return Err("Whole word requires a content term".into());
        }
        Ok(())
    }

    /// Cap for reading a file's contents, in bytes.
    pub fn content_read_cap(&self) -> u64 {
        if self.max_kib == 0 {
            DEFAULT_MAX_FILE
        } else {
            self.max_kib.saturating_mul(1024).clamp(1, HARD_MAX_FILE)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentMatch {
    /// 1-based line number of the first matching line.
    pub line: u64,
    /// The first matching line, lossily decoded and bounded to [`MAX_SNIPPET`].
    pub snippet: String,
    /// Matching lines in this file, capped at [`MAX_LINES_PER_FILE`].
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    /// Seconds since the Unix epoch; `0` when metadata was unavailable.
    pub mtime: i64,
    /// The name criterion matched (against the name, or the path in path mode).
    pub name_match: bool,
    /// The name criterion matched against the full path.
    pub path_match: bool,
    pub content: Option<ContentMatch>,
}

impl Hit {
    /// Display path with invalid UTF-8 bytes escaped as `\xNN`, so an
    /// undecodable name is never silently replaced.
    pub fn display_path(&self) -> String {
        escape_bytes(self.path.as_os_str().as_bytes())
    }

    pub fn file_name(&self) -> String {
        let name = self
            .path
            .file_name()
            .map(|n| n.as_bytes())
            .unwrap_or_else(|| self.path.as_os_str().as_bytes());
        escape_bytes(name)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub visited: u64,
    pub unreadable: u64,
    pub too_large: u64,
    pub binary: u64,
    pub depth_limited: u64,
    pub crossed_filesystems: u64,
}

#[derive(Clone, Debug)]
pub struct Summary {
    pub hits: usize,
    pub progress: Progress,
    pub cancelled: bool,
    pub truncated: bool,
    /// Which bound stopped the run, if any.
    pub limit: Option<&'static str>,
    pub elapsed_ms: f64,
    /// Set instead of `Event::Done` when the run could not start.
    pub error: Option<String>,
}

#[derive(Debug)]
pub enum Event {
    Batch { hits: Vec<Hit>, progress: Progress },
    Progress(Progress),
    Done(Summary),
    Failed(String),
}

/// Run one search on the current thread. Workers only: this blocks until the walk
/// finishes, is cancelled or the receiver is dropped.
pub fn run(query: Query, cancel: &AtomicBool, wake: impl Fn(), tx: SyncSender<Event>) {
    let mut send = |event: Event| {
        let ok = tx.send(event).is_ok();
        if ok {
            wake();
        }
        ok
    };
    run_with(query, cancel, &mut send, Limits::default());
}

/// Blocking convenience for tests: collect every hit and the final summary
/// without a UI. Uses an unbounded channel, so it cannot block on a missing
/// consumer.
pub fn run_to_completion(query: Query, cancel: &AtomicBool, limits: Limits) -> (Vec<Hit>, Summary) {
    let mut hits = Vec::new();
    let mut summary = None;
    {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut send = |event: Event| tx.send(event).is_ok();
        run_with(query, cancel, &mut send, limits);
        drop(tx);
        for event in rx {
            match event {
                Event::Batch { hits: h, .. } => hits.extend(h),
                Event::Done(s) => summary = Some(s),
                Event::Failed(e) => {
                    summary = Some(Summary {
                        hits: hits.len(),
                        progress: Progress::default(),
                        cancelled: false,
                        truncated: false,
                        limit: None,
                        elapsed_ms: 0.0,
                        error: Some(e),
                    });
                }
                Event::Progress(_) => {}
            }
        }
    }
    (
        hits,
        summary.unwrap_or(Summary {
            hits: 0,
            progress: Progress::default(),
            cancelled: false,
            truncated: false,
            limit: None,
            elapsed_ms: 0.0,
            error: None,
        }),
    )
}

// ------------------------------------------------------------------ prepared matcher

struct Prepared {
    name: Vec<u8>,
    content: Vec<u8>,
    types: Vec<Vec<u8>>,
    use_glob: bool,
    case_sensitive: bool,
    whole_word: bool,
    match_path: bool,
    include_dirs: bool,
    include_hidden: bool,
    recursive: bool,
    same_filesystem: bool,
    min_bytes: u64,
    max_bytes: u64,
    content_is_set: bool,
    content_optional: bool,
    read_cap: u64,
}

impl Prepared {
    fn new(query: &Query) -> Self {
        let raw_name = query.name.as_bytes();
        let raw_content = query.content.as_bytes();
        let case_sensitive = query.case_sensitive;
        let fold = |bytes: &[u8]| -> Vec<u8> {
            if case_sensitive {
                bytes.to_vec()
            } else {
                let mut out = Vec::with_capacity(bytes.len());
                fold_name(bytes, &mut out);
                out
            }
        };
        let types = query
            .types
            .split([',', ' ', '\t', ';'])
            .map(|t| t.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|t| !t.is_empty() && t.len() <= 32)
            .take(MAX_TYPES)
            .map(|t| t.into_bytes())
            .collect();
        Self {
            name: fold(raw_name),
            content: fold(raw_content),
            types,
            use_glob: raw_name.contains(&b'*') || raw_name.contains(&b'?'),
            case_sensitive,
            whole_word: query.whole_word,
            match_path: query.match_path,
            include_dirs: query.include_dirs,
            include_hidden: query.include_hidden,
            recursive: query.recursive,
            same_filesystem: query.same_filesystem,
            min_bytes: query.min_kib.saturating_mul(1024),
            max_bytes: query.max_kib.saturating_mul(1024),
            content_is_set: !query.content.trim().is_empty(),
            content_optional: query.content_optional,
            read_cap: query.content_read_cap(),
        }
    }

    fn name_is_set(&self) -> bool {
        !self.name.is_empty()
    }

    fn types_allow(&self, name: &[u8]) -> bool {
        if self.types.is_empty() {
            return true;
        }
        let ext = match name.iter().rposition(|&b| b == b'.') {
            Some(p) if p + 1 < name.len() && p > 0 => &name[p + 1..],
            _ => return false,
        };
        self.types.iter().any(|t| {
            t.len() == ext.len() && t.iter().zip(ext).all(|(a, b)| a.eq_ignore_ascii_case(b))
        })
    }

    fn size_allow(&self, size: u64) -> bool {
        size >= self.min_bytes && (self.max_bytes == 0 || size <= self.max_bytes)
    }

    /// `hay` must already be folded when the query is case-insensitive.
    fn name_matches(&self, hay: &[u8]) -> bool {
        if self.name.is_empty() {
            return true;
        }
        if self.use_glob {
            glob_match(&self.name, hay, self.case_sensitive)
        } else {
            contains(hay, &self.name)
        }
    }
}

// ------------------------------------------------------------------ walk

struct Walker<'a, S: FnMut(Event) -> bool> {
    prepared: Prepared,
    cancel: &'a AtomicBool,
    limits: Limits,
    started: Instant,
    progress: Progress,
    hits: usize,
    pending: Vec<Hit>,
    last_send: Instant,
    last_progress: Instant,
    send: &'a mut S,
    done: bool,
    truncated: bool,
    limit: Option<&'static str>,
    root_dev: Option<u64>,
    fold_buf: Vec<u8>,
    chunk: Vec<u8>,
}

impl<S: FnMut(Event) -> bool> Walker<'_, S> {
    fn flush_hits(&mut self, force: bool) -> bool {
        if self.pending.is_empty() {
            return true;
        }
        if !force
            && self.pending.len() < BATCH_HITS
            && self.last_send.elapsed() < Duration::from_millis(BATCH_MS)
        {
            return true;
        }
        let hits = std::mem::take(&mut self.pending);
        self.last_send = Instant::now();
        (self.send)(Event::Batch {
            hits,
            progress: self.progress,
        })
    }

    /// Send a progress-only update when one is due. Returns `false` only when
    /// the receiver is gone.
    fn progress_tick(&mut self) -> bool {
        if self.last_progress.elapsed() < Duration::from_millis(PROGRESS_MS) {
            return true;
        }
        self.last_progress = Instant::now();
        (self.send)(Event::Progress(self.progress))
    }

    fn stop(&mut self, limit: &'static str) {
        self.done = true;
        self.truncated = true;
        self.limit = Some(limit);
    }

    /// Evaluate one entry (or the root, when it is a file). `metadata` is passed
    /// only when the caller already needed it; otherwise it is fetched lazily.
    fn consider(
        &mut self,
        path: &Path,
        name: &[u8],
        is_dir: bool,
        is_symlink: bool,
        metadata: Option<&fs::Metadata>,
    ) {
        if self.done {
            return;
        }
        if !self.prepared.name_is_set() && !self.prepared.content_is_set {
            return;
        }
        let name_hay: Vec<u8> = if self.prepared.match_path {
            let mut raw = path.as_os_str().as_bytes().to_vec();
            if !self.prepared.case_sensitive {
                let mut folded = Vec::with_capacity(raw.len());
                fold_name(&raw, &mut folded);
                raw = folded;
            }
            raw
        } else if self.prepared.case_sensitive {
            name.to_vec()
        } else {
            let mut folded = std::mem::take(&mut self.fold_buf);
            folded.clear();
            fold_name(name, &mut folded);
            folded
        };

        let name_ok = self.prepared.name_matches(&name_hay);
        if !self.prepared.match_path {
            self.fold_buf = name_hay;
        }

        // Simple mode is name OR content, so a content search must still inspect
        // a file whose name does not match. Advanced mode ANDs its criteria and
        // keeps the name requirement.
        if !name_ok && !(self.prepared.content_is_set && self.prepared.content_optional) {
            return;
        }
        if is_symlink {
            // A link is a result by name only: never read its target, never
            // descend through it and never let it satisfy a content criterion.
            if !name_ok
                || is_dir
                || self.prepared.content_is_set
                || !self.prepared.name_is_set()
                || !self.prepared.types_allow(name)
            {
                return;
            }
            let meta = fs::symlink_metadata(path).ok();
            self.push_hit(path, false, meta, true, self.prepared.match_path, None);
            return;
        }
        if is_dir {
            if !name_ok
                || !self.prepared.include_dirs
                || self.prepared.content_is_set
                || !self.prepared.types.is_empty()
            {
                return;
            }
            if !self.prepared.name_is_set() {
                return;
            }
            let meta = metadata
                .cloned()
                .or_else(|| fs::symlink_metadata(path).ok());
            self.push_hit(path, true, meta, true, false, None);
            return;
        }

        let needs_meta = self.prepared.content_is_set
            || !self.prepared.types.is_empty()
            || self.prepared.min_bytes > 0
            || self.prepared.max_bytes > 0;
        let meta = if needs_meta {
            metadata
                .cloned()
                .or_else(|| fs::symlink_metadata(path).ok())
        } else {
            None
        };
        if let Some(meta) = &meta
            && (!self.prepared.types_allow(name) || !self.prepared.size_allow(meta.len()))
        {
            return;
        }
        if meta.is_none() && (!self.prepared.types.is_empty() || self.prepared.min_bytes > 0) {
            self.progress.unreadable += 1;
            return;
        }

        // In simple OR mode a name hit is already a result; do not read its
        // contents just to decorate the row. This keeps a content search cheap
        // when the query is also a common file name.
        let content =
            if self.prepared.content_is_set && !(self.prepared.content_optional && name_ok) {
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                if size > self.prepared.read_cap {
                    self.progress.too_large += 1;
                    return;
                }
                match self.scan_content(path) {
                    ContentOutcome::Match(m) => Some(m),
                    ContentOutcome::NoMatch => {
                        if self.prepared.content_optional && self.prepared.name_is_set() {
                            None
                        } else {
                            return;
                        }
                    }
                    ContentOutcome::Binary => {
                        self.progress.binary += 1;
                        if !(self.prepared.content_optional && self.prepared.name_is_set()) {
                            return;
                        }
                        None
                    }
                    ContentOutcome::TooLarge => {
                        self.progress.too_large += 1;
                        if !(self.prepared.content_optional && self.prepared.name_is_set()) {
                            return;
                        }
                        None
                    }
                    ContentOutcome::Cancelled => return,
                    ContentOutcome::Error => {
                        self.progress.unreadable += 1;
                        if !(self.prepared.content_optional && self.prepared.name_is_set()) {
                            return;
                        }
                        None
                    }
                }
            } else {
                None
            };
        if content.is_none() && !name_ok {
            return;
        }
        let meta = meta.or_else(|| fs::symlink_metadata(path).ok());
        self.push_hit(
            path,
            false,
            meta,
            name_ok,
            self.prepared.match_path,
            content,
        );
    }

    fn push_hit(
        &mut self,
        path: &Path,
        is_dir: bool,
        meta: Option<fs::Metadata>,
        name_match: bool,
        path_match: bool,
        content: Option<ContentMatch>,
    ) {
        let (size, mtime) = meta
            .as_ref()
            .map(|m| (m.len(), m.mtime()))
            .unwrap_or((0, 0));
        self.pending.push(Hit {
            path: path.to_path_buf(),
            is_dir,
            size,
            mtime,
            name_match,
            path_match,
            content,
        });
        self.hits += 1;
        if self.hits >= self.limits.max_hits {
            self.stop("result limit");
        }
        if !self.flush_hits(false) {
            self.done = true;
        }
    }

    fn scan_content(&mut self, path: &Path) -> ContentOutcome {
        let mut file = match fs::File::open(path) {
            Ok(f) => f,
            Err(_) => return ContentOutcome::Error,
        };
        if self.chunk.is_empty() {
            self.chunk = vec![0u8; CHUNK];
        }
        let mut line_no: u64 = 1;
        let mut line: Vec<u8> = Vec::with_capacity(256);
        let mut line_overflow = false;
        let mut line_matched = false;
        let mut first: Option<(u64, String)> = None;
        let mut count: u32 = 0;
        let mut read_total: u64 = 0;
        let mut first_chunk = true;
        let mut fold: Vec<u8> = Vec::with_capacity(256);

        loop {
            if self.cancel.load(Ordering::Relaxed) || self.done {
                return ContentOutcome::Cancelled;
            }
            let n = match file.read(&mut self.chunk) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return ContentOutcome::Error,
            };
            read_total += n as u64;
            if read_total > self.prepared.read_cap {
                return ContentOutcome::TooLarge;
            }
            if first_chunk {
                first_chunk = false;
                if self.chunk[..n.min(8192)].contains(&0) {
                    return ContentOutcome::Binary;
                }
            }
            let mut start = 0usize;
            while start < n {
                let end = match self.chunk[start..n].iter().position(|&b| b == b'\n') {
                    Some(p) => start + p,
                    None => n,
                };
                let segment = &self.chunk[start..end];
                let has_newline = end < n;
                if !line_matched {
                    if line_overflow {
                        // A line longer than the snippet window is matched in
                        // bounded segments; a pattern spanning two segments is
                        // deliberately not reconstructed.
                        if self.line_matches(segment, &mut fold) {
                            count += 1;
                            if first.is_none() {
                                first = Some((line_no, snippet(segment)));
                            }
                            line_matched = !has_newline;
                        }
                    } else {
                        let room = MAX_SNIPPET.saturating_sub(line.len());
                        let take = segment.len().min(room);
                        line.extend_from_slice(&segment[..take]);
                        if take < segment.len() {
                            line_overflow = true;
                            if self.line_matches(&line, &mut fold) {
                                count += 1;
                                first.get_or_insert_with(|| (line_no, snippet(&line)));
                                line_matched = !has_newline;
                            }
                        }
                    }
                }
                if has_newline {
                    if !line_matched && !line_overflow && self.line_matches(&line, &mut fold) {
                        count += 1;
                        first.get_or_insert_with(|| (line_no, snippet(&line)));
                    }
                    line_no += 1;
                    line.clear();
                    line_overflow = false;
                    line_matched = false;
                    if count >= MAX_LINES_PER_FILE {
                        break;
                    }
                }
                start = end + if has_newline { 1 } else { 0 };
                if end == n {
                    break;
                }
            }
            if count >= MAX_LINES_PER_FILE {
                break;
            }
            if self.cancel.load(Ordering::Relaxed) {
                return ContentOutcome::Cancelled;
            }
        }
        if !line_matched
            && !line_overflow
            && !line.is_empty()
            && self.line_matches(&line, &mut fold)
        {
            count += 1;
            first.get_or_insert_with(|| (line_no, snippet(&line)));
        }
        match first {
            Some((line, snippet)) => ContentOutcome::Match(ContentMatch {
                line,
                snippet,
                count: count.max(1),
            }),
            None => ContentOutcome::NoMatch,
        }
    }

    fn line_matches(&self, line: &[u8], fold: &mut Vec<u8>) -> bool {
        if self.prepared.content.is_empty() {
            return false;
        }
        if self.prepared.case_sensitive {
            return contains_word(line, &self.prepared.content, true, self.prepared.whole_word);
        }
        fold.clear();
        fold_name(line, fold);
        contains_word(
            fold,
            &self.prepared.content,
            false,
            self.prepared.whole_word,
        )
    }
}

enum ContentOutcome {
    Match(ContentMatch),
    NoMatch,
    Binary,
    TooLarge,
    Cancelled,
    Error,
}

/// Internal engine: the sender is a closure so tests and the bench can collect
/// events without spawning a thread or using a bounded channel.
fn run_with<S: FnMut(Event) -> bool>(
    query: Query,
    cancel: &AtomicBool,
    send: &mut S,
    limits: Limits,
) {
    let started = Instant::now();
    if cancel.load(Ordering::Relaxed) {
        let _ = send(Event::Done(Summary {
            hits: 0,
            progress: Progress::default(),
            cancelled: true,
            truncated: false,
            limit: None,
            elapsed_ms: 0.0,
            error: None,
        }));
        return;
    }
    if let Err(e) = query.validate() {
        let _ = send(Event::Failed(e));
        return;
    }
    let root = query.root.clone();
    let root_meta = match fs::metadata(&root) {
        Ok(m) => m,
        Err(e) => {
            let _ = send(Event::Failed(format!("{}: {e}", root.display())));
            return;
        }
    };
    let root_dev = Some(root_meta.dev());
    let prepared = Prepared::new(&query);
    let mut walker = Walker {
        prepared,
        cancel,
        limits,
        started,
        progress: Progress::default(),
        hits: 0,
        pending: Vec::new(),
        last_send: Instant::now(),
        last_progress: Instant::now(),
        send,
        done: false,
        truncated: false,
        limit: None,
        root_dev,
        fold_buf: Vec::new(),
        chunk: Vec::new(),
    };

    if root_meta.is_file() {
        let name = root.file_name().map(|n| n.as_bytes()).unwrap_or_default();
        walker.progress.visited = 1;
        walker.consider(&root, name, false, false, Some(&root_meta));
    } else if root_meta.is_dir() {
        walk(&mut walker, &root);
    } else {
        let _ = (walker.send)(Event::Failed(format!(
            "{} is not a regular file or directory",
            root.display()
        )));
        return;
    }

    let summary = Summary {
        hits: walker.hits,
        progress: walker.progress,
        cancelled: !walker.done && cancel.load(Ordering::Relaxed),
        truncated: walker.truncated,
        limit: walker.limit,
        elapsed_ms: walker.started.elapsed().as_secs_f64() * 1000.0,
        error: None,
    };
    let _ = walker.flush_hits(true);
    let _ = (walker.send)(Event::Done(summary));
}

fn walk<S: FnMut(Event) -> bool>(walker: &mut Walker<'_, S>, root: &Path) {
    // `(directory, depth)` pairs. Keeping the path in the stack preserves raw
    // bytes; `PathBuf` never converts through a lossy string.
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    let mut since_check = 0u32;
    while let Some((dir, depth)) = stack.pop() {
        if walker.cancel.load(Ordering::Relaxed) {
            break;
        }
        if walker.done {
            break;
        }
        if walker.started.elapsed().as_secs_f64() >= walker.limits.max_secs {
            walker.stop("time limit");
            break;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => {
                walker.progress.unreadable += 1;
                continue;
            }
        };
        for entry in entries {
            if walker.done {
                break;
            }
            if walker.cancel.load(Ordering::Relaxed) {
                break;
            }
            since_check += 1;
            if since_check >= 256 {
                since_check = 0;
                if walker.started.elapsed().as_secs_f64() >= walker.limits.max_secs {
                    walker.stop("time limit");
                    break;
                }
                if !walker.progress_tick() {
                    walker.done = true;
                    break;
                }
            }
            let entry = match entry {
                Ok(e) => e,
                Err(_) => {
                    walker.progress.unreadable += 1;
                    continue;
                }
            };
            walker.progress.visited += 1;
            if walker.progress.visited > walker.limits.max_visited {
                walker.stop("entry limit");
                break;
            }
            let file_type = match entry.file_type() {
                Ok(t) => t,
                Err(_) => {
                    walker.progress.unreadable += 1;
                    continue;
                }
            };
            let name = entry.file_name();
            let name_bytes = name.as_bytes();
            if !walker.prepared.include_hidden && name_bytes.first() == Some(&b'.') {
                continue;
            }
            if file_type.is_symlink() {
                // A symlink is matched by name but never opened or traversed.
                walker.consider(&entry.path(), name_bytes, false, true, None);
                continue;
            }
            if file_type.is_dir() {
                let mut descend = walker.prepared.recursive;
                if descend {
                    if depth >= walker.limits.max_depth {
                        walker.progress.depth_limited += 1;
                        descend = false;
                    } else if walker.prepared.same_filesystem {
                        match entry.metadata() {
                            Ok(meta) => {
                                if Some(meta.dev()) != walker.root_dev {
                                    walker.progress.crossed_filesystems += 1;
                                    descend = false;
                                }
                            }
                            Err(_) => walker.progress.unreadable += 1,
                        }
                    }
                }
                walker.consider(&entry.path(), name_bytes, true, false, None);
                if descend && !walker.done {
                    stack.push((entry.path(), depth + 1));
                }
                if !walker.progress_tick() {
                    walker.done = true;
                    break;
                }
            } else if file_type.is_file() {
                walker.consider(&entry.path(), name_bytes, false, false, None);
                if !walker.progress_tick() {
                    walker.done = true;
                    break;
                }
            }
        }
    }
}

// ------------------------------------------------------------------ matching

/// Plain byte substring.
fn contains(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > hay.len() {
        return false;
    }
    // Short needles dominate real queries; the skip table only pays off for
    // longer ones.
    if needle.len() >= 3 {
        let mut skip = [needle.len(); 256];
        for (i, &b) in needle[..needle.len() - 1].iter().enumerate() {
            skip[b as usize] = needle.len() - 1 - i;
        }
        let mut i = 0;
        while i + needle.len() <= hay.len() {
            let last = i + needle.len() - 1;
            if hay[last] == needle[needle.len() - 1] && &hay[i..i + needle.len()] == needle {
                return true;
            }
            i += skip[hay[last] as usize].max(1);
        }
        return false;
    }
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Substring with optional word boundaries. Boundaries are ASCII-alphanumeric or
/// `_` on either side; bytes >= 0x80 count as word characters.
fn contains_word(hay: &[u8], needle: &[u8], case_sensitive: bool, whole_word: bool) -> bool {
    if needle.is_empty() {
        return false;
    }
    if !whole_word {
        return contains(hay, needle);
    }
    let mut from = 0usize;
    while from + needle.len() <= hay.len() {
        let Some(rel) = find(&hay[from..], needle, case_sensitive) else {
            return false;
        };
        let at = from + rel;
        let before_ok = at == 0 || !is_word_byte(hay[at - 1]);
        let after = at + needle.len();
        let after_ok = after >= hay.len() || !is_word_byte(hay[after]);
        if before_ok && after_ok {
            return true;
        }
        from = at + 1;
    }
    false
}

fn find(hay: &[u8], needle: &[u8], case_sensitive: bool) -> Option<usize> {
    if case_sensitive {
        return hay.windows(needle.len()).position(|w| w == needle);
    }
    (0..=hay.len().saturating_sub(needle.len())).find(|&i| {
        hay[i..i + needle.len()]
            .iter()
            .zip(needle)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
    })
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

fn eq_byte(a: u8, b: u8, case_sensitive: bool) -> bool {
    if case_sensitive {
        a == b
    } else {
        a.eq_ignore_ascii_case(&b)
    }
}

/// Iterative glob over the whole input: `*` matches any bytes, `?` one byte.
fn glob_match(pattern: &[u8], hay: &[u8], case_sensitive: bool) -> bool {
    let (mut p, mut h) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut mark = 0usize;
    while h < hay.len() {
        if p < pattern.len() && (pattern[p] == b'?' || eq_byte(pattern[p], hay[h], case_sensitive))
        {
            p += 1;
            h += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some(p);
            p += 1;
            mark = h;
        } else if let Some(s) = star {
            p = s + 1;
            mark += 1;
            h = mark;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }
    p == pattern.len()
}

fn snippet(line: &[u8]) -> String {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let take = line.len().min(MAX_SNIPPET);
    let decoded = String::from_utf8_lossy(&line[..take]);
    if take < line.len() {
        format!("{decoded}…")
    } else {
        decoded.into_owned()
    }
}

/// Render raw path bytes with invalid UTF-8 escaped as `\xNN`.
pub fn escape_bytes(raw: &[u8]) -> String {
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

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::AtomicBool;

    struct TempTree {
        root: PathBuf,
    }

    impl TempTree {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "ms-search-{}-{}-{}",
                tag,
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn dir(&self, rel: &str) -> PathBuf {
            let p = self.root.join(rel);
            fs::create_dir_all(&p).unwrap();
            p
        }

        fn file(&self, rel: &str, contents: &[u8]) -> PathBuf {
            let p = self.root.join(rel);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&p, contents).unwrap();
            p
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn query(root: &Path, name: &str) -> Query {
        Query {
            root: root.to_path_buf(),
            name: name.into(),
            recursive: true,
            include_dirs: true,
            same_filesystem: true,
            ..Query::default()
        }
    }

    fn run_all(q: Query) -> (Vec<Hit>, Summary) {
        let cancel = AtomicBool::new(false);
        run_to_completion(q, &cancel, Limits::default())
    }

    #[test]
    fn matcher_is_ascii_case_insensitive_and_glob_aware() {
        assert!(glob_match(b"*.rs", b"main.RS", false));
        assert!(glob_match(b"a?c", b"ABC", false));
        assert!(!glob_match(b"a?c", b"abbc", false));
        assert!(glob_match(b"*report*", b"2026-report.txt", false));
        // The prepared matcher folds the needle; the haystack is folded by the
        // walker. Pin both halves.
        let q = Query {
            name: "REPORT".into(),
            ..Query::default()
        };
        let p = Prepared::new(&q);
        assert!(p.name_matches(b"2026-report.txt"));
        assert!(p.name_matches(b"report"));
        assert!(!p.name_matches(b"final"));
    }

    #[test]
    fn unicode_case_fold_matches_names_and_content() {
        let tree = TempTree::new("unicode");
        tree.file("Äpfel.txt", b"x");
        tree.file("café.txt", "CAFÉ au lait".as_bytes());
        let (hits, _) = run_all(query(&tree.root, "äPFEL"));
        assert_eq!(hits.len(), 1, "hits: {hits:?}");
        assert_eq!(hits[0].path.file_name().unwrap(), "Äpfel.txt");

        let (hits, _) = run_all(query(&tree.root, "CAFÉ"));
        assert_eq!(hits.len(), 1, "name hits: {hits:?}");

        let mut q = query(&tree.root, "");
        q.name.clear();
        q.content = "CAFÉ".into();
        let (hits, _) = run_all(q);
        assert!(
            hits.iter()
                .any(|h| h.path.file_name().is_some_and(|n| n == "café.txt")),
            "content hits: {hits:?}"
        );
    }

    #[test]
    fn whole_word_requires_boundaries() {
        assert!(contains_word(b"the cat sat", b"cat", true, true));
        assert!(!contains_word(b"concatenate", b"cat", true, true));
        assert!(!contains_word(b"cat_2", b"cat", true, true));
        assert!(contains_word(b"a CAT b", b"cat", false, true));
        assert!(!contains_word(b"aCATb", b"cat", false, true));
    }

    #[test]
    fn query_validation_is_cheap_and_explicit() {
        let mut q = Query::default();
        assert!(q.validate().unwrap_err().contains("folder"));
        q.root = PathBuf::from("/tmp");
        assert!(q.validate().unwrap_err().contains("Enter"));
        q.name = "x".into();
        assert!(q.validate().is_ok());
        q.whole_word = true;
        assert!(q.validate().unwrap_err().contains("Whole word"));
        q.content = "x".into();
        q.min_kib = 10;
        q.max_kib = 1;
        assert!(q.validate().unwrap_err().contains("Minimum"));
        q.max_kib = 0;
        assert_eq!(q.content_read_cap(), DEFAULT_MAX_FILE);
        q.max_kib = 10_000_000;
        assert_eq!(q.content_read_cap(), HARD_MAX_FILE);
    }

    #[test]
    fn finds_files_and_directories_with_advanced_filters() {
        let tree = TempTree::new("filters");
        tree.file("a.rs", b"x");
        tree.file("b.md", b"x");
        tree.file("nested/c.RS", b"x");
        tree.file("nested/deep/d.txt", b"x");
        tree.dir("empty-dir");
        let mut q = query(&tree.root, "*.rs");
        q.types = "rs".into();
        q.min_kib = 0;
        let (hits, summary) = run_all(q);
        let names: Vec<String> = hits.iter().map(|h| h.file_name()).collect();
        assert_eq!(names, ["a.rs", "c.RS"]);
        assert!(!summary.truncated);
        assert_eq!(summary.progress.visited, 7);

        let mut dirs = query(&tree.root, "empty*");
        dirs.include_dirs = true;
        let (hits, _) = run_all(dirs);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].is_dir);

        let mut files_only = query(&tree.root, "*");
        files_only.include_dirs = false;
        files_only.types = "md".into();
        let (hits, _) = run_all(files_only);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].file_name(), "b.md");
    }

    #[test]
    fn simple_or_content_keeps_a_name_hit_when_content_is_unreadable() {
        let tree = TempTree::new("or");
        tree.file("needle.bin", b"needle\0binary");
        tree.file("needle.txt", b"no match here\n");
        tree.file("other.bin", b"needle\0binary");
        let mut q = query(&tree.root, "needle");
        q.content = "needle".into();
        q.content_optional = true;
        let (hits, summary) = run_all(q);
        let names: Vec<String> = hits.iter().map(|h| h.file_name()).collect();
        assert!(names.contains(&"needle.bin".to_string()));
        assert!(names.contains(&"needle.txt".to_string()));
        assert!(!names.contains(&"other.bin".to_string()));
        assert_eq!(summary.progress.binary, 1);
    }

    #[test]
    fn simple_content_search_finds_files_whose_name_does_not_match() {
        let tree = TempTree::new("or-found");
        tree.file("unrelated-name.txt", b"a needle in the text\n");
        let mut q = query(&tree.root, "needle");
        q.content = "needle".into();
        q.content_optional = true;
        let (hits, _) = run_all(q);
        assert_eq!(hits.len(), 1);
        assert!(!hits[0].name_match);
        assert!(hits[0].content.is_some());
    }

    #[test]
    fn content_search_reports_line_snippet_and_counts() {
        let tree = TempTree::new("content");
        tree.file("one.txt", b"alpha\nneedle here\nomega\nneedle again\n");
        tree.file("two.txt", b"nothing\n");
        tree.file("nested/three.txt", b"prefix NEEDLE suffix\n");
        let mut q = query(&tree.root, "");
        q.content = "needle".into();
        let (hits, summary) = run_all(q);
        assert_eq!(hits.len(), 2);
        let one = hits
            .iter()
            .find(|h| h.file_name() == "one.txt")
            .expect("one.txt");
        let m = one.content.as_ref().unwrap();
        assert_eq!(m.line, 2);
        assert_eq!(m.snippet, "needle here");
        assert_eq!(m.count, 2);
        let three = hits
            .iter()
            .find(|h| h.file_name() == "three.txt")
            .expect("three.txt");
        assert_eq!(
            three.content.as_ref().unwrap().snippet,
            "prefix NEEDLE suffix"
        );
        assert!(!summary.truncated);
    }

    #[test]
    fn binary_and_oversized_files_are_skipped_and_counted() {
        let tree = TempTree::new("skip");
        tree.file("text.txt", b"needle\n");
        tree.file("binary.bin", b"needle\0\0\0");
        // A sparse file larger than the default content read cap. The first
        // chunk is text so it is not classified as binary, and the read stops
        // at the cap instead of allocating gigabytes.
        let huge = tree.root.join("huge.txt");
        {
            use std::io::Write;
            let mut f = fs::File::create(&huge).unwrap();
            f.write_all(&vec![b'x'; 8192]).unwrap();
            f.set_len(DEFAULT_MAX_FILE + 1024).unwrap();
        }
        let mut q = query(&tree.root, "");
        q.content = "needle".into();
        let (hits, summary) = run_all(q);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].file_name(), "text.txt");
        assert_eq!(summary.progress.binary, 1);
        assert_eq!(summary.progress.too_large, 1);

        // A result-size filter excludes larger files before any content read;
        // it is not the same counter as the read cap.
        let mut filtered = query(&tree.root, "");
        filtered.content = "needle".into();
        filtered.max_kib = 2;
        let (hits, summary) = run_all(filtered);
        assert_eq!(hits.len(), 1);
        assert_eq!(summary.progress.too_large, 0);
    }

    #[test]
    fn symlinked_directories_are_not_followed() {
        let tree = TempTree::new("symlink");
        let real = tree.dir("real");
        tree.file("real/found.txt", b"needle\n");
        std::os::unix::fs::symlink(&real, tree.root.join("loop")).unwrap();
        std::os::unix::fs::symlink(&tree.root, real.join("up")).unwrap();
        let mut q = query(&tree.root, "found*");
        q.include_dirs = false;
        let (hits, _) = run_all(q);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].file_name(), "found.txt");
        // A name hit on the symlink itself is allowed; it is not opened.
        let (links, _) = run_all(query(&tree.root, "loop"));
        assert_eq!(links.len(), 1);
        assert!(links[0].path.ends_with("loop"));
    }

    #[test]
    fn cancellation_stops_the_run_and_is_reported() {
        let tree = TempTree::new("cancel");
        for i in 0..50 {
            tree.file(&format!("d{}/f{i}.txt", i % 5), b"needle\n");
        }
        let cancel = AtomicBool::new(true);
        let (hits, summary) = run_to_completion(
            query(&tree.root, "f*"),
            &cancel,
            Limits {
                max_hits: 100,
                max_visited: 10_000,
                max_secs: 10.0,
                max_depth: 8,
            },
        );
        assert!(hits.is_empty());
        assert!(summary.cancelled);
        assert_eq!(summary.hits, 0);
    }

    #[test]
    fn time_limit_truncates_before_reading_a_directory() {
        let tree = TempTree::new("time");
        tree.file("a.txt", b"x");
        let cancel = AtomicBool::new(false);
        let (hits, summary) = run_to_completion(
            query(&tree.root, "*"),
            &cancel,
            Limits {
                max_hits: 100,
                max_visited: 1_000,
                max_secs: 0.0,
                max_depth: 8,
            },
        );
        assert!(hits.is_empty());
        assert!(summary.truncated);
        assert_eq!(summary.limit, Some("time limit"));
    }

    #[test]
    fn content_line_count_is_capped_per_file() {
        let tree = TempTree::new("lines");
        let body = "needle\n".repeat(MAX_LINES_PER_FILE as usize + 5);
        tree.file("many.txt", body.as_bytes());
        let mut q = query(&tree.root, "");
        q.content = "needle".into();
        let (hits, _) = run_all(q);
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].content.as_ref().unwrap().count,
            MAX_LINES_PER_FILE,
            "the count is capped rather than reading the whole file"
        );
    }

    #[test]
    fn path_matching_and_hidden_entries_are_opt_in() {
        let tree = TempTree::new("pathhidden");
        tree.file("nested/c.RS", b"x");
        tree.file(".secret.txt", b"x");
        let mut by_name = query(&tree.root, "nested/c");
        by_name.match_path = false;
        assert!(run_all(by_name).0.is_empty());
        let mut by_path = query(&tree.root, "nested/c");
        by_path.match_path = true;
        let (hits, _) = run_all(by_path);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].path_match);

        let mut hidden = query(&tree.root, "secret");
        hidden.include_hidden = false;
        hidden.include_dirs = false;
        assert!(run_all(hidden).0.is_empty());
        let mut hidden = query(&tree.root, "secret");
        hidden.include_hidden = true;
        hidden.include_dirs = false;
        assert_eq!(run_all(hidden).0.len(), 1);
    }

    #[test]
    fn minimum_size_excludes_smaller_files() {
        let tree = TempTree::new("minsize");
        tree.file("small.txt", b"x");
        tree.file("large.txt", &vec![b'x'; 2048]);
        let mut q = query(&tree.root, "*");
        q.include_dirs = false;
        q.types = "txt".into();
        q.min_kib = 1;
        let (hits, _) = run_all(q);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].file_name(), "large.txt");
    }

    #[test]
    fn result_and_entry_caps_truncate_with_a_named_limit() {
        let tree = TempTree::new("caps");
        for i in 0..30 {
            tree.file(&format!("f{i}.txt"), b"x");
        }
        let cancel = AtomicBool::new(false);
        let (hits, summary) = run_to_completion(
            query(&tree.root, "*"),
            &cancel,
            Limits {
                max_hits: 5,
                max_visited: 1_000,
                max_secs: 10.0,
                max_depth: 8,
            },
        );
        assert_eq!(hits.len(), 5);
        assert!(summary.truncated);
        assert_eq!(summary.limit, Some("result limit"));

        let (_, summary) = run_to_completion(
            query(&tree.root, "nomatch"),
            &cancel,
            Limits {
                max_hits: 100,
                max_visited: 3,
                max_secs: 10.0,
                max_depth: 8,
            },
        );
        assert!(summary.truncated);
        assert_eq!(summary.limit, Some("entry limit"));
    }

    #[test]
    fn depth_limit_is_counted_not_fatal() {
        let tree = TempTree::new("depth");
        tree.file("a/b/c/d.txt", b"x");
        let cancel = AtomicBool::new(false);
        let (hits, summary) = run_to_completion(
            query(&tree.root, "d.txt"),
            &cancel,
            Limits {
                max_hits: 100,
                max_visited: 1_000,
                max_secs: 10.0,
                max_depth: 2,
            },
        );
        assert!(hits.is_empty());
        assert_eq!(summary.progress.depth_limited, 1);
    }

    #[test]
    fn root_regular_file_is_matched_directly() {
        let tree = TempTree::new("rootfile");
        let path = tree.file("single.txt", b"needle\n");
        let mut q = query(&path, "single*");
        q.recursive = true;
        let (hits, summary) = run_all(q);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, path);
        assert_eq!(summary.progress.visited, 1);
    }

    #[test]
    fn non_utf8_names_keep_raw_bytes_and_display_escaped() {
        let tree = TempTree::new("raw");
        use std::ffi::OsStr;
        let name = OsStr::from_bytes(b"bad\xffname.txt");
        let path = tree.root.join(name);
        fs::write(&path, b"x").unwrap();
        let (hits, _) = run_all(query(&tree.root, "bad"));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, path);
        assert!(hits[0].display_path().contains("\\xff"));
    }

    #[test]
    fn streamed_batches_are_bounded_and_ordered() {
        let tree = TempTree::new("batches");
        for i in 0..200 {
            tree.file(&format!("f{i:03}.txt"), b"x");
        }
        let cancel = AtomicBool::new(false);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut send = |event: Event| tx.send(event).is_ok();
        run_with(
            query(&tree.root, "f*"),
            &cancel,
            &mut send,
            Limits::default(),
        );
        drop(tx);
        let mut batches = 0usize;
        let mut hits = 0usize;
        for event in rx {
            if let Event::Batch { hits: h, .. } = event {
                assert!(h.len() <= BATCH_HITS);
                batches += 1;
                hits += h.len();
            }
        }
        assert_eq!(hits, 200);
        assert!(batches >= 4, "expected several batches, got {batches}");
    }

    #[test]
    fn invalid_root_fails_without_panicking() {
        let cancel = AtomicBool::new(false);
        let mut q = query(Path::new("/definitely/not/here-ms-search"), "x");
        q.recursive = false;
        let (hits, summary) = run_to_completion(q, &cancel, Limits::default());
        assert!(hits.is_empty());
        assert!(summary.error.is_some());
    }

    #[test]
    fn escape_bytes_never_hides_an_undecodable_byte() {
        assert_eq!(escape_bytes(b"plain/name"), "plain/name");
        assert_eq!(escape_bytes(b"a\xffb"), "a\\xffb");
        assert_eq!(escape_bytes("é".as_bytes()), "é");
    }

    #[test]
    fn unreadable_directory_is_counted_not_fatal() {
        let tree = TempTree::new("perm");
        tree.file("ok.txt", b"x");
        let denied = tree.dir("denied");
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o000)).unwrap();
        // If the test runs as root the directory is still readable; in that case
        // there is nothing to assert except that the walk terminates.
        let (hits, summary) = run_all(query(&tree.root, "*"));
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(hits.iter().any(|h| h.file_name() == "ok.txt"));
        assert!(summary.progress.visited >= 2);
    }
}
