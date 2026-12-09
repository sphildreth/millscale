# Metadata fidelity policy (F-A10)

Status: implemented and verified 2026-11-29. Engine:
`crates/millscale-io/src/fidelity.rs`; call site:
`crates/millscale-gui/src/ops.rs` (`copy_entry`, `transfer`).

A copy must reproduce the file, not only its bytes. A move across filesystems is
a copy followed by a source removal, so the same guarantees apply to it.

## Preserved

| Property | Mechanism | Notes |
|---|---|---|
| File bytes | reflink (`FICLONE`) → hole-aware `copy_file_range` → buffered 4 KiB-block copy | each tier falls through on `EOPNOTSUPP`, `EINVAL`, `ENOSYS` or `EXDEV` |
| Sparse holes | `SEEK_DATA`/`SEEK_HOLE`; the buffered fallback skips whole zero 4 KiB blocks | preallocation is skipped for sparse sources so holes are not converted to allocated extents |
| Symbolic links | recreated with `symlink`; never followed | link text, link ownership and link timestamps are copied |
| Ownership | `fchownat(..., AT_SYMLINK_NOFOLLOW)` | reproduced when the kernel permits it; a denied `chown` keeps the copier's ownership and is recorded, never fatal |
| Mode bits | `fchmodat` | applied after `chown` because `chown` clears setuid/setgid, and after children for directories so a read-only mode cannot block the copy |
| Timestamps | `utimensat(..., AT_SYMLINK_NOFOLLOW)` | atime and mtime at full `statx` nanosecond precision |
| Extended attributes | `listxattr`/`getxattr`/`setxattr` | `user.*` |
| POSIX ACLs | the same xattr interface | `system.posix_acl_access` and `system.posix_acl_default` are copied as exact attribute bytes |
| Hard links | `linkat` | two names for one inode inside one operation remain one inode; a cross-device pair that cannot share an inode falls back to an independent copy |

## Deliberately not preserved

These are policy decisions, not omissions. The report records how many
attributes were refused.

| Property | Policy | Reason |
|---|---|---|
| `security.*` xattrs (SELinux label, `security.capability`) | never copied | the label belongs to the destination path and its policy; copying file capabilities would grant privilege |
| `trusted.*` xattrs | never copied | root-only namespace with filesystem semantics |
| unknown `system.*` xattrs | never copied | not understood by the engine, so not reproduced blindly |
| setuid/setgid on regular files | stripped for unprivileged copies | never manufacture a new setuid binary while copying |
| setgid on directories | preserved | standard group-inheritance mechanism; not a privilege boundary by itself |
| birth time, ctime | not settable | kernel does not allow it |
| inode number, device, blocks | not preservable | new objects necessarily have new identity |

## Reporting

`ops::completion_text` is the user-facing completion line. It names every class
the operation could not reproduce — ownership, mode, timestamps, an
xattr-incapable destination and skipped `security.*`/`trusted.*`/unknown
`system.*` attributes — and counts preserved hardlinks, copied xattrs and
copied ACLs. A same-filesystem rename or a Trash move copies no metadata, so it
does not print a metadata section at all.

## Failure semantics

* Every entry is written to a unique temporary sibling and renamed into place.
  A failure removes the temporary; no partial file appears at the final name.
* A cross-filesystem move deletes the source only after the complete copy has
  been committed. If any step fails, the source is untouched. Tests cover a
  read-only destination on a different device and a successful cross-device
  move of content, mode and xattrs.
* Cancellation is checked between entries and inside recursive directory copies.
* A cancelled or failed directory copy removes only the engine's own temporary
  tree.

## Verification

Commands and results are recorded in
[`../development/SESSION-09.md`](../development/SESSION-09.md). The acceptance
tests are:

* `crates/millscale-io/tests/fidelity.rs` — 13 tests: user xattrs, POSIX ACL and
  default ACL round-trip, sensitive-attribute refusal, mode and nanosecond
  timestamps, setuid stripping vs privileged preservation, hard-link keys and
  `linkat`, sparse preservation (8 MiB sparse fixture stays under half its
  logical size), symlink text and times, idempotent metadata application, and
  `lstat`-not-`stat` semantics.
* `ops::tests` — end-to-end copy plan preserving xattrs, hard links, mode and
  mtime, with the aggregated report asserted; setuid stripping through a real
  plan; failed copy leaving no temporary; cross-filesystem move preserving the
  source on failure and metadata on success; completion-text tests for
  deviations, silence on rename and the clean-metadata case.
