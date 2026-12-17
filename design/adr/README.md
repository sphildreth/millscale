# Millscale architecture decision records (ADRs)

This directory is the single, authoritative, flat repository of architectural
decision records for Millscale. It applies to the whole repository: the GUI, the
I/O and content engines, archive/media/sys crates, packaging, distribution,
security and every future component.

This README defines the ADR policy. The root [`AGENTS.md`](../../AGENTS.md) MUST
require compliance with it, and every component or tool instruction file MUST
inherit it without weakening it. The mandatory record format is
[`0000-template.md`](0000-template.md).

The terms MUST, MUST NOT, SHOULD and MAY indicate mandatory requirements,
prohibitions, recommendations and permitted choices.

## 1. Authority and scope

- An Accepted ADR is a binding architectural decision for every developer and
  coding agent, regardless of model, harness or crate.
- Accepted ADRs, approved requirements in `design/PRD.md` and `design/SPEC.md`,
  the acceptance evidence in `design/development/ACCEPTANCE-MATRIX.md`, and the
  performance contracts in `design/PERFORMANCE.md` MUST all be satisfied. No
  agent may silently resolve a conflict by ignoring or rewriting one of them.
- A Proposed ADR is not authorization to change product behavior or
  architecture. Existing code, a passing test or an agent recommendation is not
  evidence of maintainer acceptance.
- More recent dates, higher ADR numbers or proximity to a crate do not override
  an Accepted ADR. Records are not replaced implicitly.
- If a requirement and an Accepted ADR conflict, or the relevant decision is
  missing or ambiguous, stop the affected implementation, record the conflict
  and request the decision. Unrelated work may proceed.
- ADRs do not replace requirements, specifications or feature inventories. Do
  not remove, weaken or defer an established capability merely because it is
  absent from the ADR index.

## 2. Canonical layout

All ADRs MUST be Markdown files directly inside `design/adr/` at the repository
root. The directory name is case-sensitive: lowercase `adr` is canonical for
this repository.

```text
millscale/
├── AGENTS.md
└── design/
    └── adr/
        ├── README.md
        ├── 0000-template.md
        ├── 0001-rust-linux.md
        ├── ...
        └── NNNN-short-kebab-case-title.md
```

- Every ADR, whatever its status, MUST be a direct child of `design/adr/`.
- Subdirectories such as `design/adr/gui/` or `design/adr/archive/` are
  prohibited. Do not create symlinks, duplicate authoritative records,
  per-crate indices or independent numbering sequences.
- `README.md` is the policy and the complete index. `0000-template.md` is the
  mandatory template, not a decision. Identifier `0000` is reserved permanently.
- Scope, affected components, categories and relationships belong in ADR
  metadata, not in filesystem paths.
- Requirements, specifications, implementation plans, research and benchmark
  evidence remain in their existing `design/` locations. User-facing
  documentation remains under `docs/`. Those documents link to canonical ADRs;
  they do not establish competing architectural decisions.

## 3. When an ADR is required

Create a new ADR when a change introduces, selects, changes or supersedes a
consequential architectural decision, including any of the following:

| Area | An ADR is required when a decision changes or establishes... |
|---|---|
| Architecture | Crate boundaries, worker model, platform backend boundary, ownership or dependency direction |
| Product behavior | Lasting file-manager semantics, destructive-operation behavior, supported formats or compatibility guarantees |
| Data and storage | Trash layout, cache/index persistence, configuration schema, migration policy, consistency, durability or deletion semantics |
| Safety and containment | Deletion and confirmation policy, sandboxing, path validation, resource ceilings, failure isolation or containment rules |
| Performance and reliability | Architectural budgets, backpressure, bounded work, scheduling, cancellation or recovery strategy |
| APIs and interfaces | Cross-crate contracts, IPC/protocol shape, configuration or CLI behavior with lasting compatibility impact |
| Security and privacy | Trust boundaries, privilege, credential handling, exposure or data-handling posture |
| Dependencies and tooling | A significant crate, runtime, toolchain, native-code exception or build dependency that creates a lasting constraint |
| UI architecture | Renderer/backend structure, command and input architecture, accessibility architecture or a binding cross-screen convention |
| Governance | ADR policy, quality gates, release policy or other consequential project-wide rules |
| Decision history | An amendment, reversal, replacement, exception or change of direction affecting an Accepted ADR |

The table is a guide, not a closed list. If a future coding agent would need the
rationale to avoid reversing or misapplying a decision, record an ADR even when
the change does not fit a row above.

An ADR is normally **not** required for:

