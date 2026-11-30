# Adversarial self-review — 2026-11-29

Status: in progress. This is a **maintainer-side self-review**, not an independent
security review and not a signoff. It records findings that were reproduced from
committed code, the fixes applied, the evidence, and the areas that still need an
independent reviewer.

## Scope

File-operation engine (copy/move/rename/delete), Trash metadata and restore,
archive extraction/listing, thumbnail cache, media parsers and worker isolation,
network discovery, and the hand-written syscall / unsafe boundaries.

## Findings and remediation

### F-S1 — `.trashinfo` from a mounted volume could redirect a restore outside the mount

- **Severity:** medium (integrity of user files).
- **Confirmed:** yes, from the restore path in `ops.rs`: `start_trash_restore`
  used the recorded `Path=` verbatim. A `.trashinfo` file on a shared/mounted
  volume is writable by other users of that volume; a hostile record could point
  at `$HOME/.bashrc` or any writable path when the user restores that entry.
- **Fix:** `TrashEntry` now carries the owning mount prefix. Entries read from a
  per-mount `.Trash-$uid` / `.Trash/uid` may only restore to paths inside that
  mount; all records must be absolute, traversal-free and not point inside a
  Trash `files`/`info` directory. Home Trash remains user-owned and may restore to
  any clean absolute path.
- **Tests:** `trash_restore_metadata_is_confined_to_its_owning_mount`,
  `restore_prefix_is_derived_for_mount_trash_roots_only`.

### F-S2 — ZIP extraction trusted the declared entry size before writing

- **Severity:** medium (bounded-resource bypass / disk exhaustion).
- **Confirmed:** yes: the pre-check used the ZIP header size, then copied the
  whole entry and only checked the byte count afterwards. A malformed archive
  could stream more than the declared size before the error path ran.
- **Fix:** copy through a `take(remaining + 1)` limit derived from the per-entry
  and total budgets, and check the written count before advancing the total.
  TAR entries are likewise limited to header size + 1, and a mismatch between
  header size and actual data is rejected.
- **Tests:** existing archive safety tests plus `archive_path_sanitizer_rejects_
  escapes_and_normalizes`; size-limit construction is covered by code inspection
  because the limits are 8 GiB/64 GiB.

### F-S3 — archive path sanitizer (reviewed, no change needed)

`safe_archive_path` rejects absolute paths, parent traversal and empty results and
normalizes `.` components; ZIP additionally requires `enclosed_name`. Symlinks,
hardlinks, devices and FIFOs are skipped and counted, never reproduced.

## Areas reviewed with no new defect found

- **Cache:** shard paths are validated against symlinks, the ownership marker is
  required before recursive removal, and `clear` refuses a symlinked cache root
  (`cache.rs` tests).
- **Copy/move:** temporary + rename commit, source deletion after commit,
  cross-device failure tests, and the F-A10 metadata policy.
- **Worker isolation:** decoder panic containment, child address-space limits,
  timeouts and restart accounting are tested in `worker_isolation.rs`.
- **Network discovery:** user-initiated, bounded, cancellable, no credentials, no
  address sweeps.
- **Unsafe/syscall layer:** every wrapper is a direct ABI translation; the touched
  metadata wrappers were reviewed for NUL-termination, buffer bounds and errno
  handling. No new unsafe was added for this review except bounded reads already
  covered by tests.

## Still required for reviewer signoff

- Independent review of the unsafe/syscall layer and the Trash engine.
- A fuzz campaign over archive and ASF/MP4 parsers with retained minimized
  seeds. The committed asf/mp4/content/cache targets were run for 60 s each at
  this commit with no new artifacts (see
  `../development/evidence/VERIFICATION-2026-11-29.md`); this is a bounded
  campaign, not exhaustive proof, and archive extraction has no dedicated fuzz
  target yet.
- Adversarial tests for ZIP64 declared-size lies and TAR PAX long names in a
  dedicated corpus.
- Review of the Wayland data-device/clipboard code added in Sessions 09 (new
  attack surface; not part of the original X11 audit).
- Signoff must not cite this document as independent verification.

### F-S4 — test automation listed real per-mount Trash contents

- **Severity:** low for confidentiality, high for test hygiene and the project's
  safety rules. Confirmed during this review: a synthetic Trash UI test set
  `HOME`/`XDG_DATA_HOME` but the read-only listing also enumerates per-mount
  Trash roots from `/proc/self/mounts`, so the screenshot captured unrelated
  real items from mounted volumes.
