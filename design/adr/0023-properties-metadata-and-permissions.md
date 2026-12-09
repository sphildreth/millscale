---
id: ADR-0023
title: "Properties metadata and a safe permissions editor"
status: Accepted
record_kind: decision
scope: cross-component
components:
  - gui
  - io
  - sys
categories:
  - metadata
  - operations
  - security
summary: "Compute folder size/free space/checksums on demand and edit mode bits through the operation worker without privilege escalation"
date_recorded: "2026-12-09"
date_proposed: "2026-12-09"
date_accepted: "2026-12-09"
date_rejected: null
date_superseded: null
decision_authority: "Steven Hildreth (maintainer)"
decision_reference: "Direct maintainer instruction in the DSH session, 2026-12-09"
status_authority: "Steven Hildreth (maintainer)"
status_reference: "Direct maintainer instruction in the DSH session, 2026-12-09"
supersedes: []
superseded_by: []
amends: []
amended_by: []
refines: []
related_adrs:
  - ADR-0009
  - ADR-0017
legacy_ids: []
qualification: "Accepted 2026-12-09; implementation in progress."
---

# ADR 0023 — Properties metadata and a safe permissions editor

## 1. Context and problem statement

Properties shows a fixed mode number, raw uid/gid, "not counted automatically"
for directories and no free space. There is no way to change a mode bit or
checksum a file without leaving the file manager.

## 2. Requirements and decision drivers

- Folder size must be computed on demand, cancellable and symlink-safe; never on
  the UI thread.
- Free space must come from the containing filesystem, not a guess.
- Owner/group should be names, falling back to numeric ids.
- A checksum should be computed only on explicit request and verified against an
  independent tool in tests.
- Permission edits must be unprivileged, explicit, journaled where reversible,
  and must never manufacture privilege.

## 3. Alternatives considered

1. Compute directory size during the scan. Rejected: it turns every navigation
   into a recursive walk.
2. Shell out to `du`, `df`, `stat` or `sha256sum`. Rejected: external tools and
   shell parsing.
3. Add a filesystem/crypto framework. Rejected as disproportionate.
4. Mode editor only, no owner/group. Safer first step; owner/group remains a
   later, separately reviewed increment.

## 4. Decision

- Add a cancellable `millscale-io` walker that returns total logical size,
   directories, files, unreadable subtrees and whether the result is partial.
- Add a `statfs` wrapper in `millscale-sys` for free/total bytes; no libc.
- Resolve uid/gid from `/etc/passwd` and `/etc/group` with a bounded parser and
  numeric fallback.
- Checksum only on request, off the UI thread, with a reviewed pure-Rust
  implementation (in-tree SHA-256 or an audited `sha2` dependency, decided when
  the item is implemented).
- Permission edits change mode bits through a new operation kind. chown/chgrp
  are attempted only when the kernel permits and the user explicitly requests
  them; no setuid/setgid widening and no "open as root".

## 5. Rationale

On-demand work preserves the "no speculative scanning" rule. A syscall wrapper
keeps the no-libc boundary. A mode editor covers the common need without opening
ownership changes; ownership changes are the privilege-sensitive part and can
ship later.

## 6. Binding architectural constraints and invariants

- No recursive size walk on the UI thread; no symlink following.
- Free space is read from the containing mount; a read-only mount is reported as
  such.
- Checksums are labelled with the algorithm and bounded by the file size; a
  cancelled checksum reports cancellation, not a digest.
- Permission edits are validated (mode mask), journaled where reversible, and
  refuse to widen beyond the explicitly selected bits.
- No privileged helper, polkit prompt or credential storage.

## 7. Consequences and trade-offs

### Positive consequences

- Larger folders and free space become answerable without a terminal.
- Mode edits are auditable and undoable.

### Negative consequences and risks

- A recursive size walk on a slow mount can take long; cancellation and partial
  reporting are mandatory.
- A checksum dependency (if chosen) adds supply-chain surface and needs the
  dependency gate.
- chown/chgrp can fail for ordinary users; the dialog must explain why.

### Compatibility and product behavior

Properties remains read-only until the user edits a mode. Existing metadata
fields keep their meaning; the checksum row appears only after an explicit
request.

## 8. Security, privacy and data integrity

Mode edits are limited to the owner's authority as enforced by the kernel.
setuid/setgid are never granted by Millscale. Ownership edits are opt-in and
never silently attempted. Checksums read data only.

## 9. Performance, memory and operational implications

The walker streams directory entries and keeps one accumulator; per-depth name
tables are bounded. A checksum reads the file in bounded chunks. Free space is a
single syscall. None of this runs on the UI thread.

## 10. Implementation, migration and recovery

Implement in `millscale-io` (walker), `millscale-sys` (statfs), `ops.rs` (mode
edit), `app.rs`/`render.rs` (Properties actions). No persisted migration.
Cancellation leaves no partial output; a failed mode edit reports the item.

## 11. Verification and architectural fitness

Tests: 100k-entry size walk with cancellation and an unreadable subtree, free
space against `statfs`, owner-name fallback, checksum against `sha256sum` (test
oracle only), mode edit journal/undo, and a read-only mount. Full gate required.

## 12. Related decisions and references

- ADR-0009 — deletion/containment policy.
- ADR-0017 — operation journal.
- `docs/file-operations.md`.

## 13. Decision authority and lifecycle history

Proposed 2026-12-09 by the coding agent; accepted 2026-12-09 by direct maintainer instruction from Steven Hildreth.

## 14. As-built reconstruction and outstanding decisions

Nothing is implemented. The maintainer must accept the checksum dependency
choice and whether owner/group editing is in the first increment.

