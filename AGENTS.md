# Millscale — coding-agent contract

Read README, design/PRD.md, design/SPEC.md, design/IMPLEMENTATION.md,
design/PERFORMANCE.md, design/development/ACCEPTANCE-MATRIX.md and design/adr before
editing. Historical records under design/history are evidence only.

`design/development/ACCEPTANCE-MATRIX.md` is the single source of truth for what is
verified today. `design/ROADMAP.md` defines scope and sequencing; its per-session
status tables are dated records, not current state. If this file, the README and the
acceptance matrix disagree, the acceptance matrix wins and the disagreement is a
defect to fix in the same change, not to work around.

Repository convention: `docs/` is exclusively user-facing documentation (installation,
getting started, usage, configuration, shortcuts, supported formats, troubleshooting,
FAQ). `design/` is exclusively engineering and project material (requirements,
specification, implementation, roadmap, ADRs, research, performance contracts,
benchmark evidence, development records, UI/UX design). `assets/branding/` holds the
approved logos and design references; `assets/icons/` holds icon assets. Never
duplicate authoritative files across the two trees.

- Work against one approved backlog item with explicit acceptance criteria. Do not
  silently change ordering, defer mandated work, expand scope or claim completion
  when acceptance evidence is missing. Report blockers with reproduction and impact.
- Preserve the baseline and Cargo.lock; minimal dependencies. No native C/C++ codec
  libraries, FFI codec wrappers, external thumbnailers or FFmpeg runtime. Use pure
  Rust, with FFmpeg/ffprobe only for development fixtures/oracles. Document provenance;
  do not translate licensed source without respecting its license.
- Safety first: destructive operations must follow the approved deletion policy —
  recoverable by default (freedesktop Trash), permanent only by explicit user
  action or an explicit opt-in setting (ADR 0009, ADR 0014, ADR 0015). No
  unbounded reads, allocations, background work or UI-thread filesystem I/O; a
  filesystem change belongs on the operation worker, never inline in an event
  handler. Do not weaken checks to meet latency goals. Never use personal files in
  fault injection or publish them, and never point a test at the operator's real
  Trash, cache or home directory — pass an explicit temporary root.
- Architect: specify interfaces, alternatives, tests and measurable acceptance criteria.
  Developer: implement approved scope and run tests. Reviewer: independently verify
  behavior, unsafe code, failures, benchmark fairness, resource limits and regressions.
- Keep each change small, runnable and independently reviewable; do not reformat or
  reorganize the entire workspace to hide a functional diff.
- Report exact commands and outputs actually observed, changed files, tests, baseline
  vs new measurements and unresolved problems. Distinguish measured and estimated,
  supported and untested, cold source cache and cold thumbnail cache. Never omit
  failed or unsupported candidates from denominators.
- Project state, as of the last recorded review: MS-001 through the M2 daily-driver
  items and the M3 write/desktop/Wayland items are implemented, with per-requirement
  status and remaining gaps in `design/development/ACCEPTANCE-MATRIX.md`. The
  workspace builds, tests and launches on the reference host
  (`bash scripts/check.sh`).
- Milestone approval trail. M3 write operations were approved by the maintainer for
  the work recorded in `design/development/SESSION-07.md`; that session is the
  authority, and ADR 0009/0010/0014/0015 are the accepted policy around it. Still
  **not** approved and still requiring explicit maintainer action: publishing or
  tagging releases, signing, pushing to external channels (COPR/AUR/crates.io), and
  any change to the deletion or containment policy itself.
- Do not infer approval from the existence of code. If a task needs authority that is
  not recorded in a session document or an accepted ADR, stop and report the missing
  approval rather than proceeding or pretending the work is done.
- One backlog item per commit, with acceptance evidence recorded in the same change.
  Evidence must distinguish measured from estimated, and supported from untested.
