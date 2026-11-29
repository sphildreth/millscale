# Session 07 — safe file operations, Trash, archives and daily-driver integration

Date: 2026-11-29. Reference host: Fedora 45, X11, rustc/cargo 1.100.1.
M3 write operations were explicitly approved by the maintainer for this session.
Implementation commits: `70a4b76` (initial M3 slice), `d3e4eb3` (visibility and
Delete-key policy), `c2da0f5` (Trash restore-to), `94fa32d` (home-only Empty
Trash). CI run:

https://github.com/sphildreth/millscale/actions/runs/46283105650 — success.

## Implemented

### Core file operations

- `F2` rename, `F7` new folder, `F5` copy to target pane, `F6` move, `Ctrl+V`
  paste, `F8`/`Delete` Trash, `Shift+Delete` permanent delete.
- Copy/cross-filesystem move uses unique temporary siblings and atomic rename;
  same-filesystem move uses `rename`; the source is deleted only after the
  destination commits.
- Recursive directory copy/move, merge into existing directories, symlinks
  operated on as links, permissions and mtime preserved for copied files.
- Conflict policy: Replace, Skip, Keep both, Cancel. Confirmations show action,
  count, total size and destination.
- Background worker with progress, cancellation, completion/failure reporting and
  a refresh of all panes. A stale-view panic discovered during a move was fixed
  in `Tab::install` and covered by a regression test.
- Undo for rename, move, Trash, new folder, copy and archive extraction where
  still safe. Redo is not implemented.

### Trash

- Freedesktop `.trashinfo` records with original path and deletion timestamp.
- Home trash under `$XDG_DATA_HOME/Trash`; local non-home mounts use
  `.Trash-$uid` on the mount. Cross-filesystem fallback is refused.
- Trash sidebar/view lists home and reachable local mounted Trash entries with
  name, original location, date and size. Empty Trash clears home only; mounted
  entries are deleted individually.
- Restore selected, permanent-delete selected, Empty Trash and empty state.
  Network mounts are deliberately not probed by the Trash list so a hard mount
  cannot block it.
- Restore conflicts use the same policy dialog. Permanent deletion requires a
  confirmation.

### Archives

- ZIP create/extract, TAR create/extract, tar.gz and tar.zst create/extract using
  pure-Rust crates (`zip`, `tar`, `flate2` Rust backend, `ruzstd`).
- Extraction rejects absolute paths, `..`, NUL/escaping entries, symlinks,
  hardlinks, devices and FIFOs; bounds entry count, per-entry size and total
  output; stages in a temporary directory and commits by rename.
- Archive creation streams files and skips symlinks with a progress notice.
- Archive browsing without extraction is not implemented.

### Desktop/network/clipboard

- Foreign `text/uri-list` clipboard paste: `Ctrl+V` requests the X11 selection,
  parses file URIs and offers the normal copy confirmation.
- Settings → General exposes Trash sidebar visibility, Network sidebar visibility
  and Delete-key behaviour (Trash or permanent; Shift+Delete stays permanent).
- Network sidebar lists already-mounted CIFS/SMB3/NFS/NFS4/SSHFS/rclone and GVFS
  locations. No credentials are stored; no background discovery is performed.
- `F4` opens the selected file with the desktop application.
- Internal drag between panes copies; Shift-drop moves. Dragging directories to
  Bookmarks still adds bookmarks.
- Package templates: `contrib/millscale.desktop`, `contrib/millscale.spec`
  (untested source-RPM template).

## Verification

```text
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --release -- -D warnings
cargo test --locked --workspace --release
→ 129 tests passed, 0 failed
cargo build --locked --workspace --release --bins
cargo deny check
→ advisories ok, bans ok, licenses ok, sources ok
```

Manual X11 event-path checks (synthetic fixtures, isolated XDG dirs):

- F5 + Enter copied a file; F5 + Enter + `r` replaced a conflict.
- F6 + Enter moved a file; Ctrl+Z moved it back.
- F7 + typed name + Enter created a folder.
- F2 + typed name + Enter renamed a file.
- Ctrl+C/Tab/Ctrl+V copied a file; Ctrl+X/Tab/Ctrl+V moved it.
- F8 + Enter trashed a file; Trash view restore brought it back; Ctrl+Z after
  Trash restored it.
- Shift+Delete + Enter permanently deleted a fixture.
- `xclip` supplied a foreign `text/uri-list`; Ctrl+V prompted and pasted it.
- The Trash empty action was exercised against isolated data; mounted Trash
  listing uses the same `.trashinfo` format but was not emptied during tests.
- Settings Delete-key/Trash/Network visibility toggles, Trash restore-to and
  foreign URI clipboard paste were exercised manually; worker/UI unit tests cover
  mapping and persistence.
- ZIP/TAR/tar.gz/tar.zst worker round-trips and ZIP traversal refusal are unit
  tests.

## Remaining work (not claimed complete)

- Native Wayland backend and full UI HiDPI scaling.
- External drag-and-drop from other applications, desktop file associations and
  live filesystem change notifications.
- Empty Trash is home-only by design; mounted Trash entries are browsable and can
  be deleted individually. There is no per-root empty button.
- Archive browsing without extraction and tar.zst dependency packaging audit for
  distribution.
- Network discovery and credential/connection UI.
- RPM template has not been built in mock; no release/tag beyond the M0 baseline.
- Copy does not preserve ownership, ACLs, xattrs or hardlink identity.

Screenshots: `design/ui/implementation/session-07/`.
