# Millscale — coding-agent contract

Read README, design/PRD.md, design/SPEC.md, design/IMPLEMENTATION.md,
design/ROADMAP.md, design/PERFORMANCE.md and design/adr before editing. Historical
records under design/history are evidence only.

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
- Safety first: no destructive operations before M3 approval; no unbounded reads,
  allocations, background work or UI-thread filesystem I/O. Do not weaken checks to
  meet latency goals. Never use personal files in fault injection or publish them.
- Architect: specify interfaces, alternatives, tests and measurable acceptance criteria.
  Developer: implement approved scope and run tests. Reviewer: independently verify
  behavior, unsafe code, failures, benchmark fairness, resource limits and regressions.
- Keep each change small, runnable and independently reviewable; do not reformat or
  reorganize the entire workspace to hide a functional diff.
- Report exact commands and outputs actually observed, changed files, tests, baseline
  vs new measurements and unresolved problems. Distinguish measured and estimated,
  supported and untested, cold source cache and cold thumbnail cache. Never omit
  failed or unsupported candidates from denominators.
- MS-001 (imported baseline reproduction) is complete enough to proceed: the locked
  workspace builds, tests and launches on the reference host. Continue through M1 in
  the agreed order, one backlog item per commit with acceptance evidence. M3 write
  operations remain unapproved.
