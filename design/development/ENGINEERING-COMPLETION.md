# Final engineering completion audit — 2026-11-29

State: **NOT YET ENGINEERING COMPLETE / NOT RELEASE-CANDIDATE QUALIFIED.**
Independent security signoff and maintainer publication authorization are also
outstanding. This audit distinguishes implemented-and-verified work from the
remaining internally actionable engineering gaps; it is not a release note.

## Repository reconciliation

Commits since the reported code freeze `8b2f5a9` and HEAD `c966b31` are
authoritative. The actual line includes `5ec3793` (test harness), `1acfad4`
(Wayland `finish`), `3896061` (activation), `4dacfa3` (DEB/distribution),
`93561a0` (viewer), `2227d95` (themes), `0e8dd6f` (drag-state fix), security
and documentation commits. `8b2f5a9` packaging evidence is stale for the current
code and has been rebuilt in this qualification round.

## Requirement status

| Area | Status | Evidence | Remaining engineering |
|---|---|---|---|
| Wayland DnD source/target, single/multi/dir/Unicode/space, filesystem, copy, source-side Move | VERIFIED under headless Sway | `evidence/WAYLAND-DND-2026-11-29.md`, screenshots/logs/inode records, move-target.log | target-side Move is deliberately not enabled (confirmation model cannot complete before source deletion; see F-S8); transfer interruption; destination client termination; neutral-surface pre-release cancellation |
| Wayland DnD rejection/repeated drag lifecycle | VERIFIED + fixed | `rejected-drag-trace.log`, `repeated-cancel-trace.log`; commit `0e8dd6f` | self-surface loop classification |
| Wayland fractional/integer scaling 100–250% | VERIFIED via `wp_viewporter`/integer scale; compositor `wp_fractional_scale_v1` unavailable in test compositor | `evidence/wayland-app.txt`, scale screenshots, `WAYLAND.md` | rerun on a compositor advertising `wp_fractional_scale_v1`; dynamic transition/leak assertions |
| Text/Markdown/Mermaid/JSON/JSONL/source viewer | PARTIAL, visually verified | `evidence/VIEWERS-2026-11-29.md` (mouse-drag line selection) | character/column selection, full CommonMark/GFM, collapsible JSON; viewer cross-scale matrix |
| Six themes + live switch/persistence | VERIFIED; WCAG-AA semantic pairs tested | `evidence/THEMES-2026-11-29.md`, `evidence/themes/` | forced-colours/desktop high-contrast integration |
| Activation/Open With/F3/Space/bookmarks/sorting/thumbnails/shortcuts/existing features | VERIFIED | acceptance matrix; prior evidence; tests | none identified |
| Performance 8k+/100k/1M, scroll, thumbnails, startup, memory, Wayland, endurance | VERIFIED | `PERF-2026-11-29.md`, final 100k 72.6 ms; final 900 s endurance p99 5.45 ms | no threshold weakened |
| Code gates | VERIFIED at current code | `scripts/check.sh`, clippy, tests, `cargo deny` | repeat after final edits |
| Fuzz regression | VERIFIED (bounded) | archive 65,746 runs in 31 s, no artifacts | extended campaign is reviewer work |
| RPM reproducible/clean-room | VERIFIED | repro main `482d6331…`; clean-room main `5285ec42…`, install/remove logs | signing/publication only |
| DEB reproducible/install/remove | VERIFIED | `a0fea293…` at the final code, install/run/remove verified | signing/repo metadata only at publication |
| GitHub release workflow/binstall/AUR/COPR | PREPARED | `.github/workflows/release.yml`, Cargo metadata, `contrib/aur`, `contrib/copr` | external accounts/authorization; ARM64 execution |
| ARM64 binary | BLOCKED external (arch) | x86_64-only inline syscalls in `millscale-sys`; cross build fails with `invalid register eax` | port syscall/asm layer or build on native aarch64/CI |
| crates.io readiness | NOT DONE (decision) | root package `publish = false`; internal crates path-only | maintainer publication boundary decision; package metadata |
| Security package | SELF-REVIEW UPDATED | `security/REVIEW-PACKAGE.md`, `SELF-REVIEW-2026-11-29.md` (F-S1…F-S9) | independent reviewer signoff (external) |
| README/docs reconciliation | DONE for current features | README, `docs/themes.md`, installation, configuration, accessibility, supported formats | final read-through after release artifacts |

## External blockers (specific, reproducible)

1. **Independent security signoff.** No external reviewer in-session. The
   self-review explicitly must not be used as signoff. Action: reviewer runs
   `scripts/check.sh`, `cargo deny check`, fuzz campaign and reviews the paths in
   `security/REVIEW-PACKAGE.md`.
2. **Publication/signing/tagging/pushing.** Explicitly unauthorized. Local
   artifacts and workflows are prepared; the maintainer must authorize and sign.
3. **ARM64 execution.** `cargo build --target aarch64-unknown-linux-gnu` fails in
   `millscale-sys` (`invalid register eax/rax/...`); the crate uses x86_64
   inline syscalls. Needs an aarch64 syscall implementation or native builder.
4. **COPR/AUR/crates.io/registry accounts.** Require maintainer credentials and
   external project creation; prepared files are `contrib/copr/README.md`,
   `contrib/aur/PKGBUILD`, and `[package.metadata.binstall]`.

## Internally actionable work still open

- Wayland target-side Move is blocked by the confirmation-before-finish ordering (F-S8); interruption/client-termination tests remain.
- Viewer character/column selection, full CommonMark/GFM, collapsible JSON.
- Forced-colours/desktop high-contrast integration.
- ARM64 syscall port (engineering, unless declared out of initial scope).
- Rebuild and record final artifacts after any further changes.
- Regenerate acceptance matrix/security package for any further commit.

Do not report **ENGINEERING COMPLETE — RELEASE CANDIDATE QUALIFIED** until these
are closed and the external signoff/authorization gates are recorded.
