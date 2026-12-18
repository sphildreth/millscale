//! Safe, cancellable file operations.
//!
//! The worker performs all filesystem work. The UI only builds a plan, answers
//! conflict-policy questions and displays results. Copy and cross-device move
//! write to a unique temporary sibling and rename into place; source deletion
//! happens only after the destination has been committed. Symlinks are always
//! operated on as links and never followed.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, symlink};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flate2::Compression;
use flate2::write::GzEncoder;
use millscale_io::fidelity::{self, CopyPolicy, LinkKey};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    Replace,
    Skip,
    KeepBoth,
    ReplaceAll,
    SkipAll,
    KeepBothAll,
    Cancel,
}

impl Policy {
    fn base(self) -> Self {
        match self {
            Policy::ReplaceAll => Policy::Replace,
            Policy::SkipAll => Policy::Skip,
            Policy::KeepBothAll => Policy::KeepBoth,
            other => other,
        }
    }

    fn is_all(self) -> bool {
        matches!(
            self,
            Policy::ReplaceAll | Policy::SkipAll | Policy::KeepBothAll
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemOutcome {
    Done,
    Skipped,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Copy,
    Move,
    Rename,
    BatchRename,
    NewFolder,
    NewFile,
    Duplicate,
    Symlink,
    Chmod,
    Trash,
    Delete,
    CompressZip,
    CompressTarGz,
    CompressTarZst,
    Extract,
    ExtractEntries,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub kind: Kind,
    pub sources: Vec<PathBuf>,
    /// Destination directory for copy/move/paste.
    pub dest_dir: Option<PathBuf>,
    /// New name for rename/new-folder.
    pub new_name: Option<String>,
    /// Source and new basename for a batch rename. All sources must share one
    /// parent directory; this is a rename, never a move.
    pub renames: Vec<(PathBuf, String)>,
    /// Entry indices for selective archive extraction. Empty for other kinds.
    pub selection: Vec<u64>,
    /// Identity captured when the archive was listed; preview/extract refuse a
    /// changed file rather than reuse stale indices.
    pub archive_identity: Option<ArchiveIdentity>,
    /// Mode bits for [`Kind::Chmod`]; ignored by every other kind.
    pub mode: Option<u32>,
}

impl Plan {
    pub fn copy(sources: Vec<PathBuf>, dest_dir: PathBuf) -> Self {
        Self {
            kind: Kind::Copy,
            sources,
            dest_dir: Some(dest_dir),
            new_name: None,
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        }
    }
    pub fn move_to(sources: Vec<PathBuf>, dest_dir: PathBuf) -> Self {
        Self {
            kind: Kind::Move,
            sources,
            dest_dir: Some(dest_dir),
            new_name: None,
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        }
    }
    pub fn rename(source: PathBuf, new_name: String) -> Option<Self> {
        let parent = source.parent()?.to_path_buf();
        Some(Self {
            kind: Kind::Rename,
            sources: vec![source],
            dest_dir: Some(parent),
            new_name: Some(new_name),
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        })
    }
    pub fn chmod(sources: Vec<PathBuf>, mode: u32) -> Self {
        Self {
            kind: Kind::Chmod,
            sources,
            dest_dir: None,
            new_name: None,
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: Some(mode & 0o777),
        }
    }
    pub fn new_file(dir: PathBuf, name: String) -> Self {
        Self {
            kind: Kind::NewFile,
            sources: Vec::new(),
            dest_dir: Some(dir),
            new_name: Some(name),
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        }
    }
    pub fn duplicate(sources: Vec<PathBuf>, dest_dir: PathBuf) -> Self {
        Self {
            kind: Kind::Duplicate,
            sources,
            dest_dir: Some(dest_dir),
            new_name: None,
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        }
    }
    pub fn symlink(target: PathBuf, dir: PathBuf, name: String) -> Self {
        Self {
            kind: Kind::Symlink,
            sources: vec![target],
            dest_dir: Some(dir),
            new_name: Some(name),
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        }
    }
    pub fn new_folder(dest_dir: PathBuf, name: String) -> Self {
        Self {
            kind: Kind::NewFolder,
            sources: Vec::new(),
            dest_dir: Some(dest_dir),
            new_name: Some(name),
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        }
    }
    pub fn compress_zip(sources: Vec<PathBuf>, dest_dir: PathBuf, name: String) -> Self {
        Self {
            kind: Kind::CompressZip,
            sources,
            dest_dir: Some(dest_dir),
            new_name: Some(name),
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        }
    }
    pub fn compress_tar_gz(sources: Vec<PathBuf>, dest_dir: PathBuf, name: String) -> Self {
        Self {
            kind: Kind::CompressTarGz,
            sources,
            dest_dir: Some(dest_dir),
            new_name: Some(name),
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        }
    }
    pub fn compress_tar_zst(sources: Vec<PathBuf>, dest_dir: PathBuf, name: String) -> Self {
        Self {
            kind: Kind::CompressTarZst,
            sources,
            dest_dir: Some(dest_dir),
            new_name: Some(name),
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        }
    }
    pub fn extract(archive: PathBuf, dest_dir: PathBuf, new_name: String) -> Self {
        Self {
            kind: Kind::Extract,
            sources: vec![archive],
            dest_dir: Some(dest_dir),
            new_name: Some(new_name),
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        }
    }
    /// Rename several entries that share one parent directory. Returns `None`
    /// for an empty set or mixed parents; the worker validates names, duplicates
    /// and existing targets before touching anything.
    pub fn batch_rename(renames: Vec<(PathBuf, String)>) -> Option<Self> {
        let parent = renames.first()?.0.parent()?.to_path_buf();
        if renames
            .iter()
            .any(|(source, _)| source.parent() != Some(parent.as_path()))
        {
            return None;
        }
        Some(Self {
            kind: Kind::BatchRename,
            sources: renames.iter().map(|(source, _)| source.clone()).collect(),
            dest_dir: Some(parent),
            new_name: None,
            renames,
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        })
    }
    /// Extract selected entry indices from one archive into a new folder.
    pub fn extract_entries(
        archive: PathBuf,
        dest_dir: PathBuf,
        indices: Vec<u64>,
        new_name: String,
        archive_identity: Option<ArchiveIdentity>,
    ) -> Self {
        Self {
            kind: Kind::ExtractEntries,
            sources: vec![archive],
            dest_dir: Some(dest_dir),
            new_name: Some(new_name),
            renames: Vec::new(),
            selection: indices,
            archive_identity,
            mode: None,
        }
    }
    pub fn trash(sources: Vec<PathBuf>) -> Self {
        Self {
            kind: Kind::Trash,
            sources,
            dest_dir: None,
            new_name: None,
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        }
    }
    pub fn delete(sources: Vec<PathBuf>) -> Self {
        Self {
            kind: Kind::Delete,
            sources,
            dest_dir: None,
            new_name: None,
            renames: Vec::new(),
            selection: Vec::new(),
            archive_identity: None,
            mode: None,
        }
    }
}

/// What one operation actually reproduced of the source metadata.
///
/// Counters are aggregated across every copied entry so the completion report
/// can name a class the kernel or the policy refused, instead of claiming a
/// blanket success. A zero `items` value means the operation did not copy
/// metadata (a same-filesystem rename, Trash move or archive write).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FidelitySummary {
    pub items: u64,
    pub ownership_skipped: u64,
    pub mode_skipped: u64,
    pub timestamps_skipped: u64,
    pub xattrs_copied: u64,
    pub acls_copied: u64,
    pub sensitive_xattrs_skipped: u64,
    pub xattrs_unsupported: u64,
    pub hardlinks_joined: u64,
}

impl FidelitySummary {
    /// Fold one entry's metadata report into the operation total.
    ///
    /// `mode_meaningful` is false for symbolic links, whose mode bits are not
    /// portable; counting them as a mode failure would misreport every link.
    fn record(&mut self, report: &fidelity::MetadataReport, mode_meaningful: bool) {
        self.items += 1;
        if report.ownership_skipped {
            self.ownership_skipped += 1;
        }
        if mode_meaningful && !report.mode_preserved {
            self.mode_skipped += 1;
        }
        if !report.timestamps_preserved {
            self.timestamps_skipped += 1;
        }
        self.xattrs_copied += report.xattrs_copied as u64;
        self.acls_copied += report.acls_copied as u64;
        self.sensitive_xattrs_skipped += report.sensitive_xattrs_skipped as u64;
        self.xattrs_unsupported += report.xattrs_unsupported as u64;
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Summary {
    pub completed: usize,
    pub skipped: usize,
    pub failed: usize,
    pub bytes: u64,
    pub fidelity: FidelitySummary,
}

/// Build the user-facing completion line, naming every metadata class the
/// operation could not reproduce. Positive counts are included when they are
/// meaningful (xattrs, ACLs, preserved hardlinks) so the report is not silent
/// about what *was* preserved either.
pub fn completion_text(summary: &Summary) -> String {
    let mut text = format!(
        "Completed {} item(s), {} skipped, {} bytes",
        summary.completed, summary.skipped, summary.bytes
    );
    let f = summary.fidelity;
    if f.items == 0 {
        return text;
    }
    let mut notes = Vec::new();
    if f.ownership_skipped > 0 {
        notes.push(format!(
            "ownership not preserved on {} item(s)",
            f.ownership_skipped
        ));
    }
    if f.mode_skipped > 0 {
        notes.push(format!("mode not preserved on {} item(s)", f.mode_skipped));
    }
    if f.timestamps_skipped > 0 {
        notes.push(format!(
            "timestamps not preserved on {} item(s)",
            f.timestamps_skipped
        ));
    }
    if f.sensitive_xattrs_skipped > 0 {
        notes.push(format!(
            "{} security-sensitive xattr(s) skipped",
            f.sensitive_xattrs_skipped
        ));
    }
    if f.xattrs_unsupported > 0 {
        notes.push(format!(
            "xattrs unsupported on {} item(s)",
            f.xattrs_unsupported
        ));
    }
    if f.hardlinks_joined > 0 {
        notes.push(format!("{} hardlink(s) preserved", f.hardlinks_joined));
    }
    if f.xattrs_copied > 0 {
        notes.push(format!("{} xattr(s) copied", f.xattrs_copied));
    }
    if f.acls_copied > 0 {
        notes.push(format!("{} ACL(s) copied", f.acls_copied));
    }
    if notes.is_empty() {
        text.push_str("; metadata preserved");
    } else {
        text.push_str("; metadata: ");
        text.push_str(&notes.join(", "));
    }
    text
}

#[derive(Clone, Debug)]
pub struct TrashEntry {
    pub name: String,
    pub path: PathBuf,
    pub info: PathBuf,
    pub original: PathBuf,
    pub date: String,
    pub size: u64,
    /// The trashed object is a directory (size is the non-recursive entry size
    /// and is reported as zero).
    pub is_dir: bool,
    /// The recorded original path is not valid UTF-8 and other file managers
    /// may not be able to decode it (MS-206 interoperability note).
    pub raw_original: bool,
    /// For entries read from a per-mount Trash, the mount point that owns the
    /// metadata. Restore refuses recorded paths outside it: `.trashinfo` on a
    /// shared volume is untrusted input.
    pub restore_prefix: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub enum Undo {
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    BatchRename {
        renames: Vec<(PathBuf, PathBuf)>,
    },
    Remove {
        path: PathBuf,
        is_dir: bool,
    },
    /// Remove files created by an archive extraction, then the directories that
    /// become empty. Paths created by the user in the meantime are left in
    /// place; a non-empty directory makes the undo stop and report it.
    RemovePaths {
        paths: Vec<PathBuf>,
    },
    Restore {
        info: PathBuf,
        path: PathBuf,
    },
    MoveBack {
        from: PathBuf,
        to: PathBuf,
    },
    Mode {
        path: PathBuf,
        mode: u32,
    },
    /// A fixed, shell-free command (normally a PolicyKit-authorized system
    /// tool) recorded as an explicit administrator change.
    AdminCommand {
        label: String,
        program: PathBuf,
        args: Vec<String>,
    },
    /// Restore an ACL captured with `getfacl -cp`. Applied through PolicyKit
    /// from a temporary `--set-file`; the temporary file is removed afterwards.
    AdminAcl {
        path: PathBuf,
        acl: String,
    },
}

/// The exact inverse of an undo action, where one can be expressed safely.
///
/// Copy, archive-create and archive-extract are undoable (their output is
/// removed) but deliberately not redoable in this version: replaying those
/// plans would have to re-read sources that may have changed. The command
/// reason says so instead of pretending.
#[derive(Clone, Debug)]
pub enum Redo {
    Rename { from: PathBuf, to: PathBuf },
    BatchRename { renames: Vec<(PathBuf, PathBuf)> },
    Move { from: PathBuf, to: PathBuf },
    NewFolder { path: PathBuf },
    Trash { path: PathBuf },
}

/// One user-visible operation's reversal record. `undo` is in forward
/// operation order; the undo worker walks it in reverse. `redo` is in forward
/// order and is empty when the operation cannot be replayed safely.
#[derive(Clone, Debug, Default)]
pub struct Journal {
    pub label: String,
    pub undo: Vec<Undo>,
    pub redo: Vec<Redo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Undo,
    Redo,
}

pub enum Msg {
    Progress {
        done: u32,
        total: u32,
        current: String,
    },
    /// One top-level item's outcome, streamed so the UI can show a per-item
    /// report and retry only what failed.
    Item {
        path: PathBuf,
        outcome: ItemOutcome,
        reason: Option<String>,
    },
    NeedPolicy {
        conflicts: Vec<PathBuf>,
        responder: Sender<Policy>,
    },
    Done {
        summary: Summary,
        journal: Journal,
    },
    Failed {
        error: String,
        journal: Journal,
    },
    /// The plan was refused before it changed anything (for example a
    /// read-only source mount or an unusable Trash root). The UI must report
    /// it without rescanning: the listing and selection are still valid.
    Refused {
        error: String,
        journal: Journal,
    },
    Cancelled {
        journal: Journal,
    },
    /// Result of an undo or redo worker. `completed` counts actions that
    /// succeeded before an error, if any; the app must not claim the whole
    /// group was reversed when `error` is set.
    JournalDone {
        direction: Direction,
        entry: Journal,
        completed: usize,
        error: Option<String>,
    },
    TrashEntries {
        entries: Vec<TrashEntry>,
        error: Option<String>,
    },
    ArchiveListing {
        archive: PathBuf,
        token: u64,
        identity: Option<ArchiveIdentity>,
        entries: Vec<ArchiveEntry>,
        truncated: bool,
        error: Option<String>,
    },
    ArchivePreview {
        token: u64,
        index: u64,
        result: Result<ArchivePreview, String>,
    },
    /// Stale Millscale temporary files found in one directory. The UI always
    /// confirms before deleting them.
    TempCandidates {
        dir: PathBuf,
        files: Vec<(PathBuf, u64)>,
        error: Option<String>,
    },
    /// On-demand recursive size for the Properties dialog.
    DirSize {
        path: PathBuf,
        bytes: u64,
        files: u64,
        dirs: u64,
        errors: u64,
        cancelled: bool,
        free_bytes: Option<u64>,
        error: Option<String>,
    },
    /// Human-readable owner/group names for the selected entry.
    Identity {
        uid: u32,
        gid: u32,
        user: Option<String>,
        group: Option<String>,
    },
    /// On-demand SHA-256 of one file, computed on a worker.
    Checksum {
        path: PathBuf,
        hex: Option<String>,
        bytes: u64,
        error: Option<String>,
    },
}

/// One bounded content line from an archive listing. Entries carry no handles
/// and no extraction state; the inspector is a view, not an engine.
#[derive(Clone, Debug)]
pub struct ArchiveEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub date: String,
    /// Index into the archive's listing order. Used to reopen exactly one entry
    /// for preview or selective extraction.
    pub index: u64,
}

/// Stable identity of an archive at listing time: size, mtime seconds and
/// nanoseconds. Preview/extract refuse a mismatch instead of applying an index
/// to a different file.
pub type ArchiveIdentity = (u64, i64, i64);

/// Bounded preview of one archive entry. Images are decoded in the worker with
/// dimension/allocation limits and delivered as straight-alpha pixels.
#[derive(Clone, Debug)]
pub enum ArchivePreview {
    Text {
        lines: Vec<String>,
        truncated: bool,
        bytes: u64,
    },
    Image {
        width: u32,
        height: u32,
        px: Vec<u32>,
    },
    Binary {
        size: u64,
    },
    Unavailable {
        reason: String,
    },
}

#[derive(Clone)]
pub struct Handle {
    pub cancel: Arc<AtomicBool>,
}

/// Start a plan on a dedicated worker. The caller polls `rx`; a conflict policy
/// question is answered through the responder carried by `Msg::NeedPolicy`.
#[allow(dead_code)] // compatibility wrapper; the GUI uses start_with_waker
pub fn start(plan: Plan, tx: Sender<Msg>) -> Handle {
    start_with_waker(plan, tx, None)
}

/// Start an operation and wake the GUI's event loop when the terminal message
/// is queued. Progress messages are additionally polled while the operation is
/// visible.
pub fn start_with_waker(
    plan: Plan,
    tx: Sender<Msg>,
    notify: Option<crate::platform::Notify>,
) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    let fail = tx.clone();
    let fail_notify = notify.clone();
    spawn_op("ms-file-op", fail, fail_notify, move || {
        run(plan, tx, c, notify)
    });
    Handle { cancel }
}

/// Start one operation worker without letting a panic or a failed spawn take
/// the process down or leave the progress overlay permanently open. The
/// worker's own terminal message is unchanged; this only adds a failure path.
fn spawn_op<F>(
    name: &'static str,
    fail: Sender<Msg>,
    notify: Option<crate::platform::Notify>,
    body: F,
) where
    F: FnOnce() + Send + 'static,
{
    let fail_in = fail.clone();
    let wake = notify.clone();
    let spawned = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let outcome = panic::catch_unwind(AssertUnwindSafe(body));
            if let Err(payload) = outcome {
                let detail = if let Some(text) = payload.downcast_ref::<&str>() {
                    (*text).to_string()
                } else if let Some(text) = payload.downcast_ref::<String>() {
                    text.clone()
                } else {
                    "unknown panic".to_string()
                };
                let _ = fail_in.send(Msg::Failed {
                    error: format!("{name} worker panicked: {detail}"),
                    journal: Journal::default(),
                });
                if let Some(n) = &wake {
                    n();
                }
            }
        });
    if let Err(e) = spawned {
        let _ = fail.send(Msg::Failed {
            error: format!("cannot start {name} worker: {e}"),
            journal: Journal::default(),
        });
        if let Some(n) = &notify {
            n();
        }
    }
}

fn run(
    plan: Plan,
    tx: Sender<Msg>,
    cancel: Arc<AtomicBool>,
    notify: Option<crate::platform::Notify>,
) {
    let mut journal = Journal {
        label: plan_label(&plan),
        ..Journal::default()
    };
    let done = |m: Msg| {
        let _ = tx.send(m);
        if let Some(n) = &notify {
            n();
        }
    };
    // Durable marker: removed after the plan reaches a terminal result. If the
    // process is killed first, the next startup reports the in-flight operation
    // instead of silently presenting it as complete.
    let _ = crate::opjournal::mark("file operation", plan.sources.len().max(1));
    let result = execute(&plan, &tx, &cancel, &mut journal);
    crate::opjournal::clear();
    match result {
        Ok(summary) => done(Msg::Done { summary, journal }),
        Err(OpError::Cancelled) => done(Msg::Cancelled { journal }),
        Err(OpError::Refused(error)) => done(Msg::Refused { error, journal }),
        Err(OpError::Failed(error)) => done(Msg::Failed { error, journal }),
    }
}

/// A stable, user-facing label for one operation group.
fn plan_label(plan: &Plan) -> String {
    let n = plan.sources.len().max(1);
    let what = match plan.kind {
        Kind::Copy => "Copy",
        Kind::Move => "Move",
        Kind::Rename | Kind::BatchRename => "Rename",
        Kind::NewFolder => "New folder",
        Kind::NewFile => "New file",
        Kind::Duplicate => "Duplicate",
        Kind::Symlink => "Create link",
        Kind::Chmod => "Change permissions",
        Kind::Trash => "Trash",
        Kind::Delete => "Delete",
        Kind::CompressZip | Kind::CompressTarGz | Kind::CompressTarZst => "Compress",
        Kind::Extract | Kind::ExtractEntries => "Extract",
    };
    if n == 1 {
        format!("{what} 1 item")
    } else {
        format!("{what} {n} items")
    }
}

#[derive(Debug)]
enum OpError {
    Cancelled,
    Failed(String),
    /// Refused before any source was changed. Kept distinct from `Failed` so
    /// the UI does not rescan and discard a still-valid selection.
    Refused(String),
}

impl From<std::io::Error> for OpError {
    fn from(e: std::io::Error) -> Self {
        OpError::Failed(e.to_string())
    }
}

fn execute(
    plan: &Plan,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
    journal: &mut Journal,
) -> Result<Summary, OpError> {
    check_cancel(cancel)?;
    match plan.kind {
        Kind::NewFolder => new_folder(plan, tx, cancel, journal),
        Kind::NewFile => new_file(plan, journal),
        Kind::Duplicate => transfer(plan, tx, cancel, journal),
        Kind::Symlink => symlink_entry(plan, journal),
        Kind::Chmod => chmod(plan, journal),
        Kind::Rename => rename(plan, tx, cancel, journal),
        Kind::BatchRename => batch_rename(plan, tx, cancel, journal),
        Kind::Copy | Kind::Move => transfer(plan, tx, cancel, journal),
        Kind::Trash => trash(plan, tx, cancel, journal),
        Kind::Delete => delete(plan, tx, cancel, journal),
        Kind::CompressZip => compress(plan, tx, cancel, journal, true),
        Kind::CompressTarGz => compress(plan, tx, cancel, journal, false),
        Kind::CompressTarZst => compress(plan, tx, cancel, journal, false),
        Kind::Extract => extract(plan, tx, cancel, journal),
        Kind::ExtractEntries => extract_entries(plan, tx, cancel, journal),
    }
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), OpError> {
    if cancel.load(Ordering::Relaxed) {
        Err(OpError::Cancelled)
    } else {
        Ok(())
    }
}

fn new_folder(
    plan: &Plan,
    _tx: &Sender<Msg>,
    cancel: &AtomicBool,
    journal: &mut Journal,
) -> Result<Summary, OpError> {
    check_cancel(cancel)?;
    let dir = plan
        .dest_dir
        .as_ref()
        .ok_or_else(|| OpError::Failed("no destination directory".into()))?;
    let name = plan
        .new_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| OpError::Failed("Folder name is empty".into()))?;
    let target = dir.join(name);
    let target = resolve_conflict(&target, plan, _tx, cancel, &mut None)?;
    let Some(target) = target else {
        return Ok(Summary {
            completed: 0,
            skipped: 1,
            bytes: 0,
            ..Summary::default()
        });
    };
    if fs::symlink_metadata(&target).is_ok() {
        remove_path(&target)?;
    }
    fs::create_dir(&target)?;
    journal.undo.push(Undo::Remove {
        path: target.clone(),
        is_dir: true,
    });
    journal.redo.push(Redo::NewFolder { path: target });
    Ok(Summary {
        completed: 1,
        skipped: 0,
        bytes: 0,
        ..Summary::default()
    })
}

