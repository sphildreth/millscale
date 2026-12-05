# ADR 0016 — Recursive search is an on-demand, bounded worker

- Status: accepted for implementation (maintainer request, 2026-12-04)
- Date: 2026-12-04
- Related: ADR 0001 (Rust, minimal dependencies), ADR 0003 (pane model),
  ADR 0004 (performance and safety), ADR 0007 (command registry),
  PRD non-goals, MS-115
- Supersedes: none

## Context

Until this decision Millscale had only a per-directory filter (`Ctrl+F`), and
`docs/keyboard-shortcuts.md` said plainly that no recursive search shipped. Users
reasonably read the filter as a search and then wondered why a file three levels
down never appeared. The requested feature is broader than the filter:

- find files and directories by name (simple and advanced criteria);
- search inside file contents;
- stay responsive on large trees, including while results are still arriving.

The product already forbids three tempting shortcuts. The PRD lists a *search
indexing daemon* as a non-goal, `AGENTS.md` forbids unbounded background work and
UI-thread filesystem I/O, and the dependency policy asks for pure Rust with minimal
dependencies. A search that shells out to `find`/`rg`, scans continuously, or
blocks the event loop would each violate a standing decision.

## Decision

### 1. Search is an explicit, on-demand operation

Each run starts from an explicit user action (command, shortcut, toolbar button or
the Search overlay's Search button). It never starts on a timer, never watches the
tree, never builds a persistent index and never repeats after cancel or close. An
index would be a second source of truth that goes stale exactly when the user
needs it, and the PRD excludes the daemon that would keep it fresh.

### 2. One bounded worker, streaming over a bounded channel

`search::run` executes on a dedicated thread named `ms-search`. It walks
depth-first from the chosen root, checks cancellation before every entry and every
content chunk, and sends batches of at most 64 hits (or every 100 ms of work)
through a bounded `sync_channel`. A progress-only event is sent at least every
250 ms so the overlay can show visited/skipped counts even when nothing matches.
Every send wakes the event loop through the existing self-pipe `Waker`; the UI
polls with `try_recv` from `tick`, so no filesystem call ever runs on the UI thread
and the event loop is never blocked on the search.

A full channel is backpressure, not dropped work: the worker blocks until the UI
drains it, and dropping the receiver (closing the overlay) makes the next send
fail and the worker exit.

### 3. Matching is explicit about what it does not do

- Names and paths are matched on raw bytes; ASCII letters fold case-insensitively
  by default (`a`–`z` only, the same honest fold as `millscale-index`). Non-ASCII
  bytes match exactly unless **Case sensitive** is on. Full Unicode case folding
  is not claimed.
- A name pattern containing `*` or `?` is a glob over the whole file name
  (`*` any sequence, `?` one byte). Otherwise it is a substring.
- Content is matched case-insensitively by default, per line, with an optional
  whole-word mode. A match reports its line number, the first matching line
  (truncated to 4 KiB) and the number of matching lines in that file.
- Simple mode searches the name, or name **or** content when **Search inside
  files** is enabled. Advanced mode ANDs every criterion the user supplies: name
  pattern, content, extension list, size range and the option checkboxes. At least
  one criterion must be present.
- No regular expressions. A regex engine is a new dependency, a denial-of-service
  surface on untrusted file names and content, and does not improve the stated
  job. Glob plus substring plus whole word covers it; a future regex feature needs
  its own ADR and bounds.

### 4. Hard bounds (all enforced in the worker)

| Bound | Value | On hit |
|---|---|---|
| Retained hits | 5,000 | stop, mark `truncated` |
| Entries visited | 2,000,000 | stop, mark `truncated` |
| Wall clock | 60 s | stop, mark `truncated` |
| Directory depth | 64 | skip deeper, count `depth_limited` |
| Content file size | 8 MiB default, 64 MiB advanced maximum | skip, count `too_large` |
| Read chunk | 64 KiB | bounded memory |
| Line/snippet shown | 4 KiB | ellipsize, keep scanning |
| Matching lines reported per file | 20 | stop counting, report `20+` |

Directories are opened one at a time, an unreadable entry or directory is counted
and skipped rather than aborting the run, and the walk never follows symbolic
links (a symlinked directory is a result, never a path into the tree). By default
the walk does **not** cross filesystem boundaries: starting at `/` cannot wander
into `/proc`, `/sys`, `/dev` or network mounts. **Cross filesystem boundaries** in
Advanced turns that off deliberately. Hidden entries are excluded unless **Include
hidden** is on, and hidden directories are not descended in that case.

Content scanning opens only `S_IFREG` files, reads at most the size cap in 64 KiB
chunks, treats a NUL byte in the first 8 KiB as binary (skipped and counted), and
never opens a device, FIFO, socket, symlink target or file outside the size cap.
There is no write, rename, delete or metadata change anywhere in the engine.

### 5. Results reveal the location, they do not operate on it

Activating a result never copies, moves or deletes anything:

- a directory result navigates the active tab to that directory;
- a file result navigates to its parent directory and selects the file by its raw
  name bytes after the scan, using the same by-name selection identity as a
  refresh;
- a non-UTF-8 name is shown with `\xNN` escapes and is activated by its raw bytes.

Results exist only in the overlay. Nothing is written to configuration, cache,
telemetry or logs: query text and result paths are not persisted.

### 6. One command, one overlay, four entry points

`search.find` is a normal member of the command registry (`Ctrl+Shift+F` in the
built-in profiles), exposed through the application menu, the command palette and
a toolbar button where the toolbar has room. The overlay has Simple and Advanced
pages over the same `SearchState`; tabs, fields, checkboxes, the run button, the
close affordance and result rows are hit-tested from the same geometry functions
that draw them.

## Interface

```rust
pub struct Query {
    pub root: PathBuf,
    pub name: String,
    pub content: String,
    pub types: String,          // "rs, md, .txt"; empty = all
    pub min_kib: u64,
    pub max_kib: u64,           // 0 = unbounded
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub match_path: bool,       // name pattern applies to the full path
    pub include_dirs: bool,
    pub include_hidden: bool,
    pub recursive: bool,
    pub same_filesystem: bool,
}

pub struct Hit {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: i64,
    pub name_match: bool,
    pub path_match: bool,
    pub content: Option<ContentMatch>, // line, snippet, count
}

pub enum Event {
    Batch { hits: Vec<Hit>, progress: Progress },
    Progress(Progress),
    Done(Summary),
    Failed(String),
}

pub fn run(query: Query, cancel: &AtomicBool, wake: impl Fn(), tx: SyncSender<Event>);
```

`run` is blocking and worker-only; the UI-facing type is `SearchState`, which owns
the receiver, the cancellation flag and the accumulated (capped) hits.

## Consequences

- The UI remains interactive during a large search; the only shared cost is
  draining batches and repainting the overlay (bounded by the 64-hit/batch and
  30 ms poll cadence).
- Results are honest about truncation: the overlay distinguishes complete,
  cancelled, failed and capped runs, and reports visited/skipped/error counts.
- Search cannot find content in files larger than the cap, in binary files, inside
  archives, or on another filesystem unless the option is enabled. These are
  documented limits, not silent omissions.
- A cold search of a very large tree is I/O-bound and single-threaded. That is a
  deliberate first implementation: one worker bounds memory and result ordering,
  and the measured evidence in `SESSION-12.md` records throughput. A future
  parallel walker needs measured justification and its own ADR.
- No dependency was added; `Cargo.lock` is unchanged.

## Alternatives rejected

- **Shell out to `find`/`rg`.** External runtime dependency, platform-specific
  output parsing, credential/path leakage in argv and no portable cancellation.
- **Persistent index / daemon.** PRD non-goal; stale results are worse than a
  slightly slower on-demand walk.
- **Regex engine.** New dependency and an unbounded input surface; glob, substring
  and whole word meet the requirement.
- **Search on the UI thread with a progress dialog.** Violates ADR 0004 and freezes
  on cold or network paths.
- **Follow symlinks.** Cycles, escapes outside the chosen root and surprising
  duplicate results. Results include the link; they never traverse it.
- **Cross every mount by default.** Starting at `/` must not scan `/proc` and
  `/sys`; a deliberate opt-in is safer.
- **Open a dedicated results pane instead of an overlay.** The pane model and
  operation semantics assume a real directory; an overlay keeps results ephemeral
  and avoids teaching every file command about a virtual path.
