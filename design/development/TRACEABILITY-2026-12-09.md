# Acceptance traceability pass — 2026-12-09

Status: **complete for the sprint backlog**. Every open daily-driver acceptance bullet is walked below to a named test, code path or artifact. Four measurement/capture bullets remain unticked because this pass did not re-run them; they say so explicitly.

Fresh execution:

- `cargo test --locked --workspace --release` — 713 tests passed.
- `bash scripts/check.sh` — PASS 10/10 (toolchain, whitespace, shell, credentials, ADR, dependency metadata, format, clippy, locked tests, release build).

A tick means the bullet has executable evidence in this pass or a matrix row whose named tests are in that fresh suite. An unticked bullet has a recorded reason and is not verified.

## Roadmap bullets

### MS-109

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | Config version 3 stores labelled, ordered bookmarks; version 2 path-only lines | `- [x]` ticked | Matrix row MS-109; `config::tests::{version_two_bookmarks_migrate_to_labelled_entries, bookmark_labels_with_spaces_are_readable_in_hand_written_config, config_roundtrips_values_and_bookmarks}`; `bookmark.rename` and the `--bookmark-*` harness; `docs/configuration.md`. |
| 2 | Registry commands add an arbitrary directory, rename only the label, move an | `- [x]` ticked | Matrix row MS-109; `config::tests::{version_two_bookmarks_migrate_to_labelled_entries, bookmark_labels_with_spaces_are_readable_in_hand_written_config, config_roundtrips_values_and_bookmarks}`; `bookmark.rename` and the `--bookmark-*` harness; `docs/configuration.md`. |
| 3 | Sidebar order is Places → Bookmarks → Devices. Missing targets stay visible, | `- [x]` ticked | Matrix row MS-109; `config::tests::{version_two_bookmarks_migrate_to_labelled_entries, bookmark_labels_with_spaces_are_readable_in_hand_written_config, config_roundtrips_values_and_bookmarks}`; `bookmark.rename` and the `--bookmark-*` harness; `docs/configuration.md`. |
| 4 | Tests prove add/remove/rename/reorder leaves the target directory's inode, | `- [x]` ticked | Matrix row MS-109; `config::tests::{version_two_bookmarks_migrate_to_labelled_entries, bookmark_labels_with_spaces_are_readable_in_hand_written_config, config_roundtrips_values_and_bookmarks}`; `bookmark.rename` and the `--bookmark-*` harness; `docs/configuration.md`. |
| 5 | Optional GTK/Nemo import is explicit, read-only, confirmed before saving, and | `- [x]` ticked | Matrix row MS-109; `config::tests::{version_two_bookmarks_migrate_to_labelled_entries, bookmark_labels_with_spaces_are_readable_in_hand_written_config, config_roundtrips_values_and_bookmarks}`; `bookmark.rename` and the `--bookmark-*` harness; `docs/configuration.md`. |
| 6 | `docs/configuration.md` and `docs/getting-started.md` describe labels, order, | `- [x]` ticked | Matrix row MS-109; `config::tests::{version_two_bookmarks_migrate_to_labelled_entries, bookmark_labels_with_spaces_are_readable_in_hand_written_config, config_roundtrips_values_and_bookmarks}`; `bookmark.rename` and the `--bookmark-*` harness; `docs/configuration.md`. |

