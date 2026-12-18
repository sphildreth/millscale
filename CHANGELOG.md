# Changelog

Product-level release notes for Millscale. Engineering detail, ADRs and
per-requirement evidence live under [`design/`](design/); this file records
what changed for users and packagers.

The project uses calendar versioning (`YYYY.MM.DD`, with a `.N` suffix for a
second release on the same day). The policy and the version-update procedure are
in [`design/PACKAGING.md`](design/PACKAGING.md).

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/)

---

## [Unreleased]

## [2026.12.17] - 2026-12-17

Released 2026-12-17 from tag `v2026.12.17`. This release completes the desktop
file-manager replacement work for Fedora 45 Cinnamon and Wayland: on-demand
D-Bus activation with a headless `--service` mode and reversible
`--install-filemanager1` helper, typed virtual location tabs (`recent://`,
`computer://`, `network://`, GVFS remotes) and a full browseable `trash://` tab,
Wayland `xdg-activation-v1` token submission, outgoing X11 drag-out Move with
recoverable Trash disposal by default, and Fedora 45 qualification/deployment
tooling.

### Added

- **On-demand desktop activation.** The packages install
  `org.millscale.Millscale.service`, and `millscale --service` runs headless on
  the session bus until the first desktop request needs a window. It creates no
  window or decoder workers while idle and exits when its window closes.
  `millscale --install-filemanager1` enables an explicit, reversible per-user
  `org.freedesktop.FileManager1` service and masks Nemo's service file;
  `millscale --uninstall-filemanager1` removes only the files the helper created.
  Nothing in a package install or scriptlet changes the FileManager1 ownership.
- **Virtual file-manager locations.** `recent://`, `computer://`, `network://`,
  `trash://`, and the GVFS remote locations `smb://`, `sftp://`, `dav://`,
  `davs://`, `ftp://`, `mtp://` and `gphoto2://` are accepted as typed virtual
  tabs. Remote launches mount on a worker and open the resulting local GVFS
  directory in an ephemeral tab; embedded passwords are rejected without being
  echoed. `http://`, `https://`, `javascript:`, `data:` and remote `file://`
  authorities are still rejected.
