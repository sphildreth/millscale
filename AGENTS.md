# Millscale — coding-agent contract

Read README, docs/PRD.md, docs/SPEC.md, docs/IMPLEMENTATION.md, docs/ROADMAP.md,
docs/PERFORMANCE.md and ADRs before editing. Historical docs are evidence only.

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
- Initial task: MS-001 only. Reproduce the imported build and run on the target host;
  fix import blockers, capture evidence, and stop for baseline review. Then proceed
  through M1 in the agreed order. No new feature in the import commit.