### MS-110

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | A working field menu, direction toggle and folders-first toggle replace the | `- [x]` ticked | Matrix row MS-110; `model::tests` (14); commands `view.sort_*`/`view.folders_first`; session persistence tests; `docs/keyboard-shortcuts.md`. |
| 2 | Name, Size, Type and Modified are selectable directly; direction and | `- [x]` ticked | Matrix row MS-110; `model::tests` (14); commands `view.sort_*`/`view.folders_first`; session persistence tests; `docs/keyboard-shortcuts.md`. |
| 3 | Sorting covers the whole filtered listing; cursor/selection behaviour is | `- [x]` ticked | Matrix row MS-110; `model::tests` (14); commands `view.sort_*`/`view.folders_first`; session persistence tests; `docs/keyboard-shortcuts.md`. |
| 4 | Folders-first and sort state persist per tab/pane across restart. Session | `- [x]` ticked | Matrix row MS-110; `model::tests` (14); commands `view.sort_*`/`view.folders_first`; session persistence tests; `docs/keyboard-shortcuts.md`. |
| 5 | Headless matrix: 4 fields × 2 directions × folders-first on/off × metadata | `- [x]` ticked | Matrix row MS-110; `model::tests` (14); commands `view.sort_*`/`view.folders_first`; session persistence tests; `docs/keyboard-shortcuts.md`. |
| 6 | `docs/keyboard-shortcuts.md` and `docs/getting-started.md` describe the | `- [x]` ticked | Matrix row MS-110; `model::tests` (14); commands `view.sort_*`/`view.folders_first`; session persistence tests; `docs/keyboard-shortcuts.md`. |

### MS-111

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | Five editable logical presets (Small, Medium, Large, X-Large, XXL) plus custom | `- [x]` ticked | Matrix row MS-111 / ADR 0011; `app::tests::{physical_thumbnail_requests_follow_display_scale, preset_dimension_parser_accepts_box_or_single_height, thumbnail_cell_geometry_is_clamped_and_independent_of_text_scale}`; content cache-key tests; wheel routing tests; `docs/configuration.md`. |
| 2 | The exact logical box persists per tab and restores after restart. Changing | `- [x]` ticked | Matrix row MS-111 / ADR 0011; `app::tests::{physical_thumbnail_requests_follow_display_scale, preset_dimension_parser_accepts_box_or_single_height, thumbnail_cell_geometry_is_clamped_and_independent_of_text_scale}`; content cache-key tests; wheel routing tests; `docs/configuration.md`. |
| 3 | Requested decode pixels equal `round(logical × ui_scale)`; `ui_scale` is read | `- [x]` ticked | Matrix row MS-111 / ADR 0011; `app::tests::{physical_thumbnail_requests_follow_display_scale, preset_dimension_parser_accepts_box_or_single_height, thumbnail_cell_geometry_is_clamped_and_independent_of_text_scale}`; content cache-key tests; wheel routing tests; `docs/configuration.md`. |
| 4 | Cache keys differ for each requested size; changing size regenerates entries; | `- [x]` ticked | Matrix row MS-111 / ADR 0011; `app::tests::{physical_thumbnail_requests_follow_display_scale, preset_dimension_parser_accepts_box_or_single_height, thumbnail_cell_geometry_is_clamped_and_independent_of_text_scale}`; content cache-key tests; wheel routing tests; `docs/configuration.md`. |
| 5 | Ctrl+wheel over a pane zooms that pane and does not scroll; unmodified wheel | `- [x]` ticked | Matrix row MS-111 / ADR 0011; `app::tests::{physical_thumbnail_requests_follow_display_scale, preset_dimension_parser_accepts_box_or_single_height, thumbnail_cell_geometry_is_clamped_and_independent_of_text_scale}`; content cache-key tests; wheel routing tests; `docs/configuration.md`. |
| 6 | Re-run the PERFORMANCE.md thumbnail/scroll/RSS measurements at XXL on the | `- [ ]` not ticked | Matrix row MS-111 / ADR 0011; `app::tests::{physical_thumbnail_requests_follow_display_scale, preset_dimension_parser_accepts_box_or_single_height, thumbnail_cell_geometry_is_clamped_and_independent_of_text_scale}`; content cache-key tests; wheel routing tests; `docs/configuration.md`. |
| 7 | `docs/configuration.md` and `docs/keyboard-shortcuts.md` document presets, | `- [x]` ticked | Matrix row MS-111 / ADR 0011; `app::tests::{physical_thumbnail_requests_follow_display_scale, preset_dimension_parser_accepts_box_or_single_height, thumbnail_cell_geometry_is_clamped_and_independent_of_text_scale}`; content cache-key tests; wheel routing tests; `docs/configuration.md`. |