- a routine bug fix that restores approved behavior;
- implementation of an already Accepted ADR;
- a localized refactor inside existing architectural constraints;
- ordinary test additions, documentation corrections or minor presentation
  changes;
- routine dependency updates that introduce no consequential new decision.

A code change touching a governed area still requires an impact assessment (see
§4); it does not automatically require a new ADR. Use an existing ADR when it
already governs the decision. Do not create low-value ADRs merely to satisfy a
file-path rule.

## 4. Mandatory coding-agent workflow

### Before implementation

1. Read root `AGENTS.md`, the relevant `design/` documents, this README and the
   complete index. Read every applicable record in full, including supersession,
   amendment and refinement relationships.
2. Identify affected crates, boundaries and the applicable requirements,
   performance contracts and ADRs.
3. Record a brief architectural impact assessment in the task plan or the
   pull-request template:
   - affected crates and architectural boundaries;
   - applicable ADR IDs and requirements reviewed;
   - new or changed architectural decision: `none`, `new`, `superseding` or
     `uncertain`;
   - whether a new ADR is required and why;
   - conflicts, unresolved decisions and approval status;
   - planned architectural or behavioral verification.
4. If an ADR is required, copy `0000-template.md`, allocate the next global ID,
   complete the record and update the index in the same change. Present the
   decision, credible alternatives and trade-offs before implementing the
   changed architecture.
5. Proceed only when the decision is Accepted by the maintainer or an expressly
   delegated authority. A direct maintainer instruction selecting the
   architectural direction is sufficient approval for that precise decision;
   record its provenance without asking the maintainer to repeat it. A general
   instruction to implement, fix everything or work unattended does not by
   itself delegate architectural authority.

While approval is pending, analysis, documentation and non-production
exploration that cannot introduce the unapproved design into the product MAY
proceed. Do not land production implementation of a Proposed decision.

### During implementation

- Follow the constraints and verification requirements in the applicable
  Accepted ADRs.
- If a new architectural decision becomes necessary, repeat the assessment and
  decision process before implementing that part of the work.
- Do not change tests, requirements or ADRs merely to make a nonconforming
  implementation pass.
- Preserve existing capabilities unless an authorized decision and applicable
  requirement updates explicitly change them.
- If implementation evidence contradicts an ADR, report the discrepancy. Fix
  the code or obtain authorization for a new decision; do not silently change
  the ADR to match the code.

### Before completing or submitting work

- Reassess the actual diff, including changes discovered after the initial plan.
- Run `python3 scripts/do-precheck.py` before committing; it runs this policy's
  validator with the repository's other required gates and reports the exact
  verdict.
- Record the final impact assessment in the completion report and pull request.
- Identify ADRs reviewed, created, amended or superseded, approval provenance,
  tests or benchmarks run, and unresolved deviations.
- Update the ADR index, references, requirements and relevant documentation in
  the same change as the associated decision or implementation.
- Do not report architectural compliance as verified when tests, review or
  approval remain incomplete. Report the work as partial or blocked with the
  precise reason.
- An independent reviewer of a consequential change MUST check the actual code
  and evidence, not merely trust the implementing agent's assessment.

## 5. Identifiers, filenames and metadata

- Use `NNNN-short-kebab-case-title.md` with a four-digit, zero-padded global
  identifier, for example `0019-bounded-cache-eviction.md`.
- The matching heading is `# ADR 0019 — Bounded cache eviction`; the metadata ID
  is `ADR-0019`.
- Reserve `0000` for the template. Real ADR IDs begin at `0001`.
- Use the next integer after the highest allocated ID, considering the index,
  existing records and historical reservations. Do not fill old gaps, restart
  numbering per crate or reuse an ID after rejection or supersession.
- Check the current index and concurrent changes before assigning a number. A
  collision MUST be resolved before merge. Never silently change an established
  ADR identity.
- ADRs retain their identity and filename after acceptance, rejection or
  supersession.
- YAML front matter is the canonical machine-readable metadata. Do not add a
  separate handwritten status line that can disagree with it.
- Use ISO dates (`YYYY-MM-DD`), `null` for not applicable or genuinely unknown
  values, and `[]` for empty lists.
- Relationship arrays contain canonical ADR IDs. `legacy_ids` is only for
  pre-policy historical identifiers.
- `qualification` records implementation, review and operational status. It is
  not approval.

The required fields and their meanings are defined by
[`0000-template.md`](0000-template.md).

## 6. Lifecycle and authorization

Use exactly these case-sensitive `status` values:

| Status | Meaning and authority |
|---|---|
| `Proposed` | A decision awaits approval. Coding agents MAY author proposals. Not binding authority. |
| `Accepted` | Explicitly authorized decision with recorded authority, acceptance date and traceable reference. Binding unless superseded. |
| `Rejected` | The maintainer declined the proposal. Record the date, authority, reference and reason. Retain the record. |
| `Superseded` | An Accepted ADR has been replaced by one or more Accepted successors. Record the date, authority, reference and links. Retain the record. |

Allowed transitions are `Proposed → Accepted`, `Proposed → Rejected` and
`Accepted → Superseded`. An ADR may be created directly as Accepted when
explicit approval already exists and is recorded. Do not reopen a Rejected or
Superseded record; create a new proposal that references it.

- Only the maintainer or an expressly delegated authority acting within that
  scope may accept, reject or authorize supersession. Agents MUST NOT grant
  themselves this authority or infer it from an implementation request.
- Status qualifiers, independent review and implementation progress never
  replace a canonical lifecycle state. Acceptance does not prove implementation
  or production readiness.
- An Accepted record's decision, rationale and constraints are historical
  design notes, not mutable. Change them through a new ADR.
- For a partial amendment, preserve the previous record, identify the replaced
  provisions and link the Accepted amendment. If the whole prior decision is
  replaced, mark it Superseded and link the Accepted successor.
- Correct typographical errors, broken links and factual metadata only with a
  transparent change history. Do not disguise substantive edits as corrections.
- A successor MUST identify what it replaces and why. When it becomes Accepted,
  the prior record MUST link back to it. Reciprocal links are required for
  Accepted amendments and supersessions. Do not supersede a record while its
  proposed replacement is unaccepted.
- Pending proposals remain Proposed until explicitly resolved. Age alone is not
  acceptance, rejection or permission to delete them. Surface old unresolved
  proposals during review.

## 7. Amendments, supersession and legacy records

- ADRs `0001`–`0017` predate this policy. Their existing status lines are the
  authoritative historical record and MUST NOT be rewritten to invent approval
  metadata, dates or provenance.
- Those records are indexed here and remain binding where their status says
  `accepted` and relevant where it says `proposed`. They are exempt from the
  front-matter and fourteen-section requirements until they are materially
  changed.
- Do not bulk-migrate the legacy records for formatting alone. When work touches
  a legacy record's decision, prefer a new ADR that amends or supersedes it. A
  dedicated maintainer-reviewed migration may add compliant front matter and the
  full template body while preserving the original decision substance and status;
  that migration must not claim an approval that was never given.
- New records (`0018` and later) MUST use `0000-template.md`. A new record may
  not be added in the old free-form style.
- When a new ADR supersedes or amends a legacy record, update the legacy
  record's status line for a full supersession and add the reciprocal reference
  to the new ADR. That lifecycle edit is allowed and does not rewrite the
  decision substance; do not fabricate dates, authority or approval evidence.
- The template's `as-built` record kind is for documenting established behavior
  whose original rationale is not on record. Cite code, commits and tests,
  distinguish observed behavior from inference, and keep the record Proposed
  until the maintainer confirms it.

## 8. Verification and automated enforcement

ADR compliance is part of the repository quality gate:

- [`scripts/adr-check.py`](../../scripts/adr-check.py) checks the canonical flat
  layout, identifiers, headings, index completeness and order, template
  presence, `AGENTS.md` references, new-record front matter, statuses, dates,
  required sections, relationship IDs and relative links.
- [`scripts/do-precheck.py`](../../scripts/do-precheck.py) is the pre-commit
  gate. It runs the ADR check with the repository's other required gates and
  offers optional `rich` progress; `requirements-dev.txt` supplies that optional
  UI dependency.
- [`scripts/check.sh`](../../scripts/check.sh) delegates to the same runner in
  plain CI mode, and CI runs `scripts/check.sh`. A validator failure blocks
  completion.
- The validator deliberately uses only the Python standard library. It cannot
  establish that a natural-language decision is semantically correct or that a
  claimed approval is genuine. Maintainer and independent review remain
  required for those matters.
- Do not bypass, weaken or silently allowlist a finding. The fixed legacy set
  `0001`–`0017` is the only exemption; it may not be extended to new records.
- Changes to this policy, the template, the validator or the gate require the
  same review as any other architectural change.

For each Accepted ADR, identify specific verification evidence: tests,
benchmark checks, static analysis or reproducible manual probes. An assertion
that the code compiles is not sufficient verification of an architectural
guarantee.

## 9. ADR index

