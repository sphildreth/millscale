# Session 14 — operation journal, batch rename and archive browsing

Date: 2026-12-06. Base commit: `6975f4d` (batch rename was committed during this
session on top of `5bacdd3`). Reference host: Fedora 45, kernel 7.3.6-300,
rustc 1.100.1, release profile. Maintainer instruction: fix the undo defect,
then implement the three approved improvements.

## 1. Operation-scoped undo and redo (ADR 0017)

Root cause: `App::undo_stack` was a flat `Vec<ops::Undo>`. Every operation
appended to it, and `undo_last` drained the whole vector into one worker. The
documented "undo the most recent eligible operation" behavior was therefore
false: one `Ctrl+Z` reversed everything since launch. `Cmd::Redo` was registered
and advertised with `Ctrl+Shift+Z`, but the dispatcher ignored it.

Change:

- `ops::Journal` groups one operation's label, forward-order undo actions and
  safe redo actions. `Msg::Done/Failed/Refused/Cancelled` carry a journal.
- `App::undo_stack`/`redo_stack` are bounded stacks of groups (32 groups,
  8192 actions). `Ctrl+Z` pops one group; `Ctrl+Shift+Z` redoes one group. A new
  filesystem-changing operation clears the redo branch.
- `ops::start_journal` executes undo in reverse and redo in forward order,
  reports completed actions on failure and retries only a zero-action failure.
- Redo is exact for rename, move, Trash and new folder. Trash redo creates a
  fresh `.trashinfo` record and replaces the group's undo action. Copy, archive
  create and archive extract remain undo-only; the status says so.
- Batch rename is represented as one staged group, so swaps survive undo/redo.

Tests: `ops::tests::journal_undo_and_redo_round_trip_a_rename_group`,
`copy_journal_is_undoable_but_deliberately_not_redoable`,
`journal_undo_stops_and_reports_the_action_that_changed`;
`app::tests::undo_history_is_operation_scoped_and_bounded`,
`redo_reports_when_there_is_nothing_to_redo`.

## 2. Batch rename (R13, matrix BR-1)

- `Kind::BatchRename` and `Plan::batch_rename` accept same-parent source/name
  pairs. The worker preflights duplicate targets and unrelated existing targets,
  stages every source through a unique temporary name, installs final names and
  rolls back on failure. Swaps (`a→b`, `b→a`) are supported.
- UI `Overlay::BatchRename` has pattern tokens `{name}`, `{ext}`, `{n}`, literal
  `{{`/`}}`, a start number and preserve-extension toggle. The preview is
  recomputed from the tab's loaded names; validation covers empty/invalid names,
  duplicates and existing targets.
- The form is inline-edited with `EditTarget::BatchPattern/BatchStart`; Tab
  commits and moves focus. UTF-8 names only, reported rather than lossy.
- The operation is one journal group.

Tests: `ops::tests::batch_rename_swaps_names_through_staging_and_journals_both_directions`,
`batch_rename_refuses_duplicate_and_existing_targets_without_changing_anything`,
`batch_rename_skips_noops_and_rejects_mixed_parents`,
`batch_rename_name_validation_rejects_traversal_and_separators`;
`app::tests::batch_pattern_tokens_expand_and_unknown_tokens_are_rejected`,
`batch_preview_reports_duplicates_and_existing_targets`,
`batch_rename_command_needs_two_selected_items`,
`batch_rename_opens_with_a_live_preview_and_escape_closes`.

## 3. Read-only archive browsing (R18, matrix ARCH-1)

- `millscale-archive` gains `read_entry` (one bounded entry, truncation flag) and
  `extract_selected` (index allowlist, traversal/link/size limits, returns the
  created paths).
- `ops` carries an archive identity (size, mtime seconds/nanoseconds). The
  listing worker takes it before and after parsing; preview and selective
  extraction refuse a mismatch. Stale listing/preview tokens are ignored.
- Text preview is capped at 512 KiB / 4,000 lines; images at 8 MiB compressed,
  8,000,000 pixels and a 64 MiB decoder allocation cap. Binary entries are
  labelled, not rendered.
- App state synthesises implicit TAR directories, sorts folders first, navigates
  with Enter/Backspace/Left, previews the selected file and prompts for a
  destination folder for `E` extraction. A directory selection expands to its
  descendants.
- Selective extraction uses a temporary tree and the standard conflict prompt;
  undo removes only the recorded created paths, deepest first, and leaves
  user-added files in place (a non-empty directory is reported).

Tests: `millscale-archive` `read_entry_is_bounded_and_reports_truncation`,
`extract_selected_writes_only_the_requested_entries`,
`extract_selected_refuses_an_empty_selection`;
`ops::tests::archive_preview_classifies_text_binary_and_images`,
`archive_change_refuses_preview_and_selective_extraction`,
`extract_entries_writes_only_the_selection_and_is_undoable`;
`app::tests::archive_children_are_synthesised_and_navigate`,
`archive_listing_and_preview_ignore_stale_tokens`,
`archive_extract_selected_expands_a_directory_and_prompts`.

## Verification observed

```console
$ cargo check --locked --workspace --all-targets --release
    Finished `release` profile [optimized] target(s)
$ cargo test --locked --workspace --release
    ... all workspace test binaries passed
$ cargo clippy --locked --workspace --all-targets --release -- -D warnings
    Finished `release` profile [optimized] target(s)
$ bash scripts/check.sh
    == format ==
    == clippy (warnings denied) ==
    == locked tests ==
    == locked release build ==
    check.sh: all gates passed
```

The final gate ran 257 `millscale-gui` tests (plus 25 content, 2 scheduler,
11 worker isolation, 7 About dependency, 5 archive, 13 I/O fidelity, 2 media
inventory, 24 media correctness and 1 sys test) with 0 failures; formatting,
clippy `-D warnings` and the release build all passed.

## Limits and outstanding verification

- No pixel-level screenshot or live-compositor click capture was made for the
  new batch-rename or archive-browser overlays; the state, key and worker paths
  are covered by unit tests.
- No performance benchmark was run. Archive browsing adds one bounded worker
  read per selected entry and no UI-thread archive I/O; no throughput claim is
  made.
- The archive fuzz target now calls `read_entry` and `extract_selected`, but the
  fuzz campaign was not run in this session (nightly/libFuzzer is outside the
  default gate).
- Encrypted ZIPs, non-UTF-8 archive entry extraction and archive editing remain
  out of scope.
