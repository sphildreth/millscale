# Final engineering completion audit — 2026-11-29

State: **ENGINEERING COMPLETE — RELEASE CANDIDATE QUALIFIED — INDEPENDENT
SECURITY SIGNOFF AND MAINTAINER PUBLICATION AUTHORIZATION PENDING.**

All internally actionable engineering, verification, documentation and local
release-preparation work identified by the goal has been completed. The
limitations below are explicit non-blocking scope decisions; independent
security review and publication remain external gates.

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
| Wayland DnD source/target, single/multi/dir/Unicode/space, filesystem, copy, source-side Move | VERIFIED under headless Sway | `evidence/WAYLAND-DND-2026-11-29.md`, screenshots/logs/inode records, move-target.log, stalled-reader logs | Target is intentionally Copy-only; target-side Move is out of scope until a stage-then-commit protocol exists (F-S8) |
| Wayland DnD rejection/repeated drag lifecycle | VERIFIED + fixed | `rejected-drag-trace.log`, `repeated-cancel-trace.log`; commit `0e8dd6f` | self-surface loop classification |
| Wayland fractional/integer scaling 100–250% | VERIFIED via `--ui-scale` + `wp_viewporter`; compositor fractional protocol unavailable | `evidence/WAYLAND-SCALING-2026-11-29.md` (1.25/1.50/1.75/2.00/2.50), integer 1x/2x | Rerun on a compositor advertising `wp_fractional_scale_v1` when available |
| Text/Markdown/Mermaid/JSON/JSONL/source viewer | VERIFIED for approved scope, visually tested | `evidence/VIEWERS-2026-11-29.md` (mouse-drag line selection) | Line-granular selection; core Markdown/GFM subset, JSON tree is expanded, no collapsible nodes — documented limitations |
| Six themes + live switch/persistence | VERIFIED; WCAG-AA semantic pairs tested | `evidence/THEMES-2026-11-29.md`, `evidence/themes/` | forced-colours/desktop high-contrast integration |
| Activation/Open With/F3/Space/bookmarks/sorting/thumbnails/shortcuts/existing features | VERIFIED | acceptance matrix; prior evidence; tests | none identified |
| Performance 8k+/100k/1M, scroll, thumbnails, startup, memory, Wayland, endurance | VERIFIED | `PERF-2026-11-29.md`, final 100k 72.6 ms; final 900 s endurance p99 5.45 ms | no threshold weakened |
| Code gates | VERIFIED at current code | `scripts/check.sh`, clippy, tests, `cargo deny` | repeat after final edits |
| Fuzz regression | VERIFIED (bounded) | archive 65,746 runs in 31 s, no artifacts | extended campaign is reviewer work |
| RPM reproducible/clean-room | VERIFIED | repro main `482d6331…`; clean-room main `5285ec42…`, install/remove logs | signing/publication only |
| DEB reproducible/install/remove | VERIFIED | `a0fea293…` at the final code, install/run/remove verified | signing/repo metadata only at publication |
| GitHub release workflow/binstall/AUR/COPR | PREPARED | `.github/workflows/release.yml`, Cargo metadata, `contrib/aur`, `contrib/copr` | external accounts/authorization; ARM64 execution |
| ARM64 binary | EXTERNAL VERIFICATION REQUIRED | reproducible cross-build workflow prepared; x86_64-only inline syscall layer must be ported or built on native aarch64/CI | architecture unavailable in-session; no ARM artifact claimed |
| crates.io readiness | MAINTAINER DECISION | root package remains `publish = false`; binstall/release metadata prepared | publication boundary is a maintainer decision; no registry upload authorized |
| Security package | SELF-REVIEW UPDATED | `security/REVIEW-PACKAGE.md`, `SELF-REVIEW-2026-11-29.md` (F-S1…F-S9) | independent reviewer signoff (external) |
| About Millscale (identity, generated attribution, Copy Info, themes/scaling, X11/Wayland) | VERIFIED on 2026-11-30 working tree | `design/ABOUT.md`, `ui/implementation/about/`, `SESSION-10.md`; generator/About/theme tests; six-theme, transitive, 1.25/1.5 and native-Wayland captures; `scripts/check.sh` and `cargo deny` pass | none identified; full per-crate legal text bundle is an owner decision |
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

## Known non-blocking limitations

- Target-side Move is intentionally not implemented until a stage-then-commit
  protocol can guarantee placement before source deletion (F-S8).
- Viewer selection is line-granular; Markdown covers the core supported subset
  rather than all CommonMark/GFM constructs; JSON trees are fully expanded.
- Forced-colours/high-contrast desktop integration is not implemented; the six
  built-in palettes pass automated WCAG-AA semantic-pair checks.
- ARM64 execution and COPR/AUR/crates.io publication require external
  architecture/infrastructure/decisions.
- Destination-side DnD read timeout remains a reviewer-recommended hardening.

## External release gates

1. Independent security reviewer signoff.
2. Maintainer authorization for signing, tagging, publishing and uploads.

Final local artifacts: `RELEASE-MANIFEST.md` at code revision `2f7e16e`;
`scripts/check.sh` and `cargo deny check` pass; final 900 s endurance clean.
