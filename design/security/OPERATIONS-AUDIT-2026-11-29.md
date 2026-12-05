# Operations audit — all source-modifying operations (2026-11-29)

Scope: every engine path in `crates/millscale-gui/src/ops.rs` that can create,
modify, move or destroy filesystem contents, plus the UI decision points that
authorise them (`crates/millscale-gui/src/app.rs`) and Trash/archive workers.
Triggered by the incident in
[INCIDENT-2026-11-29-mounted-trash-empty.md](INCIDENT-2026-11-29-mounted-trash-empty.md)
with an explicit requirement to audit more than the reported operation.

Method: full read of `ops.rs` (planner, workers, primitives, undo) and of the
confirmation flows in `app.rs`, cross-checked against ADR-0009 and MS-201/204/206/207
acceptance bullets. Findings marked **fixed** were remediated in the same session
with regression tests; findings marked **accepted** are documented residual risk;
**open** items remain backlog work.

## Findings

### F-A1 — HIGH — Empty Trash swept all reachable mounted roots — CLOSED
Covered by the incident record. `94fa32d` restricted the sweep to the home root;
hardening and regression tests shipped this session (F-A2..F-A5).

### F-A2 — MEDIUM — uid fallback to `"0"` in root discovery — FIXED
`trash_roots()` and `trash_root_for()` fell back to `uid = "0"` when
`/proc/self/status` was unreadable. For a non-root process this would enumerate
and (pre-fix Empty Trash) sweep `.Trash-0`/`.Trash/0`, and `trash_root_for`
could create `.Trash-0` on a mount and move items into it. Now implemented:
mount-root discovery and the mounted branch of `trash_root_for` refuse to run
without a real uid (Empty Trash was already home-only and never needed uid).
Tests cover candidate discovery, network-fs exclusion and dedupe of the pure
discovery function.

### F-A3 — MEDIUM — sweep read the home `files/`/`info/` children without ownership guard — FIXED
`start_empty_trash` iterated `root/files` and `root/info` with `fs::read_dir`,
which follows symlinks: a misconfigured or malicious symlink
(`~/.local/share/Trash/files → /anything`) would cause a recursive delete of an
arbitrary tree, and a file instead of a directory is silently skipped. Both
children are now validated with `symlink_metadata` (lstat semantics) and the
sweep refuses a symlink or non-directory child with an explanatory error.

### F-A4 — MEDIUM — item/record removal was unpaired — FIXED
The sweep removed every `files/` entry, then every `info/` entry. Any
interruption left `.trashinfo` records whose items were gone (the incident's
on-disk signature) — metadata loss direction is acceptable, but it made damage
assessment ambiguous. Removal is now paired per item: the record is removed
immediately after (and only after) the item move to deletion succeeds; a second
pass removes remaining orphan records per entry with cancellation checks.

### F-A5 — MEDIUM — ADR-0009 §8 (injected mount table) not implemented — FIXED
ADR-0009 requires "the engine takes an injected mount table and trash-root
resolver so tests can use disposable directories without root, real mounts or
personal files". The shipped engine resolved `/proc/self/mounts` directly,
which made the destructive test untestable and enabled the incident. A pure
`mount_trash_roots(mounts, uid)` function is now the sole mount-scanning logic
for the read-only Trash listing. The destructive Trash move resolves only the
source's own mount from an injected `/proc/self/mounts` snapshot (`TrashEnv`)
and never enumerates or sweeps another root; `trash_in` preflights that snapshot
for read-only and unusable roots before the first rename (2026-12-04). Both
paths are unit tested with synthetic mount tables.

### F-A6 — MEDIUM — tar/zip extraction silently skipped non-regular entries — FIXED
TAR extraction skipped symlink/hardlink/device/FIFO entries without reporting
them; zip symlink-mode entries were extracted as plain files
(safe — no link is created — but unreported). MS-204 requires completion to
report skipped/failed entries "never only successes". Both extractors now count
skipped entries and surface them via `Summary.skipped`, which the completion
dialog displays.

### F-A7 — LOW — unbounded `.trashinfo` reads — FIXED
`read_trash_original` and the listing's date extraction read the whole file.
A pathologically large record in a reachable mounted root is attacker-controlled
input on the listing path. Reads are now capped (first 4 KiB) and a record
missing its `Path=` within that bound is skipped.

### F-A8 — LOW — path-based TOCTOU between plan build and execution — ACCEPTED
Plans name paths; the engine revalidates (`revalidate_source`,
`symlink_metadata` before every primitive) but cannot pin inode identity for
cross-device copies (no kernel-open file handle is threaded through). A path
swapped between selection and execution is acted on by name. Standard file
manager exposure (Nemo/Dolphin accept the same), documented here as residual
risk. Mitigations already present: source deleted only after destination
commit; rename/move revalidate immediately before the atomic step.

### F-A9 — LOW — Replace deletes the existing target before the new one lands — ACCEPTED
`rename`, `new_folder` and `commit_temp` remove the confirmed-conflict target,
then rename the staged item in. A crash in the window loses the old target.
The staged item always exists at that point, so the failure mode is bounded to
the previous content of the confirmed target. Documented; no transactional
journal exists (MS-201's journaling was scoped to undo, which is implemented
for rename/move/trash/new-folder/copy).

### F-A10 — OPEN — copy preserves permissions and mtime only — BACKLOG
Ownership, ACLs, xattrs and hardlink identity are not preserved; known
limitation recorded in Session 07 and docs.

### F-A11 — INFO — verified safe properties (no change required)

- Permanent delete and Trash operate with `symlink_metadata` (lstat) semantics;
  links are deleted, never followed (`delete_symlink_does_not_touch_target`).
- Copy/move stage into unique temp siblings (`.{name}.millscale-{pid}-{n}.tmp`)
  and commit by atomic rename; `create_new` prevents clobbering other writers.
- Cross-filesystem move never copy-deletes before commit; failed copies leave
  the source intact (`failed_copy_does_not_remove_the_move_source`).
- Archive extraction refuses absolute paths, `..`, NUL/escaping components
  (`safe_archive_path`, `enclosed_name`), creates everything under a staged
  temp directory that is removed on any error, enforces entry/size/total
  budgets, and never creates symlinks from archive metadata.
- Conflict policies (Replace/Skip/KeepBoth/Cancel) are answered through the UI
  via `Msg::NeedPolicy`; Cancel makes no further filesystem changes.
- Undo never removes a non-empty directory (`Undo::Remove { is_dir: true }` →
  `fs::remove_dir` only).
- Foreign `text/uri-list` paste flows through the copy confirmation; no shell or
  command execution is involved in any file operation.
- The Trash listing is fully async and bounded (10 000 entries) and never
  probes network-type mounts.

## Destructive-testing rule (effective 2026-11-29)

Any test or manual procedure that exercises a destructive operation must use
injected/disposable roots (pure functions or synthetic mount tables), never
`/proc/self/mounts` resolution against the live host, and never the maintainer's
own Trash. Redirecting `XDG_DATA_HOME` alone is NOT sufficient isolation, as the
2026-11-29 incident proved (mounted roots remain reachable). M3 write procedures
are additionally bound by the no-personal-files fault-injection rule in
AGENTS.md.

## Verification of the fixes in this audit

```text
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --release -- -D warnings
cargo test --locked --workspace --release
```

with tests added for: mount-table discovery (network exclusion, uid candidates,
dedupe), empty-sweep refusal on symlinked/non-directory children, per-item
record pairing, orphan-record pass, tar/zip skipped-entry reporting and the
capped info-record reader. Exact command output is in the session record.
