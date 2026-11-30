# Independent review package (MS-301 / R12)

Status: **prepared for an external reviewer; no independent review has been
performed.** Nothing in this package is a signoff. The self-review record is
`SELF-REVIEW-2026-11-29.md`; it must not be cited as independent verification.

## Target

- Repository: Millscale (MIT first-party; one vendored MPL-2.0 decoder).
- Commit under review: fill in at handoff. The latest self-review covers the
  native X11/Wayland implementation, external DnD, text/Markdown/Mermaid/JSON
  viewers, six themes and the `millscale-archive` extraction crate; the exact
  handoff commit and artifact hashes are in `development/RELEASE-MANIFEST.md`.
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
| Wayland data device, clipboard, DnD | `crates/millscale-gui/src/wayland.rs` | clipboard verified; compositor-mediated copy DnD verified both directions incl. multi/Unicode/dirs and rejection; `development/evidence/WAYLAND-DND-2026-11-29.md` |
| Text/Markdown/Mermaid/JSON viewer | `crates/millscale-gui/src/textview.rs`, `render.rs` | bounded 512 KiB reads; 4 unit tests + GUI screenshots; `development/evidence/VIEWERS-2026-11-29.md` |
| Runtime theme mapping | `crates/millscale-gui/src/theme.rs`, `gfx.rs` | palette/key/config tests; no new I/O or unsafe |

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
6. Run the fuzz targets for a longer campaign and retain minimized seeds. A
   dedicated archive-extraction target exists and previously ran 153,351 execs /
   2,628 units with no artifacts.
7. Review the Wayland data-device code (clipboard source, DnD source/target,
   `wl_data_offer.finish`, rejected-drag lifecycle) and the new text/Mermaid/
   JSON parser paths, plus the vendored decoder modifications for WMV1.
8. Report findings with reproduction, impact, and file/line references. Do not
   edit the incident Trash directories.

## Known limitations to verify, not overlook

- WMV1: keyframes only, single-slice only, Advanced Intra Coding refused.
- WMV3/VC-1: keyframe extraction verified on public samples; no B-frame or
  interlaced profile claim.
- Wayland drag-and-drop: copy gestures are verified; move-action negotiation,
  interruption and client termination during transfer remain untested.
- Trash listing traverses mounted Trash roots by design; the test gate only
  isolates automation.
- Incident Trash recovery is maintainer-only and explicitly out of scope.