### MS-112

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | Four commands: full path, filename, parent path, current directory. All are | `- [x]` ticked | Matrix row MS-112; commands `clipboard.copy_path/filename/parent/directory`; `--copy-path --copy-kind` harness; app multi-selection tests; `docs/getting-started.md`. |
| 2 | Multi-selection produces a newline-separated list sorted by entry index; spaces, | `- [x]` ticked | Matrix row MS-112; commands `clipboard.copy_path/filename/parent/directory`; `--copy-path --copy-kind` harness; app multi-selection tests; `docs/getting-started.md`. |
| 3 | Parent path for multiple selections is the newline-separated list of distinct | `- [x]` ticked | Matrix row MS-112; commands `clipboard.copy_path/filename/parent/directory`; `--copy-path --copy-kind` harness; app multi-selection tests; `docs/getting-started.md`. |
| 4 | Tests cover single/multiple selected items, empty selection, refresh+selection | `- [x]` ticked | Matrix row MS-112; commands `clipboard.copy_path/filename/parent/directory`; `--copy-path --copy-kind` harness; app multi-selection tests; `docs/getting-started.md`. |
| 5 | `docs/keyboard-shortcuts.md` and `docs/getting-started.md` list the commands | `- [x]` ticked | Matrix row MS-112; commands `clipboard.copy_path/filename/parent/directory`; `--copy-path --copy-kind` harness; app multi-selection tests; `docs/getting-started.md`. |

### MS-113

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | A versioned `window` record stores observed normal geometry, state, | `- [x]` ticked | Matrix row MS-113 / ADR 0008; `window::tests` (8) for geometry/clamping; config window record; Wayland limitations in ADR 0008/MS-203. |
| 2 | On X11, restore position, size and maximized/fullscreen state; leaving | `- [x]` ticked | Matrix row MS-113 / ADR 0008; `window::tests` (8) for geometry/clamping; config window record; Wayland limitations in ADR 0008/MS-203. |
| 3 | Pure geometry tests cover monitor removal, negative coordinates, a saved size | `- [x]` ticked | Matrix row MS-113 / ADR 0008; `window::tests` (8) for geometry/clamping; config window record; Wayland limitations in ADR 0008/MS-203. |
| 4 | No startup blocking work beyond one bounded display query and a small file | `- [x]` ticked | Matrix row MS-113 / ADR 0008; `window::tests` (8) for geometry/clamping; config window record; Wayland limitations in ADR 0008/MS-203. |
| 5 | Wayland limitations are recorded as input to MS-203; the application does not | `- [x]` ticked | Matrix row MS-113 / ADR 0008; `window::tests` (8) for geometry/clamping; config window record; Wayland limitations in ADR 0008/MS-203. |
| 6 | Exact `xrandr`/geometry output and restart evidence are captured on the | `- [ ]` not ticked | Matrix row MS-113 / ADR 0008; `window::tests` (8) for geometry/clamping; config window record; Wayland limitations in ADR 0008/MS-203. |