This is the complete authoritative index. Every real ADR appears exactly once,
ordered numerically, regardless of status. The template is excluded. The
validator checks this table; update it in the same change as the record.

<!-- ADR-INDEX:BEGIN -->
| ADR | Title | Status | Scope / qualification |
|---|---|---|---|
| [ADR-0001](0001-rust-linux.md) | Rust-native Linux-first architecture | Proposed | platform; legacy foundational direction awaiting maintainer confirmation |
| [ADR-0002](0002-native-content.md) | Native media and self-healing cache | Proposed | platform; legacy foundational direction awaiting maintainer confirmation |
| [ADR-0003](0003-pane-model.md) | Flexible multi-pane state | Proposed | platform; legacy foundational direction awaiting maintainer confirmation |
| [ADR-0004](0004-performance-safety.md) | Performance is a contract, not a reason to weaken safety | Proposed | platform; legacy foundational direction awaiting maintainer confirmation |
| [ADR-0005](0005-renderer.md) | Keep the demonstrated renderer and separate backends | Proposed | platform; legacy foundational direction awaiting maintainer confirmation |
| [ADR-0006](0006-decoder-worker-isolation.md) | Decoder isolation in Millscale-owned worker processes | Accepted | content; accepted Session 02; legacy record |
| [ADR-0007](0007-command-registry-and-keyboard-profiles.md) | One command registry and profile-driven keyboard resolution | Accepted | gui; accepted Session 03; legacy record |
| [ADR-0008](0008-window-placement-persistence.md) | Persist window placement without trusting stale geometry | Accepted | gui; X11 placement accepted Session 04; Wayland addendum remains open; legacy record |
| [ADR-0009](0009-trash-and-deletion-policy.md) | Trash per freedesktop.org, deletion policy separate from the engine | Accepted | io; core accepted Session 07; mounted-Trash remediation applied; legacy record |
| [ADR-0010](0010-native-archive-engine.md) | Native archive engine and dependency boundary | Accepted | archive; ZIP/TAR/tar.gz/tar.zst create/extract accepted Session 07; amended by ADR-0020 for bzip2 extraction; archive browsing without extraction remains; legacy record |
| [ADR-0011](0011-adaptive-thumbnail-sizing.md) | Adaptive, per-pane thumbnail sizing in logical pixels | Accepted | gui; accepted M2 Session 04; full UI HiDPI remains open; legacy record |
| [ADR-0012](0012-network-storage-integration.md) | Network storage through OS mounts first, bounded discovery later | Accepted | io; mounted locations accepted Session 07; discovery and connection UI remain; legacy record |
| [ADR-0013](0013-worker-aggregate-ceiling.md) | Enforced aggregate decoder-worker address space | Accepted | content; accepted Session 05; legacy record |
| [ADR-0014](0014-operation-confirmation-is-opt-in.md) | Operation confirmation is opt-in | Accepted | io; accepted 2026-12-01; amends ADR-0009 confirmation default; legacy record |
| [ADR-0015](0015-drag-move-source-disposal.md) | Outgoing drag-move disposes of sources recoverably | Accepted | io; accepted 2026-12-02; amends ADR-0009 drag-triggered disposal; legacy record |
| [ADR-0016](0016-bounded-recursive-search.md) | Recursive search is an on-demand, bounded worker | Accepted | io; accepted 2026-12-04; legacy record |
| [ADR-0017](0017-operation-journal-and-redo.md) | Operation-scoped undo journal and redo | Accepted | io; accepted 2026-12-06; legacy record |
| [ADR-0018](0018-adr-governance.md) | Mandatory architecture decision records | Accepted | platform; repository; accepted 2026-12-06 by direct maintainer instruction; policy, template, index, PR assessment and validator added |
| [ADR-0019](0019-pre-commit-quality-gate.md) | One pre-commit quality gate with interactive progress | Accepted | platform; repository; accepted 2026-12-06 by direct maintainer instruction; runner, rich progress, CI delegation and hygiene gates added |
| [ADR-0020](0020-bzip2-archive-extraction.md) | Bzip2 archive extraction through the native archive pipeline | Accepted | archive, gui; accepted 2026-12-08 by direct maintainer instruction; tar.bz2 extraction/browsing and plain .bz2 extraction added with a pure-Rust decoder; amends ADR-0010 |
| [ADR-0021](0021-archive-metadata-and-safe-internal-links.md) | Archive extraction metadata and safe internal link restoration | Proposed | archive, gui; restores ordinary mode/mtime, strips setuid/setgid and creates only links that resolve inside the extraction root; amends ADR-0010; accepted 2026-12-09 by direct maintainer instruction |
| [ADR-0022](0022-operation-queue-and-per-item-reporting.md) | Bounded operation queue with apply-to-all conflicts and per-item reporting | Accepted | gui/io; bound one active operation, apply-to-all policy, per-item results and retry; refines ADR-0017; accepted 2026-12-09 by direct maintainer instruction; amended by ADR-0030 for successful report closure |
| [ADR-0023](0023-properties-metadata-and-permissions.md) | Properties metadata and a safe permissions editor | Accepted | gui/io/sys; on-demand folder size, free space, owner names, checksums and unprivileged mode edits; accepted 2026-12-09 by direct maintainer instruction |
| [ADR-0024](0024-search-results-virtual-listing.md) | Actionable search results as a virtual listing with saved searches | Accepted | gui/io; identity-checked virtual results, operation guards and saved queries without an index; accepted 2026-12-09 by direct maintainer instruction |
| [ADR-0025](0025-gui-library-and-headless-harness.md) | GUI library boundary, layout-as-data and a headless event/paint harness | Accepted | gui/repository; extract a testable library, single-source overlay geometry and recorded-event tests; accepted 2026-12-09 by direct maintainer instruction |
| [ADR-0026](0026-calendar-versioning-and-changelog.md) | Calendar versioning and a maintained product changelog | Accepted | packaging/repository; CalVer `YYYY.M.D`, root version authority, `set-version.py --check` gate and `CHANGELOG.md`; accepted 2026-12-09 by direct maintainer instruction |
| [ADR-0027](0027-desktop-file-manager-integration.md) | Desktop file-manager integration: launch contract, single instance and FileManager1 | Accepted | gui/platform/packaging; positional paths and file URIs, D-Bus single instance, FileManager1, handler session isolation; accepted 2026-12-09 by direct maintainer instruction; amended by ADR-0031 and ADR-0032 (2026-12-17) |
| [ADR-0028](0028-atspi-accesskit.md) | Publish the custom-painted UI through AccessKit and AT-SPI | Accepted | gui/platform; bounded AccessKit tree, zbus 6 adapter, read-only actions first; accepted 2026-12-09 by direct maintainer instruction |
| [ADR-0029](0029-custom-open-with-items.md) | Millscale-local custom Open With items | Accepted | gui/repository; user-defined installed-app pins and shell-free command templates in a bounded local catalogue, never desktop entry or association files; accepted 2026-12-16 with the implementation plan |
| [ADR-0030](0030-operation-report-close-policy.md) | Auto-close clean successful copy and move reports | Accepted | gui/repository; clean copy/move completion no longer leaves a modal by default, with an opt-in setting to retain it; amends ADR-0022; accepted 2026-12-16 by direct maintainer instruction |
| [ADR-0031](0031-dbus-activation-and-headless-service.md) | D-Bus activation, a headless service mode and an explicit FileManager1 opt-in | Accepted | gui/platform/packaging; headless --service activation, packaged own-name service file and reversible per-user FileManager1 switch; amends ADR-0027; accepted 2026-12-17 by explicit maintainer approval |
| [ADR-0032](0032-virtual-locations-and-trash-tab.md) | Virtual-location tabs, desktop URI launch and a browseable Trash listing | Accepted | gui/io/packaging; typed recent/computer/network/trash/remote location tabs, explicit remote GVFS launch and browseable Trash; amends ADR-0027 and ADR-0012; accepted 2026-12-17 by explicit maintainer approval |
| [ADR-0033](0033-x11-drag-move-negotiation.md) | Outgoing X11 drag-move negotiation with recoverable source disposal | Accepted | gui/platform; XdndActionMove negotiation gated on XdndFinished success, existing Trash/opt-in permanent disposal; amends ADR-0015; accepted 2026-12-17 by explicit maintainer approval |
<!-- ADR-INDEX:END -->

## 10. Migration status and open questions

Adopted 2026-12-06. This change adds the policy, template, index, pull-request
assessment and deterministic validator. ADRs `0001`–`0017` remain legacy
records with their original wording; they are not bulk-rewritten. ADR `0018`
established the policy; ADR `0019` added the pre-commit quality gate that runs
the validator with the rest of the required checks.

Open decisions:

- whether to backfill compliant front matter for `0001`–`0017` in a dedicated
  maintainer-reviewed change, or continue amend-on-contact indefinitely;
- whether the validator should gain Git-baseline historical-integrity checks
  comparable to a full migration gate.

Neither open question blocks new work. New significant work MUST follow this
policy now.
