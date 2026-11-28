# Session 01 — Adaptive Commander product foundation

Status: in progress. This document is the honest working record for this session.
Update it as items complete; never mark an item passed without a command or artifact.

## Host and baseline

| Item | Value |
|---|---|
| Host | Fedora 45, kernel `7.3.4-300.fc45.x86_64`, X11 session (`:0`) |
| CPU / RAM | AMD Ryzen 9 3900X (12C/24T), 62 GiB |
| Storage | NVMe, `/home` 1.9 T, 581 G free at session start |
| Toolchain | `rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0`, edition 2024, resolver 3 |
| Baseline commit | `48759f6` (imported tree, docs/design restructure already applied) |
| Session start commit | `5c34263` (docs/design split + single MIT license) |

Baseline gates at `48759f6` (reproduced this session):

```
cargo fmt --all -- --check            -> pass
cargo test --locked --workspace --release -> pass (11 media correctness tests + workspace targets)
cargo build --locked --workspace --release --bins -> pass
```

Baseline GUI: launched the 0.0.1 PoC with synthetic fixtures
(`/tmp/ms-fixtures`, generated locally, never committed) at 1600×1000 in dual
thumbnail mode. Screenshot retained outside the repository. Observed: functional
two-pane virtualised grid, telemetry strip, blue selection, no chrome, no tabs,
fixed two panes, WMV1 shown as `UNAVAILABLE`, `--no-cache` required by the import
notes.

Historical PoC numbers remain claims until re-measured; do not conflate them with
this session's results.

## Session checklist

| ID | Item | Status | Evidence |
|---|---|---|---|
| A | docs/design split, edition 2024, single MIT license | done | commit `5c34263`; fmt/tests/build above |
| MS-010 | Cache trust boundary | pending | |
| MS-011 | Unsafe/ABI/parser audit | pending | |
| MS-012 | Global budgets / containment | pending | |
| MS-013 | Fuzz parser/decoder paths | pending | |
| MS-020 | ASF indexed + bounded unindexed seek | pending | |
| MS-021 | MP4 regression protection | pending | |
| MS-022 | Aggregate corpus inventory | not started (no authorized corpus this session) | |
| MS-030 | Pane identity and target model | pending | |
| MS-031 | Navigation and sorting correctness | pending | |
| MS-032 | Event/worker audit | pending | |
| MS-103 | Adaptive Commander shell and settings | pending | |
| MS-104 | Native previews / metadata | pending | |
| MS-040 | Integrated reliability + performance | pending | |

## Fixtures

`/tmp/ms-fixtures` (gitignored/temporary, not evidence of user data):

* `pictures/`: 24 synthetic gradient JPEGs 1600–4800 px wide, 6 synthetic PNGs,
  one 12 MP JPEG.
* `videos/`: synthetic H.264 MP4 (4 s and 30 s), WMV2 (4 s), WMV1 (4 s), and a
  synthetic 2-minute WMV2 clip for the ASF seek work (FFmpeg is a development
  fixture generator only).
* `media/`: text file, symlink, unknown binary, and a non-UTF-8 filename.
* `empty/`, `unreadable/` (mode 000) for state tests.

Reproduce images with ImageMagick and clips with FFmpeg; none of the commands or
files belong in the runtime path or the repository.

## Notes and deviations

* The imported raster design references live in `assets/branding/` rather than
  `design/ui/mockups/`. They were inspected there and deliberately not moved or
  rewritten. `design/ui/DESIGN-SYSTEM.md` and `UX-SPEC.md` cite them.
* The import already contained the `docs/` → `design/` restructure; session work
  only finished the link/notice/license cleanup. `docs/` now holds user docs.
* `cargo test --locked --workspace --release` includes the 11 media correctness
  tests; the shorter output tail in some logs only shows the doc-test summary.
