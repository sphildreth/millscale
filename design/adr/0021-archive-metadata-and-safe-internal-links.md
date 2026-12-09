---
id: ADR-0021
title: "Archive extraction metadata and safe internal link restoration"
status: Proposed
record_kind: decision
scope: cross-component
components:
  - archive
  - gui
categories:
  - archive
  - safety
  - data-integrity
summary: "Restore ordinary archive mode/mtime and recreate only link targets that stay inside the extraction root"
date_recorded: "2026-12-09"
date_proposed: "2026-12-09"
date_accepted: null
date_rejected: null
date_superseded: null
decision_authority: null
decision_reference: null
status_authority: null
status_reference: null
supersedes: []
superseded_by: []
amends:
  - ADR-0010
amended_by: []
refines: []
related_adrs:
  - ADR-0010
  - ADR-0020
legacy_ids: []
qualification: "Implemented and tested in the 2026-12-09 change; maintainer acceptance of this record and its link policy is still required before release."
---

# ADR 0021 — Archive extraction metadata and safe internal link restoration

## 1. Context and problem statement

ADR 0010 allowed extraction to preserve ordinary permissions and mtime "only
where safe and configured", and required link entries to be refused until an
explicit tested policy allowed internal links. The shipped extractor enforced
the conservative link default but never restored ordinary modes or mtimes, and
the user documentation did not disclose that loss. Extracting a source tarball
therefore lost executable bits and timestamps even when every link was skipped.

## 2. Requirements and decision drivers

- Preserve the archive's ordinary file semantics without creating a privilege
  boundary: no setuid/setgid, devices, FIFOs or sockets.
- Keep the extraction root a containment boundary: no absolute or escaping
  symbolic-link target, no hardlink to a path outside the destination.
- Preserve the "no partial trust" rule: stage into a temporary tree and apply
  directory metadata last.
- Report what was skipped; a successful extraction that skipped entries is not
  silently complete.
- Keep the change inside `millscale-archive` plus the existing operation
  pipeline; no new dependency, worker or configuration surface.

## 3. Alternatives considered

1. **Keep skipping every link and only restore mode/mtime.** Safest, but a tar
   of a source tree still extracts without its intra-tree links; the acceptance
   item explicitly asks for safe links.
2. **Create links with no validation.** Rejected: a classic archive escape.
3. **Resolve links against the process working directory or a realpath of the
   destination.** Rejected: lexical containment is deterministic and does not
   depend on whether a path currently exists.
4. **Add a user setting to opt into links.** Reasonable, but the tested lexical
   policy is conservative enough that a default-on policy is justified for
   intra-archive links; a setting can be added later if experience shows a need.

## 4. Decision

- Apply `mode & 0o777` and the archive mtime to regular files and directories.
  Directory metadata is applied after all children, deepest first.
- Strip setuid/setgid in every case. Never create device nodes, FIFOs or
  sockets.
- Recreate a symbolic link only when its target is relative and its lexical
  resolution against the entry's parent stays inside the destination. The
  original link text is written, not the resolved path.
- Recreate a hardlink only when its archive target normalises inside the
  destination and is an already-extracted regular file.
- Absolute or escaping links, missing hardlink targets and non-file entries
  are skipped and counted; the completion report includes the skipped count.

## 5. Rationale

Lexical containment is sufficient for the attack this policy prevents: a link
target that climbs out of the extraction root. It refuses absolute targets even
when they point inside, because the archive cannot know the extraction root.
Writing the original relative link text keeps intra-tree links portable.
Applying directory metadata last avoids a read-only directory blocking its own
children. The policy needs no new dependency and reuses the existing staging,
limits and operation reporting.

## 6. Binding architectural constraints and invariants

- Extraction remains a single plan/validate/execute/report path.
- No entry may create a path, link or hardlink outside `dest`.
- setuid/setgid are never restored; devices/FIFOs/sockets are never created.
- Directory metadata is applied after children; temporary trees are removed on
  failure or cancellation.
- Skipped entries are counted and reported, never silently treated as success.
- The archive crate does not gain a dependency or a second write path.

## 7. Consequences and trade-offs

### Positive consequences

- Source tarballs and ordinary ZIP trees extract with their executable bits,
  timestamps and internal links intact.
- The escape policy is explicit, tested and independent of the host filesystem.

### Negative consequences and risks

- A legitimate archive using absolute symlink targets is no longer extractable
  with links; those entries are skipped and reported.
- ZIP mtime is derived from the DOS timestamp's two-second resolution.
- A future "restore links" setting would need to preserve this policy as the
  safe default.

### Compatibility and product behavior

Behavior changes from "all links skipped" to "internal links restored,
escaping links skipped". The completion summary and user docs state the new
behavior. Archives that were previously extracted without links now produce
links; the archive itself is never modified.

## 8. Security, privacy and data integrity

The policy prevents symlink and hardlink escapes from the extraction root.
Absolute targets are refused. No privileged operation is performed. Mode bits
are masked to `0o777`; setuid/setgid are stripped so extraction cannot create a
privileged binary. Data integrity is improved because ordinary mode and mtime
survive, and the no-partial-trust staging rule is unchanged.

## 9. Performance, memory and operational implications

The change adds one metadata syscall pair per extracted entry and one link
syscall per link; it does not change the byte limits, entry limits, cancellation
model or memory profile. ZIP symlink targets are read with the same
per-entry bound as file content. Directory metadata is collected in memory as
one tuple per directory, bounded by the existing entry count.

## 10. Implementation, migration and recovery

Implemented in `millscale-archive` (`apply_metadata`, `safe_symlink_target`,
`days_from_civil`, `zip_mtime`) and reached through the existing operation
pipeline. No migration is needed: archives are inputs, not stored state.
Cancellation or failure still removes the temporary tree, so a partial link
tree is never published.

## 11. Verification and architectural fitness

Tests: `ops::tests::tar_extraction_preserves_mode_mtime_and_internal_links`,
`tar_extraction_refuses_an_escaping_symlink` and
`zip_extraction_creates_internal_symlinks`. The tests assert mode, mtime,
symlink text, hardlink inode identity and an escaped link that is skipped with
no output. `scripts/check.sh` is the structural gate; the archive fuzz target
remains the hostile-input check.

## 12. Related decisions and references

- ADR 0010 — native archive engine and the original conservative link default.
- ADR 0020 — bzip2 extraction through the same TAR path.
- `docs/archives.md`, `docs/file-operations.md`, `design/SPEC.md`.

## 13. Decision authority and lifecycle history

Proposed 2026-12-09 by the coding agent as part of the post-alpha review work.
No maintainer acceptance has been recorded. Under the ADR policy this record is
not authorization on its own; it amends ADR 0010 only once the maintainer
accepts it.

## 14. As-built reconstruction and outstanding decisions

The implementation and tests exist in the 2026-12-09 change. The outstanding
decision is whether the maintainer accepts default-on restoration of internal
links (the conservative alternative is a setting that defaults to refusing
links). Independent security review of the link path remains part of the
release sign-off.