fn new_file(plan: &Plan, journal: &mut Journal) -> Result<Summary, OpError> {
    let dir = plan
        .dest_dir
        .as_ref()
        .ok_or_else(|| OpError::Failed("no destination directory".into()))?;
    let name = plan
        .new_name
        .as_deref()
        .ok_or_else(|| OpError::Failed("no file name".into()))?;
    let name = validate_batch_name(name)?;
    let target = dir.join(name);
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)?;
    file.sync_all()?;
    drop(file);
    journal.undo.push(Undo::Remove {
        path: target,
        is_dir: false,
    });
    Ok(Summary {
        completed: 1,
        skipped: 0,
        bytes: 0,
        ..Summary::default()
    })
}

fn symlink_entry(plan: &Plan, journal: &mut Journal) -> Result<Summary, OpError> {
    let dir = plan
        .dest_dir
        .as_ref()
        .ok_or_else(|| OpError::Failed("no destination directory".into()))?;
    let name = plan
        .new_name
        .as_deref()
        .ok_or_else(|| OpError::Failed("no link name".into()))?;
    let name = validate_batch_name(name)?;
    let target = plan
        .sources
        .first()
        .ok_or_else(|| OpError::Failed("no link target".into()))?;
    let link = dir.join(name);
    if fs::symlink_metadata(&link).is_ok() {
        return Err(OpError::Failed(format!(
            "{} already exists",
            link.display()
        )));
    }
    std::os::unix::fs::symlink(target, &link)?;
    journal.undo.push(Undo::Remove {
        path: link,
        is_dir: false,
    });
    Ok(Summary {
        completed: 1,
        skipped: 0,
        bytes: 0,
        ..Summary::default()
    })
}

fn chmod(plan: &Plan, journal: &mut Journal) -> Result<Summary, OpError> {
    let mode = plan
        .mode
        .ok_or_else(|| OpError::Failed("no permission mode".into()))?
        & 0o777;
    for path in &plan.sources {
        let meta = fs::symlink_metadata(path)?;
        let old = (meta.permissions().mode() & 0o7777) as u32;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
        journal.undo.push(Undo::Mode {
            path: path.clone(),
            mode: old,
        });
    }
    Ok(Summary {
        completed: plan.sources.len(),
        skipped: 0,
        failed: 0,
        bytes: 0,
        ..Summary::default()
    })
}

fn rename(
    plan: &Plan,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
    journal: &mut Journal,
) -> Result<Summary, OpError> {
    check_cancel(cancel)?;
    let source = plan
        .sources
        .first()
        .ok_or_else(|| OpError::Failed("nothing to rename".into()))?;
    let parent = source
        .parent()
        .ok_or_else(|| OpError::Failed("cannot rename the root".into()))?;
    let name = plan
        .new_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| OpError::Failed("Name is empty".into()))?;
    if name.contains('/') || name == "." || name == ".." {
        return Err(OpError::Failed("Enter a single file or folder name".into()));
    }
    let target = parent.join(name);
    if &target == source {
        return Ok(Summary {
            completed: 0,
            skipped: 1,
            bytes: 0,
            ..Summary::default()
        });
    }
    let target = resolve_conflict(&target, plan, tx, cancel, &mut None)?;
    let Some(target) = target else {
        return Ok(Summary {
            completed: 0,
            skipped: 1,
            bytes: 0,
            ..Summary::default()
        });
    };
    revalidate_source(source)?;
    if fs::symlink_metadata(&target).is_ok() {
        remove_path(&target)?;
    }
    fs::rename(source, &target)?;
    journal.undo.push(Undo::Rename {
        from: target.clone(),
        to: source.clone(),
    });
    journal.redo.push(Redo::Rename {
        from: source.clone(),
        to: target,
    });
    Ok(Summary {
        completed: 1,
        skipped: 0,
        bytes: 0,
        ..Summary::default()
    })
}

/// Rename several entries in one directory without ever overwriting a file.
///
/// Targets are preflighted as a set, so a swap (`a→b`, `b→a`) is allowed while
/// a duplicate target or an unrelated existing entry is refused before any
/// change. `rename_pairs` then stages every source through a unique temporary
/// name before installing the final names.
fn batch_rename(
    plan: &Plan,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
    journal: &mut Journal,
) -> Result<Summary, OpError> {
    check_cancel(cancel)?;
    let dir = plan
        .dest_dir
        .as_ref()
        .ok_or_else(|| OpError::Failed("no destination directory".into()))?;
    if plan.renames.is_empty() {
        return Err(OpError::Failed("nothing to rename".into()));
    }
    let mut seen_sources = HashSet::new();
    let mut seen_targets = HashSet::new();
    let mut pairs = Vec::new();
    let mut skipped = 0usize;
    for (source, name) in &plan.renames {
        if source.parent() != Some(dir.as_path()) {
            return Err(OpError::Failed(format!(
                "{} is not in the rename directory",
                source.display()
            )));
        }
        if !seen_sources.insert(source.clone()) {
            return Err(OpError::Failed(format!(
                "{} is selected more than once",
                source.display()
            )));
        }
        let name = validate_batch_name(name)?;
        let target = dir.join(name);
        if target == *source {
            skipped += 1;
            continue;
        }
        if !seen_targets.insert(target.clone()) {
            return Err(OpError::Refused(format!(
                "two selected items would be renamed to {}. No items were renamed.",
                target.display()
            )));
        }
        pairs.push((source.clone(), target));
    }
    for target in &seen_targets {
        let target_is_source = plan.renames.iter().any(|(source, _)| source == target);
        if fs::symlink_metadata(target).is_ok() && !target_is_source {
            return Err(OpError::Refused(format!(
                "cannot rename: {} already exists. No items were renamed.",
                target.display()
            )));
        }
    }
    if pairs.is_empty() {
        return Ok(Summary {
            completed: 0,
            skipped,
            bytes: 0,
            ..Summary::default()
        });
    }
    let _ = tx.send(Msg::Progress {
        done: 0,
        total: pairs.len() as u32,
        current: "Renaming…".into(),
    });
    rename_pairs(&pairs).map_err(OpError::Failed)?;
    journal.undo.push(Undo::BatchRename {
        renames: pairs
            .iter()
            .map(|(source, target)| (target.clone(), source.clone()))
            .collect(),
    });
    journal.redo.push(Redo::BatchRename {
        renames: pairs.clone(),
    });
    let _ = tx.send(Msg::Progress {
        done: pairs.len() as u32,
        total: pairs.len() as u32,
        current: String::new(),
    });
    Ok(Summary {
        completed: pairs.len(),
        skipped,
        bytes: 0,
        ..Summary::default()
    })
}

/// Rename a set of same-directory paths through temporary names. Preflight
/// allows targets that are also sources (swaps), refuses duplicates and
/// unrelated existing targets, and rolls back every staged name on failure.
fn rename_pairs(pairs: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    if pairs.is_empty() {
        return Ok(());
    }
    let mut sources = HashSet::new();
    let mut targets = HashSet::new();
    for (source, target) in pairs {
        if source.parent() != target.parent() {
            return Err(format!(
                "{} and {} are in different directories",
                source.display(),
                target.display()
            ));
        }
        if !sources.insert(source.clone()) {
            return Err(format!("{} is selected more than once", source.display()));
        }
        if !targets.insert(target.clone()) {
            return Err(format!(
                "two items would be renamed to {}",
                target.display()
            ));
        }
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("{} has no UTF-8 file name", target.display()))?;
        validate_batch_name(name).map_err(|e| match e {
            OpError::Failed(s) | OpError::Refused(s) => s,
            OpError::Cancelled => "cancelled".into(),
        })?;
    }
    for target in &targets {
        let target_is_source = pairs.iter().any(|(source, _)| source == target);
        if fs::symlink_metadata(target).is_ok() && !target_is_source {
            return Err(format!("{} already exists", target.display()));
        }
    }
    for source in &sources {
        if fs::symlink_metadata(source).is_err() {
            return Err(format!("{} is no longer present", source.display()));
        }
    }

    let mut staged: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::new();
    for (i, (source, target)) in pairs.iter().enumerate() {
        let temp =
            batch_temp_path(source.parent().unwrap_or(Path::new(".")), i).map_err(|e| match e {
                OpError::Failed(s) | OpError::Refused(s) => s,
                OpError::Cancelled => "cancelled".into(),
            })?;
        if let Err(e) = fs::rename(source, &temp) {
            let rollback = rollback_batch(&staged, &[]);
            return Err(format!(
                "cannot stage {}: {e}. {}{}",
                source.display(),
                if rollback.is_empty() {
                    "Rolled back.".into()
                } else {
                    format!("Rollback incomplete: {}.", rollback.join("; "))
                },
                ""
            ));
        }
        staged.push((source.clone(), temp, target.clone()));
    }

    let mut finalized = vec![false; staged.len()];
    for i in 0..staged.len() {
        let (_, temp, target) = staged[i].clone();
        if fs::symlink_metadata(&target).is_ok() {
            let rollback = rollback_batch(&staged, &finalized);
            return Err(format!(
                "{} appeared while renaming; no items were overwritten. {}{}",
                target.display(),
                if rollback.is_empty() {
                    "Rolled back.".into()
                } else {
                    format!("Rollback incomplete: {}.", rollback.join("; "))
                },
                ""
            ));
        }
        if let Err(e) = fs::rename(&temp, &target) {
            let rollback = rollback_batch(&staged, &finalized);
            return Err(format!(
                "cannot rename to {}: {e}. {}{}",
                target.display(),
                if rollback.is_empty() {
                    "Rolled back.".into()
                } else {
                    format!("Rollback incomplete: {}.", rollback.join("; "))
                },
                ""
            ));
        }
        finalized[i] = true;
    }
    Ok(())
}

fn validate_batch_name(name: &str) -> Result<&str, OpError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(OpError::Failed("A new name is empty".into()));
    }
    if name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err(OpError::Failed(format!(
            "{name:?} is not a single file name"
        )));
    }
    Ok(name)
}

fn batch_temp_path(dir: &Path, index: usize) -> Result<PathBuf, OpError> {
    let pid = std::process::id();
    for attempt in 0..10_000u32 {
        let candidate = dir.join(format!(".millscale-rename-{pid}-{index}-{attempt}"));
        if fs::symlink_metadata(&candidate).is_err() {
            return Ok(candidate);
        }
    }
    Err(OpError::Failed(
        "cannot allocate a temporary rename name".into(),
    ))
}

/// Undo the staging phase. Finalized entries are first moved back to their
/// temporary names, then every temporary is restored to its source. Returns
/// human-readable failures; an empty vector means the rollback completed.
fn rollback_batch(staged: &[(PathBuf, PathBuf, PathBuf)], finalized: &[bool]) -> Vec<String> {
    let mut errors = Vec::new();
    for (i, (_, temp, target)) in staged.iter().enumerate() {
        if finalized.get(i).copied().unwrap_or(false)
            && target.exists()
            && let Err(e) = fs::rename(target, temp)
        {
            errors.push(format!("{} → {}: {e}", target.display(), temp.display()));
        }
    }
    for (source, temp, _) in staged {
        if temp.exists()
            && let Err(e) = fs::rename(temp, source)
        {
            errors.push(format!("{} → {}: {e}", temp.display(), source.display()));
        }
    }
    errors
}

fn transfer(
    plan: &Plan,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
    journal: &mut Journal,
) -> Result<Summary, OpError> {
    let dest_dir = plan
        .dest_dir
        .as_ref()
        .ok_or_else(|| OpError::Failed("no destination directory".into()))?;
    if !dest_dir.is_dir() {
        return Err(OpError::Failed(format!(
            "destination is not a directory: {}",
            dest_dir.display()
        )));
    }
    let total = plan.sources.len().max(1) as u32;
    let mut summary = Summary {
        completed: 0,
        skipped: 0,
        bytes: 0,
        ..Summary::default()
    };
    // Hard-link identity and metadata policy are scoped to one plan: links only
    // exist where the whole set of names is being reproduced together.
    let mut links: HashMap<LinkKey, PathBuf> = HashMap::new();
    let policy = CopyPolicy::detect();
    let mut fidelity = FidelitySummary::default();
    let mut ctx = TransferCtx {
        plan,
        tx,
        cancel,
        journal,
        links: &mut links,
        policy: &policy,
        fidelity: &mut fidelity,
        sticky: None,
    };
    for (i, source) in plan.sources.iter().enumerate() {
        check_cancel(cancel)?;
        let _ = tx.send(Msg::Progress {
            done: i as u32,
            total,
            current: source.display().to_string(),
        });
        let Some(name) = source.file_name() else {
            return Err(OpError::Failed(format!(
                "cannot use {} as a source",
                source.display()
            )));
        };
        let target = dest_dir.join(name);
        if dest_dir.starts_with(source) {
            return Err(OpError::Failed(format!(
                "cannot copy {} into itself",
                source.display()
            )));
        }
        match transfer_one(source, &target, &mut ctx) {
            Ok(OneResult::Done(bytes)) => {
                summary.completed += 1;
                summary.bytes += bytes;
                let _ = tx.send(Msg::Item {
                    path: source.clone(),
                    outcome: ItemOutcome::Done,
                    reason: None,
                });
            }
            Ok(OneResult::Skipped) => {
                summary.skipped += 1;
                let _ = tx.send(Msg::Item {
                    path: source.clone(),
                    outcome: ItemOutcome::Skipped,
                    reason: None,
                });
            }
            Err(OpError::Cancelled) => return Err(OpError::Cancelled),
            Err(OpError::Refused(reason)) | Err(OpError::Failed(reason)) => {
                summary.failed += 1;
                let _ = tx.send(Msg::Item {
                    path: source.clone(),
                    outcome: ItemOutcome::Failed,
                    reason: Some(reason),
                });
            }
        }
    }
    let _ = tx.send(Msg::Progress {
        done: total,
        total,
        current: String::new(),
    });
    summary.fidelity = fidelity;
    if summary.completed == 0 && summary.failed > 0 {
        return Err(OpError::Failed(format!(
            "all {} item(s) failed; nothing was committed",
            summary.failed
        )));
    }
    Ok(summary)
}

enum OneResult {
    Done(u64),
    Skipped,
}

/// Everything one plan's entries share: conflict policy, cancellation, undo
/// log, hard-link map and metadata policy. Bundled so recursion cannot pass the
/// pieces in the wrong order.
struct TransferCtx<'a> {
    plan: &'a Plan,
    tx: &'a Sender<Msg>,
    cancel: &'a AtomicBool,
    journal: &'a mut Journal,
    links: &'a mut HashMap<LinkKey, PathBuf>,
    policy: &'a CopyPolicy,
    fidelity: &'a mut FidelitySummary,
    sticky: Option<Policy>,
}

fn transfer_one(source: &Path, target: &Path, ctx: &mut TransferCtx) -> Result<OneResult, OpError> {
    check_cancel(ctx.cancel)?;
    revalidate_source(source)?;
    let source_meta = fs::symlink_metadata(source)?;
    let target_meta = fs::symlink_metadata(target).ok();
    let is_copy = matches!(ctx.plan.kind, Kind::Copy | Kind::Duplicate);

    if let Some(tm) = &target_meta
        && source_meta.is_dir()
        && tm.is_dir()
    {
        // Merge directory trees; conflicts inside ask through the same policy.
        let (bytes, skipped) = merge_tree(source, target, ctx)?;
        if !is_copy {
            if skipped > 0 {
                return Err(OpError::Failed(format!(
                    "{} was kept because {skipped} child item(s) were skipped",
                    source.display()
                )));
            }
            // Source is removed only after all children were committed.
            fs::remove_dir(source)?;
            ctx.journal.undo.push(Undo::Remove {
                path: source.to_path_buf(),
                is_dir: true,
            });
        }
        return Ok(OneResult::Done(bytes));
    }

    let target = if ctx.plan.kind == Kind::Duplicate {
        // Duplicate never asks: an existing destination gets a Keep-both name.
        if fs::symlink_metadata(target).is_ok() {
            unique_path(target)
        } else {
            target.to_path_buf()
        }
    } else {
        let Some(target) = resolve_conflict(target, ctx.plan, ctx.tx, ctx.cancel, &mut ctx.sticky)?
        else {
            return Ok(OneResult::Skipped);
        };
        target
    };

    if !is_copy && same_device(source, &target) {
        fs::rename(source, &target)?;
        ctx.journal.undo.push(Undo::MoveBack {
            from: target.clone(),
            to: source.to_path_buf(),
        });
        ctx.journal.redo.push(Redo::Move {
            from: source.to_path_buf(),
            to: target,
        });
        return Ok(OneResult::Done(source_meta.len()));
    }

    let bytes = copy_entry(
        source,
        &target,
        ctx.policy,
        ctx.links,
        ctx.fidelity,
        ctx.cancel,
    )?;
    if !is_copy {
        remove_path(source)?;
        ctx.journal.undo.push(Undo::MoveBack {
            from: target.clone(),
            to: source.to_path_buf(),
        });
        ctx.journal.redo.push(Redo::Move {
            from: source.to_path_buf(),
            to: target,
        });
    } else {
        ctx.journal.undo.push(Undo::Remove {
            path: target.clone(),
            is_dir: source_meta.is_dir(),
        });
    }
    Ok(OneResult::Done(bytes))
}

fn merge_tree(
    source: &Path,
    target: &Path,
    ctx: &mut TransferCtx,
) -> Result<(u64, usize), OpError> {
    let mut bytes = 0u64;
    let mut skipped = 0usize;
    for entry in fs::read_dir(source)? {
        check_cancel(ctx.cancel)?;
        let entry = entry?;
        let child_source = entry.path();
        let child_target = target.join(entry.file_name());
        match transfer_one(&child_source, &child_target, ctx)? {
            OneResult::Done(n) => bytes += n,
            OneResult::Skipped => skipped += 1,
        }
    }
    Ok((bytes, skipped))
}

/// Copy one entry — bytes, links, mode, ownership, xattrs, ACLs and timestamps.
///
/// Every destination is written to a unique temporary sibling and renamed into
/// place, so a failure never leaves a half-written file at the final name. On
/// failure the temporary is removed and the error propagates; the caller only
/// removes a move source after this returns `Ok`.
fn copy_entry(
    source: &Path,
    target: &Path,
    policy: &CopyPolicy,
    links: &mut HashMap<LinkKey, PathBuf>,
    fidelity: &mut FidelitySummary,
    cancel: &AtomicBool,
) -> Result<u64, OpError> {
    check_cancel(cancel)?;
    let meta = fidelity::stat_path(source)?;

    if meta.is_symlink() {
        let link = fs::read_link(source)?;
        let temp = temp_path(target);
        symlink(&link, &temp)?;
        // Link text plus the link's own timestamps and ownership. There is no
        // portable xattr namespace for symlinks on Linux.
        let report = match fidelity::apply_metadata(&temp, &meta, policy) {
            Ok(report) => report,
            Err(e) => {
                let _ = remove_path(&temp);
                return Err(e.into());
            }
        };
        fidelity.record(&report, false);
        commit_temp(&temp, target)?;
        return Ok(0);
    }

    if meta.is_dir() {
        let temp = temp_path(target);
        fs::create_dir(&temp)?;
        let mut bytes = 0u64;
        for entry in fs::read_dir(source)? {
            check_cancel(cancel)?;
            let entry = entry?;
            let child = entry.path();
            let child_target = temp.join(entry.file_name());
            match copy_entry(&child, &child_target, policy, links, fidelity, cancel) {
                Ok(n) => bytes += n,
                Err(e) => {
                    // A partial tree must not survive; it is our own temp path,
                    // never a user-visible destination.
                    let _ = remove_path(&temp);
                    return Err(e);
                }
            }
        }
        // Directory metadata is applied last: a read-only directory mode must
        // not prevent the children from being created.
        let report = match fidelity::apply_with_xattrs(source, &temp, &meta, policy) {
            Ok(report) => report,
            Err(e) => {
                let _ = remove_path(&temp);
                return Err(e.into());
            }
        };
        fidelity.record(&report, true);
        commit_temp(&temp, target)?;
        return Ok(bytes);
    }

    if !meta.is_reg() {
        return Err(OpError::Failed(format!(
            "unsupported file type: {}",
            source.display()
        )));
    }

    // Reproduce hard-link identity: the second name for an inode becomes a link
    // to the first committed destination rather than a second copy. `EXDEV`
    // (for example a bind-mount boundary or a destination on another fs) means
    // the pair cannot share an inode; fall back to an independent copy.
    let key = fidelity::link_key(&meta);
    if let Some(key) = key
        && let Some(existing) = links.get(&key)
    {
        let temp = temp_path(target);
        match fidelity::link_existing(existing, &temp) {
            Ok(()) => {
                fidelity.hardlinks_joined += 1;
                commit_temp(&temp, target)?;
                return Ok(0);
            }
            Err(e) if e.raw_os_error() == Some(millscale_io::Errno::EXDEV) => {}
            Err(e) => return Err(e.into()),
        }
    }

    // No-follow read: the entry was classified from `lstat` above; if it is
    // swapped for a symlink between the stat and the open, refuse rather than
    // read an unexpected target.
    let input = OpenOptions::new()
        .read(true)
        .custom_flags(millscale_io::consts::O_NOFOLLOW as i32)
        .open(source)?;
    let temp = temp_path(target);
    let output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let copied = match fidelity::copy_contents(&input, &output, meta.stx_size) {
        Ok(v) => v,
        Err(e) => {
            let _ = remove_path(&temp);
            return Err(e.into());
        }
    };
    if let Err(e) = output.sync_all() {
        let _ = remove_path(&temp);
        return Err(e.into());
    }
    drop(output);
    drop(input);
    let report = match fidelity::apply_with_xattrs(source, &temp, &meta, policy) {
        Ok(report) => report,
        Err(e) => {
            let _ = remove_path(&temp);
            return Err(e.into());
        }
    };
    fidelity.record(&report, true);
    if let Err(e) = commit_temp(&temp, target) {
        let _ = remove_path(&temp);
        return Err(e);
    }
    if let Some(key) = key {
        links.entry(key).or_insert_with(|| target.to_path_buf());
    }
    Ok(copied.0)
}

