# ADR 0009 — Trash per freedesktop.org, deletion policy separate from the engine

- Status: accepted for core implementation (Session 07); restore-to and delete-key configuration remain. §8's injectable mount table was not implemented by the initial engine; it was implemented on 2026-11-29 as remediation for the mounted-Trash sweep incident recorded under [design/security](../security/INCIDENT-2026-11-29-mounted-trash-empty.md) (commit follows this ADR in history) — shipped as `4feac9e`.
- Date: 2026-11-28
- Related: ADR 0004 (safety), MS-201, MS-206, MS-207, R22, R23
- Supersedes: none

## Context

Millscale has no deletion implementation. The registry already reserves `Trash`
and `PermanentDelete`, but both report "File operations are disabled until the M3
safety milestone". The requirement is not just "delete": it asks for recoverable
deletion by default, an explicit permanent action, confirmations that distinguish
the two, safe behaviour when a filesystem has no usable trash, and a browsable
Trash that interoperates with other Linux file managers.

A private trash format would strand users' files and break interoperability. A
single monolithic "delete" command would make the Delete key policy leak into the
filesystem engine and make Shift+Delete impossible to keep permanently bound.

## Decision

1. **Follow the freedesktop.org Trash specification.** Home trash is
   `$XDG_DATA_HOME/Trash` (default `~/.local/share/Trash`) with `files/` and
   `info/`. Other filesystems use the spec's `.Trash/$uid` or `.Trash-$uid` on the
   mount's top directory, only when it is a valid, same-filesystem trash root.
   Entries are moved by rename, never copy-and-delete. `.trashinfo` records use
   percent-encoded original paths and the specified deletion timestamp.
2. **Engine and policy are separate.** MS-201 owns trash primitives, restore,
   path validation, conflict handling and the deletion journal. MS-207 owns the
   user policy: default Delete behaviour, confirmations, the unsupported-trash
   explanation and the explicit approval for permanent deletion. MS-206 owns only
   the Trash listing and actions UI.
3. **Delete-key configuration changes the default map, not the command.** With
   `delete_key = trash` (default), `Delete` resolves to `Trash`. With
   `delete_key = permanent`, the effective default binding for `Delete` moves to
   `PermanentDelete`. `Shift+Delete` always resolves to `PermanentDelete`
   regardless of the setting. The resulting map is validated by the existing
   keymap conflict checker; user overrides remain authoritative and are never
   silently rewritten.
4. **No silent permanent fallback.** If no compliant trash exists (unsupported
   filesystem, read-only mount, permission denied, unavailable network share),
   Millscale explains the limitation and requires explicit approval before any
   permanent deletion. It does not offer "delete anyway" as an unlabelled default.
5. **Confirmations are information-complete.** The dialog states recoverable vs
   irreversible, the number of selected items and their total size when known.
   Cancel performs no filesystem change. Emptying Trash is confirmed separately.
6. **Symlinks are links.** Trash, restore, permanent delete and size calculation
   use `lstat` semantics. Moving or deleting a symlink acts on the link itself;
   no target is followed, and Trash cleanup never recursively follows links.
7. **Same-filesystem invariant.** A trash operation either uses a trash directory
   on the source filesystem or refuses. Cross-device copy-then-delete is not a
   trash operation and must not be introduced as a convenience fallback.
8. **Testability.** The engine takes an injected mount table and trash-root
   resolver so tests can use disposable directories without root, real mounts or
   personal files. Production resolves mounts from `/proc/self/mounts` and uses
   the spec's ownership/permission checks.

## Consequences

- Trashed files are visible to Nemo, Dolphin, Thunar and other compliant managers,
  and Millscale can restore their entries.
- Non-UTF-8 original paths are the hard interoperability edge: `.trashinfo` is a
  text format. Millscale percent-encodes raw bytes and labels entries whose
  original path other managers may not decode. It does not silently transliterate
  the path used for restore.
- Network shares usually have no usable trash. The explicit approval path is a
  normal scenario, tested as such, not an exception.
- Empty Trash and restore are asynchronous and cancellable; a hung mount must not
  block the UI thread.
- Undo is not implied. If the MS-201 journal cannot safely reverse a trash move,
  the command must say so rather than offer a fake undo.

## Alternatives rejected

- **Private trash directory in the cache:** disposable cache semantics would make
  user data loss look like cache eviction; also breaks interoperability.
- **Always permanent-delete on unsupported filesystems:** violates the
  recoverability default and the explicit-approval rule.
- **Follow symlinks to "really" delete the target:** destroys data outside the
  selection and contradicts file-manager expectations.
- **Use `gio trash` or another external helper:** adds a runtime dependency and
  behaviour that cannot be verified in-process; the spec is implementable with the
  existing syscall layer.
- **Bind Delete to a single command whose behaviour is configured internally:**
  hides permanent deletion behind the trash command and defeats the
  "Shift+Delete always permanent" contract.

## Verification

- Engine tests: home and per-mount layout, `.trashinfo` encode/decode (including
  non-UTF-8 bytes), same-filesystem rename, restore to original, restore conflict,
  missing parent, permission denied, read-only mount, no-trash mount, ENOSPC.
- Symlink tests: link to a file, link to a directory, dangling link; assert target
  bytes/inodes are unchanged after trash/delete/restore.
- UI tests: confirmation text/count/size, cancel no-op, empty-trash confirmation.
- Keymap tests: both delete-key settings produce a conflict-free map; Shift+Delete
  resolves to permanent in both; overrides are preserved.
- Real-desktop interoperability check against at least one other compliant file
  manager, reported as manual evidence.
