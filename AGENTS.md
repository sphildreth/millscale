# Millscale — coding-agent contract

Read README, CHANGELOG.md, design/PRD.md, design/SPEC.md, design/IMPLEMENTATION.md,
design/PERFORMANCE.md, design/development/ACCEPTANCE-MATRIX.md and
design/adr/README.md before editing. Read design/adr/0000-template.md before
authoring a record. Historical records under design/history are evidence only.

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

## Architecture decision records (mandatory)

ADRs are mandatory engineering records, not optional documentation. The
authoritative policy is [design/adr/README.md](design/adr/README.md); the
mandatory format is [design/adr/0000-template.md](design/adr/0000-template.md).
Read the policy, the complete index and every applicable record before starting
work.

- **Impact assessment before implementation.** Record affected crates and
  boundaries, applicable ADR IDs and requirements reviewed, whether the decision
  is `none`, `new`, `superseding` or `uncertain`, whether a new ADR is required
  and why, conflicts and approval status, and planned verification. The
  pull-request template carries the same fields.
- **Create an ADR when** work establishes, changes or supersedes a consequential
  decision: crate or worker architecture, lasting product behavior, data or
  storage, deletion/safety/containment, performance or reliability contracts,
  interfaces, security or privacy, significant dependencies, UI architecture,
  governance, or decision history. An ADR is normally not required for a routine
  bug fix that restores approved behavior, implementation of an Accepted ADR, a
  localized refactor, ordinary test additions, documentation corrections, minor
  presentation changes or routine dependency updates that introduce no
  consequential decision. The list is a guide: if a future agent would need the
  rationale to avoid reversing the decision, record it.
- **Workflow.** If a new ADR is required, copy the template, allocate the next
  global four-digit ID, update the single index in the same change, and present
  the decision and alternatives before implementing the changed architecture.
  Use one flat `design/adr/` directory; no per-crate directories or separate
  numbering.
- **Authority.** Only the maintainer or an expressly delegated authority may
  accept, reject or authorize supersession. An agent may author a `Proposed`
  record but MUST NOT accept its own proposal. A direct maintainer instruction
  selecting the direction is approval for that precise decision; record its
  provenance. A general instruction to implement, fix everything or work
  unattended does not delegate architectural authority.
- **Do not rewrite Accepted decisions.** Amend or supersede them with a new ADR
  and update reciprocal links and the index. Never fabricate approval dates,
  authority or evidence. If code and an ADR disagree, fix the code or record a
  new authorized decision; do not change the ADR to match the code.
- **Legacy records.** ADRs 0001–0017 predate the policy and keep their original
  wording and status lines. Do not bulk-rewrite them; new records (0018+) must
  use the template.
- **Pre-commit gate.** Run `python3 scripts/do-precheck.py` before committing.
  It runs the ADR check, dependency metadata, version consistency, format, clippy, locked tests,
  release build, shell syntax, credential scan and pending-diff whitespace
  checks. `scripts/check.sh` delegates to the same runner in plain CI mode, so
  the local and CI gate lists cannot drift. `rich` is optional; install
  `requirements-dev.txt` for interactive progress. A failure blocks completion;
  do not bypass or weaken a gate.
- **ADR enforcement.** `python3 scripts/adr-check.py` is part of the pre-commit
  gate and checks the canonical ADR repository. A validator failure blocks
  completion. Do not bypass or weaken it.
- **Report.** State ADRs reviewed, created, amended or superseded, approval
  provenance, verification run and unresolved deviations in the completion
  report.

## Changelog and calendar versioning (mandatory)

The product changelog is [`CHANGELOG.md`](CHANGELOG.md). It is product-facing,
not a duplicate of the ADRs or session records.

- **Every user-visible, packaging, security or behavior change updates
  `CHANGELOG.md` in the same commit.** Add a concise bullet under
  `## [Unreleased]`, in `Added`, `Changed`, `Fixed`, `Removed` or `Security`.
  Internal-only refactors and test additions may omit it; if a user or packager
  would notice the change, it belongs there.
- **Do not leave a completed change only in a session record or ADR.** If the
  behavior ships, the changelog names it.
- **Version format is CalVer `YYYY.M.D`**, using the release date in
  `America/Chicago`. A second release on the same day appends `.1`, `.2`, … .
  Cargo versions and git tags use the same digits; tags are `vYYYY.M.D[.N]`.
- **The root `Cargo.toml` version is the product version.** Workspace crates use
  `version.workspace = true`; do not give a crate its own divergent version.
  `contrib/millscale.spec` carries the same fallback and the RPM scripts pass it
  explicitly.
- **To update the version**, run:

  ```sh
  python3 scripts/set-version.py --next          # print the next CalVer
  python3 scripts/set-version.py <version>       # update Cargo, spec, About metadata
  python3 scripts/set-version.py --check         # verify consistency
  ```

  Then move the `[Unreleased]` entries under a new
  `## [<version>] - <YYYY-MM-DD>` heading in the same change. `set-version.py`
  refreshes `Cargo.lock` and regenerates the About dependency metadata; do not
  hand-edit only one version field. The pre-commit gate runs `--check`.
- **Do not tag, publish, upload packages or claim a release** without explicit
  maintainer approval. A version bump prepares a candidate; it does not publish
  it.

## Work discipline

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