fn commit_temp(temp: &Path, target: &Path) -> Result<(), OpError> {
    if fs::symlink_metadata(target).is_ok() {
        remove_path(target)?;
    }
    fs::rename(temp, target)?;
    Ok(())
}

fn resolve_conflict(
    target: &Path,
    _plan: &Plan,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
    sticky: &mut Option<Policy>,
) -> Result<Option<PathBuf>, OpError> {
    check_cancel(cancel)?;
    if fs::symlink_metadata(target).is_err() {
        return Ok(Some(target.to_path_buf()));
    }
    if let Some(policy) = *sticky {
        return apply_policy(policy, target);
    }
    let (ptx, prx) = mpsc::channel();
    if tx
        .send(Msg::NeedPolicy {
            conflicts: vec![target.to_path_buf()],
            responder: ptx,
        })
        .is_err()
    {
        return Err(OpError::Cancelled);
    }
    let policy = prx.recv().map_err(|_| OpError::Cancelled)?;
    if policy.is_all() {
        *sticky = Some(policy.base());
    }
    apply_policy(policy.base(), target)
}

fn apply_policy(policy: Policy, target: &Path) -> Result<Option<PathBuf>, OpError> {
    match policy {
        Policy::Cancel => Err(OpError::Cancelled),
        Policy::Skip | Policy::SkipAll => Ok(None),
        Policy::KeepBoth | Policy::KeepBothAll => Ok(Some(unique_path(target))),
        Policy::Replace | Policy::ReplaceAll => Ok(Some(target.to_path_buf())),
    }
}

fn unique_path(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_stem()
        .map(|s| s.to_os_string())
        .unwrap_or_else(|| OsString::from("item"));
    let ext = path.extension().map(|s| s.to_os_string());
    for n in 1..=9999u32 {
        let mut candidate = stem.clone();
        candidate.push(format!(" ({n})"));
        if let Some(ext) = &ext {
            candidate.push(".");
            candidate.push(ext);
        }
        let p = parent.join(candidate);
        if fs::symlink_metadata(&p).is_err() {
            return p;
        }
    }
    parent.join(format!("{}.replacement", path.display()))
}

fn temp_path(target: &Path) -> PathBuf {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let name = target
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "item".into());
    let pid = std::process::id();
    for n in 0..10000u32 {
        let p = parent.join(format!(".{name}.millscale-{pid}-{n}.tmp"));
        if fs::symlink_metadata(&p).is_err() {
            return p;
        }
    }
    parent.join(format!(".{name}.millscale-{pid}.tmp"))
}

fn same_device(a: &Path, b: &Path) -> bool {
    match (
        fs::symlink_metadata(a),
        b.parent().and_then(|p| fs::metadata(p).ok()),
    ) {
        (Ok(a), Some(b)) => a.dev() == b.dev(),
        _ => false,
    }
}

fn revalidate_source(path: &Path) -> Result<(), OpError> {
    fs::symlink_metadata(path).map_err(|e| {
        OpError::Failed(format!(
            "source is no longer available: {}: {e}",
            path.display()
        ))
    })?;
    Ok(())
}

fn remove_path(path: &Path) -> Result<(), OpError> {
    let md = fs::symlink_metadata(path)?;
    if md.file_type().is_dir() {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn delete(
    plan: &Plan,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
    _journal: &mut Journal,
) -> Result<Summary, OpError> {
    let total = plan.sources.len().max(1) as u32;
    let mut summary = Summary {
        completed: 0,
        skipped: 0,
        bytes: 0,
        ..Summary::default()
    };
    for (i, source) in plan.sources.iter().enumerate() {
        check_cancel(cancel)?;
        let _ = tx.send(Msg::Progress {
            done: i as u32,
            total,
            current: source.display().to_string(),
        });
        remove_path(source)?;
        summary.completed += 1;
    }
    Ok(summary)
}

fn compress(
    plan: &Plan,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
    journal: &mut Journal,
    zip: bool,
) -> Result<Summary, OpError> {
    let dir = plan
        .dest_dir
        .as_ref()
        .ok_or_else(|| OpError::Failed("no archive destination".into()))?;
    let name = plan
        .new_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| OpError::Failed("Archive name is empty".into()))?;
    if name.contains('/') || name == "." || name == ".." {
        return Err(OpError::Failed("Enter a single archive filename".into()));
    }
    let target = dir.join(name);
    let Some(target) = resolve_conflict(&target, plan, tx, cancel, &mut None)? else {
        return Ok(Summary {
            completed: 0,
            skipped: 1,
            bytes: 0,
            ..Summary::default()
        });
    };
    let temp = temp_path(&target);
    let mut bytes = 0u64;
    let zst = plan.kind == Kind::CompressTarZst;
    if zip {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let mut z = ZipWriter::new(std::io::BufWriter::new(file));
        for source in &plan.sources {
            check_cancel(cancel)?;
            let Some(base) = source.file_name() else {
                continue;
            };
            bytes += add_zip_tree(&mut z, source, Path::new(base), cancel, tx)?;
        }
        let mut out = z.finish().map_err(|e| OpError::Failed(e.to_string()))?;
        out.flush()?;
        out.get_ref().sync_all()?;
    } else {
        // Build the TAR stream in a temporary file first, then compress it. This
        // keeps both the TAR builder and the zstd encoder streaming and avoids
        // holding the archive in memory.
        let raw = temp.with_extension("tar");
        {
            let file = OpenOptions::new().write(true).create_new(true).open(&raw)?;
            let mut tar = tar::Builder::new(std::io::BufWriter::new(file));
            for source in &plan.sources {
                check_cancel(cancel)?;
                if let Some(base) = source.file_name() {
                    bytes += add_tar_tree(&mut tar, source, Path::new(base), cancel, tx)?;
                }
            }
            let mut out = tar.into_inner()?;
            out.flush()?;
            out.get_ref().sync_all()?;
        }
        let input = File::open(&raw)?;
        let output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        if zst {
            ruzstd::encoding::compress(
                std::io::BufReader::new(input),
                std::io::BufWriter::new(output),
                ruzstd::encoding::CompressionLevel::Fastest,
            );
        } else {
            let enc = GzEncoder::new(std::io::BufWriter::new(output), Compression::default());
            let mut enc = enc;
            std::io::copy(&mut std::io::BufReader::new(input), &mut enc)?;
            let mut out = enc.finish()?;
            out.flush()?;
            out.get_ref().sync_all()?;
        }
        let _ = fs::remove_file(&raw);
    }
    commit_temp(&temp, &target)?;
    journal.undo.push(Undo::Remove {
        path: target,
        is_dir: false,
    });
    Ok(Summary {
        completed: plan.sources.len(),
        skipped: 0,
        bytes,
        ..Summary::default()
    })
}

fn add_zip_tree<W: Write + std::io::Seek>(
    z: &mut ZipWriter<W>,
    source: &Path,
    name: &Path,
    cancel: &AtomicBool,
    tx: &Sender<Msg>,
) -> Result<u64, OpError> {
    check_cancel(cancel)?;
    let md = fs::symlink_metadata(source)?;
    if md.file_type().is_symlink() {
        tx.send(Msg::Progress {
            done: 0,
            total: 0,
            current: format!("skipping symlink {}", source.display()),
        })
        .ok();
        return Ok(0);
    }
    let name_s = name.to_string_lossy().replace('\\', "/");
    let opts = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(md.permissions().mode());
    if md.is_dir() {
        z.add_directory(format!("{name_s}/"), opts)
            .map_err(|e| OpError::Failed(e.to_string()))?;
        let mut bytes = 0u64;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            bytes += add_zip_tree(z, &entry.path(), &name.join(entry.file_name()), cancel, tx)?;
        }
        Ok(bytes)
    } else if md.is_file() {
        z.start_file(name_s, opts)
            .map_err(|e| OpError::Failed(e.to_string()))?;
        let mut f = File::open(source)?;
        let n = std::io::copy(&mut f, z).map_err(|e| OpError::Failed(e.to_string()))?;
        let _ = tx.send(Msg::Progress {
            done: 0,
            total: 0,
            current: source.display().to_string(),
        });
        Ok(n)
    } else {
        Ok(0)
    }
}

fn add_tar_tree<W: Write>(
    tar: &mut tar::Builder<W>,
    source: &Path,
    name: &Path,
    cancel: &AtomicBool,
    tx: &Sender<Msg>,
) -> Result<u64, OpError> {
    check_cancel(cancel)?;
    let md = fs::symlink_metadata(source)?;
    if md.file_type().is_symlink() {
        tx.send(Msg::Progress {
            done: 0,
            total: 0,
            current: format!("skipping symlink {}", source.display()),
        })
        .ok();
        return Ok(0);
    }
    if md.is_dir() {
        let mut h = tar::Header::new_gnu();
        h.set_metadata(&md);
        h.set_entry_type(tar::EntryType::Directory);
        h.set_path(name)
            .map_err(|e| OpError::Failed(e.to_string()))?;
        h.set_size(0);
        h.set_cksum();
        tar.append_data(&mut h, name, std::io::empty())
            .map_err(|e| OpError::Failed(e.to_string()))?;
        let mut bytes = 0u64;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            bytes += add_tar_tree(
                tar,
                &entry.path(),
                &name.join(entry.file_name()),
                cancel,
                tx,
            )?;
        }
        Ok(bytes)
    } else if md.is_file() {
        let mut h = tar::Header::new_gnu();
        h.set_metadata(&md);
        h.set_path(name)
            .map_err(|e| OpError::Failed(e.to_string()))?;
        h.set_cksum();
        let mut f = File::open(source)?;
        let n = h.size().map_err(|e| OpError::Failed(e.to_string()))?;
        tar.append_data(&mut h, name, &mut f)
            .map_err(|e| OpError::Failed(e.to_string()))?;
        let _ = tx.send(Msg::Progress {
            done: 0,
            total: 0,
            current: source.display().to_string(),
        });
        Ok(n)
    } else {
        Ok(0)
    }
}

fn safe_archive_path(path: &Path) -> Option<PathBuf> {
    millscale_archive::safe_relative_path(path)
}

fn extract(
    plan: &Plan,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
    journal: &mut Journal,
) -> Result<Summary, OpError> {
    let archive = plan
        .sources
        .first()
        .ok_or_else(|| OpError::Failed("no archive selected".into()))?;
    if let Some(expected) = plan.archive_identity
        && archive_identity(archive) != Some(expected)
    {
        return Err(OpError::Refused(
            "archive changed since it was listed; nothing was extracted".into(),
        ));
    }
    let dir = plan
        .dest_dir
        .as_ref()
        .ok_or_else(|| OpError::Failed("no extraction destination".into()))?;
    let name = plan
        .new_name
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("extracted");
    let target = dir.join(name);
    let Some(target) = resolve_conflict(&target, plan, tx, cancel, &mut None)? else {
        return Ok(Summary {
            completed: 0,
            skipped: 1,
            bytes: 0,
            ..Summary::default()
        });
    };
    let temp = temp_path(&target);
    fs::create_dir(&temp)?;
    let mut progress = |done: u64, total: u64, current: &str| {
        let _ = tx.send(Msg::Progress {
            done: done.min(u32::MAX as u64) as u32,
            total: total.min(u32::MAX as u64) as u32,
            current: current.to_string(),
        });
    };
    let result = millscale_archive::extract(
        archive,
        &temp,
        cancel,
        millscale_archive::Limits::default(),
        &mut progress,
    )
    .map_err(OpError::Failed);
    let (bytes, skipped) = match result {
        Ok((n, skipped)) => (n, skipped),
        Err(e) => {
            let _ = fs::remove_dir_all(&temp);
            return Err(e);
        }
    };
    commit_temp(&temp, &target)?;
    journal.undo.push(Undo::Remove {
        path: target,
        is_dir: true,
    });
    Ok(Summary {
        completed: 1,
        skipped,
        bytes,
        ..Summary::default()
    })
}

fn extract_entries(
    plan: &Plan,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
    journal: &mut Journal,
) -> Result<Summary, OpError> {
    let archive = plan
        .sources
        .first()
        .ok_or_else(|| OpError::Failed("no archive selected".into()))?;
    if let Some(expected) = plan.archive_identity
        && archive_identity(archive) != Some(expected)
    {
        return Err(OpError::Refused(
            "archive changed since it was listed; nothing was extracted".into(),
        ));
    }
    let dir = plan
        .dest_dir
        .as_ref()
        .ok_or_else(|| OpError::Failed("no extraction destination".into()))?;
    let name = plan
        .new_name
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("extracted");
    let target = dir.join(name);
    let Some(target) = resolve_conflict(&target, plan, tx, cancel, &mut None)? else {
        return Ok(Summary {
            completed: 0,
            skipped: 1,
            bytes: 0,
            ..Summary::default()
        });
    };
    let temp = temp_path(&target);
    fs::create_dir(&temp)?;
    let mut progress = |done: u64, total: u64, current: &str| {
        let _ = tx.send(Msg::Progress {
            done: done.min(u32::MAX as u64) as u32,
            total: total.min(u32::MAX as u64) as u32,
            current: current.to_string(),
        });
    };
    let result = millscale_archive::extract_selected(
        archive,
        &temp,
        &plan.selection,
        cancel,
        millscale_archive::Limits::default(),
        &mut progress,
    )
    .map_err(OpError::Failed);
    let (bytes, skipped, created) = match result {
        Ok((n, skipped, created)) => (n, skipped, created),
        Err(e) => {
            let _ = fs::remove_dir_all(&temp);
            return Err(e);
        }
    };
    commit_temp(&temp, &target)?;
    // Record every created path plus its ancestors so undo removes files first
    // (the worker walks in reverse), then only-empty directories. A user file
    // added later makes a directory removal fail and is reported, never swept.
    let mut paths = vec![target.clone()];
    for rel in created {
        let mut path = target.join(rel);
        while path != target {
            paths.push(path.clone());
            if !path.pop() {
                break;
            }
        }
    }
    paths.sort_by_key(|path| path.components().count());
    paths.dedup();
    journal.undo.push(Undo::RemovePaths { paths });
    Ok(Summary {
        completed: 1,
        skipped,
        bytes,
        ..Summary::default()
    })
}

/// The two pieces of host state a Trash move depends on. Tests supply explicit
/// roots and a synthetic mount table, so a destructive check never consults the
/// live host (ADR-0009 §8, incident 2026-11-29).
struct TrashEnv {
    home_root: PathBuf,
    mounts: Option<String>,
}

impl TrashEnv {
    fn from_process() -> Result<Self, OpError> {
        let home_root = trash_root().map_err(|e| match e {
            OpError::Failed(message) => OpError::Refused(message),
            other => other,
        })?;
        Ok(Self {
            home_root,
            mounts: fs::read_to_string("/proc/self/mounts").ok(),
        })
    }
}

fn trash(
    plan: &Plan,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
    journal: &mut Journal,
) -> Result<Summary, OpError> {
    let env = TrashEnv::from_process()?;
    trash_in(plan, tx, cancel, journal, &env)
}

fn trash_in(
    plan: &Plan,
    tx: &Sender<Msg>,
    cancel: &AtomicBool,
    journal: &mut Journal,
    env: &TrashEnv,
) -> Result<Summary, OpError> {
    // Phase 1: refuse a read-only mount before creating any Trash directory.
    // A multi-selection that includes one read-only mount must not leave an
    // empty Trash root (or an earlier item) behind.
    for source in &plan.sources {
        check_cancel(cancel)?;
        refuse_read_only(source, env)?;
    }
    // Phase 2: resolve every destination before moving anything. A read-only
    // or unusable filesystem is then reported before the first rename instead
    // of leaving a multi-selection partly trashed.
    let mut targets = Vec::with_capacity(plan.sources.len());
    for source in &plan.sources {
        check_cancel(cancel)?;
        targets.push((source.clone(), trash_root_for(source, env)?));
    }
    let total = targets.len().max(1) as u32;
    let mut summary = Summary {
        completed: 0,
        skipped: 0,
        bytes: 0,
        ..Summary::default()
    };
    for (i, (source, root)) in targets.iter().enumerate() {
        check_cancel(cancel)?;
        let _ = tx.send(Msg::Progress {
            done: i as u32,
            total,
            current: source.display().to_string(),
        });
        summary.completed += usize::from(trash_one(source, root, journal)?);
    }
    Ok(summary)
}

/// Refuse a source on a read-only mount with an actionable message. The raw
/// `EROFS` from the first write used to be the only feedback, which made a
/// refused F8 look like a screen flash on read-only server/removable mounts.
fn refuse_read_only(source: &Path, env: &TrashEnv) -> Result<(), OpError> {
    let Some(mount) = env
        .mounts
        .as_deref()
        .and_then(|table| source_mount(table, source))
    else {
        return Ok(());
    };
    if !mount.read_only {
        return Ok(());
    }
    Err(OpError::Refused(format!(
        "read-only mount {}: cannot move {} to Trash. No files were moved.",
        mount.path.display(),
        source.display()
    )))
}

/// Create the freedesktop `files/` and `info/` children of a Trash root.
fn ensure_trash_layout(root: &Path) -> std::io::Result<()> {
    fs::create_dir_all(root.join("files"))?;
    fs::create_dir_all(root.join("info"))?;
    Ok(())
}

/// A temporary file is only considered stale after an hour. A live PID or the
/// current process is never included, and the scan is one directory deep.
const TEMP_STALE_AFTER: Duration = Duration::from_secs(3600);

/// Scan `dir` for Millscale's own abandoned temporary files.
///
/// Two shapes exist: `.{name}.millscale-{pid}-{n}.tmp` from copy/archive writes
/// and `.millscale-rename-{pid}-{index}-{attempt}` from batch rename. Only
/// regular files owned by the current user, older than [`TEMP_STALE_AFTER`],
/// whose recorded process is gone are returned. Symlinks are never followed.
fn stale_temp_candidates(dir: &Path) -> Result<Vec<(PathBuf, u64)>, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let uid = millscale_io::fs::geteuid();
    let current = std::process::id();
    let mut out = Vec::new();
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = temp_owner_pid(&name.to_string_lossy()) else {
            continue;
        };
        if pid == current || Path::new("/proc").join(pid.to_string()).exists() {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() || meta.uid() != uid {
            continue;
        }
        let age = now.saturating_sub(meta.mtime());
        if age < TEMP_STALE_AFTER.as_secs() as i64 {
            continue;
        }
        out.push((path, meta.len()));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// The PID encoded in one of Millscale's temporary names, if it is one.
fn temp_owner_pid(name: &str) -> Option<u32> {
    let rest = if let Some(rest) = name.strip_prefix(".millscale-rename-") {
        rest
    } else if name.ends_with(".tmp") {
        let at = name.rfind(".millscale-")?;
        &name[at + ".millscale-".len()..]
    } else {
        return None;
    };
    let pid = rest.split('-').next()?.parse::<u32>().ok()?;
    (pid > 0).then_some(pid)
}

/// Scan on an operation worker and report candidates; the command itself never
/// deletes anything without the explicit confirmation dialog.
pub fn start_temp_scan(
    dir: PathBuf,
    tx: Sender<Msg>,
    notify: Option<crate::platform::Notify>,
) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    spawn_op("ms-temp-scan", tx.clone(), notify, move || {
        if c.load(Ordering::Relaxed) {
            return;
        }
        let (files, error) = match stale_temp_candidates(&dir) {
            Ok(files) => (files, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        let _ = tx.send(Msg::TempCandidates { dir, files, error });
    });
    Handle { cancel }
}

/// Compute one file's SHA-256 on a worker. The caller triggers this
/// explicitly from Properties; it is never speculative.
pub fn start_checksum(
    path: PathBuf,
    tx: Sender<Msg>,
    notify: Option<crate::platform::Notify>,
) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    spawn_op("ms-checksum", tx.clone(), notify, move || {
        use std::io::Read;
        let result = (|| {
            let mut file = File::open(&path).map_err(|e| e.to_string())?;
            let mut hasher = crate::sha256::Sha256::new();
            let mut buf = vec![0u8; 64 * 1024];
            let mut total = 0u64;
            loop {
                if c.load(Ordering::Relaxed) {
                    return Err("cancelled".to_string());
                }
                let n = match file.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e.to_string()),
                };
                hasher.update(&buf[..n]);
                total = total.saturating_add(n as u64);
            }
            let mut out = String::with_capacity(64);
            for byte in hasher.finish() {
                out.push_str(&format!("{byte:02x}"));
            }
            Ok((out, total))
        })();
        let _ = tx.send(match result {
            Ok((hex, bytes)) => Msg::Checksum {
                path,
                hex: Some(hex),
                bytes,
                error: None,
            },
            Err(error) => Msg::Checksum {
                path,
                hex: None,
                bytes: 0,
                error: Some(error),
            },
        });
    });
    Handle { cancel }
}