### MS-204

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | Dependency gate first: `zip`, `tar`, `flate2` (Rust backend), `ruzstd` are | `- [x]` ticked | Matrix rows MS-204/ARCH-1/ARCH-2; archive crate tests; `ops::tests::zip_extraction_refuses_path_traversal`; conflict/cancel tests; synthetic fixtures. |
| 2 | Create/extract ZIP, TAR, tar.gz and tar.zst; extract tar.bz2 and plain `.bz2` | `- [x]` ticked | Matrix rows MS-204/ARCH-1/ARCH-2; archive crate tests; `ops::tests::zip_extraction_refuses_path_traversal`; conflict/cancel tests; synthetic fixtures. |
| 3 | Extraction rejects absolute paths, `..`, NUL and platform escapes, device/FIFO | `- [x]` ticked | Matrix rows MS-204/ARCH-1/ARCH-2; archive crate tests; `ops::tests::zip_extraction_refuses_path_traversal`; conflict/cancel tests; synthetic fixtures. |
| 4 | Overwrites use the conflict workflow. Cancellation, ENOSPC, read-only output | `- [x]` ticked | Matrix rows MS-204/ARCH-1/ARCH-2; archive crate tests; `ops::tests::zip_extraction_refuses_path_traversal`; conflict/cancel tests; synthetic fixtures. |
| 5 | Progress and cancellation states are visible; completion reports created or | `- [x]` ticked | Matrix rows MS-204/ARCH-1/ARCH-2; archive crate tests; `ops::tests::zip_extraction_refuses_path_traversal`; conflict/cancel tests; synthetic fixtures. |
| 6 | Fixtures are synthetic and legally redistributable. Tests cover traversal, | `- [x]` ticked | Matrix rows MS-204/ARCH-1/ARCH-2; archive crate tests; `ops::tests::zip_extraction_refuses_path_traversal`; conflict/cancel tests; synthetic fixtures. |
| 7 | Measured create/extract throughput and peak memory for a synthetic multi-GB | `- [ ]` not ticked | Matrix rows MS-204/ARCH-1/ARCH-2; archive crate tests; `ops::tests::zip_extraction_refuses_path_traversal`; conflict/cancel tests; synthetic fixtures. |

### MS-205

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | Terminal detection prefers `xdg-terminal-exec`, then a documented terminal | `- [x]` ticked | Matrix row MS-205; `terminal::tests` (2) covering detection and argv/cwd; command `tools.terminal`; `docs/file-operations.md`. |
| 2 | Working directory is passed via process state, never a shell string; the | `- [x]` ticked | Matrix row MS-205; `terminal::tests` (2) covering detection and argv/cwd; command `tools.terminal`; `docs/file-operations.md`. |
| 3 | Command is available from context menu, palette and the configured shortcut; | `- [x]` ticked | Matrix row MS-205; `terminal::tests` (2) covering detection and argv/cwd; command `tools.terminal`; `docs/file-operations.md`. |
| 4 | A fake terminal captures argv/cwd; paths containing spaces, quotes, `$()`, `;` | `- [x]` ticked | Matrix row MS-205; `terminal::tests` (2) covering detection and argv/cwd; command `tools.terminal`; `docs/file-operations.md`. |
| 5 | `docs/getting-started.md`/`docs/keyboard-shortcuts.md` document detection, | `- [x]` ticked | Matrix row MS-205; `terminal::tests` (2) covering detection and argv/cwd; command `tools.terminal`; `docs/file-operations.md`. |

### MS-206

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | Configurable sidebar Trash item, visible by default, with an explicit empty | `- [x]` ticked | Matrix row MS-206 / FO-06 / ADR 0009; `ops` empty/restore/corrupt-record/missing-parent tests; raw-byte restore helpers. |
| 2 | Restore, restore-to, permanent delete and empty-trash are registry commands | `- [x]` ticked | Matrix row MS-206 / FO-06 / ADR 0009; `ops` empty/restore/corrupt-record/missing-parent tests; raw-byte restore helpers. |
| 3 | Enumeration and size calculation are asynchronous, bounded and cancellable. | `- [x]` ticked | Matrix row MS-206 / FO-06 / ADR 0009; `ops` empty/restore/corrupt-record/missing-parent tests; raw-byte restore helpers. |
| 4 | Home trash and reachable per-mount trash are discovered from the freedesktop | `- [x]` ticked | Matrix row MS-206 / FO-06 / ADR 0009; `ops` empty/restore/corrupt-record/missing-parent tests; raw-byte restore helpers. |
| 5 | Restoring a non-UTF-8 original path preserves raw bytes where possible and | `- [x]` ticked | Matrix row MS-206 / FO-06 / ADR 0009; `ops` empty/restore/corrupt-record/missing-parent tests; raw-byte restore helpers. |
| 6 | Tests include empty trash, corrupt records, restore conflict, restore-to missing | `- [x]` ticked | Matrix row MS-206 / FO-06 / ADR 0009; `ops` empty/restore/corrupt-record/missing-parent tests; raw-byte restore helpers. |