- **Browseable Trash tab.** The sidebar Trash item and `trash://` open a tab
  showing original location, deletion date, size and type with sorting,
  filtering, selection, Quick Look/Properties, Enter/**Restore from Trash**,
  Restore to…, Delete permanently and Empty Trash. Empty Trash still clears the
  home Trash only; mounted Trash entries are deleted individually.
- **Desktop scheme handlers.** The installed desktop entry registers the
  accepted file-manager schemes so `xdg-open` and desktop Places can route them
  to Millscale. A user can still override any scheme association.
- **Fedora 45 qualification tooling.** `scripts/verify-fedora-cinnamon.sh`
  checks the installed RPM payload, desktop/AppStream metadata, the isolated
  D-Bus activation/forwarding/FileManager1/DoNotQueue contracts and
  `trash://`/`recent://`/`computer://`/`network://` launches under isolated XDG
  roots. The manual live-desktop/hardware checklist is in
  `design/development/FEDORA-45-CINNAMON-CHECKLIST.md`; IME remains the
  documented MS-213 gap.
- **Multi-workstation deployment docs.** `docs/installation.md` now gives the
  direct-RPM and self-hosted signed-DNF-repository workflow for deploying the
  same Fedora 45 build across workstations, with the per-user Preferred
  Applications and FileManager1 steps called out.
- **Wayland activation tokens.** Forwarded desktop opens now submit the
  launcher's `startup_id`/`XDG_ACTIVATION_TOKEN` through `xdg-activation-v1`
  when the compositor advertises it. Without the protocol or a token the
  request still opens the target tab and the compositor decides focus; X11
  `_NET_ACTIVE_WINDOW` behavior is unchanged.
- **X11 drag-out Move.** Outgoing X11 drags propose Copy by default and Move
  while `Shift` is held (Ctrl forces Copy), renegotiating on target or modifier
  changes. A successful finished Move disposes of Millscale's own originals
  through recoverable Trash by default, or permanent `mv` only when
  **Settings → Desktop → Drag-out move** is set to **Delete permanently**.
  Copy, failed/cancelled drops and timeouts leave originals untouched; incoming
  drags remain Copy-only.

### Changed

- **Trash is a browseable tab, not a modal overlay.** Trash actions use the same
  deferred operation pipeline as other file changes, and virtual tabs are not
  written to the saved session. Generic rename/copy/move/archive actions are
  disabled on virtual rows.
- **Cinnamon desktop-icon ownership is documented.** Preferred Applications and
  the optional FileManager1 switch do not replace Cinnamon's `nemo-desktop` icon
  surface; desktop icons can still open Nemo. The desktop-integration guide now
  explains how to keep icons or turn them off in Cinnamon Settings → Desktop.
- **Desktop integration tests can target the installed binary.**
  `scripts/test-desktop-integration.sh` now honours a supplied `MILLSCALE_BIN`
  instead of always rebuilding, and the private-bus suite adds normal
  single-instance CLI forwarding and `DoNotQueue` FileManager1-conflict checks.

## [2026.12.16] - 2026-12-16

Released 2026-12-16 from tag `v2026.12.16`. This release adds user-defined
custom Open With items and closes clean successful copy and move reports by
default, while keeping failures, skipped items and opt-in report confirmation
visible.

### Added

- **Custom Open With items.** The Open With chooser can remember an installed
  application for a file type or add a named, shell-free command that receives
  the selected files. A manager, also available from the command palette, edits
  and removes these Millscale-local choices without changing desktop menus,
  system defaults or the applications themselves.

### Changed

- **Completed copy and move reports close automatically.** By default, a clean
  successful copy or move no longer leaves an operation report that must be
  dismissed; failures and skipped items always remain visible. **Settings →
  General → Confirm closing reports** (`confirm_operation_close = true`) keeps
  the report open until Close or Esc.

## [2026.12.11] - 2026-12-11

Released 2026-12-11 from tag `v2026.12.11`. This release adds the post-alpha
daily-driver work: column, tree and group-by views, a persistent preview pane,
broader media/PDF/Office previews, AT-SPI accessibility, removable devices and
network connections, and a broad localization, RTL and complex-script pass. It
also fixes Shift-key input in rename fields and a viewer UTF-8 crash.

### Added

- **Basic tree view.** The command palette can switch the listing to an
  expandable tree; folders load children on demand (recursive to eight levels)
  and `Enter` opens a selected file with the desktop association. Deeper column
  views remain open.

- **Column view.** The command palette can show up to three ancestor folders
  beside the current listing; clicking a directory in any ancestor column
  navigates to it, and Left/Right move to the parent/activate.

- **Language switch (partial).** `app.language` cycles English, German and a
  pseudo-locale; Settings category labels/descriptions are translated first.

- **Locale date order.** Modified-time columns follow `LC_TIME`/`LANG`
  (Y-M-D, D.M.Y or M/D/Y).

- **Compose/Multi_key sequences.** Text fields resolve common Multi_key
  sequences for ligatures, punctuation, symbols and dashes.

- **Unicode keysym input.** Text fields accept Unicode keysyms (including the
  X11 `0x01000000|cp` form), not only Latin-1.

- **Dead-key composition.** Text fields compose common Latin accents from
  X11/Wayland dead keys (acute, grave, circumflex, tilde, diaeresis, cedilla and
  related marks).

- **Unicode pane filtering.** The per-pane filter now matches valid UTF-8 names
  case-insensitively with Unicode lowercase.

- **German dialogs.** Common rename/new-folder/new-file/permissions/workspace/
  search/archive prompts and their hints are translated.

- **More German command labels.** Bookmark, network/device, admin, archive,
  undo/redo and selection commands are translated.

- **More German command labels.** Workspace, tab/window, view/sort and
  diagnostics command labels are translated.

- **Pluralised pane footer.** Item/selection counts use singular/plural forms
  and German labels for filter/scanning.

- **RTL language cycle.** `app.language` now continues from the pseudo-locale
  through Arabic and Hebrew before returning to English.

- **German palette categories.** Command palette/help category headers and the
  keyboard-category selector follow the selected language.

- **More German UI text.** Tooltips, idle/working/queued statuses, all Settings
  rows and common application-menu/palette command labels follow the selected
  language.

- **Locale clock.** `en_US`/`en_PH` timestamps use a 12-hour AM/PM clock.

- **Locale byte sizes.** Size decimals follow `LC_NUMERIC`/`LANG` (`.` or `,`).

- **RTL edit fields.** Pure Arabic/Hebrew rename prompts, search fields and the
  command-palette query render shaped and right-aligned; the caret follows the
  logical cursor through shaped clusters.

- **RTL layout.** Arabic/Hebrew/Farsi/Urdu language codes mirror the sidebar,
  pane order, toolbar controls, brand block and status chips to the right side
  of the window, and right-align file names in list, gallery and preview panes.

- **Indic and Thai filename shaping.** Devanagari, Bengali, Tamil and Thai names
  are shaped with `harfrust` and their Noto faces when installed.

- **CJK/emoji font fallback.** Glyphs missing from the primary face are drawn
  from Noto Sans CJK/Noto Emoji when installed.

- **RTL filename display.** Hebrew/Arabic filenames in list/grid/preview labels
  are reordered with the Unicode Bidi Algorithm, and pure Arabic/Hebrew names are
  shaped with Noto Sans Arabic when installed. Mixed-script joining remains out.

- **Unicode name sorting.** Valid UTF-8 filenames compare by Unicode simple
  lowercase rather than ASCII bytes, so Cyrillic/Greek/accented names order
  case-insensitively; invalid UTF-8 keeps the byte fallback.

- **Group-by view.** Cycle type/date/size grouping from the command palette; the
  detailed list renders labelled sections and the gallery starts a new row per
  group, preserving the active sort inside each group. Persisted per tab.

- **Persistent preview pane.** A per-tab preview side panel shows the selected
  item's thumbnail, name, type, size, modified time and path; toggle it from the
  command palette and it restores with the session.

- **AT-SPI accessibility tree.** Millscale publishes a bounded AccessKit tree
  over AT-SPI: window, sidebar, visible pane rows/selection, status and dialogs.
  AT-SPI Focus/Click actions move the pane/row selection and activate a row; a
  live pyatspi client verified the application, pane rows and selection. Orca
  end-to-end testing remains open.

- **WebM VP8 thumbnails.** WebM/VP8 keyframes decode through the pure-Rust
  `vp8-decoder` with a bounded packet read.

- **WebM VP9 thumbnails.** WebM/VP9 keyframes decode through the pure-Rust
  `vp9dec` decoder with a bounded packet read.

- **Audio metadata in Quick Look.** Title, artist, album, duration and cover
  dimensions are shown beside the cover image.

- **Office text previews.** DOCX/XLSX/PPTX Quick Look extracts bounded plain text
  from the document XML; layout and images are not rendered.

- **PDF thumbnails.** The first PDF page is rasterised with the pure-Rust
  `hayro` renderer, bounded to 64 MiB and capped scale.

- **HEIC/HEIF thumbnails.** `.heic`/`.heif` stills decode through the
  pure-Rust `heifer` decoder, bounded to 64 MiB/64 MP.

- **AVIF thumbnails.** `.avif` stills decode through the pure-Rust `avif-rust`
  decoder, bounded to 64 MP and converted to ARGB.

- **JPEG XL thumbnails.** `.jxl` stills decode through the pure-Rust
  `jxl-oxide` decoder, bounded to 64 MP and rendered as sRGB ARGB.

- **Audio cover art.** MP3/FLAC/Ogg/Opus/M4A/AAC/WAV/WavPack/APE/MPC/AIFF tags
  are read with the pure-Rust `lofty` crate; an embedded cover is shown as the
  thumbnail/preview. Audio is not decoded or played.

- **SVG thumbnails and previews.** SVG files are parsed with the pure-Rust
  `usvg` and rasterised with `resvg` inside the bounded worker; the source is
  capped at 8 MiB and the output is clipped to the requested box.

- **MPEG-TS and MOV thumbnails.** MPEG-TS/H.264 is recognised by its 188-byte
  packet sync and decoded through the bounded OxideAV path; `.mov` is handled by
  the existing ISO-BMFF/H.264 path. Both have synthetic fixture tests.

- **Administrator file changes.** **Change permissions/owner as
  administrator…**, **Rename as administrator…**, **Delete as administrator…**,
  **Edit ACL as administrator…** and **Edit extended attribute…** run fixed
  system tools through PolicyKit for one selected item, with validated arguments
  and no shell. Rename refuses overwrites, delete is permanent and refuses
  directories, and mode/owner/rename/ACL/`user.*` xattr changes are journaled
  for undo. Capability editing is intentionally not offered.

- **Operation notifications and crash reporting.** Long or failed file
  operations can post a desktop notification (on by default, configurable), and
  a durable in-flight marker reports an operation interrupted by a kill/restart
  instead of presenting it as complete.

- **Signed channel automation.** `scripts/make-apt-repo.sh` and
  `scripts/make-dnf-repo.sh` build signed apt/dnf repositories from the package
  artifacts; container checks install, validate and remove from them. A Flatpak
  manifest and COPR/PPA notes are included. Public hosting, key fingerprint and
  Flathub/COPR/PPA accounts remain maintainer-gated and are not published.

- **Removable devices, phones and cameras.** The Devices sidebar now includes
  removable media and GVFS MTP/PTP volumes discovered from `lsblk` and
  `gio mount -li`, with Mount/Unmount/Eject commands through udisks2 or GVFS.
  Device work runs on the auxiliary worker with a 25-second deadline and
  actionable errors; no device is auto-mounted or polled continuously.

- **Connect to Server over GVFS.** SMB, SFTP, WebDAV and FTP locations can be
  mounted and disconnected from the path bar (`network.connect` /
  `network.disconnect`). GVFS and the desktop keyring handle credentials;
  Millscale rejects passwords embedded in a URI and logs none. Operations run on
  the auxiliary worker with a 25-second deadline and actionable errors.

- **Unicode-aware search and recent files.** Search name/content matching now
  uses Unicode lowercase for valid UTF-8 (`Ä` matches `ä`) and keeps the ASCII
  fast path for non-UTF-8 bytes. The sidebar gains a bounded, read-only
  **RECENT** section from the desktop's `recently-used.xbel`; bookmarks remain the
  favorites/quick-access store. No background index is required.

- **Desktop file-manager integration.** Millscale now accepts positional paths
  and local `file://` URIs (including `--select`, `--new-window`, `--new-tab`,
  `trash://` and `--`), forwards an external open to one running instance over
  the session bus, and serves `org.freedesktop.FileManager1`
  `ShowFolders`/`ShowItems`/`ShowItemProperties`. Desktop-opened tabs are
  ephemeral and never overwrite the saved session. The desktop entry gains
  `StartupWMClass`, `%U`, New Window/New Tab actions and an AppStream metainfo
  file, so Millscale can be chosen in Preferred Applications → File Manager.

- **Animated GIF viewing.** Quick Look/F3 plays animated GIF frames with their
  delays and loop count; thumbnails still use the first frame. Frames are bounded
  (256 frames, 64 MP total, 1600 px long side).

### Changed

- The Wayland `app_id` is now `millscale`, matching the installed
  `millscale.desktop` file; the X11 class remains `Millscale`.
- Packaging is repository-ready: the RPM builds offline from a vendored source
  tarball, validates the desktop entry/AppStream metadata and runs the binary in
  `%check`; a Debian source package (`debian/`) builds with
  `CARGO_NET_OFFLINE=true`; both install all hicolor icon sizes and a man page.
  `scripts/make-vendored-source.sh` produces the source tarball, and CI builds,
  lints, installs, validates and removes both formats in clean containers.

### Security

- Updated `serde`/`serde_json` from 1.0.229/1.0.154 to 1.0.230/1.0.157 to
  address RUSTSEC-2026-0649, RUSTSEC-2026-0650 and RUSTSEC-2026-0659 and to
  leave the yanked `serde_core` 1.0.229.

### Fixed

- **Shift no longer types into name fields.** Pressing Shift (or another
  modifier) while renaming inserted a fullwidth non-text character that looked
  like a space, so typing `Upper Name` produced ` Upper  Name`; function,
  modifier and dead-key keysyms are no longer treated as printable text.

- **Viewer crash on non-ASCII source.** Quick Look and the F3 viewer no longer
  panic when a highlighted source file (for example Python) contains a non-ASCII
  character outside a string or comment — a Unicode identifier, a UTF-8 BOM, or
  a 512 KiB preview cut mid-character. Highlight spans now always start and end
  on UTF-8 character boundaries.

- **Stale read-only notice.** Settings → General no longer shows the retired
  "READ-ONLY BUILD" card that claimed rename, copy, move, delete, trash and
  permission changes were disabled until the M3 safety milestone and that named
  version 0.0.1. Those operations are implemented; About reports the current
  CalVer version. The keyboard-shortcut and configuration docs no longer label
  the corresponding commands as M3-gated.

- **Test configuration isolation.** Unit-test Apps no longer write the
  operator's config/session; a stray test write could switch `language` to an
  RTL locale and move the sidebar to the right.

- **Settings overflow.** The settings body reserves the footer strip, clips
  scrolled rows, and the General rows scroll with Up/Down instead of painting
  past the dialog edge.

- **Fedora debugsource build.** The RPM spec disables Fedora's shebang mangle
  pass, which mistook Rust inner attributes in vendored sources for invalid
  shebangs and blocked the debugsource package.

- **Reproducible RPM builds.** The local RPM harness pins the embedded build
  revision to the archived commit, so two builds cannot disagree when the
  enclosing checkout moves between runs.

- **Release artifact workflow.** The tag workflow installs
  `desktop-file-utils` and `appstream` before the RPM `%check`, and a manual
  dispatch can rebuild an existing tag with the current workflow file.

- CI: the Fedora container installs `git`/`diffutils` before the gate, the fuzz
  smoke job installs the Wayland/xkbcommon headers, and a failed reproducible
  RPM build now prints its build log instead of only an exit code.
- Release workflow: the RPM build passes `RPMBUILD_FLAGS=--nodeps` because the
  Ubuntu runner provides Rust through rustup and the Wayland libraries through
  apt, not as Fedora RPM build requirements, and builds one artifact
  (`RPM_REPRO_RUNS=1`) because Ubuntu's RPM does not reproduce the Fedora
  header. Byte-for-byte reproduction remains the Fedora/local `repro-rpm.sh`
  default. The unsupported aarch64 job is removed; releases are x86_64-only
  until `millscale-sys` has an aarch64 syscall backend.

## [2026.12.9] - 2026-12-09

Released 2026-12-09 from tag `v2026.12.9` (commit `174c3b5`). This is the
first release under calendar versioning; the previous product version was
`0.0.1`.

### Added

- **Operation queue and per-item reporting.** File operations can queue behind a
  running one; conflict choices can apply to all remaining items; the operation
  report lists each item, and failed items can be retried without rerunning the
  successful ones.
- **Properties 2.0.** Folder size and entry counts are computed on demand on a
  worker, the containing filesystem's free space is shown, owner/group names are
  resolved, a file SHA-256 can be computed explicitly, and mode bits can be
  edited with an unprivileged, journaled `000`–`777` editor.
- **Search actions and saved searches.** Search results can be multi-selected,
  their paths copied, or moved to Trash after confirmation; search criteria can
  be saved and reapplied without saving the results.
- **Native archive engine.** ZIP, TAR, tar.gz and tar.zst create/extract;
  tar.bz2 and plain `.bz2` extract/browse; archive entry metadata and safe
  internal symlinks/hardlinks are preserved.
- **Trash and deletion policy.** Freedesktop home and per-mount Trash,
  restore/restore-to, permanent delete and empty-Trash commands, with recoverable
  deletion as the default.
- **Desktop integration.** Open in Terminal with an argv-safe working directory,
  custom argv actions, bookmarks, network locations/anonymous discovery,
  configurable themes including High Contrast, and window placement persistence.
- **Headless GUI library and tests.** The GUI modules are available as a
  testable library; frame painting and a recorded Wayland event path are covered
  without a display.

### Changed

- Project versioning moves to CalVer `YYYY.MM.DD`; `0.0.1` remains the historical
  PoC/import baseline and is no longer the current product version.
- The GUI library mirror is a test harness; the shipped binary remains the root
  package target.
- Documentation updated for properties, search, file operations and the release
  policy.

### Fixed

- Release RPM builds use a workspace temporary directory, so a read-only
  `/var/tmp` cannot fail packaging.
- Copy/move operations continue after an individual item fails instead of
  aborting the whole plan, while an all-failed operation still reports a terminal
  error.
- Directory-change rescans, sidebar work and search stay off the UI thread and
  remain cancellable/bounded.

### Earlier development

The `0.0.1` line covers the imported proof of concept and the implementation
work recorded in [`design/ROADMAP.md`](design/ROADMAP.md) and the session
records under [`design/development/`](design/development/). It was never a
published product release.