/// Resolve one uid/gid pair on a worker. Unknown ids stay numeric in the UI.
pub fn start_identity(
    uid: u32,
    gid: u32,
    tx: Sender<Msg>,
    notify: Option<crate::platform::Notify>,
) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    spawn_op("ms-identity", tx.clone(), notify, move || {
        let identity = crate::identity::load();
        let _ = tx.send(Msg::Identity {
            uid,
            gid,
            user: identity.user(uid).map(str::to_string),
            group: identity.group(gid).map(str::to_string),
        });
    });
    Handle { cancel }
}

/// Compute a directory's logical size on an operation worker. Symlinks are not
/// followed; unreadable subtrees are counted and the caller can show a partial
/// result.
pub fn start_dir_size(
    path: PathBuf,
    tx: Sender<Msg>,
    notify: Option<crate::platform::Notify>,
) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    spawn_op("ms-dir-size", tx.clone(), notify, move || {
        use millscale_io::{consts::*, fs, walk};
        let mut bytes = path.as_os_str().as_encoded_bytes().to_vec();
        bytes.push(0);
        let fd = unsafe {
            fs::openat(
                AT_FDCWD,
                bytes.as_ptr(),
                O_RDONLY | O_DIRECTORY | O_CLOEXEC,
                0,
            )
        };
        let free_bytes = fs::statfs(&bytes).ok().map(|s| {
            let unit = if s.f_frsize > 0 {
                s.f_frsize as u64
            } else {
                s.f_bsize.max(0) as u64
            };
            s.f_bavail.saturating_mul(unit)
        });
        let msg = match fd {
            Ok(fd) => {
                let size = walk::walk_size(fd, &c);
                let _ = fs::close(fd);
                Msg::DirSize {
                    path,
                    bytes: size.bytes,
                    files: size.stats.files,
                    dirs: size.stats.dirs,
                    errors: size.stats.errors,
                    cancelled: size.cancelled,
                    free_bytes,
                    error: None,
                }
            }
            Err(e) => Msg::DirSize {
                path,
                bytes: 0,
                files: 0,
                dirs: 0,
                errors: 0,
                cancelled: false,
                free_bytes,
                error: Some(e.to_string()),
            },
        };
        let _ = tx.send(msg);
    });
    Handle { cancel }
}

/// Move one source into an explicit freedesktop Trash root and record the
/// reversal. Takes the root as an argument (like `empty_trash_contents`) so the
/// recoverability contract is testable without ever touching the operator's
/// real Trash.
fn trash_one(source: &Path, root: &Path, journal: &mut Journal) -> Result<bool, OpError> {
    let files = root.join("files");
    let info = root.join("info");
    ensure_trash_layout(root).map_err(|e| {
        OpError::Failed(format!(
            "cannot move {} to Trash: cannot prepare {} ({e}). This item was not moved.",
            source.display(),
            root.display()
        ))
    })?;
    let name = unique_trash_name(&files, &info, source.file_name());
    let dest = files.join(&name);
    let info_path = info.join(format!("{name}.trashinfo"));
    let body = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        percent_encode_path(source),
        crate::localtime::now_local()
    );
    let temp_info = info.join(format!(".{name}.{}.tmp", std::process::id()));
    fs::write(&temp_info, body).map_err(|e| {
        let _ = fs::remove_file(&temp_info);
        OpError::Failed(format!(
            "cannot move {} to Trash: cannot write {} ({e}). This item was not moved.",
            source.display(),
            info_path.display()
        ))
    })?;
    fs::rename(source, &dest).map_err(|e| {
        let _ = fs::remove_file(&temp_info);
        OpError::Failed(format!(
            "cannot move {} to Trash: {e}. No permanent deletion was attempted.",
            source.display()
        ))
    })?;
    if let Err(e) = fs::rename(&temp_info, &info_path) {
        let _ = fs::rename(&dest, source);
        let _ = fs::remove_file(&temp_info);
        return Err(OpError::Failed(format!(
            "cannot write Trash metadata for {}: {e}; source restored",
            source.display()
        )));
    }
    journal.undo.push(Undo::Restore {
        info: info_path,
        path: dest,
    });
    journal.redo.push(Redo::Trash {
        path: source.to_path_buf(),
    });
    Ok(true)
}

fn trash_root() -> Result<PathBuf, OpError> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .ok_or_else(|| OpError::Failed("HOME/XDG_DATA_HOME are unavailable".into()))?;
    Ok(base.join("Trash"))
}

fn trash_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(home) = trash_root() {
        roots.push(home);
    }
    // Test/automation isolation: never enumerate per-mount Trash roots, which
    // may contain another user's or the maintainer's real items. Destructive
    // tests already use home-only Empty Trash; this gates the read-only listing
    // too.
    if std::env::var_os("MILLSCALE_TRASH_HOME_ONLY").is_some() {
        return roots;
    }
    // Without a real uid the mount branch is refused instead of probing
    // root-owned `.Trash-0`/`.Trash/0` directories (operations audit F-A2).
    let Some(uid) = crate::mounts::current_uid() else {
        return roots;
    };
    let Ok(mounts) = fs::read_to_string("/proc/self/mounts") else {
        return roots;
    };
    roots.extend(mount_trash_roots(&mounts, &uid.to_string_lossy()));
    roots
}

/// Discover per-mount Trash roots from a mounts table. Pure function:
/// tests run against synthetic tables so no test can ever sweep the live
/// host's mounts or the maintainer's Trash (ADR-0009 §8, incident
/// 2026-11-29). Used only by the read-only Trash listing.
fn mount_trash_roots(mounts: &str, uid: &str) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in mounts.lines() {
        let mut it = line.split_whitespace();
        let _dev = it.next();
        let Some(mount) = it.next() else { continue };
        let Some(fs_type) = it.next() else { continue };
        // Never probe network mounts while building the Trash view: a timed-out
        // hard mount must not hold the list worker.
        if matches!(
            fs_type,
            "cifs" | "smb3" | "smb" | "nfs" | "nfs4" | "fuse.sshfs" | "fuse.rclone"
        ) {
            continue;
        }
        let top = crate::mounts::path_from_mount(mount);
        if !seen.insert(top.clone()) {
            continue;
        }
        for candidate in [
            top.join(format!(".Trash-{uid}")),
            top.join(".Trash").join(uid),
        ] {
            if candidate.join("files").is_dir() && candidate.join("info").is_dir() {
                roots.push(candidate);
                break;
            }
        }
    }
    roots
}

fn trash_root_for(source: &Path, env: &TrashEnv) -> Result<PathBuf, OpError> {
    let source_dev = fs::symlink_metadata(source).map(|m| m.dev()).map_err(|e| {
        OpError::Refused(format!(
            "cannot move {} to Trash: {e}. No files were moved.",
            source.display()
        ))
    })?;
    let mount = env
        .mounts
        .as_deref()
        .and_then(|table| source_mount(table, source));
    let home_root = &env.home_root;
    let home_layout = ensure_trash_layout(home_root)
        .and_then(|()| fs::metadata(home_root.join("files")))
        .map(|m| m.dev());
    let home_dev = match &home_layout {
        Ok(dev) => Some(*dev),
        Err(_) => fs::metadata(home_root.parent().unwrap_or(Path::new("/")))
            .ok()
            .map(|m| m.dev()),
    };
    if home_dev == Some(source_dev) {
        if let Err(e) = home_layout {
            return Err(OpError::Refused(format!(
                "no usable Trash at {}: cannot move {} ({e}). No files were moved.",
                home_root.display(),
                source.display()
            )));
        }
        return Ok(home_root.clone());
    }
    // Non-home filesystem: use the spec's per-mount trash directory on the
    // source filesystem. Refuse rather than copying across filesystems.
    let Some(mount) = mount else {
        return Err(OpError::Refused(format!(
            "cannot move {} to Trash: cannot determine the source mount. No files were moved.",
            source.display()
        )));
    };
    let uid = crate::mounts::current_uid().ok_or_else(|| {
        OpError::Refused(format!(
            "cannot move {} to Trash: cannot determine uid; refusing to use a mounted trash. No files were moved.",
            source.display()
        ))
    })?;
    let root = mount.path.join(format!(".Trash-{}", uid.to_string_lossy()));
    ensure_trash_layout(&root).map_err(|e| {
        OpError::Refused(format!(
            "no usable Trash at {}: cannot move {} ({e}). No files were moved; use Shift+Delete to delete permanently if the mount is writable.",
            root.display(),
            source.display()
        ))
    })?;
    Ok(root)
}

/// One mount point that contains a source path.
struct SourceMount {
    path: PathBuf,
    read_only: bool,
}

/// Find the mount containing `source`, preferring the longest matching mount
/// point (so a bind mount below `/home` wins over `/home`). `/proc/self/mounts`
/// escapes spaces and other bytes in mount points. Pure, so tests can pass a
/// synthetic table instead of reading the host's mounts.
fn source_mount(mounts: &str, source: &Path) -> Option<SourceMount> {
    let mut best: Option<(usize, SourceMount)> = None;
    for entry in crate::mounts::parse(mounts) {
        let mount = entry.path;
        let length = mount.as_os_str().len();
        let matches = mount == Path::new("/") || source == mount || source.starts_with(&mount);
        if matches && best.as_ref().is_none_or(|(len, _)| length > *len) {
            best = Some((
                length,
                SourceMount {
                    path: mount,
                    read_only: entry.options.split(',').any(|option| option == "ro"),
                },
            ));
        }
    }
    best.map(|(_, mount)| mount)
}

fn unique_trash_name(files: &Path, info: &Path, name: Option<&std::ffi::OsStr>) -> String {
    let base = name
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "item".into());
    for n in 1..=9999u32 {
        let candidate = if n == 1 {
            base.clone()
        } else {
            format!("{base}.{n}")
        };
        if fs::symlink_metadata(files.join(&candidate)).is_err()
            && !info.join(format!("{candidate}.trashinfo")).exists()
        {
            return candidate;
        }
    }
    format!("{base}.{}", std::process::id())
}

fn percent_encode_path(path: &Path) -> String {
    let mut out = String::new();
    for &b in path.as_os_str().as_encoded_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push_str(&format!("{b:02X}"));
        }
    }
    out
}

/// List home and per-mount Trash entries from an explicit set of roots. Pure
/// filesystem reads; callers run this on a worker. Bounded at 10,000 entries.
pub(crate) fn trash_entries_from_roots(roots: &[PathBuf]) -> (Vec<TrashEntry>, usize) {
    let mut out = Vec::new();
    let mut malformed = 0usize;
    for root in roots {
        let files = root.join("files");
        let info = root.join("info");
        let Ok(rd) = fs::read_dir(&files) else {
            continue;
        };
        for entry in rd.flatten() {
            if out.len() >= 10_000 {
                break;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let info_path = info.join(format!("{name}.trashinfo"));
            let Some(original) = read_trash_original(&info_path) else {
                malformed += 1;
                continue;
            };
            let date = read_info_limited(&info_path)
                .and_then(|t| {
                    t.lines()
                        .find(|l| l.starts_with("DeletionDate="))
                        .map(|l| normalize_trash_date(&l[13..]))
                })
                .unwrap_or_default();
            let metadata = fs::symlink_metadata(entry.path());
            let is_dir = metadata.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let size = metadata
                .map(|m| if m.is_dir() { 0 } else { m.len() })
                .unwrap_or(0);
            out.push(TrashEntry {
                name,
                path: entry.path(),
                info: info_path,
                raw_original: original.to_str().is_none(),
                original,
                date,
                size,
                is_dir,
                restore_prefix: restore_prefix_for(root),
            });
        }
    }
    out.sort_by(|a, b| {
        trash_date_key(&b.date)
            .cmp(&trash_date_key(&a.date))
            .then_with(|| a.name.cmp(&b.name))
    });
    (out, malformed)
}

/// Production Trash listing for the virtual Trash tab. Returns the entries and
/// a bounded diagnostic for malformed records, without touching `.trashinfo`
/// on the UI thread.
pub fn list_trash() -> (Vec<TrashEntry>, Option<String>) {
    let (entries, malformed) = trash_entries_from_roots(&trash_roots());
    let error = (malformed > 0).then(|| {
        format!("{malformed} malformed .trashinfo record(s) skipped; their items stay untouched")
    });
    (entries, error)
}

/// List home trash entries on a worker. The UI never reads `.trashinfo` or stats
/// a trashed file.
pub fn start_trash_list(tx: Sender<Msg>) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let fail = tx.clone();
    spawn_op("ms-trash-list", fail, None, move || {
        let (entries, error) = list_trash();
        let _ = tx.send(Msg::TrashEntries { entries, error });
    });
    Handle { cancel }
}

/// Comparable key for a normalized display date. Only ordering is used.
pub(crate) fn trash_date_seconds(date: &str) -> i64 {
    let Some((y, m, d, h, mi, s)) = trash_date_key(date) else {
        return 0;
    };
    (((((y as i64 * 12 + m as i64) * 31 + d as i64) * 24 + h as i64) * 60 + mi as i64) * 60)
        + s as i64
}

/// Derive the filesystem root that may contain a recorded original path.
///
/// Home Trash (`.../Trash`) has no prefix: it is writable only by this user, so
/// its records are treated as trusted. A per-mount `.Trash-$uid` or `.Trash/uid`
/// belongs to the mount, and its records may have been created by another user
/// on a shared volume; restoring outside the mount would let that metadata
/// redirect writes into unrelated paths.
fn restore_prefix_for(root: &Path) -> Option<PathBuf> {
    let name = root.file_name()?.to_string_lossy();
    if name == ".Trash" {
        return root.parent().map(Path::to_path_buf);
    }
    if name.starts_with(".Trash-") {
        return root.parent().map(Path::to_path_buf);
    }
    // `.Trash/<uid>`
    let parent = root.parent()?;
    if parent.file_name().map(|n| n == ".Trash").unwrap_or(false) {
        return parent.parent().map(Path::to_path_buf);
    }
    None
}

/// Validate a `.trashinfo` recorded path before any restore write.
fn validate_restore_path(original: &Path, prefix: Option<&Path>) -> Result<(), String> {
    if !original.is_absolute() {
        return Err("recorded original path is not absolute".into());
    }
    let mut clean = PathBuf::new();
    for c in original.components() {
        match c {
            std::path::Component::RootDir => clean.push("/"),
            std::path::Component::Normal(s) => clean.push(s),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir | std::path::Component::Prefix(_) => {
                return Err("recorded original path contains a traversal component".into());
            }
        }
    }
    if let Some(prefix) = prefix
        && !clean.starts_with(prefix)
    {
        return Err(format!(
            "recorded original path {} is outside the owning mount {}",
            clean.display(),
            prefix.display()
        ));
    }
    // Never restore into a Trash files/info directory itself.
    let comps: Vec<_> = clean
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if comps.windows(2).any(|w| {
        (w[0] == "Trash" || w[0] == ".Trash" || w[0].starts_with(".Trash-"))
            && (w[1] == "files" || w[1] == "info")
    }) {
        return Err("recorded original path points into a Trash directory".into());
    }
    Ok(())
}

/// Restore selected trash entries to their recorded original paths.
pub fn start_trash_restore(entries: Vec<TrashEntry>, tx: Sender<Msg>) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    let fail = tx.clone();
    spawn_op("ms-trash-restore", fail, None, move || {
        let mut done = 0usize;
        for (i, entry) in entries.into_iter().enumerate() {
            if c.load(Ordering::Relaxed) {
                let _ = tx.send(Msg::Cancelled {
                    journal: Journal::default(),
                });
                return;
            }
            let _ = tx.send(Msg::Progress {
                done: i as u32,
                total: 1,
                current: entry.original.display().to_string(),
            });
            if let Err(reason) =
                validate_restore_path(&entry.original, entry.restore_prefix.as_deref())
            {
                let _ = tx.send(Msg::Failed {
                    error: format!("refusing to restore {}: {reason}", entry.name),
                    journal: Journal::default(),
                });
                return;
            }
            let parent = entry.original.parent().unwrap_or_else(|| Path::new("/"));
            let conflict = fs::symlink_metadata(&entry.original).is_ok();
            let mut target = entry.original.clone();
            if conflict {
                let (ptx, prx) = mpsc::channel();
                if tx
                    .send(Msg::NeedPolicy {
                        conflicts: vec![entry.original.clone()],
                        responder: ptx,
                    })
                    .is_err()
                {
                    let _ = tx.send(Msg::Cancelled {
                        journal: Journal::default(),
                    });
                    return;
                }
                match prx.recv() {
                    Ok(Policy::Cancel) | Err(_) => {
                        let _ = tx.send(Msg::Cancelled {
                            journal: Journal::default(),
                        });
                        return;
                    }
                    Ok(Policy::Skip | Policy::SkipAll) => continue,
                    Ok(Policy::KeepBoth | Policy::KeepBothAll) => {
                        target = unique_path(&entry.original)
                    }
                    Ok(Policy::Replace | Policy::ReplaceAll) => {}
                }
            }
            if let Err(e) = fs::create_dir_all(parent) {
                let _ = tx.send(Msg::Failed {
                    error: e.to_string(),
                    journal: Journal::default(),
                });
                return;
            }
            if fs::symlink_metadata(&target).is_ok()
                && let Err(e) = remove_path(&target)
            {
                let _ = tx.send(Msg::Failed {
                    error: match e {
                        OpError::Failed(s) | OpError::Refused(s) => s,
                        OpError::Cancelled => "cancelled".into(),
                    },
                    journal: Journal::default(),
                });
                return;
            }
            match fs::rename(&entry.path, &target) {
                Ok(()) => {
                    let _ = fs::remove_file(&entry.info);
                    done += 1;
                }
                Err(e) => {
                    // Cross-device fallback is deliberately not used: the
                    // source is already in the trash and a partial copy must
                    // not look like a successful restore.
                    let _ = tx.send(Msg::Failed {
                        error: format!("cannot restore {}: {e}", entry.original.display()),
                        journal: Journal::default(),
                    });
                    return;
                }
            }
        }
        let _ = tx.send(Msg::Done {
            summary: Summary {
                completed: done,
                skipped: 0,
                bytes: 0,
                ..Summary::default()
            },
            journal: Journal::default(),
        });
    });
    Handle { cancel }
}

/// Permanently delete selected trash entries and their metadata.
pub fn start_trash_delete(entries: Vec<TrashEntry>, tx: Sender<Msg>) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    let fail = tx.clone();
    spawn_op("ms-trash-delete", fail, None, move || {
        let mut done = 0usize;
        for (i, entry) in entries.into_iter().enumerate() {
            if c.load(Ordering::Relaxed) {
                let _ = tx.send(Msg::Cancelled {
                    journal: Journal::default(),
                });
                return;
            }
            let _ = tx.send(Msg::Progress {
                done: i as u32,
                total: 1,
                current: entry.name.clone(),
            });
            if let Err(e) = remove_path(&entry.path) {
                let _ = tx.send(Msg::Failed {
                    error: match e {
                        OpError::Failed(s) | OpError::Refused(s) => s,
                        OpError::Cancelled => "cancelled".into(),
                    },
                    journal: Journal::default(),
                });
                return;
            }
            let _ = fs::remove_file(&entry.info);
            done += 1;
        }
        let _ = tx.send(Msg::Done {
            summary: Summary {
                completed: done,
                skipped: 0,
                bytes: 0,
                ..Summary::default()
            },
            journal: Journal::default(),
        });
    });
    Handle { cancel }
}

/// Restore selected Trash entries into a caller-selected directory.
pub fn start_trash_restore_to(
    entries: Vec<TrashEntry>,
    dest_dir: PathBuf,
    tx: Sender<Msg>,
) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    let fail = tx.clone();
    spawn_op("ms-trash-restore-to", fail, None, move || {
        let mut done = 0usize;
        for (i, entry) in entries.into_iter().enumerate() {
            if c.load(Ordering::Relaxed) {
                let _ = tx.send(Msg::Cancelled {
                    journal: Journal::default(),
                });
                return;
            }
            let _ = tx.send(Msg::Progress {
                done: i as u32,
                total: 1,
                current: entry.name.clone(),
            });
            let name = entry
                .path
                .file_name()
                .map(|s| s.to_os_string())
                .unwrap_or_else(|| "restored".into());
            let mut target = dest_dir.join(name);
            if fs::symlink_metadata(&target).is_ok() {
                let (ptx, prx) = mpsc::channel();
                if tx
                    .send(Msg::NeedPolicy {
                        conflicts: vec![target.clone()],
                        responder: ptx,
                    })
                    .is_err()
                {
                    let _ = tx.send(Msg::Cancelled {
                        journal: Journal::default(),
                    });
                    return;
                }
                match prx.recv() {
                    Ok(Policy::Cancel) | Err(_) => {
                        let _ = tx.send(Msg::Cancelled {
                            journal: Journal::default(),
                        });
                        return;
                    }
                    Ok(Policy::Skip | Policy::SkipAll) => continue,
                    Ok(Policy::KeepBoth | Policy::KeepBothAll) => target = unique_path(&target),
                    Ok(Policy::Replace | Policy::ReplaceAll) => {
                        if let Err(e) = remove_path(&target) {
                            let _ = tx.send(Msg::Failed {
                                error: match e {
                                    OpError::Failed(s) | OpError::Refused(s) => s,
                                    OpError::Cancelled => "cancelled".into(),
                                },
                                journal: Journal::default(),
                            });
                            return;
                        }
                    }
                }
            }
            if let Err(e) = fs::create_dir_all(&dest_dir) {
                let _ = tx.send(Msg::Failed {
                    error: e.to_string(),
                    journal: Journal::default(),
                });
                return;
            }
            match fs::rename(&entry.path, &target) {
                Ok(()) => {
                    let _ = fs::remove_file(&entry.info);
                    done += 1;
                }
                Err(e) => {
                    let _ = tx.send(Msg::Failed {
                        error: format!("cannot restore {}: {e}", entry.name),
                        journal: Journal::default(),
                    });
                    return;
                }
            }
        }
        let _ = tx.send(Msg::Done {
            summary: Summary {
                completed: done,
                skipped: 0,
                bytes: 0,
                ..Summary::default()
            },
            journal: Journal::default(),
        });
    });
    Handle { cancel }
}

