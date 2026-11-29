# Incident 2026-11-29 — Empty Trash swept a mounted Trash root

Status: investigation complete. Remediation partially shipped (`94fa32d`), hardening
follow-up implemented this session. Recovery of lost contents is a maintainer
decision, not an automated action; see "No recovery" below.

Severity: data loss (user data destroyed outside the intended test scope).
Classification: destructive-testing-procedure defect interacting with a
missing scope safeguard in `start_empty_trash`.

## Summary

During Session 07 (2026-11-29), the Empty Trash operation shipped in
`70a4b76` (refined to commit time 09:49:09 local) iterated **every reachable
Trash root**: the home trash plus, for each local mount in `/proc/self/mounts`,
`.Trash-$uid`/`.Trash/$uid`. At 09:36:37 that morning the contents of
`/mnt/incoming/.Trash-1000/files/` were permanently deleted — 469 of 518 items —
while the operation stopped before reaching that root's `info/` pass and before
the next mounted root. The real home Trash was untouched. The commit `94fa32d`
(10:16:47) restricted Empty Trash to the home root as an emergency remediation.

## Confirmed findings (reproducible or on-disk)

Each of these was verified by read-only inspection of committed source and of the
affected storage on 2026-11-29. Nothing was modified, emptied, repaired,
reconciled, or recovered.

### F1 — The destructive code path

Confirmed from `git show 70a4b76:crates/millscale-gui/src/ops.rs` (and unchanged
through `c2da0f5`): `start_empty_trash` ran

```rust
for root in trash_roots() {
    for child in ["files", "info"] {
        for entry in read_dir(root.join(child)) {
            if cancelled { return Err("cancelled") }
            remove_path(entry.path())?;
        }
    }
}
```

`trash_roots()` at the same revision was confirmed to return the home trash plus
per-mount `.Trash-$uid` / `.Trash/$uid` candidates whose `files/` and `info/`
subdirectories both exist, skipping network filesystem types
(`cifs|smb3|smb|nfs|nfs4|fuse.sshfs|fuse.rclone`).

Properties of this path relevant to the outcome:

- One confirmation dialog covered the entire multi-root sweep.
- It deleted **every entry** under `files/` and `info/` of each root, regardless
  of whether a valid `.trashinfo` record or ownership marker existed for it.
- It processed `files/` fully before `info/`, per root, with no pairing between
  an item and its record. An interruption between the passes leaves
  exactly the on-disk signature observed (files gone, records left).
- Cancellation was only checked per entry, so a mid-loop cancellation stopped
  cleanly at the boundary where the observed damage stopped.

### F2 — Which filesystem roots the sweep could reach

Confirmed from `/proc/self/mounts` on 2026-11-29 and from existing directories:
given the running user (uid 1000), `trash_roots()` could enumerate

- the home trash `$XDG_DATA_HOME/Trash` (or `~/.local/share/Trash`),
- `/mnt/incoming/.Trash-1000` (exists, populated: 518 `.trashinfo` records),
- `/mnt/storage/.Trash-1000` (exists, empty),
- `/tmp` (tmpfs) if a fixture had created `/tmp/.Trash-1000` there,
- and every other local mount present that day; the nfs4 mounts
  (`/mnt/nas_restic_batman`, `/mnt/fileserver_eros`) were excluded by the
  network-filesystem filter.

### F3 — What happened on disk at 09:36:37

All read-only (`ls`, `stat`, `comm`, `find -newermt`):

- `/mnt/incoming/.Trash-1000/files/` directory mtime is
  `2026-11-29 09:36:37.508340717 -0600`. No entry in `files/` has an mtime after
  2026-11-29 00:00 (`find -newermt '2026-11-29 00:00'` matches nothing), so the
  directory's mtime change was caused by **removals only**, not additions.
- `files/` now contains **49** entries; `info/` contains **518** `.trashinfo`
  records. All 49 surviving files have a matching record (`comm` shows zero
  files without a record); **469 records have no corresponding file**.
- `info/` directory mtime is `2026-11-05 17:51:01` — untouched since before the
  incident window. Consequently the 09:36:37 event never removed a single
  record.
- All 49 surviving files have an mtime older than 2026-11-29 00:00, so no item
  was *added* to `files/` during the incident either: the sole change was
  deletion.
- `directorysizes` (mtime 2025-01-19) was untouched. The pre-fix sweep only
  removed children of `files/` and `info/`, never `directorysizes` — consistent
  with F1.
- For all 469 orphaned records, the recorded original
  `Path=` (percent-decoded) **does not exist on disk** (`os.path.exists`:
  0 of 469 exist). Deletion dates on those records range
  `2024-12-27T09:28:39` to `2026-10-01T16:54:15`. Therefore this was not a
  restore/move-back: the swept items are gone from the filesystem.
- The last content added to the trash was on 2026-11-05 (file and record pair
  at 17:50/17:51). Between 2026-11-05 and the incident `files/` was unchanged,
  so the immediate pre-incident population of `files/` was 518 items; **469
  items were permanently destroyed and 49 survive with their records intact**.

### F4 — The real home Trash was not the swept home root

- `~/.local/share/Trash/files` and `.../info` directory mtimes are
  `2026-11-28 18:26` — untouched on 2026-11-29. Counts: 647 files, 645 records.
