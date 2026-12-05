# Session 12 — recursive find and content search (MS-115)

Date: 2026-12-04. Reference host: Fedora 45, kernel 7.3.6, X11 session unavailable
for capture in this environment; the scripted UI run used headless Weston 13
(Wayland backend). Base commit `d7363ca`.

Trigger: *"I don't see a search? Need the ability to do simple and advanced search
to find files, directories and do search in files. This needs to be extremely
performant and not lock up the UI while searching."*

## What was built

One Search overlay with two pages over one result list:

- **Simple**: one field; subfolder and hidden-file toggles; **Search inside files**
  (name **or** content). Starts in the active pane's directory and carries the
  pane filter into the query.
- **Advanced**: name/path glob or substring, content substring, extension list,
  min/max size, case sensitivity, whole word, full-path matching, include folders,
  include hidden, subfolders and stay-on-filesystem. Supplied criteria are ANDed.
- Results stream in; the footer distinguishes searching, complete, cancelled,
  failed and capped runs and shows visited/skipped/error counts. `Enter` opens a
  folder or reveals a file's parent and selects the raw name; `Tab`/arrows/wheel
  navigate; `Escape` cancels and closes.
- Entry points: command `search.find` (`Ctrl+Shift+F` in all built-in profiles),
  application menu, context menu, command palette and a toolbar button when the
  toolbar has room (≥ 900 logical px).

The engine is `crates/millscale-gui/src/search.rs`; the contract is
[ADR 0016](../adr/0016-bounded-recursive-search.md) and the user documentation is
[`docs/search.md`](../../docs/search.md).

## Architecture

`search::run` executes on one `ms-search` thread per explicit run. It walks
depth-first, checks cancellation before every entry and content chunk, and sends
at most 64 hits per batch (or every 100 ms) through a bounded `sync_channel(8)`;
progress is sent at least every 250 ms. Each send wakes the event loop through the
existing self-pipe `Waker`. The UI drains at most 16 events per tick from `tick`,
so no filesystem call and no wait for the worker happens on the UI thread. A full
channel is backpressure; dropping the receiver (closing the overlay) makes the
next send fail and the worker exits.

Bounds are enforced in the worker and covered by tests: 5,000 hits, 2,000,000
visited entries, 60 s, depth 64, 8 MiB content read (64 MiB via the Advanced max
size), 64 KiB chunks, 4 KiB snippet, 20 reported lines per file. Symlinks are
never followed or opened; directories are not descended across filesystems unless
**Stay on this filesystem** is turned off; hidden directories are not descended
unless included; unreadable entries are counted and skipped.

Matching is byte-based with an ASCII-only case fold (the same honest fold as
`millscale-index`). Names are substrings or `*`/`?` globs; content is a per-line
substring with optional whole-word boundaries. No regex engine and no new
dependency: `Cargo.lock` is unchanged.

## Tests

```console
$ cargo test --locked --release --bin millscale search::
running 22 tests
test result: ok. 22 passed; 0 failed
```

Engine tests cover case folding and globs, whole-word boundaries, query
validation, name/type/size/dir filters, path matching, hidden entries, content
line/snippet/counts, the 20-line per-file cap, simple OR semantics for binary
content, binary and oversized skips, symlink cycles, depth, time and
result/entry caps, cancellation before work, streaming batch sizes, root files,
non-UTF-8 names, unreadable directories and invalid roots. App tests cover
the command entry point, command/shortcut resolution, typing/Tab/toggle/Escape
routing, batch+Done application and telemetry, reveal-in-pane, close/cancel and
layout containment at the 900×600 minimum. The full bin suite is 238 tests.

## Measured search throughput

Headless harness (no window, no cache involvement):