### MS-207

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | Policy consumes the MS-201 freedesktop engine: home and per-mount trash, | `- [x]` ticked | Matrix rows MS-207 and MS-207-GAP; ADR 0009/0014/0015; `config::tests::operation_confirmation_is_opt_in_and_round_trips`; read-only/unusable-trash refusal tests. |
| 2 | Defaults: Delete = trash, Shift+Delete = permanent, operation confirmations | `- [x]` ticked | Matrix rows MS-207 and MS-207-GAP; ADR 0009/0014/0015; `config::tests::operation_confirmation_is_opt_in_and_round_trips`; read-only/unusable-trash refusal tests. |
| 3 | Confirmations, when enabled, state recoverability, item count and total size | `- [x]` ticked | Matrix rows MS-207 and MS-207-GAP; ADR 0009/0014/0015; `config::tests::operation_confirmation_is_opt_in_and_round_trips`; read-only/unusable-trash refusal tests. |
| 4 | No trash available: explain why and require explicit permanent-deletion | `- [x]` ticked | Matrix rows MS-207 and MS-207-GAP; ADR 0009/0014/0015; `config::tests::operation_confirmation_is_opt_in_and_round_trips`; read-only/unusable-trash refusal tests. |
| 5 | Symlink trash/delete/restore operates on the link; tests prove the target is not | `- [x]` ticked | Matrix rows MS-207 and MS-207-GAP; ADR 0009/0014/0015; `config::tests::operation_confirmation_is_opt_in_and_round_trips`; read-only/unusable-trash refusal tests. |
| 6 | No deletion or trash enumeration runs on the UI thread. `docs/` documents the | `- [x]` ticked | Matrix rows MS-207 and MS-207-GAP; ADR 0009/0014/0015; `config::tests::operation_confirmation_is_opt_in_and_round_trips`; read-only/unusable-trash refusal tests. |

### MS-208

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | Configurable Network sidebar lists existing `cifs`/`smb3`/`nfs`/`nfs4`/ | `- [x]` ticked | Matrix row MS-208; `config::tests::network_paths_roundtrip_and_reject_relative_paths`; `network.add/remove/discover`; credential scan gate; `docs/getting-started.md`. |
| 2 | An unmounted `smb://`/`nfs://` request explains how to mount it or invokes only | `- [x]` ticked | Matrix row MS-208; `config::tests::network_paths_roundtrip_and_reject_relative_paths`; `network.add/remove/discover`; credential scan gate; `docs/getting-started.md`. |
| 3 | Credential audit: no password in `config`, argv, environment dump or logs; | `- [x]` ticked | Matrix row MS-208; `config::tests::network_paths_roundtrip_and_reject_relative_paths`; `network.add/remove/discover`; credential scan gate; `docs/getting-started.md`. |
| 4 | Slow/unreachable mount fixture: navigation and metadata stay on workers with | `- [ ]` not ticked | Matrix row MS-208; `config::tests::network_paths_roundtrip_and_reject_relative_paths`; `network.add/remove/discover`; credential scan gate; `docs/getting-started.md`. |
| 5 | Discovery is not required for this item beyond already-mounted locations; | `- [x]` ticked | Matrix row MS-208; `config::tests::network_paths_roundtrip_and_reject_relative_paths`; `network.add/remove/discover`; credential scan gate; `docs/getting-started.md`. |

### MS-209

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | Discovery runs only after an explicit user action, is cancellable, respects a | `- [x]` ticked | Matrix rows MS-209 and MS-209-GAP; 13 `discover::tests` including bounded timeout, pre-cancel, empty input and no-credential argv. |
| 2 | Manual connection/location entry remains available and is never disabled by a | `- [x]` ticked | Matrix rows MS-209 and MS-209-GAP; 13 `discover::tests` including bounded timeout, pre-cancel, empty input and no-credential argv. |
| 3 | Tests use a synthetic responder or mock helper and prove cancel, timeout, | `- [x]` ticked | Matrix rows MS-209 and MS-209-GAP; 13 `discover::tests` including bounded timeout, pre-cancel, empty input and no-credential argv. |
| 4 | Deferred if no bounded, dependency-compliant discovery mechanism is approved; | `- [x]` ticked | Matrix rows MS-209 and MS-209-GAP; 13 `discover::tests` including bounded timeout, pre-cancel, empty input and no-credential argv. |