- The incident root order is home → mounts. Had the sweep processed the real
  home trash, its `files/`/`info/` mtimes would be 09:36:37. They are not.
  Therefore the home root processed was a **redirected** `XDG_DATA_HOME` (the
  Session 07 manual-test isolation procedure redirected `XDG_DATA_HOME` to
  synthetic fixture directories), and the sweep then continued into the mounted
  roots.

### F5 — Root cause: test isolation was not actual isolation

The Session 07 manual check redirected `XDG_DATA_HOME` so the *home* root became
synthetic. Because `trash_roots()` reads `/proc/self/mounts` irrespective of
`XDG_DATA_HOME`, mounted Trash roots remained inside the sweep scope. An
operation asserted to be exercised "against isolated data" was therefore not
isolated for any mounted filesystem that happened to contain a Trash layout.
This is confirmed from the code (F1) and is consistent with the on-disk state
(F3, F4).

### F6 — Remediation shipped

- `94fa32d` — `start_empty_trash` now resolves **only** `trash_root()` (the
  `XDG_DATA_HOME`-derived home trash) and never calls `trash_roots()`; the
  confirmation dialog and `docs/file-operations.md` document the home-only
  scope; the SESSION-07 record was amended.
- Follow-up hardening implemented with this incident record (see
  `OPERATIONS-AUDIT-2026-11-29.md` and the commits referenced there):
  ADR-0009 §8's injected mount table and Trash-root resolver are now actually
  implemented, with regression tests proving mounted roots are never swept;
  the `uid == "0"` fallback when `/proc/self/status` is unreadable is refused
  instead of probing root's Trash; the home-only sweep refuses a
  symlinked/non-directory `files/` or `info/` child; item↔record removal is
  paired per entry.

## Assumptions and hypotheses (not independently proven)

- **A1 — Operation identity.** The 09:36:37 event was executed by a build of
  the pre-fix Millscale binary (the pre-fix code pattern in F1 is the only
  repository code path that removes `files/` entries in bulk while leaving
  `info/` records; alternative bulk deleters remove both per entry). The exact
  binary identity, invocation, and which test or UI action started it are not
  recoverable from available logs. The Session 07 record lists exactly one
  exercise of the Empty Trash action (the manual X11 event-path check "against
  isolated data"), performed in the incident window; F4 shows that run's home
  root was redirected, F3 shows mounted roots were reached — which together
  point to that run as the destructive invocation. Alternative explanations
  (a manual shell deletion producing exactly this ordering) cannot be excluded
  and are not contradicted by any evidence in this repository.
- **A2 — Interruption mechanism.** The stop between the `files/` pass and the
  `info/` pass of `/mnt/incoming/.Trash-1000` (49 of 518 surviving) was most
  likely per-entry cancellation/worker termination. Whether it was cancellation
  from the UI, process termination, or the maintainer noticing unexpected
  progress paths is unknown.
- **A3 — Loss accounting.** Pre-incident population of `files/` is inferred
  (518) from record count, record/file pairing evidence and the absence of any
  change between 2026-11-05 and 09:36:37. Some earlier records may already have
  been orphaned before 2026-11-05 if earlier tools misbehaved; the *minimum*
  confirmed destruction on 2026-11-29 is 469 items with the recorded
  originals no longer present.

## Impact

- User data: 469 trashed items belonging to `/mnt/incoming` were permanently
  destroyed (recorded originals date `2024-12-27`–`2026-10-01`; total byte
  volume unknown — the Trash spec stores no per-entry size, and
  `directorysizes` predates 2025). The 49 surviving items and all 518 records
  preserved on `/mnt/incoming/.Trash-1000` are intact and have **not** been
  reconciled, repaired or cleaned up. `~/.local/share/Trash` (647 files/645
  records) and `/mnt/storage/.Trash-1000` are intact.
- Project: a destructive testing procedure lacked genuine isolation; Empty
  Trash had no mount-scope safeguard despite MS-206's requirement that
  "malformed records, foreign entries and symlinked trash roots are reported
  and never deleted outside the owned trash directories" and ADR-0009 §8's
  injectable-mount-table testability requirement, both of which the Session 07
  engine implementation did not honour.

## No recovery performed — and none may be automated

Per the maintainer's instruction, no recovery, reconciliation, repair or
deletion was attempted against `/mnt/incoming/.Trash-1000` (or any Trash
location). Specifically this session did **not**:

- delete orphaned `.trashinfo` records,
- "repair" `directorysizes`,
- attempt undelete/carving on `/mnt/incoming`,
- modify any entry under any Trash root.

Recovery from available backups (if any exist of `/mnt/incoming` around
2026-11-29 ~09:36) is the maintainer's decision and must be a manual,
supervised process against the storage owner's own copies.

## Remediation status

| Action | Status |
|---|---|
| Restrict Empty Trash to home root, document scope (`94fa32d`) | shipped 2026-11-29 |
| Incident record preserved (this file) | shipped |
| Operations audit across all source-modifying operations (`OPERATIONS-AUDIT-2026-11-29.md`) | shipped |
| ADR-0009 §8 injectable mount table + root resolver, with regression tests proving mounted roots cannot be swept | shipped — `4feac9e` |
| Refuse uid fallback to `"0"` when `/proc/self/status` is unreadable | shipped — `4feac9e` |
| Refuse sweep when home `files/` or `info/` is a symlink or not a directory; pair item and record removal | shipped — `4feac9e` |
| Testing procedure: destructive-operation fixtures must use injected roots, never real `/proc/self/mounts` resolution | this session (rule recorded in the ops audit) |
