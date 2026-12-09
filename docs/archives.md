# Archives

Millscale creates, lists, browses and extracts ZIP, TAR, tar.gz and tar.zst
archives with pure-Rust code. It also extracts and browses `.tar.bz2` archives
and decompresses plain `.bz2` files. No external `unzip`, `tar`, `bzip2` or
FFmpeg process is used, and bzip2 creation is not offered.

## Inspect and browse

Select an archive and choose **Inspect archive…** from the context menu, the
command palette, or run the `file.list_archive` command. The inspector is a
read-only view: browsing never writes to the archive or extracts it to your
folders.

| Key | Action |
|---|---|
| `Up` / `Down` | Move through the current archive folder |
| `Enter` | Open the selected folder inside the archive |
| `Backspace` / `Left` | Go up one archive folder |
| `E` | Extract the selected file or folder |
| `Esc` | Close the inspector |
| Wheel | Scroll the entry list |

The inspector shows a breadcrumb, name, modified date and size. Selecting a file
loads a bounded preview on a worker:

- text: UTF-8 text up to 512 KiB and 4,000 lines; the header says when it is
  truncated;
- images: JPEG, PNG, GIF, BMP, WebP and TIFF up to 8 MiB compressed and
  8,000,000 pixels, decoded off the UI thread;
- anything else is labelled binary and is not rendered.

Archive listing is capped at 10,000 entries and reports truncation. It reads
the ZIP central directory or TAR headers only. Nested archives are not opened
recursively.

## Extract selected

Press `E` on a file or folder. A folder selection includes its descendants.
Choose a new folder name; Millscale extracts only those entries into a temporary
tree and renames it into place. Existing destinations use the normal conflict
prompt. Cancellation or failure removes the temporary tree.

Selective extraction enforces the same safety rules as whole-archive extraction:
absolute paths, `..`, NUL, escaping entries, unsafe links, devices and FIFOs are
rejected or skipped and reported; entry count, per-entry size and total output
are bounded. The extracted selection is one undo group.

If the archive changes size or modification time after it was listed, preview
and extraction refuse with a message instead of applying stale entry indices.

## Bzip2 files

`.tar.bz2` (and the `.tbz2` / `.tbz` aliases) are TAR archives with a bzip2
compressed stream. They can be inspected, previewed, selectively extracted and
extracted whole exactly like `.tar.gz` and `.tar.zst`.

A plain `.bz2` file is a single compressed payload, not an entry-indexed
archive. **Extract archive…** decompresses it into the new folder under the
source name with `.bz2` removed: `notes.txt.bz2` becomes `notes.txt` inside the
folder you name. **Inspect archive…** is intentionally unavailable for a plain
`.bz2`, because there are no entries to browse.

Both paths use the same temporary staging, conflict prompt, cancellation and
undo as other archive extraction. The decompressed output is bounded by the
per-entry and total extraction limits, and an unsafe derived output name is
refused.

## Limits and limitations

- Archive browsing has no editing, renaming, deletion or creation inside the
  archive.
- Non-UTF-8 entry names are displayed with escapes; extraction preserves the
  archive's name where the format permits.
- Ordinary mode bits and modification times are restored. setuid/setgid are
  stripped. A symbolic link is recreated only when its target resolves inside
  the extraction root; an absolute or escaping link is skipped and counted. A
  hardlink is recreated only when its archive target is an already-extracted
  regular file.
- Bzip2 is extraction/browsing only: Millscale does not create `.tar.bz2` or
  `.bz2` files.
- A 10,000-entry listing or a preview limit is reported, never silently ignored.
- Archives are never modified by browsing or extraction.