- **Fix:** added the `MILLSCALE_TRASH_HOME_ONLY=1` isolation gate for the listing
  path (destructive Empty Trash was already home-only). Synthetic Trash tests run
  with it. The screenshot containing unrelated items was deleted before any
  commit; the replacement screenshot and JSONL evidence contain only the
  synthetic `old.txt` fixture.
- **Residual:** normal (non-test) operation still lists mounted Trash by design
  (MS-206); that is read-only and never deletes. The gate is documented as a test
  isolation mechanism, not a user-facing safety switch.

## Findings added during the expanded release qualification (2026-11-29)

### F-S5 — Wayland drop target never finished the data offer

- **Severity:** medium for interoperability, not memory safety. The target read
  the URI list but did not retain the `DragOffer`, so `wl_data_offer.finish()`
  was never sent. Real sources stayed in the dropped state and received
  `cancelled` instead of `dnd_finished`.
- **Fix:** retain the offer until the worker returns the URI list, then call
  `finish()` (commit `1acfad4`). Verified with an independent SCTK source: peer
  log now shows `Finished`.
- **Residual:** data is read before user confirmation, which is normal Wayland
  DnD; the confirmation governs filesystem writes, not the byte transfer.

### F-S6 — rejected Wayland drag left the source grab armed

- **Severity:** low (availability/usability). After a drag was rejected or
  cancelled, the app did not receive a button release, so `wayland_drag`
  remained true and the next drag silently did nothing.
- **Fix:** clear `wayland_drag` and the row-drag state on `W::DragFinished`
  (commit `0e8dd6f`), which is emitted for both `cancelled` and `dnd_finished`.
  Two consecutive rejected drags now issue two `start_drag` requests.
- **Residual:** a release over the source's own surface can loop back through
  the app's target handler; not a deletion path, but the harness needs a neutral
  non-target surface to classify pre-release cancellation cleanly.

### F-S7 — new untrusted text/Mermaid/JSON viewer paths

- **Severity:** informational/needs review. Viewer content is untrusted file
  data. Reads are bounded to 512 KiB, parsing is on the UI thread only after the
  bounded read, JSON recursion is bounded by serde_json's default depth and the
  tree projection is capped at 4,000 lines, and the Mermaid renderer is pure Rust
  with no filesystem/network access. Markdown rendering is a line-oriented
  display projection and does not execute HTML or links.
- **Verification:** `cargo test --bin millscale textview`; `cargo deny check`
  passes with the new `mermaid-text` and `serde_json` dependencies; viewer
  screenshots in `development/evidence/VIEWERS-2026-11-29.md`.
- **Residual:** no dedicated fuzz target for the Markdown/Mermaid/JSON viewer
  projections; recommended for the external reviewer.

## Updated remaining items

- The archive-extraction fuzz target now exists (`fuzz/fuzz_targets/archive.rs`)
  and completed 153,351 execs / 2,628 units with no artifacts; this is still a
  bounded campaign, not proof.
- Independent review of the unsafe/syscall layer, Trash engine, DnD lifecycle and
  viewer parsers remains external. This document is self-review only.

### F-S8 — Move DnD lets the destination request source deletion

- **Severity:** by design, but a real trust boundary. A Wayland destination that
  selects `DndAction::Move` can read the URI list without copying the files, and
  Millscale deletes the source paths after `dnd_finished`. This is standard
  drag-and-drop move semantics (the destination is trusted to complete the
  move), but a malicious or buggy destination could cause data loss.
- **Verification:** an independent SCTK peer selected Move and logged the URI
  data; the source file was then removed (`WAYLAND-DND-2026-11-29.md`).
- **Required reviewer action:** decide whether the initial release should offer
  Move only with an explicit modifier, require a destination confirmation, or
  retain standards-compliant Move trust. Document the chosen policy in
  `docs/file-operations.md`; do not silently claim source-side verification is
  a safety guarantee.

### F-S9 — DnD writes must not block the compositor thread

- **Severity:** low/medium availability. `send_request` wrote the complete URI
  list synchronously. A destination that accepted the offer but never drained
  the pipe could block the Wayland event loop and therefore the UI for an
  unbounded time.
- **Fix:** the write runs on a short-lived worker named `ms-wl-send`; `EPIPE` and
  partial writes terminate only that worker. The source data remains bounded by
  the selected-path URI string already held by the app.
- **Verified:** a target held the pipe without reading while a 20k-file source
  transfer was active; the source UI remained interactive, and killing the
  target left the source and fixture intact (`WAYLAND-DND-2026-11-29.md`).
- **Residual:** the destination-side `read_to_end` still has no timeout; a
  malicious source can keep a worker thread alive until the transfer is
  cancelled. Reviewers should consider a timeout/cancellation path.