/// Permanently empty the home trash. Only the application-owned `files` and
/// `info` children of the home trash root are removed, with records paired to
/// their items; a symlinked or non-directory child is refused.
/// Empty the given Trash root. The caller decides the scope (Empty Trash is
/// home-only); this function removes `files/` items with their `.trashinfo`
/// records paired per item, then any remaining orphan records, and touches
/// nothing else under the root (e.g. `directorysizes`). It refuses a symlinked
/// or non-directory `files`/`info` child so a misconfigured symlink can never
/// direct a recursive delete at an unrelated tree.
fn empty_trash_contents(root: &Path, cancel: &AtomicBool) -> Result<usize, String> {
    for child in ["files", "info"] {
        match fs::symlink_metadata(root.join(child)) {
            Ok(md) if md.is_dir() => {}
            Ok(_) => {
                return Err(format!(
                    "home Trash {child} is not a directory; refusing to empty"
                ));
            }
            Err(e) => {
                return Err(format!(
                    "home Trash {child} is unavailable ({e}); refusing to empty"
                ));
            }
        }
    }
    let mut n = 0usize;
    let files = fs::read_dir(root.join("files")).map_err(|e| e.to_string())?;
    for entry in files {
        let Ok(entry) = entry else {
            continue;
        };
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let p = entry.path();
        remove_path(&p).map_err(|e| match e {
            OpError::Failed(s) | OpError::Refused(s) => s,
            OpError::Cancelled => "cancelled".into(),
        })?;
        // Remove the record only after the item is gone, paired by name, so an
        // interruption can never orphan items (only records).
        let record = root
            .join("info")
            .join(format!("{}.trashinfo", entry.file_name().to_string_lossy()));
        let _ = fs::remove_file(&record);
        n += 1;
    }
    // Second pass: records whose item is already gone (pre-existing orphans and
    // anything interrupted before pairing completed).
    let info = fs::read_dir(root.join("info")).map_err(|e| e.to_string())?;
    for entry in info {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let Ok(entry) = entry else {
            continue;
        };
        remove_path(&entry.path()).map_err(|e| match e {
            OpError::Failed(s) | OpError::Refused(s) => s,
            OpError::Cancelled => "cancelled".into(),
        })?;
    }
    Ok(n)
}

pub fn start_empty_trash(tx: Sender<Msg>) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    let fail = tx.clone();
    spawn_op("ms-trash-empty", fail, None, move || {
        let result = (|| -> Result<usize, String> {
            // Empty Trash is intentionally home-only. Mounted trash roots are
            // browsable and can be emptied item-by-item; a single button must
            // not silently sweep unrelated mounted filesystems (incident
            // 2026-11-29: the pre-fix implementation swept every reachable
            // mount and destroyed data on /mnt/incoming).
            let root = trash_root().map_err(|e| match e {
                OpError::Failed(s) | OpError::Refused(s) => s,
                OpError::Cancelled => "cancelled".into(),
            })?;
            crate::opjournal::mark("empty Trash", 1).ok();
            let result = empty_trash_contents(&root, &c);
            crate::opjournal::clear();
            result
        })();
        match result {
            Ok(n) => {
                let _ = tx.send(Msg::Done {
                    summary: Summary {
                        completed: n,
                        skipped: 0,
                        bytes: 0,
                        ..Summary::default()
                    },
                    journal: Journal::default(),
                });
            }
            Err(e) if e == "cancelled" => {
                let _ = tx.send(Msg::Cancelled {
                    journal: Journal::default(),
                });
            }
            Err(e) => {
                let _ = tx.send(Msg::Failed {
                    error: e,
                    journal: Journal::default(),
                });
            }
        }
    });
    Handle { cancel }
}

const ARCHIVE_LIST_MAX: usize = 10_000;

/// List an archive's entries in a bounded worker, without extracting anything.
/// ZIP listing reads the central directory; TAR-family listing streams headers
/// and skips entry bodies. The listing is capped at [`ARCHIVE_LIST_MAX`]
/// entries and reports truncation; memory stays bounded regardless of the
/// archive's size.
pub fn start_archive_list(archive: PathBuf, token: u64, tx: Sender<Msg>) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    let fail = tx.clone();
    spawn_op("ms-archive-list", fail, None, move || {
        let before = archive_identity(&archive);
        let result = list_archive(&archive, &c);
        let after = archive_identity(&archive);
        let (entries, truncated, error) = if before != after {
            (
                Vec::new(),
                false,
                Some("archive changed while it was being read".into()),
            )
        } else {
            match result {
                Ok((entries, truncated)) => (entries, truncated, None),
                Err(e) => (Vec::new(), false, Some(e)),
            }
        };
        let _ = tx.send(Msg::ArchiveListing {
            archive,
            token,
            identity: after,
            entries,
            truncated,
            error,
        });
    });
    Handle { cancel }
}

const ARCHIVE_PREVIEW_BYTES: u64 = 8 << 20;
const ARCHIVE_TEXT_BYTES: usize = 512 << 10;
const ARCHIVE_PREVIEW_PIXELS: u64 = 8_000_000;

/// Read and classify one archive entry on a worker. Text is capped at 512 KiB;
/// images are decoded with strict dimensions and a 64 MiB decoder allocation
/// limit; anything else is reported as binary without being rendered.
pub fn start_archive_preview(
    archive: PathBuf,
    token: u64,
    index: u64,
    name: String,
    identity: Option<ArchiveIdentity>,
    tx: Sender<Msg>,
) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    let fail = tx.clone();
    spawn_op("ms-archive-preview", fail, None, move || {
        let result = if c.load(Ordering::Relaxed) {
            Err("cancelled".into())
        } else if identity.is_some() && archive_identity(&archive) != identity {
            Err("archive changed since it was listed".into())
        } else {
            preview_entry(&archive, index, &name)
        };
        let _ = tx.send(Msg::ArchivePreview {
            token,
            index,
            result,
        });
    });
    Handle { cancel }
}

fn archive_identity(path: &Path) -> Option<ArchiveIdentity> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.len(), meta.mtime(), meta.mtime_nsec()))
}

fn preview_entry(archive: &Path, index: u64, name: &str) -> Result<ArchivePreview, String> {
    let (bytes, truncated) = millscale_archive::read_entry(archive, index, ARCHIVE_PREVIEW_BYTES)?;
    let size = bytes.len() as u64;
    if archive_name_is_image(name) {
        if truncated {
            return Ok(ArchivePreview::Unavailable {
                reason: "image is larger than the 8 MiB preview limit".into(),
            });
        }
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(64 << 20);
        let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        reader.limits(limits);
        let img = reader.decode().map_err(|e| format!("image: {e}"))?;
        let (width, height) = (img.width(), img.height());
        if u64::from(width) * u64::from(height) > ARCHIVE_PREVIEW_PIXELS {
            return Ok(ArchivePreview::Unavailable {
                reason: "image is too large to preview".into(),
            });
        }
        let rgba = img.to_rgba8();
        let px = rgba
            .pixels()
            .map(|p| {
                ((p[3] as u32) << 24) | ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32
            })
            .collect();
        return Ok(ArchivePreview::Image { width, height, px });
    }
    let text_truncated = truncated || bytes.len() > ARCHIVE_TEXT_BYTES;
    let slice = &bytes[..bytes.len().min(ARCHIVE_TEXT_BYTES)];
    if slice.contains(&0) {
        return Ok(ArchivePreview::Binary { size });
    }
    let text = String::from_utf8_lossy(slice);
    if text.chars().any(|c| c == '\0') {
        return Ok(ArchivePreview::Binary { size });
    }
    Ok(ArchivePreview::Text {
        lines: text.lines().take(4000).map(str::to_string).collect(),
        truncated: text_truncated,
        bytes: size,
    })
}

fn archive_name_is_image(name: &str) -> bool {
    matches!(
        name.rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .as_deref(),
        Some("jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff")
    )
}

fn list_archive(archive: &Path, cancel: &AtomicBool) -> Result<(Vec<ArchiveEntry>, bool), String> {
    let name = archive
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name.ends_with(".zip") {
        return list_zip(archive, cancel);
    }
    list_tar(millscale_archive::open_tar_stream(archive)?, cancel)
}
fn list_zip(archive: &Path, cancel: &AtomicBool) -> Result<(Vec<ArchiveEntry>, bool), String> {
    let file = File::open(archive).map_err(|e| e.to_string())?;
    let mut z = ZipArchive::new(file).map_err(|e| format!("zip: {e}"))?;
    let entries = z.len();
    let mut out = Vec::new();
    for i in 0..entries {
        if cancel.load(Ordering::Relaxed) {
            return Ok((out, true));
        }
        if out.len() >= ARCHIVE_LIST_MAX {
            return Ok((out, true));
        }
        let entry = z.by_index(i).map_err(|e| format!("zip: {e}"))?;
        let rel = entry
            .enclosed_name()
            .ok_or("archive entry escapes destination")?;
        let date = entry
            .last_modified()
            .map(|d| format_date_ymd(d.year() as u64, d.month() as u64, d.day() as u64))
            .unwrap_or_default();
        out.push(ArchiveEntry {
            name: rel.display().to_string(),
            is_dir: entry.is_dir(),
            size: entry.size(),
            date,
            index: i as u64,
        });
    }
    Ok((out, false))
}

fn list_tar<R: Read>(reader: R, cancel: &AtomicBool) -> Result<(Vec<ArchiveEntry>, bool), String> {
    use std::io::Sink;
    let mut archive = tar::Archive::new(reader);
    let mut entries = archive.entries().map_err(|e| format!("tar: {e}"))?;
    let mut out = Vec::new();
    let mut sink: Sink = std::io::sink();
    for entry in entries.by_ref() {
        if cancel.load(Ordering::Relaxed) {
            return Ok((out, true));
        }
        if out.len() >= ARCHIVE_LIST_MAX {
            return Ok((out, true));
        }
        let mut entry = entry.map_err(|e| format!("tar: {e}"))?;
        let rel = entry.path().map_err(|e| format!("tar: {e}"))?;
        let Some(rel) = safe_archive_path(&rel) else {
            return Err("archive entry escapes destination".into());
        };
        let kind = entry.header().entry_type();
        let mtime = entry.header().mtime().unwrap_or(0);
        let (y, m, d) = crate::localtime::civil_from_days((mtime as i64).div_euclid(86_400));
        out.push(ArchiveEntry {
            name: rel.display().to_string(),
            is_dir: kind.is_dir(),
            size: entry.header().size().unwrap_or(0),
            date: format_date_ymd(y as u64, m as u64, d as u64),
            index: out.len() as u64,
        });
        // Skip the entry body so reading never buffers content in memory.
        std::io::copy(&mut entry, &mut sink).map_err(|e| format!("tar: {e}"))?;
    }
    Ok((out, false))
}

fn format_date_ymd(y: u64, m: u64, d: u64) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

/// Normalise a freedesktop `DeletionDate` for display.
///
/// Current records are written as `YYYY-MM-DDThh:mm:ss`; records written before
/// the local-time fix are also `...T...`. Older or foreign managers may use a
/// space. Everything that is not a complete timestamp is passed through so a
/// malformed record is visible rather than silently discarded.
fn normalize_trash_date(raw: &str) -> String {
    let bytes = raw.as_bytes();
    if bytes.len() >= 19
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && (bytes[10] == b'T' || bytes[10] == b' ')
        && bytes[13] == b':'
        && bytes[16] == b':'
        && let (Some(date), Some(time)) = (raw.get(..10), raw.get(11..19))
    {
        return format!("{date} {time}");
    }
    raw.to_string()
}

/// Sort key for a normalised Trash date. A foreign or malformed date sorts
/// after every valid record instead of jumping to the top on a string compare.
fn trash_date_key(display: &str) -> Option<(i32, u8, u8, u8, u8, u8)> {
    let bytes = display.as_bytes();
    if bytes.len() < 19
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !matches!(bytes[10], b' ' | b'T')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let number = |range: std::ops::Range<usize>| display.get(range)?.parse::<u32>().ok();
    let year = number(0..4)? as i32;
    let month = number(5..7)? as u8;
    let day = number(8..10)? as u8;
    let hour = number(11..13)? as u8;
    let minute = number(14..16)? as u8;
    let second = number(17..19)? as u8;
    (1..=12).contains(&month).then_some(())?;
    (1..=31).contains(&day).then_some(())?;
    (hour < 24 && minute < 60 && second < 60).then_some(())?;
    Some((year, month, day, hour, minute, second))
}

/// Start an undo or redo worker for one journal group.
///
/// Undo walks `entry.undo` in reverse; redo walks `entry.redo` forward. The
/// worker stops at the first failure and reports how many actions completed,
/// so the app never claims a whole group was reversed when it was not.
pub fn start_journal(
    direction: Direction,
    entry: Journal,
    tx: Sender<Msg>,
    notify: Option<crate::platform::Notify>,
) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let c = cancel.clone();
    let fail = tx.clone();
    spawn_op("ms-file-journal", fail, None, move || {
        let total = match direction {
            Direction::Undo => entry.undo.len(),
            Direction::Redo => entry.redo.len(),
        };
        let verb = if direction == Direction::Undo {
            "Undoing"
        } else {
            "Redoing"
        };
        let mut completed = 0usize;
        let mut error = None;
        let mut entry = entry;
        if direction == Direction::Undo {
            for i in 0..entry.undo.len() {
                if c.load(Ordering::Relaxed) {
                    error = Some("cancelled".into());
                    break;
                }
                let _ = tx.send(Msg::Progress {
                    done: completed as u32,
                    total: total as u32,
                    current: format!("{verb} {}…", entry.label),
                });
                let action = &entry.undo[entry.undo.len() - 1 - i];
                if let Err(e) = undo_one(action) {
                    error = Some(e);
                    break;
                }
                completed += 1;
            }
        } else {
            for i in 0..entry.redo.len() {
                if c.load(Ordering::Relaxed) {
                    error = Some("cancelled".into());
                    break;
                }
                let _ = tx.send(Msg::Progress {
                    done: completed as u32,
                    total: total as u32,
                    current: format!("{verb} {}…", entry.label),
                });
                let action = entry.redo[i].clone();
                if let Err(e) = redo_one(&action, &mut entry, i) {
                    error = Some(e);
                    break;
                }
                completed += 1;
            }
        }
        let _ = tx.send(Msg::JournalDone {
            direction,
            entry,
            completed,
            error,
        });
        if let Some(n) = &notify {
            n();
        }
    });
    Handle { cancel }
}