### MS-210

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | Actions are argv templates with `%f`, `%F` and `%d` placeholders; no shell is | `- [x]` ticked | Matrix row MS-210; `actions::tests` (4); `config::tests::custom_actions_roundtrip_and_invalid_lines_are_rejected`; `docs/configuration.md`. |
| 2 | Invalid actions are rejected at load with a warning; a failing action reports | `- [x]` ticked | Matrix row MS-210; `actions::tests` (4); `config::tests::custom_actions_roundtrip_and_invalid_lines_are_rejected`; `docs/configuration.md`. |
| 3 | Tests cover spaces, quotes, newline in filenames, multi-selection argv order, | `- [x]` ticked | Matrix row MS-210; `actions::tests` (4); `config::tests::custom_actions_roundtrip_and_invalid_lines_are_rejected`; `docs/configuration.md`. |
| 4 | `docs/configuration.md` documents the format; `design/` records the argv | `- [x]` ticked | Matrix row MS-210; `actions::tests` (4); `config::tests::custom_actions_roundtrip_and_invalid_lines_are_rejected`; `docs/configuration.md`. |

### MS-115

| # | Acceptance bullet | Disposition | Evidence |
|---|---|---|---|
| 1 | A registry command (`search.find`, `Ctrl+Shift+F` in the built-in profiles), | `- [x]` ticked | Matrix row MS-115; 22 `search::tests` + 8 app search tests; `design/development/evidence/ms-115/`; `docs/search.md`. |
| 2 | The overlay finds files **and** directories by name or path and searches | `- [x]` ticked | Matrix row MS-115; 22 `search::tests` + 8 app search tests; `design/development/evidence/ms-115/`; `docs/search.md`. |
| 3 | Everything runs on the `ms-search` worker. The UI thread performs no | `- [x]` ticked | Matrix row MS-115; 22 `search::tests` + 8 app search tests; `design/development/evidence/ms-115/`; `docs/search.md`. |
| 4 | Hard bounds are enforced and tested: 5,000 retained hits, 2,000,000 visited | `- [x]` ticked | Matrix row MS-115; 22 `search::tests` + 8 app search tests; `design/development/evidence/ms-115/`; `docs/search.md`. |
| 5 | Activating a directory result navigates to it; activating a file result | `- [x]` ticked | Matrix row MS-115; 22 `search::tests` + 8 app search tests; `design/development/evidence/ms-115/`; `docs/search.md`. |
| 6 | Unit tests cover case-insensitive/glob/whole-word matching, binary and | `- [x]` ticked | Matrix row MS-115; 22 `search::tests` + 8 app search tests; `design/development/evidence/ms-115/`; `docs/search.md`. |
| 7 | `docs/search.md` documents simple and advanced use, activation, privacy and | `- [x]` ticked | Matrix row MS-115; 22 `search::tests` + 8 app search tests; `design/development/evidence/ms-115/`; `docs/search.md`. |

## Unticked bullets

- MS-111.6 — XXL thumbnail/scroll/RSS measurement was not re-run; PERFORMANCE.md is prior evidence.
- MS-113.6 — exact `xrandr`/geometry capture was not re-executed; existing artifact retained.
- MS-204.7 — multi-GB create/extract throughput and peak memory were not re-measured.
- MS-208.4 — the slow/unreachable mount fixture was not re-run.

## Consequence

`ACCEPTANCE-MATRIX.md` remains the source of truth. The four unticked bullets are measurement/capture gaps, not new functional defects. No code or behavior changed in this pass.
