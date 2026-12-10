# Search

Millscale can find files and folders below any directory and search inside regular
files. Search is **on demand**: nothing is indexed in the background, no daemon
runs, and results exist only while the window is open.

Open it with **`Ctrl+Shift+F`**, the toolbar search button (wide windows),
**Application menu → Find files…**, or the command palette (`Ctrl+K`, “Find
files”). The search starts
in the active pane's directory; a pane filter that is already set is copied into
the query. Pane filters themselves use Unicode lowercase for valid UTF-8 names
(with the byte-wise ASCII fallback for invalid UTF-8).

## Simple search

One field searches file and folder names below the current directory. **Enter**
starts the search; results arrive while it runs. The status line reports results,
entries visited, and any files that were skipped.

- **Subfolders** — descend below the starting directory (on by default). Turn it
  off to search the current directory only.
- **Search inside files** — the query also matches file contents. A result is
  kept when either the name or the content matches, so a file whose name matches
  is still listed when its content is binary or too large to read.
- **Include hidden** — include names starting with `.` (starts from the pane's
  hidden-file setting).

Case is ignored in simple mode. Valid UTF-8 names and contents use Unicode lowercase (`Ä` matches `ä`); non-UTF-8 bytes fall back to ASCII folding.

## Advanced search

Advanced adds criteria. Every criterion you supply must match (AND); empty
criteria are ignored. At least one of **Name** or **Inside** must be present.

| Criterion | Meaning |
|---|---|
| **Name** | Name substring, or a glob when it contains `*` or `?` (`*.rs`, `report-??.md`). |
| **Inside** | Substring searched per line inside regular files. |
| **Types** | Comma- or space-separated extensions (`rs, md, .txt`). Files only. |
| **Min / Max** | File size range in KiB. Max also raises the content read cap, up to 64 MiB. |
| **Case sensitive** | Exact byte case for names and contents. Without it, Unicode lowercase is used for valid UTF-8 and ASCII folding for non-UTF-8 bytes. |
| **Whole word** | Content matches must start and end at a word boundary (ASCII letters, digits and `_`). |
| **Match full path** | The **Name** pattern is matched against the complete path, not only the file name. |
| **Include folders** | Directories may be results. With a content criterion, directories cannot match. |
| **Include hidden** | Include and descend into dot names. |
| **Subfolders** | Recurse below the starting directory. |
| **Stay on this filesystem** | Do not cross mount points (on by default). This is what keeps a search started at `/` out of `/proc`, `/sys`, `/dev` and network mounts. |

## Using results

- `↑` / `↓` (or the wheel) move through results; `PgUp` / `PgDn` page.
- **Enter** on a result opens a folder, or opens a file's parent directory and
  selects that file.
- With the result list focused, **Space** marks/unmarks a result, **Ctrl+A**
  marks all, **Ctrl+C** copies the marked paths (or the current result) as
  newline-separated text, and **Delete** moves the marked results to Trash after
  the normal confirmation. Each source is revalidated by the operation worker. The file is selected by its raw name bytes, including names
  that are not valid UTF-8 (shown with `\xNN` escapes).
- **Tab** moves between the form controls and the result list; **Shift+Tab** moves
  back. A focused checkbox toggles with **Space** or **Enter**.
- **Escape** closes the overlay and cancels a running search. Closing never
  changes, copies, moves or deletes a file.
- The **Search / Stop** button starts a new run or cancels the current one. The
  **Stop** path keeps results found so far and marks the run cancelled.

## Recent files and favorites

The sidebar **RECENT** section lists up to ten local files from the desktop's
freedesktop recent list (`$XDG_DATA_HOME/recently-used.xbel`). The list is read
only, bounded to 1 MiB, and recent entries are not written by Millscale.
Selecting one opens its parent directory and selects the file.

**Bookmarks are the favorites/quick-access store**: `Ctrl+D` adds or removes the
active folder, the Bookmarks section persists labels and order, and
`bookmark.add_selection` adds selected folders without changing them. No separate
favorites database is needed.

## Saved searches

`Ctrl+S` in the search overlay names the current criteria and saves them beside
the config (only the query fields, never the results). `Ctrl+O` shows the saved
list; Up/Down selects and Enter applies and runs the query. The list is bounded
to 64 records and is written atomically.

## Limits and privacy

Search is bounded by design so a mistyped root cannot consume the machine:

| Limit | Value |
|---|---|
| Retained results | 5,000 (the run stops and is marked truncated) |
| Entries inspected | 2,000,000 |
| Wall clock | 60 seconds |
| Directory depth | 64 |
| Content read | 8 MiB per file by default, 64 MiB maximum via **Max** |
| Matching lines per file | 20 |
| Line/snippet shown | 4 KiB |

- Symbolic links are listed by name but never followed, opened or searched
  through, so link cycles cannot loop the walk.
- Content search reads only regular files. Devices, FIFOs, sockets and symlink
  targets are never opened.
- A NUL byte in the first 8 KiB marks a file as binary; binary and oversized
  files are skipped and counted in the status line.
- A line longer than 4 KiB is matched in 4 KiB segments, so a pattern that spans
  a segment boundary inside one enormous line may be missed.
- Names and contents are matched as bytes. Invalid UTF-8 bytes fall back to
  ASCII folding rather than being lossily decoded; valid UTF-8 uses Unicode
  lowercase. This is not full locale-tailored collation (`strcoll`) and does not
  expand case pairs such as `ß`/`SS`.
- No background index is built. The on-demand walk below is the supported
  default; an OS index (Tracker/local-search) is optional and is not required for
  any result.
- There is no regular-expression mode. Globs and substrings are deliberate: a
  regex engine is a new dependency and a denial-of-service surface on untrusted
  names and file content.
- Search does not look inside archives or Trash, and it does not follow the
  browsed pane if you navigate while it runs. Start a new search to change the
  root.
- Nothing is written to configuration, cache, telemetry or logs. The query and
  result paths stay in memory and disappear when the overlay closes.

A hard-blocked network filesystem can keep an in-flight `read` in the kernel after
you close the overlay. The interface stays usable and the result is discarded; the
worker exits when the kernel returns. This is the same limitation as text preview
on such a mount.
