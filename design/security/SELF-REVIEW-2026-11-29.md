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