fn undo_one(action: &Undo) -> Result<(), String> {
    match action {
        Undo::Rename { from, to } => {
            if fs::symlink_metadata(from).is_err() {
                return Err(format!("{} is no longer present", from.display()));
            }
            if fs::symlink_metadata(to).is_ok() {
                return Err(format!("{} already exists", to.display()));
            }
            fs::rename(from, to).map_err(|e| e.to_string())
        }
        Undo::Mode { path, mode } => fs::set_permissions(path, fs::Permissions::from_mode(*mode))
            .map_err(|e| format!("{}: {e}", path.display())),
        Undo::AdminCommand {
            label,
            program,
            args,
        } => crate::admin::run_argv(program, args, std::time::Duration::from_secs(90))
            .map(|_| ())
            .map_err(|e| format!("{label}: {e}")),
        Undo::AdminAcl { path, acl } => {
            let tmp = std::env::temp_dir().join(format!(
                "ms-acl-undo-{}-{}.acl",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            std::fs::write(&tmp, acl).map_err(|e| format!("{}: {e}", tmp.display()))?;
            let result = crate::admin::run_argv(
                std::path::Path::new("/usr/bin/pkexec"),
                &[
                    "/usr/bin/setfacl".into(),
                    "--set-file".into(),
                    tmp.display().to_string(),
                    "--".into(),
                    path.display().to_string(),
                ],
                std::time::Duration::from_secs(90),
            );
            let _ = std::fs::remove_file(&tmp);
            result.map(|_| ()).map_err(|e| format!("ACL undo: {e}"))
        }
        Undo::MoveBack { from, to } => {
            if fs::symlink_metadata(from).is_err() {
                return Err(format!("{} is no longer present", from.display()));
            }
            if fs::symlink_metadata(to).is_ok() {
                return Err(format!("{} already exists", to.display()));
            }
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            match fs::rename(from, to) {
                Ok(()) => Ok(()),
                Err(_) => {
                    // Cross-device undo: copy then remove only after success.
                    copy_path_fallback(from, to)?;
                    remove_path(Path::new(from)).map_err(|e| match e {
                        OpError::Failed(s) | OpError::Refused(s) => s,
                        OpError::Cancelled => "cancelled".into(),
                    })
                }
            }
        }
        Undo::BatchRename { renames } => rename_pairs(renames),
        Undo::RemovePaths { paths } => {
            for path in paths.iter().rev() {
                let Ok(meta) = fs::symlink_metadata(path) else {
                    continue;
                };
                if meta.is_dir() {
                    // Only removes the directory if the user has not added
                    // anything; a non-empty directory is reported, not swept.
                    fs::remove_dir(path)
                        .map_err(|e| format!("{} is not empty: {e}", path.display()))?;
                } else {
                    fs::remove_file(path).map_err(|e| e.to_string())?;
                }
            }
            Ok(())
        }
        Undo::Remove { path, is_dir } => {
            if fs::symlink_metadata(path).is_err() {
                return Ok(());
            }
            if *is_dir {
                // Only remove an empty directory; never delete user additions.
                fs::remove_dir(path).map_err(|e| e.to_string())
            } else {
                fs::remove_file(path).map_err(|e| e.to_string())
            }
        }
        Undo::Restore { info, path } => {
            let original = read_trash_original(info)
                .ok_or_else(|| format!("cannot read {}", info.display()))?;
            if fs::symlink_metadata(&original).is_ok() {
                return Err(format!("{} already exists", original.display()));
            }
            if let Some(parent) = original.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::rename(path, &original).map_err(|e| e.to_string())?;
            let _ = fs::remove_file(info);
            Ok(())
        }
    }
}

/// Reapply one recorded action. `index` aligns the redo vector with the undo
/// vector; a Trash redo creates a fresh `.trashinfo` record, so the group's
/// undo entry is replaced with the new one before the group returns to the
/// undo stack.
fn redo_one(action: &Redo, entry: &mut Journal, index: usize) -> Result<(), String> {
    match action {
        Redo::Rename { from, to } => {
            if fs::symlink_metadata(from).is_err() {
                return Err(format!("{} is no longer present", from.display()));
            }
            if fs::symlink_metadata(to).is_ok() {
                return Err(format!("{} already exists", to.display()));
            }
            fs::rename(from, to).map_err(|e| e.to_string())
        }
        Redo::Move { from, to } => {
            if fs::symlink_metadata(from).is_err() {
                return Err(format!("{} is no longer present", from.display()));
            }
            if fs::symlink_metadata(to).is_ok() {
                return Err(format!("{} already exists", to.display()));
            }
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            match fs::rename(from, to) {
                Ok(()) => Ok(()),
                Err(_) => {
                    copy_path_fallback(from, to)?;
                    remove_path(Path::new(from)).map_err(|e| match e {
                        OpError::Failed(s) | OpError::Refused(s) => s,
                        OpError::Cancelled => "cancelled".into(),
                    })
                }
            }
        }
        Redo::BatchRename { renames } => rename_pairs(renames),
        Redo::NewFolder { path } => {
            if fs::symlink_metadata(path).is_ok() {
                return Err(format!("{} already exists", path.display()));
            }
            fs::create_dir_all(path).map_err(|e| e.to_string())
        }
        Redo::Trash { path } => {
            let env = TrashEnv::from_process().map_err(|e| match e {
                OpError::Failed(s) | OpError::Refused(s) => s,
                OpError::Cancelled => "cancelled".into(),
            })?;
            let root = trash_root_for(path, &env).map_err(|e| match e {
                OpError::Failed(s) | OpError::Refused(s) => s,
                OpError::Cancelled => "cancelled".into(),
            })?;
            let mut tmp = Journal::default();
            trash_one(path, &root, &mut tmp).map_err(|e| match e {
                OpError::Failed(s) | OpError::Refused(s) => s,
                OpError::Cancelled => "cancelled".into(),
            })?;
            if let Some(new_undo) = tmp.undo.into_iter().next()
                && let Some(slot) = entry.undo.get_mut(index)
            {
                *slot = new_undo;
            }
            Ok(())
        }
    }
}

fn copy_path_fallback(from: &Path, to: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(from).map_err(|e| e.to_string())?;
    if meta.is_dir() {
        fs::create_dir_all(to).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(from).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            copy_path_fallback(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else if meta.file_type().is_symlink() {
        let link = fs::read_link(from).map_err(|e| e.to_string())?;
        symlink(link, to).map_err(|e| e.to_string())
    } else {
        fs::copy(from, to).map(|_| ()).map_err(|e| e.to_string())
    }
}

fn read_trash_original(info: &Path) -> Option<PathBuf> {
    let text = read_info_limited(info)?;
    let line = text
        .lines()
        .find(|l| l.starts_with("Path="))
        .map(|l| &l[5..])?;
    percent_decode_path(line)
}

/// Read at most the first 4 KiB of a `.trashinfo` record. Records are tiny by
/// specification; a larger (or hostile) file on a reachable mounted root is
/// truncated rather than read unbounded (operations audit F-A7).
fn read_info_limited(info: &Path) -> Option<String> {
    let mut file = File::open(info).ok()?;
    let mut buf = vec![0u8; 4096];
    let mut end = 0usize;
    while end < buf.len()
        && let Ok(n) = file.read(&mut buf[end..])
        && n > 0
    {
        end += n;
    }
    String::from_utf8(buf[..end].to_vec()).ok()
}

fn percent_decode_path(s: &str) -> Option<PathBuf> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if i + 2 >= b.len() {
                return None;
            }
            let h = (b[i + 1] as char).to_digit(16)?;
            let l = (b[i + 2] as char).to_digit(16)?;
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ms-ops-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn run_plan(plan: Plan, policy: Policy) -> (Summary, Journal) {
        let (tx, rx) = mpsc::channel();
        let _h = start(plan, tx);
        loop {
            match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
                Msg::NeedPolicy { responder, .. } => responder.send(policy).unwrap(),
                Msg::Done { summary, journal } => return (summary, journal),
                Msg::Failed { error, .. } => panic!("{error}"),
                Msg::Refused { error, .. } => panic!("refused: {error}"),
                Msg::Cancelled { .. } => panic!("cancelled"),
                Msg::Progress { .. } => {}
                Msg::TrashEntries { .. } => panic!("unexpected trash listing"),
                Msg::ArchiveListing { .. } => panic!("unexpected archive listing"),
                Msg::JournalDone { .. } => panic!("unexpected journal result"),
                Msg::ArchivePreview { .. } => panic!("unexpected archive preview"),
                Msg::TempCandidates { .. } => panic!("unexpected temp candidates"),
                Msg::DirSize { .. } => panic!("unexpected directory size"),
                Msg::Identity { .. } => panic!("unexpected identity"),
                Msg::Checksum { .. } => panic!("unexpected checksum"),
                Msg::Item { .. } => {}
            }
        }
    }

    #[test]
    fn trash_restore_metadata_is_confined_to_its_owning_mount() {
        let mount = Path::new("/mnt/share");
        assert!(validate_restore_path(Path::new("/mnt/share/docs/a.txt"), Some(mount)).is_ok());
        assert!(validate_restore_path(Path::new("/etc/passwd"), Some(mount)).is_err());
        assert!(validate_restore_path(Path::new("/mnt/share/../etc/passwd"), Some(mount)).is_err());
        assert!(validate_restore_path(Path::new("relative/path"), None).is_err());
        assert!(
            validate_restore_path(Path::new("/home/u/.local/share/Trash/files/x"), None).is_err()
        );
        assert!(
            validate_restore_path(Path::new("/mnt/share/.Trash-1000/files/x"), Some(mount))
                .is_err()
        );
        // Home Trash records are user-owned and may legitimately point anywhere
        // absolute and clean.
        assert!(validate_restore_path(Path::new("/home/u/doc.txt"), None).is_ok());
    }

    #[test]
    fn apply_to_all_resolves_every_remaining_conflict() {
        let root = temp("apply-all");
        let src = root.join("src");
        let dest = root.join("dest");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dest).unwrap();
        let a = src.join("a.txt");
        let b = src.join("b.txt");
        fs::write(&a, b"new-a").unwrap();
        fs::write(&b, b"new-b").unwrap();
        fs::write(dest.join("a.txt"), b"old-a").unwrap();
        fs::write(dest.join("b.txt"), b"old-b").unwrap();

        let (tx, rx) = mpsc::channel();
        let _h = start(Plan::copy(vec![a, b], dest.clone()), tx);
        let mut asked = 0;
        let mut done = 0;
        loop {
            match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
                Msg::NeedPolicy { responder, .. } => {
                    asked += 1;
                    responder.send(Policy::ReplaceAll).unwrap();
                }
                Msg::Item {
                    outcome: ItemOutcome::Done,
                    ..
                } => done += 1,
                Msg::Item { .. } => {}
                Msg::Done { summary, .. } => {
                    assert_eq!(asked, 1, "one apply-to-all answer covers both conflicts");
                    assert_eq!(done, 2);
                    assert_eq!(summary.completed, 2);
                    assert_eq!(summary.failed, 0);
                    break;
                }
                Msg::Failed { error, .. } => panic!("{error}"),
                Msg::Refused { error, .. } => panic!("refused: {error}"),
                Msg::Cancelled { .. } => panic!("cancelled"),
                Msg::Progress { .. } => {}
                Msg::TrashEntries { .. } | Msg::ArchiveListing { .. } => {}
                Msg::ArchivePreview { .. }
                | Msg::TempCandidates { .. }
                | Msg::DirSize { .. }
                | Msg::Identity { .. }
                | Msg::Checksum { .. } => {}

                Msg::JournalDone { .. } => panic!("unexpected journal result"),
            }
        }
        assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"new-a");
        assert_eq!(fs::read(dest.join("b.txt")).unwrap(), b"new-b");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_item_is_reported_and_the_rest_continue() {
        let root = temp("item-failure");
        let src = root.join("present.txt");
        let dest = root.join("dest");
        fs::create_dir_all(&dest).unwrap();
        fs::write(&src, b"data").unwrap();
        let missing = root.join("missing.txt");

        let (tx, rx) = mpsc::channel();
        let _h = start(Plan::copy(vec![missing.clone(), src], dest.clone()), tx);
        let mut failed = Vec::new();
        let mut done = 0;
        loop {
            match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
                Msg::Item {
                    path,
                    outcome: ItemOutcome::Failed,
                    reason,
                } => {
                    failed.push(path);
                    assert!(reason.is_some());
                }
                Msg::Item {
                    outcome: ItemOutcome::Done,
                    ..
                } => done += 1,
                Msg::Item { .. } => {}
                Msg::Done { summary, .. } => {
                    assert_eq!(done, 1);
                    assert_eq!(failed, vec![missing]);
                    assert_eq!(summary.completed, 1);
                    assert_eq!(summary.failed, 1);
                    break;
                }
                Msg::Failed { error, .. } => panic!("{error}"),
                Msg::Refused { error, .. } => panic!("refused: {error}"),
                Msg::Cancelled { .. } => panic!("cancelled"),
                Msg::Progress { .. } | Msg::NeedPolicy { .. } => {}
                Msg::TrashEntries { .. } | Msg::ArchiveListing { .. } => {}
                Msg::ArchivePreview { .. }
                | Msg::TempCandidates { .. }
                | Msg::DirSize { .. }
                | Msg::Identity { .. }
                | Msg::Checksum { .. } => {}

                Msg::JournalDone { .. } => panic!("unexpected journal result"),
            }
        }
        assert!(dest.join("present.txt").exists());
        assert!(!dest.join("missing.txt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn chmod_sets_mode_and_undo_restores_it() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp("chmod");
        let file = root.join("a.txt");
        fs::write(&file, b"x").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        let (summary, journal) = run_plan(Plan::chmod(vec![file.clone()], 0o644), Policy::Replace);
        assert_eq!(summary.completed, 1);
        assert_eq!(
            fs::symlink_metadata(&file).unwrap().permissions().mode() & 0o777,
            0o644
        );
        let (_, completed, error) = run_journal(Direction::Undo, journal);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(completed, 1);
        assert_eq!(
            fs::symlink_metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn new_file_duplicate_and_symlink_are_applied() {
        let root = temp("create");
        let src = root.join("a.txt");
        fs::write(&src, b"hello").unwrap();

        let (created, journal) = run_plan(
            Plan::new_file(root.clone(), "new.txt".into()),
            Policy::Replace,
        );
        assert_eq!(created.completed, 1);
        assert_eq!(fs::read(root.join("new.txt")).unwrap(), b"");
        assert!(matches!(
            journal.undo[0],
            Undo::Remove { is_dir: false, .. }
        ));

        let (duplicated, _) = run_plan(
            Plan::duplicate(vec![src.clone()], root.clone()),
            Policy::Replace,
        );
        assert_eq!(duplicated.completed, 1);
        assert_eq!(fs::read(root.join("a (1).txt")).unwrap(), b"hello");

        let link = root.join("link");
        let (linked, _) = run_plan(
            Plan::symlink(src.clone(), root.clone(), "link".into()),
            Policy::Replace,
        );
        assert_eq!(linked.completed, 1);
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_link(&link).unwrap(), src);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn checksum_worker_matches_the_sha256_vector() {
        let root = temp("checksum");
        let path = root.join("abc.txt");
        fs::write(&path, b"abc").unwrap();
        let (tx, rx) = mpsc::channel();
        let _h = start_checksum(path.clone(), tx, None);
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            Msg::Checksum {
                hex, bytes, error, ..
            } => {
                assert!(error.is_none());
                assert_eq!(bytes, 3);
                assert_eq!(
                    hex.as_deref(),
                    Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
                );
            }
            _ => panic!("expected a checksum result"),
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn dir_size_reports_bytes_and_counts_on_a_worker() {
        let root = temp("dir-size");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("a"), b"12345").unwrap();
        fs::write(root.join("sub/b"), b"1234567").unwrap();
        let (tx, rx) = mpsc::channel();
        let _h = start_dir_size(root.clone(), tx, None);
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            Msg::DirSize {
                bytes,
                files,
                dirs,
                errors,
                error,
                ..
            } => {
                assert_eq!(bytes, 12);
                assert_eq!(files, 2);
                assert_eq!(dirs, 1);
                assert_eq!(errors, 0);
                assert!(error.is_none());
            }
            _ => panic!("expected a directory-size result"),
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn stale_temp_scan_finds_only_dead_owner_regular_files() {
        use std::os::unix::ffi::OsStrExt;
        let root = temp("temp-scan");
        let old = root.join(".a.bin.millscale-4294967294-0.tmp");
        fs::write(&old, b"partial").unwrap();
        let old_rename = root.join(".millscale-rename-4294967294-0-1");
        fs::write(&old_rename, b"staged").unwrap();
        let fresh = root.join(".b.bin.millscale-4294967294-1.tmp");
        fs::write(&fresh, b"fresh").unwrap();
        let alive = root.join(format!(".c.bin.millscale-{}-0.tmp", std::process::id()));
        fs::write(&alive, b"active").unwrap();
        let plain = root.join("plain.tmp");
        fs::write(&plain, b"not ours").unwrap();
        let link = root.join(".d.bin.millscale-4294967294-0.tmp");
        symlink("/etc/passwd", &link).unwrap();

        let old_time = millscale_io::fs::Timespec {
            tv_sec: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64
                - 7200,
            tv_nsec: 0,
        };
        for path in [&old, &old_rename, &alive, &plain] {
            let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
            unsafe {
                millscale_io::fs::utimensat(
                    millscale_io::consts::AT_FDCWD,
                    c.as_ptr() as *const u8,
                    &[old_time, old_time],
                    millscale_io::consts::AT_SYMLINK_NOFOLLOW,
                )
                .unwrap();
            }
        }

        let got: Vec<PathBuf> = stale_temp_candidates(&root)
            .unwrap()
            .into_iter()
            .map(|(path, _)| path)
            .collect();
        assert_eq!(got, vec![old, old_rename]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_panicking_operation_worker_reports_failure() {
        let (tx, rx) = mpsc::channel();
        spawn_op("test-op", tx, None, || panic!("boom"));
        match rx.recv_timeout(Duration::from_secs(2)).unwrap() {
            Msg::Failed { error, .. } => {
                assert!(error.contains("test-op"), "{error}");
                assert!(error.contains("boom"), "{error}");
            }
            _ => panic!("a panicking worker must report Failed"),
        }
    }

    #[test]
    fn trash_dates_are_normalized_and_sorted_by_components() {
        assert_eq!(
            normalize_trash_date("2026-12-08T20:15:30"),
            "2026-12-08 20:15:30"
        );
        assert_eq!(
            normalize_trash_date("2026-12-08 20:15:30"),
            "2026-12-08 20:15:30"
        );
        assert_eq!(normalize_trash_date("not-a-date"), "not-a-date");
        assert!(
            trash_date_key("2026-12-08 20:15:30") > trash_date_key("2026-12-07 23:59:59"),
            "later dates compare greater"
        );
        assert!(trash_date_key("2026-13-40 99:99:99").is_none());
        assert!(trash_date_key("not a date").is_none());

        let mut dates = vec!["2026-01-01 00:00:00", "not a date", "2025-12-31 23:59:59"];
        dates.sort_by_key(|date| std::cmp::Reverse(trash_date_key(date)));
        assert_eq!(
            dates,
            vec!["2026-01-01 00:00:00", "2025-12-31 23:59:59", "not a date"]
        );
    }

    #[test]
    fn restore_prefix_is_derived_for_mount_trash_roots_only() {
        assert_eq!(
            restore_prefix_for(Path::new("/mnt/share/.Trash-1000")),
            Some(PathBuf::from("/mnt/share"))
        );
        assert_eq!(
            restore_prefix_for(Path::new("/mnt/share/.Trash/1000")),
            Some(PathBuf::from("/mnt/share"))
        );
        assert_eq!(
            restore_prefix_for(Path::new("/home/u/.local/share/Trash")),
            None
        );
    }

    #[test]
    fn archive_path_sanitizer_rejects_escapes_and_normalizes() {
        assert_eq!(
            safe_archive_path(Path::new("a/./b/c.txt")),
            Some(PathBuf::from("a/b/c.txt"))
        );
        assert_eq!(safe_archive_path(Path::new("/etc/passwd")), None);
        assert_eq!(safe_archive_path(Path::new("../escape")), None);
        assert_eq!(safe_archive_path(Path::new("a/../../escape")), None);
        assert_eq!(safe_archive_path(Path::new("")), None);
        assert_eq!(safe_archive_path(Path::new(".")), None);
    }

    #[test]
    fn copy_and_move_preserve_symlinks_and_content() {
        let root = temp("copy");
        let src = root.join("src");
        fs::create_dir(&src).unwrap();
        fs::write(src.join("a.txt"), b"hello").unwrap();
        symlink("a.txt", src.join("link")).unwrap();
        let dest = root.join("dest");
        fs::create_dir(&dest).unwrap();
        let (s, _) = run_plan(Plan::copy(vec![src.clone()], dest.clone()), Policy::Replace);
        assert_eq!(s.completed, 1);
        assert_eq!(fs::read(dest.join("src/a.txt")).unwrap(), b"hello");
        assert!(
            fs::symlink_metadata(dest.join("src/link"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        let moved = root.join("moved");
        fs::create_dir(&moved).unwrap();
        let (s, _) = run_plan(
            Plan::move_to(vec![dest.join("src")], moved.clone()),
            Policy::Replace,
        );
        assert_eq!(s.completed, 1);
        assert!(!dest.join("src").exists());
        assert!(moved.join("src/a.txt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn conflict_policies_skip_keep_both_and_replace() {
        let root = temp("conflict");
        let src = root.join("src.txt");
        fs::write(&src, b"new").unwrap();
        let dest = root.join("dest");
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("src.txt"), b"old").unwrap();
        let (s, _) = run_plan(Plan::copy(vec![src.clone()], dest.clone()), Policy::Skip);
        assert_eq!(s.skipped, 1);
        assert_eq!(fs::read(dest.join("src.txt")).unwrap(), b"old");
        let (s, _) = run_plan(
            Plan::copy(vec![src.clone()], dest.clone()),
            Policy::KeepBoth,
        );
        assert_eq!(s.completed, 1);
        assert_eq!(fs::read(dest.join("src (1).txt")).unwrap(), b"new");
        let (s, _) = run_plan(Plan::copy(vec![src.clone()], dest.clone()), Policy::Replace);
        assert_eq!(s.completed, 1);
        assert_eq!(fs::read(dest.join("src.txt")).unwrap(), b"new");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_symlink_does_not_touch_target() {
        let root = temp("link-delete");
        let target = root.join("target");
        fs::write(&target, b"keep").unwrap();
        let link = root.join("link");
        symlink(&target, &link).unwrap();
        let (s, _) = run_plan(Plan::delete(vec![link.clone()]), Policy::Replace);
        assert_eq!(s.completed, 1);
        assert!(!link.exists());
        assert_eq!(fs::read(&target).unwrap(), b"keep");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn failed_copy_does_not_remove_the_move_source() {
        // root bypasses mode bits; these fixtures need a permission failure.
        if millscale_io::fs::geteuid() == 0 {
            eprintln!("skipping read-only destination test as root");
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let root = temp("readonly");
        let src = root.join("src.txt");
        fs::write(&src, b"keep").unwrap();
        let dest = root.join("dest");
        fs::create_dir(&dest).unwrap();
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o555)).unwrap();
        let (tx, rx) = mpsc::channel();
        let _h = start(Plan::move_to(vec![src.clone()], dest.clone()), tx);
        let mut failed = false;
        while let Ok(msg) = rx.recv_timeout(Duration::from_secs(5)) {
            match msg {
                Msg::NeedPolicy { responder, .. } => responder.send(Policy::Replace).unwrap(),
                Msg::Failed { .. } => {
                    failed = true;
                    break;
                }
                Msg::Done { .. } => break,
                _ => {}
            }
        }
        assert!(failed);
        assert_eq!(fs::read(&src).unwrap(), b"keep");
        let _ = fs::set_permissions(&dest, fs::Permissions::from_mode(0o755));
        let _ = fs::remove_dir_all(&root);
    }

    fn write_tar_bz2(path: &Path, entries: &[(&str, &[u8])]) {
        let f = File::create(path).unwrap();
        let enc = bzip2::write::BzEncoder::new(f, bzip2::Compression::default());
        let mut b = tar::Builder::new(enc);
        for (name, bytes) in entries {
            let mut h = tar::Header::new_gnu();
            h.set_size(bytes.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            b.append_data(&mut h, *name, *bytes).unwrap();
        }
        b.into_inner().unwrap().finish().unwrap();
    }

    fn write_bz2(path: &Path, bytes: &[u8]) {
        let f = File::create(path).unwrap();
        let mut enc = bzip2::write::BzEncoder::new(f, bzip2::Compression::default());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap();
    }

    #[test]
    fn tar_bz2_and_plain_bz2_extract_through_the_operation_pipeline() {
        let root = temp("bz2-archives");
        let archive = root.join("bundle.tar.bz2");
        write_tar_bz2(&archive, &[("a.txt", b"hello"), ("sub/b.txt", b"world")]);
        let (entries, truncated) = list_archive(&archive, &AtomicBool::new(false)).unwrap();
        assert!(!truncated);
        assert!(entries.iter().any(|e| e.name == "sub/b.txt"));

        let (summary, journal) = run_plan(
            Plan::extract(archive.clone(), root.clone(), "tar-out".into()),
            Policy::Replace,
        );
        assert_eq!(summary.completed, 1);
        assert_eq!(summary.bytes, 10);
        assert_eq!(fs::read(root.join("tar-out/a.txt")).unwrap(), b"hello");
        assert_eq!(fs::read(root.join("tar-out/sub/b.txt")).unwrap(), b"world");
        assert!(journal.undo.iter().any(
            |u| matches!(u, Undo::Remove { path, is_dir: true } if path == &root.join("tar-out"))
        ));

        let plain = root.join("notes.txt.bz2");
        write_bz2(&plain, b"plain payload");
        let (summary, _) = run_plan(
            Plan::extract(plain, root.clone(), "plain-out".into()),
            Policy::Replace,
        );
        assert_eq!(summary.completed, 1);
        assert_eq!(summary.bytes, b"plain payload".len() as u64);
        assert_eq!(
            fs::read(root.join("plain-out/notes.txt")).unwrap(),
            b"plain payload"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn zip_and_tar_gz_round_trip_and_extract_safely() {
        let root = temp("archives");
        let src = root.join("src");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("a.txt"), b"hello").unwrap();
        fs::write(src.join("sub/b.txt"), b"world").unwrap();
        let zip_path = root.join("bundle.zip");
        let (s, _) = run_plan(
            Plan::compress_zip(vec![src.clone()], root.clone(), "bundle.zip".into()),
            Policy::Replace,
        );
        assert_eq!(s.completed, 1);
        assert!(zip_path.exists());
        let zip_out = root.join("zip-out");
        let (s, _) = run_plan(
            Plan::extract(zip_path.clone(), root.clone(), "zip-out".into()),
            Policy::KeepBoth,
        );
        assert_eq!(s.completed, 1);
        assert_eq!(fs::read(zip_out.join("src/a.txt")).unwrap(), b"hello");
        assert_eq!(fs::read(zip_out.join("src/sub/b.txt")).unwrap(), b"world");

        let tar_path = root.join("bundle.tar.gz");
        let (s, _) = run_plan(
            Plan::compress_tar_gz(vec![src.clone()], root.clone(), "bundle.tar.gz".into()),
            Policy::Replace,
        );
        assert_eq!(s.completed, 1);
        assert!(tar_path.exists());
        let tar_out = root.join("tar-out");
        let (s, _) = run_plan(
            Plan::extract(tar_path, root.clone(), "tar-out".into()),
            Policy::KeepBoth,
        );
        assert_eq!(s.completed, 1);
        assert_eq!(fs::read(tar_out.join("src/a.txt")).unwrap(), b"hello");

        let zst_path = root.join("bundle.tar.zst");
        let (s, _) = run_plan(
            Plan::compress_tar_zst(vec![src.clone()], root.clone(), "bundle.tar.zst".into()),
            Policy::Replace,
        );
        assert_eq!(s.completed, 1);
        assert!(zst_path.exists());
        let zst_out = root.join("zst-out");
        let (s, _) = run_plan(
            Plan::extract(zst_path, root.clone(), "zst-out".into()),
            Policy::KeepBoth,
        );
        assert_eq!(s.completed, 1);
        assert_eq!(fs::read(zst_out.join("src/a.txt")).unwrap(), b"hello");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn zip_extraction_refuses_path_traversal() {
        let root = temp("zip-traversal");
        let archive_path = root.join("bad.zip");
        {
            let file = File::create(&archive_path).unwrap();
            let mut z = ZipWriter::new(file);
            let opts =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            z.start_file("../escape.txt", opts).unwrap();
            z.write_all(b"escape").unwrap();
            z.finish().unwrap();
        }
        let (tx, rx) = mpsc::channel();
        let _h = start(Plan::extract(archive_path, root.clone(), "out".into()), tx);
        let mut failed = false;
        while let Ok(msg) = rx.recv_timeout(Duration::from_secs(5)) {
            match msg {
                Msg::NeedPolicy { responder, .. } => responder.send(Policy::Replace).unwrap(),
                Msg::Failed { .. } => {
                    failed = true;
                    break;
                }
                Msg::Done { .. } => break,
                _ => {}
            }
        }
        assert!(failed, "traversal archive must be refused");
        assert!(!root.join("escape.txt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn moving_into_an_existing_directory_merges_and_keeps_source_on_skip() {
        let root = temp("merge-move");
        let src = root.join("src");
        let dest = root.join("dest");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::create_dir_all(dest.join("src")).unwrap();
        fs::write(src.join("sub/new.txt"), b"new").unwrap();
        fs::write(dest.join("src/existing.txt"), b"old").unwrap();
        let (s, _) = run_plan(
            Plan::move_to(vec![src.clone()], dest.clone()),
            Policy::KeepBoth,
        );
        assert_eq!(s.completed, 1);
        assert!(dest.join("src/sub/new.txt").exists());
        assert!(!src.exists());

        // Skip leaves the conflicting child in the source and reports failure
        // rather than deleting data or claiming success.
        let src2 = root.join("src2");
        fs::create_dir_all(src2.join("sub")).unwrap();
        fs::write(src2.join("sub/new.txt"), b"new").unwrap();
        let dest2 = root.join("dest2");
        fs::create_dir_all(dest2.join("src2/sub")).unwrap();
        fs::write(dest2.join("src2/sub/new.txt"), b"old").unwrap();
        let (tx, rx) = mpsc::channel();
        let _h = start(Plan::move_to(vec![src2.clone()], dest2.clone()), tx);
        let mut result = None;
        while let Ok(msg) = rx.recv_timeout(Duration::from_secs(5)) {
            match msg {
                Msg::NeedPolicy { responder, .. } => {
                    responder.send(Policy::Skip).unwrap();
                }
                Msg::Failed { .. } => {
                    result = Some(false);
                    break;
                }
                Msg::Done { .. } => {
                    result = Some(true);
                    break;
                }
                _ => {}
            }
        }
        assert_eq!(result, Some(false));
        assert!(src2.join("sub/new.txt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mount_table_discovery_uses_uid_candidates_and_skips_network() {
        let root = temp("mounts");
        let a = root.join("a");
        let b = root.join("b");
        let c = root.join("c");
        fs::create_dir_all(a.join(".Trash-1000/files")).unwrap();
        fs::create_dir_all(a.join(".Trash-1000/info")).unwrap();
        fs::create_dir_all(b.join(".Trash-1000/files")).unwrap();
        fs::create_dir_all(b.join(".Trash-1000/info")).unwrap();
        fs::create_dir_all(c.join(".Trash/1000/files")).unwrap();
        fs::create_dir_all(c.join(".Trash/1000/info")).unwrap();
        let mounts = format!(
            "/dev/x {} ext4 rw\nnone {} nfs4 rw\n/dev/y {} ext4 rw\n/dev/z {} ext4 rw\n",
            a.display(),
            b.display(),
            a.display(),
            c.display()
        );
        let roots = mount_trash_roots(&mounts, "1000");
        assert_eq!(roots, vec![a.join(".Trash-1000"), c.join(".Trash/1000")]);
        // A different uid must not see the fixtures either.
        assert!(mount_trash_roots(&mounts, "0").is_empty());
        // Only files+info together qualify.
        let partial = format!("/dev/w {} ext4 rw\n", root.join("d").display());
        fs::create_dir_all(root.join("d/.Trash-1000/files")).unwrap();
        assert!(mount_trash_roots(&partial, "1000").is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn trash_listing_reports_typed_rows_and_malformed_records_from_explicit_roots() {
        let root = temp("trash-list");
        fs::create_dir_all(root.join("files")).unwrap();
        fs::create_dir_all(root.join("info")).unwrap();
        fs::write(root.join("files/a.txt"), b"hello").unwrap();
        fs::write(
            root.join("info/a.txt.trashinfo"),
            b"[Trash Info]\nPath=/tmp/a.txt\nDeletionDate=2026-12-17T12:34:56\n",
        )
        .unwrap();
        fs::create_dir_all(root.join("files/dir")).unwrap();
        fs::write(
            root.join("info/dir.trashinfo"),
            b"[Trash Info]\nPath=/tmp/dir\nDeletionDate=2026-12-16T01:02:03\n",
        )
        .unwrap();
        fs::write(root.join("files/bad.txt"), b"no record").unwrap();
        let (entries, malformed) = trash_entries_from_roots(std::slice::from_ref(&root));
        assert_eq!(malformed, 1);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "a.txt");
        assert_eq!(entries[0].original, PathBuf::from("/tmp/a.txt"));
        assert_eq!(entries[0].date, "2026-12-17 12:34:56");
        assert_eq!(entries[0].size, 5);
        assert!(!entries[0].is_dir);
        assert!(
            entries
                .iter()
                .any(|e| e.name == "dir" && e.is_dir && e.size == 0)
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn empty_home_trash_pairs_records_and_never_touched_other_children() {
        let root = temp("empty-pair");
        fs::create_dir_all(root.join("files")).unwrap();
        fs::create_dir_all(root.join("info")).unwrap();
        fs::write(root.join("files/a.txt"), b"x").unwrap();
        fs::write(root.join("info/a.txt.trashinfo"), b"[Trash Info]\n").unwrap();
        fs::write(root.join("files/b.txt"), b"y").unwrap();
        // Orphan record whose item is already gone.
        fs::write(root.join("info/c.txt.trashinfo"), b"[Trash Info]\n").unwrap();
        // An unrelated child of the root must survive untouched.
        fs::write(root.join("directorysizes"), b"4096 1 abc\n").unwrap();
        let cancel = AtomicBool::new(false);
        let n = empty_trash_contents(&root, &cancel).unwrap();
        assert_eq!(n, 2);
        assert!(!root.join("files/a.txt").exists());
        assert!(!root.join("files/b.txt").exists());
        assert!(!root.join("info/a.txt.trashinfo").exists());
        assert!(!root.join("info/c.txt.trashinfo").exists());
        assert_eq!(
            fs::read(root.join("directorysizes")).unwrap(),
            b"4096 1 abc\n"
        );
        assert!(root.join("files").is_dir());
        assert!(root.join("info").is_dir());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn empty_home_trash_refuses_symlinked_and_non_directory_children() {
        let root = temp("empty-guard");
        let real = root.join("real");
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("keep.txt"), b"keep").unwrap();
        fs::create_dir_all(root.join("info")).unwrap();
        symlink(&real, root.join("files")).unwrap();
        let cancel = AtomicBool::new(false);
        let err = empty_trash_contents(&root, &cancel).unwrap_err();
        assert!(err.contains("not a directory"));
        assert!(
            real.join("keep.txt").exists(),
            "symlink target must survive"
        );

        // A `files` entry that is a plain file is refused as well.
        let root2 = temp("empty-guard2");
        fs::create_dir_all(root2.join("files")).unwrap();
        fs::write(root2.join("info"), b"junk").unwrap();
        let cancel2 = AtomicBool::new(false);
        assert!(empty_trash_contents(&root2, &cancel2).is_err());
        assert_eq!(fs::read(root2.join("info")).unwrap(), b"junk");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tar_extraction_preserves_mode_mtime_and_internal_links() {
        let root = temp("tar-link");
        let archive = root.join("with-link.tar");
        {
            let f = File::create(&archive).unwrap();
            let mut b = tar::Builder::new(f);
            let mut h = tar::Header::new_gnu();
            h.set_size(4);
            h.set_mode(0o750);
            h.set_mtime(1_650_000_000);
            h.set_cksum();
            b.append_data(&mut h, "file.txt", b"data".as_ref()).unwrap();

            let mut h = tar::Header::new_gnu();
            h.set_size(0);
            h.set_entry_type(tar::EntryType::Symlink);
            h.set_link_name("file.txt").unwrap();
            h.set_cksum();
            b.append_data(&mut h, "link", std::io::empty()).unwrap();

            let mut h = tar::Header::new_gnu();
            h.set_size(0);
            h.set_entry_type(tar::EntryType::Link);
            h.set_link_name("file.txt").unwrap();
            h.set_cksum();
            b.append_data(&mut h, "hard", std::io::empty()).unwrap();
            b.finish().unwrap();
        }
        let (s, _) = run_plan(
            Plan::extract(archive, root.clone(), "out".into()),
            Policy::Replace,
        );
        assert_eq!(s.completed, 1);
        assert_eq!(s.skipped, 0);
        let file = root.join("out/file.txt");
        assert_eq!(fs::read(&file).unwrap(), b"data");
        let meta = fs::symlink_metadata(&file).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o750);
        assert_eq!(meta.mtime(), 1_650_000_000);
        let link = root.join("out/link");
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("file.txt"));
        let hard = root.join("out/hard");
        assert_eq!(
            fs::symlink_metadata(&hard).unwrap().ino(),
            meta.ino(),
            "an internal hardlink must stay one inode"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tar_extraction_refuses_an_escaping_symlink() {
        let root = temp("tar-escape");
        let archive = root.join("escape.tar");
        {
            let f = File::create(&archive).unwrap();
            let mut b = tar::Builder::new(f);
            let mut h = tar::Header::new_gnu();
            h.set_size(0);
            h.set_entry_type(tar::EntryType::Symlink);
            h.set_link_name("../../etc/passwd").unwrap();
            h.set_cksum();
            b.append_data(&mut h, "escape", std::io::empty()).unwrap();
            b.finish().unwrap();
        }
        let (s, _) = run_plan(
            Plan::extract(archive, root.clone(), "out".into()),
            Policy::Replace,
        );
        assert_eq!(s.skipped, 1);
        assert!(fs::symlink_metadata(root.join("out/escape")).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn zip_extraction_creates_internal_symlinks() {
        let root = temp("zip-link");
        let archive = root.join("with-link.zip");
        {
            let file = File::create(&archive).unwrap();
            let mut z = ZipWriter::new(file);
            let opts =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            z.start_file("file.txt", opts).unwrap();
            z.write_all(b"data").unwrap();
            // A symbolic-link entry carries the S_IFLNK file type in the
            // external attributes; the writer preserves it for links.
            z.add_symlink("link", "file.txt", opts.unix_permissions(0o777))
                .unwrap();
            z.finish().unwrap();
        }
        let (s, _) = run_plan(
            Plan::extract(archive, root.clone(), "out".into()),
            Policy::Replace,
        );
        assert_eq!(s.completed, 1);
        assert_eq!(s.skipped, 0);
        assert_eq!(fs::read(root.join("out/file.txt")).unwrap(), b"data");
        let link = root.join("out/link");
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("file.txt"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn archive_listing_lists_zip_and_tar_without_extracting() {
        let root = temp("archive-list");
        let src = root.join("src");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("a.txt"), b"hello").unwrap();
        fs::write(src.join("sub/b.txt"), b"world").unwrap();

        let zip_path = root.join("bundle.zip");
        {
            let file = File::create(&zip_path).unwrap();
            let mut z = ZipWriter::new(file);
            let opts =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            z.add_directory("src/", opts).unwrap();
            z.start_file("src/a.txt", opts).unwrap();
            z.write_all(b"hello").unwrap();
            z.start_file("src/sub/b.txt", opts).unwrap();
            z.write_all(b"world").unwrap();
            z.finish().unwrap();
        }
        let (entries, truncated) = list_archive(&zip_path, &AtomicBool::new(false)).unwrap();
        assert!(!truncated);
        assert_eq!(entries.len(), 3);
        assert!(
            entries
                .iter()
                .any(|e| e.is_dir && (e.name == "src" || e.name == "src/"))
        );
        let a = entries.iter().find(|e| e.name == "src/a.txt").unwrap();
        assert_eq!(a.size, 5);
        assert!(!a.is_dir);
        assert!(root.join("bundle.zip").exists());
        assert!(!root.join("src").join("extracted").exists());

        let tar_path = root.join("bundle.tar");
        {
            let f = File::create(&tar_path).unwrap();
            let mut b = tar::Builder::new(f);
            b.append_dir_all("src", &src).unwrap();
            b.finish().unwrap();
        }
        let (entries, truncated) = list_archive(&tar_path, &AtomicBool::new(false)).unwrap();
        assert!(!truncated);
        assert!(entries.iter().any(|e| e.is_dir));
        assert!(entries.iter().any(|e| e.name == "src/a.txt" && !e.is_dir));
        assert_eq!(entries.iter().filter(|e| e.name == "src/a.txt").count(), 1);

        // Refusal for unsupported types keeps the inspector a viewer only.
        let other = root.join("bundle.txt");
        fs::write(&other, b"x").unwrap();
        assert!(list_archive(&other, &AtomicBool::new(false)).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn archive_listing_stops_at_the_entry_bound_and_reports_truncation() {
        let root = temp("archive-list-trunc");
        let tar_path = root.join("many.tar");
        {
            let f = File::create(&tar_path).unwrap();
            let mut b = tar::Builder::new(f);
            for i in 0..ARCHIVE_LIST_MAX + 50 {
                let mut h = tar::Header::new_gnu();
                h.set_size(1);
                h.set_cksum();
                b.append_data(&mut h, format!("f{i}"), b"x".as_ref())
                    .unwrap();
            }
            b.finish().unwrap();
        }
        let (entries, truncated) = list_archive(&tar_path, &AtomicBool::new(false)).unwrap();
        assert!(truncated);
        assert_eq!(entries.len(), ARCHIVE_LIST_MAX);

        // Cancellation also stops the listing and reports truncation.
        let cancel = AtomicBool::new(true);
        let (entries, truncated) = list_archive(&tar_path, &cancel).unwrap();
        assert!(truncated);
        assert!(entries.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    fn archive_preview(archive: &Path, index: u64, name: &str) -> ArchivePreview {
        let (tx, rx) = mpsc::channel();
        let _h = start_archive_preview(archive.to_path_buf(), 7, index, name.to_string(), None, tx);
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            Msg::ArchivePreview { result, .. } => result.unwrap(),
            _ => panic!("unexpected message from archive-preview worker"),
        }
    }

    #[test]
    fn extract_entries_writes_only_the_selection_and_is_undoable() {
        use std::io::Write;
        let root = temp("extract-selected");
        let zip_path = root.join("bundle.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("keep.txt", opts).unwrap();
            z.write_all(b"keep").unwrap();
            z.start_file("skip.txt", opts).unwrap();
            z.write_all(b"skip").unwrap();
            z.finish().unwrap();
        }
        let (summary, journal) = run_plan(
            Plan::extract_entries(zip_path, root.clone(), vec![0], "out".into(), None),
            Policy::Replace,
        );
        assert_eq!(summary.completed, 1);
        assert_eq!(fs::read(root.join("out/keep.txt")).unwrap(), b"keep");
        assert!(!root.join("out/skip.txt").exists());
        assert_eq!(journal.undo.len(), 1);
        let (_entry, completed, error) = run_journal(Direction::Undo, journal);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(completed, 1);
        assert!(!root.join("out").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn archive_change_refuses_preview_and_selective_extraction() {
        use std::io::Write;
        let root = temp("archive-changed");
        let zip_path = root.join("bundle.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("one.txt", opts).unwrap();
            z.write_all(b"one").unwrap();
            z.finish().unwrap();
        }
        let stale = Some((u64::MAX, 0, 0));
        let (tx, rx) = mpsc::channel();
        let _h = start_archive_preview(zip_path.clone(), 1, 0, "one.txt".into(), stale, tx);
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            Msg::ArchivePreview { result, .. } => {
                assert!(result.unwrap_err().contains("changed"));
            }
            _ => panic!("unexpected message"),
        }
        let plan = Plan::extract_entries(zip_path, root.clone(), vec![0], "out".into(), stale);
        let err = run_plan_outcome(plan, Policy::Replace).unwrap_err();
        assert!(err.contains("changed"), "{err}");
        assert!(!root.join("out").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn archive_preview_classifies_text_binary_and_images() {
        use std::io::Write;
        let root = temp("archive-preview");
        let zip_path = root.join("preview.zip");
        let image_bytes = {
            let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 255]));
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        {
            let f = File::create(&zip_path).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            z.start_file("note.txt", opts).unwrap();
            z.write_all(b"hello\nworld\n").unwrap();
            z.start_file("data.bin", opts).unwrap();
            z.write_all(&[0, 1, 2, 3]).unwrap();
            z.start_file("pixel.png", opts).unwrap();
            z.write_all(&image_bytes).unwrap();
            z.finish().unwrap();
        }
        match archive_preview(&zip_path, 0, "note.txt") {
            ArchivePreview::Text { lines, .. } => {
                assert_eq!(lines, vec!["hello".to_string(), "world".to_string()]);
            }
            other => panic!("expected text preview, got {other:?}"),
        }
        assert!(matches!(
            archive_preview(&zip_path, 1, "data.bin"),
            ArchivePreview::Binary { .. }
        ));
        match archive_preview(&zip_path, 2, "pixel.png") {
            ArchivePreview::Image { width, height, px } => {
                assert_eq!((width, height), (3, 2));
                assert_eq!(px.len(), 6);
                assert_eq!(px[0] >> 24, 255, "opaque alpha survives");
            }
            other => panic!("expected image preview, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rename_and_new_folder_are_committed() {
        let root = temp("rename");
        let src = root.join("old.txt");
        fs::write(&src, b"x").unwrap();
        let (s, _) = run_plan(
            Plan::rename(src.clone(), "new.txt".into()).unwrap(),
            Policy::Replace,
        );
        assert_eq!(s.completed, 1);
        assert!(root.join("new.txt").exists());
        let (s, _) = run_plan(
            Plan::new_folder(root.clone(), "dir".into()),
            Policy::Replace,
        );
        assert_eq!(s.completed, 1);
        assert!(root.join("dir").is_dir());
        let _ = fs::remove_dir_all(&root);
    }

    // ---------------------------------------------------------------- F-A10

    #[test]
    fn copy_plan_preserves_xattrs_hardlinks_mode_and_mtime() {
        use std::os::unix::ffi::OsStrExt;
        let root = temp("fidelity");
        let src = root.join("src");
        fs::create_dir(&src).unwrap();
        let a = src.join("a.bin");
        fs::write(&a, b"same inode").unwrap();
        fs::hard_link(&a, src.join("b.bin")).unwrap();
        millscale_io::fidelity::set_xattr(&a, b"user.millscale.origin", b"fixture").unwrap();
        fs::set_permissions(&a, fs::Permissions::from_mode(0o640)).unwrap();
        let when = millscale_io::fs::Timespec {
            tv_sec: 1_650_000_000,
            tv_nsec: 314_159_265,
        };
        let c = std::ffi::CString::new(a.as_os_str().as_bytes()).unwrap();
        unsafe {
            millscale_io::fs::utimensat(
                millscale_io::consts::AT_FDCWD,
                c.as_ptr() as *const u8,
                &[when, when],
                millscale_io::consts::AT_SYMLINK_NOFOLLOW,
            )
            .unwrap();
        }
        let dest = root.join("dest");
        fs::create_dir(&dest).unwrap();
        let (s, _) = run_plan(Plan::copy(vec![src.clone()], dest.clone()), Policy::Replace);
        assert_eq!(s.completed, 1);

        // The completion report has to name what happened, not just the count.
        assert_eq!(s.fidelity.hardlinks_joined, 1, "the second link must join");
        assert!(
            s.fidelity.xattrs_copied >= 1,
            "the user xattr must be counted"
        );
        assert_eq!(s.fidelity.mode_skipped, 0);
        assert_eq!(s.fidelity.timestamps_skipped, 0);
        assert_eq!(s.fidelity.ownership_skipped, 0);
        assert_eq!(s.fidelity.sensitive_xattrs_skipped, 0);
        assert!(
            completion_text(&s).contains("1 hardlink(s) preserved"),
            "{}",
            completion_text(&s)
        );

        let da = fs::symlink_metadata(dest.join("src/a.bin")).unwrap();
        let db = fs::symlink_metadata(dest.join("src/b.bin")).unwrap();
        assert_eq!(da.ino(), db.ino(), "hard links must stay hard links");
        assert_eq!(da.nlink(), 2);
        assert_eq!(
            millscale_io::fidelity::get_xattr(&dest.join("src/a.bin"), b"user.millscale.origin")
                .unwrap(),
            b"fixture"
        );
        assert_eq!(da.permissions().mode() & 0o777, 0o640);
        assert_eq!(da.mtime(), when.tv_sec);
        assert_eq!(da.mtime_nsec(), when.tv_nsec);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn completion_text_names_each_metadata_deviation() {
        let fidelity = FidelitySummary {
            items: 3,
            ownership_skipped: 2,
            mode_skipped: 1,
            timestamps_skipped: 1,
            sensitive_xattrs_skipped: 4,
            xattrs_unsupported: 1,
            hardlinks_joined: 2,
            xattrs_copied: 5,
            acls_copied: 1,
        };
        let text = completion_text(&Summary {
            completed: 3,
            skipped: 0,
            failed: 0,
            bytes: 9,
            fidelity,
        });
        for needle in [
            "ownership not preserved on 2 item(s)",
            "mode not preserved on 1 item(s)",
            "timestamps not preserved on 1 item(s)",
            "4 security-sensitive xattr(s) skipped",
            "xattrs unsupported on 1 item(s)",
            "2 hardlink(s) preserved",
            "5 xattr(s) copied",
            "1 ACL(s) copied",
        ] {
            assert!(text.contains(needle), "missing {needle:?} in {text}");
        }
    }

    #[test]
    fn completion_text_is_silent_about_metadata_for_a_rename() {
        let text = completion_text(&Summary {
            completed: 1,
            skipped: 0,
            failed: 0,
            bytes: 0,
            fidelity: FidelitySummary::default(),
        });
        assert_eq!(text, "Completed 1 item(s), 0 skipped, 0 bytes");
    }

    #[test]
    fn completion_text_claims_preserved_metadata_only_when_no_class_failed() {
        let text = completion_text(&Summary {
            completed: 1,
            skipped: 0,
            failed: 0,
            bytes: 24,
            fidelity: FidelitySummary {
                items: 1,
                ..FidelitySummary::default()
            },
        });
        assert_eq!(
            text,
            "Completed 1 item(s), 0 skipped, 24 bytes; metadata preserved"
        );
    }

    #[test]
    fn copy_plan_strips_setuid_when_unprivileged() {
        if millscale_io::fidelity::CopyPolicy::detect().privileged {
            return; // root preserves modes by policy; covered by the io tests
        }
        let root = temp("setuid-plan");
        let src = root.join("tool");
        fs::write(&src, b"#!/bin/sh\ntrue\n").unwrap();
        fs::set_permissions(&src, fs::Permissions::from_mode(0o4755)).unwrap();
        let dest = root.join("dest");
        fs::create_dir(&dest).unwrap();
        let (s, _) = run_plan(Plan::copy(vec![src.clone()], dest.clone()), Policy::Replace);
        assert_eq!(s.completed, 1);
        let mode = fs::symlink_metadata(dest.join("tool"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o6000, 0, "setuid must not be manufactured");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn failed_copy_leaves_no_partial_temporary_at_the_destination() {
        // root bypasses mode bits; these fixtures need a permission failure.
        if millscale_io::fs::geteuid() == 0 {
            eprintln!("skipping read-only destination test as root");
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let root = temp("no-temp");
        let src = root.join("src");
        fs::create_dir(&src).unwrap();
        fs::write(src.join("a.txt"), b"a").unwrap();
        fs::write(src.join("b.txt"), b"b").unwrap();
        let dest = root.join("dest");
        fs::create_dir(&dest).unwrap();
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o555)).unwrap();
        let (tx, rx) = mpsc::channel();
        let _h = start(Plan::copy(vec![src.clone()], dest.clone()), tx);
        let mut failed = false;
        while let Ok(msg) = rx.recv_timeout(Duration::from_secs(5)) {
            match msg {
                Msg::NeedPolicy { responder, .. } => responder.send(Policy::Replace).unwrap(),
                Msg::Failed { .. } => {
                    failed = true;
                    break;
                }
                Msg::Done { .. } => break,
                _ => {}
            }
        }
        assert!(failed, "copy into a read-only directory must fail");
        let leftovers: Vec<_> = fs::read_dir(&dest)
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert!(
            leftovers.is_empty(),
            "failed copy left temporary entries: {leftovers:?}"
        );
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o755)).unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    /// A cross-filesystem move must copy + verify + commit before removing the
    /// source, and a failure must leave the source byte-identical.
    #[test]
    fn cross_filesystem_move_preserves_source_on_failure_and_metadata_on_success() {
        // root bypasses mode bits; these fixtures need a permission failure.
        if millscale_io::fs::geteuid() == 0 {
            eprintln!("skipping read-only destination test as root");
            return;
        }
        use std::os::unix::fs::MetadataExt;
        let here = std::env::temp_dir();
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let other = [manifest.join("target"), manifest.join("../../target")]
            .into_iter()
            .find(|p| p.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        if fs::metadata(&here).unwrap().dev() == fs::metadata(&other).unwrap().dev() {
            eprintln!("skipping cross-filesystem test: one device on this host");
            return;
        }
        let src_root = here.join(format!("ms-cross-src-{}", std::process::id()));
        let dst_root = other.join(format!("ms-cross-dst-{}", std::process::id()));
        let _ = fs::remove_dir_all(&src_root);
        let _ = fs::remove_dir_all(&dst_root);
        fs::create_dir_all(&src_root).unwrap();
        fs::create_dir_all(&dst_root).unwrap();

        // Failure: destination is read-only, so the copy step fails before the
        // source may be removed.
        let src = src_root.join("payload.bin");
        fs::write(&src, b"important bytes").unwrap();
        let blocked = dst_root.join("blocked");
        fs::create_dir(&blocked).unwrap();
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o555)).unwrap();
        let (tx, rx) = mpsc::channel();
        let _h = start(Plan::move_to(vec![src.clone()], blocked.clone()), tx);
        let mut failed = false;
        while let Ok(msg) = rx.recv_timeout(Duration::from_secs(10)) {
            match msg {
                Msg::NeedPolicy { responder, .. } => responder.send(Policy::Replace).unwrap(),
                Msg::Failed { .. } => {
                    failed = true;
                    break;
                }
                Msg::Done { .. } => break,
                _ => {}
            }
        }
        assert!(failed, "cross-device move into read-only dir must fail");
        assert_eq!(fs::read(&src).unwrap(), b"important bytes");
        assert!(fs::symlink_metadata(&src).unwrap().is_file());
        assert!(
            fs::read_dir(&blocked).unwrap().next().is_none(),
            "failed move must not leave a partial destination"
        );
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o755)).unwrap();

        // Success: content, mode and xattrs cross the device boundary and only
        // then is the source removed.
        millscale_io::fidelity::set_xattr(&src, b"user.millscale.cross", b"1").unwrap();
        fs::set_permissions(&src, fs::Permissions::from_mode(0o600)).unwrap();
        let ok_dir = dst_root.join("ok");
        fs::create_dir(&ok_dir).unwrap();
        let (s, _) = run_plan(
            Plan::move_to(vec![src.clone()], ok_dir.clone()),
            Policy::Replace,
        );
        assert_eq!(s.completed, 1);
        assert!(!src.exists());
        let moved = ok_dir.join("payload.bin");
        assert_eq!(fs::read(&moved).unwrap(), b"important bytes");
        assert_eq!(
            fs::symlink_metadata(&moved).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            millscale_io::fidelity::get_xattr(&moved, b"user.millscale.cross").unwrap(),
            b"1"
        );
        let _ = fs::remove_dir_all(&src_root);
        let _ = fs::remove_dir_all(&dst_root);
    }

    /// Regression for the outgoing drag-and-drop "move" path. The trigger is a
    /// drag gesture, not an explicit delete, so disposing of the source has to
    /// stay recoverable and has to leave a freedesktop record behind.
    #[test]
    fn trashed_drag_move_source_is_recoverable_end_to_end() {
        let root = temp("dnd-trash");
        let src = root.join("src");
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::write(src.join("clip.txt"), b"drag payload").unwrap();
        fs::write(src.join("nested/deep.txt"), b"deep").unwrap();
        let trash = root.join("trash");

        let mut journal = Journal::default();
        assert!(trash_one(&src, &trash, &mut journal).unwrap());
        assert!(!src.exists(), "source must no longer be in place");

        let infos: Vec<PathBuf> = fs::read_dir(trash.join("info"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(infos.len(), 1, "exactly one trashinfo record: {infos:?}");
        let record = fs::read_to_string(&infos[0]).unwrap();
        assert!(record.starts_with("[Trash Info]"), "{record}");
        assert!(
            record.contains(&format!("Path={}", percent_encode_path(&src))),
            "record must name the original location: {record}"
        );
        assert_eq!(fs::read_dir(trash.join("files")).unwrap().count(), 1);

        assert!(
            matches!(journal.undo[0], Undo::Restore { .. }),
            "trashing must record a reversal"
        );
        undo_one(&journal.undo[0]).unwrap();
        assert_eq!(fs::read(src.join("clip.txt")).unwrap(), b"drag payload");
        assert_eq!(fs::read(src.join("nested/deep.txt")).unwrap(), b"deep");
        let _ = fs::remove_dir_all(&root);
    }

    fn trash_env(home: PathBuf, root: &Path, options: &str) -> TrashEnv {
        TrashEnv {
            home_root: home,
            mounts: Some(format!("tmpfs {} tmpfs {options} 0 0\n", root.display())),
        }
    }

    fn trash_error(plan: Plan, env: &TrashEnv) -> (OpError, Journal) {
        let (tx, _rx) = mpsc::channel();
        let cancel = AtomicBool::new(false);
        let mut journal = Journal::default();
        let err = trash_in(&plan, &tx, &cancel, &mut journal, env).unwrap_err();
        (err, journal)
    }

    #[test]
    fn multiple_sources_refuse_a_read_only_mount_before_moving_anything() {
        let root = temp("trash-read-only");
        let home = root.join("home");
        fs::create_dir_all(&home).unwrap();
        let writable = root.join("writable");
        let read_only = root.join("read-only");
        fs::create_dir_all(writable.join("one")).unwrap();
        fs::create_dir_all(read_only.join("two")).unwrap();
        fs::write(writable.join("one/a.txt"), b"a").unwrap();
        fs::write(read_only.join("two/b.txt"), b"b").unwrap();
        let env = TrashEnv {
            home_root: home.join("Trash"),
            mounts: Some(format!(
                "tmpfs {} tmpfs rw 0 0\ntmpfs {} tmpfs ro 0 0\n",
                writable.display(),
                read_only.display()
            )),
        };
        let plan = Plan::trash(vec![writable.join("one"), read_only.join("two")]);
        let (err, undo) = trash_error(plan, &env);
        let OpError::Refused(message) = err else {
            panic!("expected a refusal")
        };
        assert!(message.contains("read-only mount"), "{message}");
        assert!(message.contains("No files were moved"), "{message}");
        // Preflight runs for every source, so a read-only item later in the
        // selection must not leave the earlier item in Trash.
        assert!(writable.join("one").exists(), "first source must not move");
        assert!(
            read_only.join("two").exists(),
            "second source must not move"
        );
        assert!(
            undo.undo.is_empty(),
            "no reversal can be recorded for a refusal"
        );
        assert!(
            !home.join("Trash").exists(),
            "a refusal must not create a Trash root"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn read_only_mount_is_detected_from_the_injected_mount_table() {
        // Longest mount point wins; a read-only bind below a writable parent
        // must be the one that decides.
        let mounts = "tmpfs /tmp tmpfs rw 0 0\ntmpfs /tmp/nested tmpfs ro 0 0\n";
        let inside = source_mount(mounts, Path::new("/tmp/nested/dir/file")).unwrap();
        assert_eq!(inside.path, PathBuf::from("/tmp/nested"));
        assert!(inside.read_only);
        let parent = source_mount(mounts, Path::new("/tmp/other/file")).unwrap();
        assert_eq!(parent.path, PathBuf::from("/tmp"));
        assert!(!parent.read_only);
    }

    #[test]
    fn trash_reports_an_unusable_home_trash_without_moving_the_source() {
        let root = temp("trash-unusable");
        let home = root.join("home");
        fs::create_dir_all(&home).unwrap();
        // A file where the Trash root must be makes the layout unusable.
        fs::write(home.join("Trash"), b"not a directory").unwrap();
        let src = root.join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), b"a").unwrap();
        let env = trash_env(home.join("Trash"), &root, "rw");
        let (err, undo) = trash_error(Plan::trash(vec![src.clone()]), &env);
        let OpError::Refused(message) = err else {
            panic!("expected a refusal")
        };
        assert!(message.contains("no usable Trash"), "{message}");
        assert!(message.contains("No files were moved"), "{message}");
        assert!(src.exists());
        assert!(undo.undo.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn trash_in_moves_sources_into_an_explicit_writable_home_root() {
        let root = temp("trash-in");
        let home = root.join("home");
        fs::create_dir_all(&home).unwrap();
        let src = root.join("src");
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::write(src.join("nested/a.txt"), b"a").unwrap();
        let env = trash_env(home.join("Trash"), &root, "rw");
        let mut journal = Journal::default();
        let (tx, _rx) = mpsc::channel();
        let summary = trash_in(
            &Plan::trash(vec![src.clone()]),
            &tx,
            &AtomicBool::new(false),
            &mut journal,
            &env,
        )
        .unwrap();
        assert_eq!(summary.completed, 1);
        assert!(!src.exists());
        assert!(home.join("Trash/files/src/nested/a.txt").exists());
        assert!(home.join("Trash/info/src.trashinfo").exists());
        let record = fs::read_to_string(home.join("Trash/info/src.trashinfo")).unwrap();
        let date = record
            .lines()
            .find_map(|line| line.strip_prefix("DeletionDate="))
            .expect("record carries a deletion date");
        assert_eq!(date.len(), 19, "local timestamp is complete: {date}");
        assert!(trash_date_key(&normalize_trash_date(date)).is_some());
        assert!(matches!(journal.undo[0], Undo::Restore { .. }));
        let _ = fs::remove_dir_all(&root);
    }

    fn run_plan_outcome(plan: Plan, policy: Policy) -> Result<(Summary, Journal), String> {
        let (tx, rx) = mpsc::channel();
        let _h = start(plan, tx);
        loop {
            match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
                Msg::NeedPolicy { responder, .. } => responder.send(policy).unwrap(),
                Msg::Done { summary, journal } => return Ok((summary, journal)),
                Msg::Refused { error, .. } | Msg::Failed { error, .. } => return Err(error),
                Msg::Cancelled { .. } => return Err("cancelled".into()),
                Msg::Progress { .. } => {}
                Msg::TrashEntries { .. } => panic!("unexpected trash listing"),
                Msg::ArchiveListing { .. } => panic!("unexpected archive listing"),
                Msg::JournalDone { .. } => panic!("unexpected journal result"),
                Msg::ArchivePreview { .. } => panic!("unexpected archive preview"),
                Msg::TempCandidates { .. } => panic!("unexpected temp candidates"),
                Msg::DirSize { .. } => panic!("unexpected directory size"),
                Msg::Identity { .. } => panic!("unexpected identity"),
                Msg::Checksum { .. } => panic!("unexpected checksum"),
                Msg::Item { .. } => {}
            }
        }
    }

    #[test]
    fn batch_rename_swaps_names_through_staging_and_journals_both_directions() {
        let root = temp("batch-swap");
        let a = root.join("a.txt");
        let b = root.join("b.txt");
        fs::write(&a, b"A").unwrap();
        fs::write(&b, b"B").unwrap();
        let plan = Plan::batch_rename(vec![
            (a.clone(), "b.txt".into()),
            (b.clone(), "a.txt".into()),
        ])
        .expect("same parent");
        let (summary, journal) = run_plan(plan, Policy::Replace);
        assert_eq!(summary.completed, 2);
        assert_eq!(fs::read(&a).unwrap(), b"B");
        assert_eq!(fs::read(&b).unwrap(), b"A");
        assert_eq!(journal.undo.len(), 1);
        assert_eq!(journal.redo.len(), 1);

        let (entry, completed, error) = run_journal(Direction::Undo, journal);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(completed, 1);
        assert_eq!(fs::read(&a).unwrap(), b"A");
        assert_eq!(fs::read(&b).unwrap(), b"B");
        let (_entry, completed, error) = run_journal(Direction::Redo, entry);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(completed, 1);
        assert_eq!(fs::read(&a).unwrap(), b"B");
        assert_eq!(fs::read(&b).unwrap(), b"A");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn batch_rename_refuses_duplicate_and_existing_targets_without_changing_anything() {
        let root = temp("batch-refuse");
        let a = root.join("a.txt");
        let b = root.join("b.txt");
        fs::write(&a, b"A").unwrap();
        fs::write(&b, b"B").unwrap();

        let duplicate = Plan::batch_rename(vec![
            (a.clone(), "same.txt".into()),
            (b.clone(), "same.txt".into()),
        ])
        .unwrap();
        let err = run_plan_outcome(duplicate, Policy::Replace).unwrap_err();
        assert!(err.contains("two selected items"), "{err}");
        assert_eq!(fs::read(&a).unwrap(), b"A");
        assert_eq!(fs::read(&b).unwrap(), b"B");

        fs::write(root.join("taken.txt"), b"T").unwrap();
        let existing = Plan::batch_rename(vec![
            (a.clone(), "taken.txt".into()),
            (b.clone(), "renamed-b.txt".into()),
        ])
        .unwrap();
        let err = run_plan_outcome(existing, Policy::Replace).unwrap_err();
        assert!(err.contains("already exists"), "{err}");
        assert_eq!(fs::read(&a).unwrap(), b"A");
        assert_eq!(fs::read(&b).unwrap(), b"B");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn batch_rename_skips_noops_and_rejects_mixed_parents() {
        let root = temp("batch-noop");
        let a = root.join("a.txt");
        fs::write(&a, b"A").unwrap();
        let plan = Plan::batch_rename(vec![(a.clone(), "a.txt".into())]).unwrap();
        let (summary, journal) = run_plan(plan, Policy::Replace);
        assert_eq!(summary.completed, 0);
        assert_eq!(summary.skipped, 1);
        assert!(journal.undo.is_empty());
        assert_eq!(fs::read(&a).unwrap(), b"A");

        let other = temp("batch-other");
        assert!(
            Plan::batch_rename(vec![
                (a, "x.txt".into()),
                (other.join("y.txt"), "y2.txt".into())
            ])
            .is_none(),
            "mixed parents are refused by the constructor"
        );
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&other);
    }

    #[test]
    fn batch_rename_name_validation_rejects_traversal_and_separators() {
        assert!(validate_batch_name("ok.txt").is_ok());
        assert!(validate_batch_name("").is_err());
        assert!(validate_batch_name(".").is_err());
        assert!(validate_batch_name("..").is_err());
        assert!(validate_batch_name("a/b").is_err());
        assert!(validate_batch_name("a\0b").is_err());
    }

    fn run_journal(direction: Direction, entry: Journal) -> (Journal, usize, Option<String>) {
        let (tx, rx) = mpsc::channel();
        let _h = start_journal(direction, entry, tx, None);
        loop {
            match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
                Msg::JournalDone {
                    entry,
                    completed,
                    error,
                    ..
                } => return (entry, completed, error),
                Msg::Progress { .. } => {}
                _ => panic!("unexpected message from journal worker"),
            }
        }
    }

    #[test]
    fn journal_undo_and_redo_round_trip_a_rename_group() {
        let root = temp("journal-rename");
        let src = root.join("a.txt");
        fs::write(&src, b"payload").unwrap();
        let (summary, journal) = run_plan(
            Plan::rename(src.clone(), "b.txt".into()).unwrap(),
            Policy::Replace,
        );
        assert_eq!(summary.completed, 1);
        assert_eq!(journal.undo.len(), 1);
        assert_eq!(journal.redo.len(), 1);
        assert!(root.join("b.txt").exists());

        let (entry, completed, error) = run_journal(Direction::Undo, journal);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(completed, 1);
        assert!(src.exists(), "undo restores the original name");
        assert!(!root.join("b.txt").exists());

        let (_entry, completed, error) = run_journal(Direction::Redo, entry);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(completed, 1);
        assert!(root.join("b.txt").exists(), "redo reapplies the rename");
        assert!(!src.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_journal_is_undoable_but_deliberately_not_redoable() {
        let root = temp("journal-copy");
        let dest = root.join("dest");
        fs::create_dir_all(&dest).unwrap();
        let src = root.join("a.txt");
        fs::write(&src, b"payload").unwrap();
        let (summary, journal) =
            run_plan(Plan::copy(vec![src.clone()], dest.clone()), Policy::Replace);
        assert_eq!(summary.completed, 1);
        assert_eq!(journal.undo.len(), 1);
        assert!(journal.redo.is_empty(), "copy replay is not offered");
        let (entry, completed, error) = run_journal(Direction::Undo, journal);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(completed, 1);
        assert!(!dest.join("a.txt").exists());
        assert!(src.exists());
        assert!(entry.redo.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn journal_undo_stops_and_reports_the_action_that_changed() {
        let root = temp("journal-stale");
        let a = root.join("a.txt");
        let b = root.join("b.txt");
        fs::write(&a, b"a").unwrap();
        fs::write(&b, b"b").unwrap();
        let journal = Journal {
            label: "Rename 1 item".into(),
            undo: vec![Undo::Rename {
                from: a.clone(),
                to: b.clone(),
            }],
            redo: vec![Redo::Rename {
                from: b.clone(),
                to: a.clone(),
            }],
        };
        let (_entry, completed, error) = run_journal(Direction::Undo, journal);
        assert_eq!(completed, 0);
        assert!(error.is_some(), "an existing target must be reported");
        assert!(a.exists() && b.exists());
        let _ = fs::remove_dir_all(&root);
    }

    /// The opt-in permanent option is deliberately irreversible. Pin that so no
    /// later change can claim a recoverability it does not provide.
    #[test]
    fn permanent_drag_move_disposal_is_not_recoverable() {
        let root = temp("dnd-permanent");
        fs::write(root.join("a.txt"), b"a").unwrap();
        fs::create_dir_all(root.join("tree/inner")).unwrap();
        fs::write(root.join("tree/inner/b.txt"), b"b").unwrap();

        let (s, undo) = run_plan(
            Plan::delete(vec![root.join("a.txt"), root.join("tree")]),
            Policy::Replace,
        );
        assert_eq!(
            s.completed, 2,
            "a file and a whole directory tree are both disposed of"
        );
        assert!(!root.join("a.txt").exists());
        assert!(!root.join("tree").exists());
        assert!(
            undo.undo.is_empty(),
            "permanent disposal must not advertise a reversal it cannot perform"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn admin_command_undo_runs_a_fixed_argv() {
        let undo = Undo::AdminCommand {
            label: "test".into(),
            program: PathBuf::from("/bin/true"),
            args: Vec::new(),
        };
        assert!(undo_one(&undo).is_ok());
    }
}