```console
$ target/release/millscale --search-bench .cache/perf/tree100k --search-query 'f042'
search-bench root=.cache/perf/tree100k kind=name query="f042" hits=1000 visited=101000 unreadable=0 binary=0 too_large=0 truncated=false limit=None elapsed_ms=50.971 hits_per_s=19619.1
search-bench root=.cache/perf/tree100k kind=name query="f042" hits=1000 visited=101000 unreadable=0 binary=0 too_large=0 truncated=false limit=None elapsed_ms=49.889 hits_per_s=20044.4

$ target/release/millscale --search-bench .cache/perf/tree100k --search-query 'zzz-no-such-name'
search-bench root=.cache/perf/tree100k kind=name query="zzz-no-such-name" hits=0 visited=101000 unreadable=0 binary=0 too_large=0 truncated=false limit=None elapsed_ms=45.460 hits_per_s=0.0
search-bench root=.cache/perf/tree100k kind=name query="zzz-no-such-name" hits=0 visited=101000 unreadable=0 binary=0 too_large=0 truncated=false limit=None elapsed_ms=45.486 hits_per_s=0.0

$ target/release/millscale --search-bench .cache/perf/content20k --search-query 'needle' --search-content
search-bench root=.cache/perf/content20k kind=content query="needle" hits=2000 visited=20100 unreadable=0 binary=0 too_large=0 truncated=false limit=None elapsed_ms=152.503 hits_per_s=13114.5
search-bench root=.cache/perf/content20k kind=content query="needle" hits=2000 visited=20100 unreadable=0 binary=0 too_large=0 truncated=false limit=None elapsed_ms=153.978 hits_per_s=12988.9

$ target/release/millscale --search-bench .cache/perf/content100k --search-query 'needle' --search-content
search-bench root=.cache/perf/content100k kind=content query="needle" hits=5000 visited=50296 unreadable=0 binary=0 too_large=0 truncated=true limit=Some("result limit") elapsed_ms=383.965 hits_per_s=13022.0
search-bench root=.cache/perf/content100k kind=content query="needle" hits=5000 visited=50296 unreadable=0 binary=0 too_large=0 truncated=true limit=Some("result limit") elapsed_ms=382.305 hits_per_s=13078.6
```

Fixtures: `tree100k` is 100,000 files in 1,000 directories; `content20k` is 20,000
files of about 4 KiB (≈79 MiB), 1 in 10 containing the needle; `content100k` is
five hardlinked copies of it (100,000 directory entries, 5× logical bytes). All
were generated under the ignored `.cache/perf/` tree and deleted after the run.
The source page cache was warm from generation; this is **not** a cold-cache
measurement. The 100,000-file name run visits 101,000 entries because the 1,000
directories are counted too.

## Scripted UI evidence

Headless Weston, 1600×1000, synthetic four-file tree, disposable config/cache:

```console
$ target/release/millscale --backend wayland --left …/docs --right …/docs \
    --no-session --w 1600 --h 1000 --script …/script.txt --script-log …/script.jsonl \
    --dump …/dump.json
{"t_ms":709,"step":"Key { sym: 102, shift: true, ctrl: true, alt: false }","ok":true}
{"t_ms":709,"step":"AssertOverlay(\"search\")","ok":true,"detail":"overlay=search expected=search"}
{"t_ms":709,"step":"Type(\"needle\")","ok":true,"detail":"typed"}
{"t_ms":1410,"step":"AssertSearchMin(2)","ok":true,"detail":"results=2"}
{"t_ms":1913,"step":"AssertOverlay(\"none\")","ok":true,"detail":"overlay=none expected=none"}
{"t_ms":1913,"step":"AssertMessage(\"Selected\")","ok":true,"detail":"message=\"Selected needle.txt\" needle=\"Selected\""}
```

The dump recorded `"search": {"running": false, "hits": 2, "visited": 6,
"elapsed_ms": 0.123}` and 6 application frames with p50 3.66 ms, p95 7.41 ms.
That run proves the full path (shortcut → overlay → typing → run → reveal) but
is too small to measure UI responsiveness under load.

The content path was verified separately on the 20,000-file fixture by clicking
the **Search inside files** checkbox and the Search button:

```console
{"t_ms":709,"step":"Click(700, 230)","ok":true,"detail":""}
{"t_ms":709,"step":"AssertSearchContents(true)","ok":true,"detail":"contents=true"}
{"t_ms":709,"step":"Click(1348, 907)","ok":true,"detail":""}
{"t_ms":1610,"step":"AssertSearchMin(2000)","ok":true,"detail":"results=2000"}
{"t_ms":1610,"step":"AssertSearchContents(true)","ok":true,"detail":"contents=true"}
"search": {"hits": 2000, "visited": 20100, "elapsed_ms": 179.390, "content_mode": true, "recursive": true}
```

### Bug found by the scripted run

The first content run returned **0** results with `elapsed_ms: 9.2` over 20,100
entries: `consider` returned before the content scan whenever the *name* did not
match. That is correct for Advanced's AND semantics but wrong for Simple's
name-**or**-content promise. The walker now lets a content search inspect a file
whose name did not match when `content_optional` is set, and
`search::tests::simple_content_search_finds_files_whose_name_does_not_match`
pins it. The same class of error is why the scripted content assertions exist:
unit tests with an empty name could not see it.

The responsiveness run used the 100,000-entry content tree with a content search
that caps at 5,000 results while the script scrolled the result list:

```console
$ target/release/millscale --backend wayland --left …/content100k \
    --no-session --script …/content.txt --script-log …/content.jsonl --dump …/content.json
{"t_ms":3663,"step":"AssertSearchMin(5000)","ok":true,"detail":"results=5000"}
{"t_ms":3663,"step":"AssertOverlay(\"none\")","ok":true,"detail":"overlay=none expected=none"}
```

Observed telemetry for that run:

```text
frames 64
frame_app_ms  p50 7.384  p95 8.717  p99 10.603  max 14.135
search        hits 5000  visited 50296  elapsed_ms 454.905
              content_mode true  recursive true
rss_kb        242392      cpu_avg_pct 25.05
```

Every application frame stayed below the 16.7 ms interactive budget while the
worker read 5× the 79 MiB fixture (capped at 5,000 results after 50,296 entries)
and the script scrolled 20 wheel steps. The RSS includes the 100,000-entry listing
and 5,000 retained results, not just search.

## Limitations

- Visual capture of the overlay was not possible in this environment (no X11
  server; headless Weston has no screenshot client installed). Layout containment,
  hit geometry and state transitions are covered by headless tests; pixel-level
  review is outstanding.
- Case folding is ASCII-only; non-ASCII matches are case-sensitive.
- Lines longer than 4 KiB are matched in 4 KiB segments, so a pattern spanning a
  segment boundary inside one enormous line can be missed.
- A hard-blocked network mount can keep a worker's `read` in the kernel after the
  overlay closes; the UI is unaffected and the result is discarded, but the thread
  exits only when the kernel returns.
- No regex, no archive/Trash content search, no indexing and no cross-filesystem
  traversal by default.
- The 100,000-entry content run is dominated by the result cap, not by a complete
  scan; the 20,000-file run is the full-scan measurement.

## Verification

```console
$ bash scripts/check.sh
== about dependency metadata == ok
== format == clean
== clippy (warnings denied) == clean
== locked tests == all suites pass (238 bin tests, 0 failed)
== locked release build == ok
check.sh: all gates passed
```

Changed files: `crates/millscale-gui/src/search.rs` (new),
`crates/millscale-gui/src/app.rs`, `crates/millscale-gui/src/render.rs`,
`crates/millscale-gui/src/commands.rs`, `crates/millscale-gui/src/telemetry.rs`,
`crates/millscale-gui/src/main.rs`, `docs/search.md` (new),
`docs/keyboard-shortcuts.md`, `docs/getting-started.md`, `README.md`,
`design/adr/0016-bounded-recursive-search.md` (new), `design/adr/README.md`,
`design/ROADMAP.md`, `design/PERFORMANCE.md`,
`design/development/ACCEPTANCE-MATRIX.md`, `design/development/SESSION-12.md`,
and `design/development/evidence/ms-115/` (benchmark log, scripted logs and
telemetry dumps).
