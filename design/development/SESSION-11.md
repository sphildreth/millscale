# Session 11 — F8 lost a multi-selection across a background rescan

Date: 2026-12-04. Reference host: Fedora 45, X11, base commit `f243af5`.
Trigger: "I select many directories and press F8 and the screen flashes and the
directories are still there."

## Root cause 1 (the reported bug): a rescan collapsed the selection

`Msg::Scanned` called `Tab::select_cursor()` after `Tab::install()`. `install`
had just restored the multi-selection by raw entry name; `select_cursor` then
cleared it and selected only the cursor. Any rescan between selecting and
pressing F8 therefore reduced N selected items to one:

- the inotify watcher refreshes the pane ~350 ms after a directory change
  (new media, a server write, a temporary file);
- F8 then received a one-item plan and moved only the cursor item;
- the remaining directories stayed in place, exactly as reported.

`Ctrl+R` did not show it because `refresh()` calls `load_tab()`, which clears the
selection before scanning. The watcher path does not clear it, so it reached the
buggy handler.

Fix: remove the `select_cursor()` call from `Msg::Scanned`; `install` already
re-inserts the cursor when the previous selection is empty. `set_sort_field` and
`sort_header` keep their deliberate cursor reset. Regression test:
`app::tests::watcher_rescan_keeps_a_multi_selection`.

Before/after, same synthetic fixture, same script, watcher triggered by creating
`newfile.txt` after the selection:

```text
old binary (~/.local/bin/millscale, HEAD build):
  Completed 1 item(s)
  entries left: 11 (dir1 missing; dir2..dir10, keep.txt, newfile.txt)
  trash items: 1
new binary (this working tree):
  Completed 11 item(s)
  entries left: 1 (newfile.txt, created after the selection)
  trash items: 11
```

## Root cause 2 (hardening found while investigating): read-only Trash refusal

On a read-only mount, `trash_root_for`/`trash_one` wrote a `.trashinfo` first and
returned the raw `EROFS` through `?`; the overlay flashed and the status said
only `Read-only file system (os error 30)`. There was no preflight, so a
multi-mount selection could also be partly moved before a later failure.

Fix:

- `TrashEnv` carries the home Trash root and an **injectable** mount table.
  Production reads `/proc/self/mounts`; tests pass a synthetic table and
  explicit temporary roots (ADR-0009 §8).
- `trash_in` refuses a source whose longest matching mount entry is `ro` before
  creating a Trash directory, then resolves every destination before the first
  rename. A later unusable root cannot follow an earlier successful move.
- A writable mount without a usable Trash root is refused with that root and the
  OS error, plus the explicit `Shift+Delete` alternative.
- `trash_one` wraps layout and `.trashinfo` write failures with the source path
  and whether that item moved, and removes a partial temp record.
- Preflight errors are `OpError::Refused` / `Msg::Refused`. The UI reports
  `File operation refused:` and does not rescan, so a refusal does not flash a
  fresh listing or drop the multi-selection. `Msg::Failed` still rescans because
  files may have changed.

## Verification observed

```text
bash scripts/check.sh
  == format == clean
  == clippy (warnings denied) == clean
  == locked tests == all suites pass
      root bin: 206 passed; 0 failed
  == locked release build == ok
  check.sh: all gates passed
```

Scripted UI under headless Weston with a synthetic read-only tmpfs bind mount
(no personal files, no host mounts):

```text
key F8 -> File operation refused: read-only mount /tmp/ms-refused/source:
cannot move /tmp/ms-refused/source/keep.txt to Trash. No files were moved.
assert-entries 4 -> ok (no rescan)
home Trash: not created
```

The same binary trashed 13 writable items normally in an isolated fixture. The
watcher before/after above used 10 synthetic directories plus `keep.txt`.

## Limits

- The watcher comparison used a synthetic fixture and an externally created
  file, not the reporter's media directory. It reproduces the same event path
  (`inotify` → debounced rescan → `Msg::Scanned`).
- No live read-only server mount or personal file was used; that case was a
  user-namespace tmpfs bind mount.
- ENOSPC after preflight, NFS authentication failures and a mount becoming
  read-only between preflight and rename are not newly tested; they still fail
  through the contextualized error paths.
- The operation overlay still opens and closes briefly for a fast/refused plan;
  the listing is not rescanned and the selection survives.

Changed files: `crates/millscale-gui/src/app.rs`,
`crates/millscale-gui/src/ops.rs`, `docs/file-operations.md`,
`docs/troubleshooting.md`, `design/development/ACCEPTANCE-MATRIX.md`,
`design/security/OPERATIONS-AUDIT-2026-11-29.md`.
