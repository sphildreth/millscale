# Independent review package (MS-301 / R12)

Status: **prepared for an external reviewer; no independent review has been
performed.** Nothing in this package is a signoff. The self-review record is
`SELF-REVIEW-2026-11-29.md`; it must not be cited as independent verification.

## Target

- Repository: Millscale (MIT first-party; one vendored MPL-2.0 decoder).
- Commit under review: fill in at handoff (currently `3e3fe9a`; packaging and
  verification commits after it are listed in `development/SESSION-09.md`).
- Build: `bash scripts/check.sh` (locked, fmt, clippy `-D warnings`, release
  tests, release bins). Dependency audit: `cargo deny check`.
- Runtime policy: no root, no network credential storage, no periodic discovery,
  bounded worker resource limits.

## Scope and where to look

| Area | Primary code | Existing tests/evidence |
|---|---|---|
| File operations, metadata, hardlinks, sparse, cross-device | `crates/millscale-gui/src/ops.rs` | unit/integration tests in same file; `design/security/OPERATIONS-AUDIT-2026-11-29.md`, F-A10 notes |
| Trash engine and metadata | `ops.rs` (trash/restore/empty), `design/security/INCIDENT-2026-11-29-mounted-trash-empty.md` | mount-confined restore tests; `MILLSCALE_TRASH_HOME_ONLY` test gate (F-S4) |
| Archive extraction/listing | `ops.rs` (`extract_zip`, `extract_tar`, `safe_archive_path`) | traversal/symlink/limit tests; F-S2 byte-bound fix |
| Cache ownership and removal | `crates/millscale-content/src/cache.rs` | symlinked root/shard, marker, clear-scope tests |
| Media parsing and worker isolation | `crates/millscale-media`, `crates/millscale-content/src/worker*`, `vendor/wmv-decoder` | correctness suite, panic containment, fuzz campaign (`development/evidence/VERIFICATION-2026-11-29.md`), WMV evidence |
| Network discovery | `crates/millscale-gui/src/discover.rs` | parser/runner/UI fixture tests; no live scan in tests |
| Syscall/unsafe boundary | `crates/millscale-sys` | per-wrapper tests; target list below |
| Wayland data device, clipboard, DnD | `crates/millscale-gui/src/wayland.rs` | clipboard verified; DnD implemented but gesture-unverified |

## Reviewer checklist

1. Reproduce the build and test suite; record OS, rustc, and any skipped test.
2. Review every `unsafe` block and syscall wrapper for bounds, NUL termination,
   errno handling, and integer overflow. Grep: `grep -rn "unsafe" crates`.
3. Threat-model archive extraction and Trash metadata as untrusted input; try to
   escape the destination or redirect a restore; verify the fixes and look for
   bypasses (symlink races, hardlinks, PAX long names, ZIP64 lies).
4. Confirm no source deletion before a committed copy/rename; exercise
   cross-device failure and cancellation.
5. Inspect worker limits: address space, timeouts, restart accounting, and
   malformed-input panic containment.
6. Run the fuzz targets for a longer campaign and retain minimized seeds;
   archive extraction does not yet have a dedicated fuzz target.
7. Review Wayland data-device code added after the X11 audit (clipboard source,
   DnD source/target) and the vendored decoder modifications for WMV1.
8. Report findings with reproduction, impact, and file/line references. Do not
   edit the incident Trash directories.

## Known limitations to verify, not overlook

- WMV1: keyframes only, single-slice only, Advanced Intra Coding refused.
- WMV3/VC-1: keyframe extraction verified on public samples; no B-frame or
  interlaced profile claim.
- Wayland drag-and-drop: no end-to-end gesture evidence yet.
- Trash listing traverses mounted Trash roots by design; the test gate only
  isolates automation.
- Incident Trash recovery is maintainer-only and explicitly out of scope.
