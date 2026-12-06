---
id: ADR-0018
title: "Mandatory architecture decision records"
status: Accepted
record_kind: decision
scope: platform
components:
  - repository
categories:
  - governance
  - documentation
  - engineering-process
summary: "Adopt a single flat ADR repository with a mandatory template, index, review workflow and deterministic gate."
date_recorded: "2026-12-06"
date_proposed: "2026-12-06"
date_accepted: "2026-12-06"
date_rejected: null
date_superseded: null
decision_authority: "Project maintainer"
decision_reference: "Direct maintainer instruction in the 2026-12-06 session: adopt the ADR pattern used by the Melodee project, including the agent instructions and ADR template."
status_authority: "Project maintainer"
status_reference: "Direct maintainer instruction in the 2026-12-06 session: adopt the ADR pattern used by the Melodee project, including the agent instructions and ADR template."
supersedes: []
superseded_by: []
amends: []
amended_by: []
refines: []
related_adrs:
  - ADR-0004
legacy_ids: []
qualification: "Policy, template, index, pull-request assessment and validator added in this change; ADRs 0001-0017 remain documented legacy records."
---

# ADR 0018 — Mandatory architecture decision records

## 1. Context and problem statement

Millscale already keeps seventeen ADRs in `design/adr/`, but the repository has
no mandatory record format, no trigger for creating one, no complete status
index and no automated check. The existing records use several free-form styles:
a `Status:` line, a bullet list of dates and relationships, or an inline
sentence in the heading area.

That state has three concrete costs for future coding agents:

1. An agent can make a consequential decision in code without creating a record,
   so later work has no authoritative rationale or constraints to read.
2. A new record can be added in an arbitrary shape, making the index and any
   later migration ambiguous.
3. Existing accepted decisions can be silently rewritten to match new code
   because there is no amendment or supersession convention.

The Melodee project demonstrates a working pattern: one flat ADR directory, a
policy README that is also the complete index, a mandatory fourteen-section
template with YAML metadata, a strict `AGENTS.md` workflow, a pull-request
impact assessment and a deterministic validator in the quality gate. This ADR
adopts that pattern for Millscale, adapted to this repository's crates,
terminology and existing records.

## 2. Requirements and decision drivers

| Requirement or constraint | Source/reference | Impact on this decision |
|---|---|---|
| Significant future work must leave an authoritative decision record for later agents | Direct maintainer instruction, 2026-12-06 | Requires a trigger, a template and an indexed record, not merely optional documentation |
| The existing seventeen records must remain readable and must not be rewritten with invented approval data | [ADR 0001](0001-rust-linux.md) through [ADR 0017](0017-operation-journal-and-redo.md); repository history | Keep legacy records in place and exempt them from the new schema until materially changed |
| `docs/` stays user-facing and `design/` stays engineering material | [`AGENTS.md`](../../AGENTS.md) | ADRs stay under `design/adr/`; no duplication into `docs/` |
| Accepted decisions and the acceptance matrix must not diverge | [`AGENTS.md`](../../AGENTS.md), [`ACCEPTANCE-MATRIX.md`](../development/ACCEPTANCE-MATRIX.md) | ADRs record decisions and constraints; the matrix remains the source of truth for verified state |
| Safety, performance and evidence discipline are existing project contracts | [`ADR 0004`](0004-performance-safety.md), [`PERFORMANCE.md`](../PERFORMANCE.md) | The template requires constraints, consequences and verification evidence |
| The repository uses a Rust quality gate and minimal tooling | [`scripts/check.sh`](../../scripts/check.sh), Cargo workspace | The validator is a small standard-library Python script invoked by the existing gate |
| Agents must not accept their own decisions or infer approval from code | [`AGENTS.md`](../../AGENTS.md) | Lifecycle status and approval provenance are explicit; only the maintainer accepts |

## 3. Alternatives considered

| Alternative | Advantages | Disadvantages and risks | Disposition |
|---|---|---|---|
| Keep the current informal ADR practice | No migration effort; existing records stay untouched | No trigger, no consistent format, no index integrity, no gate; future agents can skip or rewrite decisions | Rejected |
| Bulk-migrate all seventeen legacy ADRs to the new template now | One uniform format immediately | Large diff; requires inventing or reconstructing dates and approval authority; rewrites historical records; high review cost | Rejected |
| Adopt the full Melodee policy verbatim, including its migration and historical-integrity machinery | Closest match to the reference project | Its evidence files, component layout and baseline-hash workflow are specific to a different repository; over-engineered for Millscale's current size | Rejected |
| Adopt the pattern incrementally: policy, template, index, PR assessment and validator now; legacy records exempt until touched | Low-risk, reviewable change; new work is governed immediately; no invented history | Two record styles coexist until legacy records are amended or migrated | Selected |
| Require an ADR for every code change | Maximum documentation | Produces low-value records, slows routine fixes and encourages ritual compliance | Rejected |

## 4. Decision

Millscale adopts ADR governance as follows.

1. `design/adr/` is the single, flat, case-sensitive repository of all ADRs.
   `README.md` is the policy and complete index; `0000-template.md` is the
   mandatory template and is not a decision.
2. New records (`0018` and later) MUST use `0000-template.md`: YAML front
   matter, a `# ADR NNNN — Title` heading and all fourteen body sections.
3. Significant work MUST start from a recorded architectural impact assessment
   and, when it establishes or changes a consequential decision, a new ADR.
   Routine fixes, implementation of an Accepted ADR, localized refactors, tests,
   documentation corrections and routine dependency updates do not require one.
4. Only the maintainer may accept, reject or authorize supersession. Agents may
   author `Proposed` records. A direct maintainer instruction selecting the
   direction is approval for that precise decision and its provenance must be
   recorded; a general instruction to implement everything is not delegation.
5. The index MUST be updated in the same change as any new or changed record.
   Every real ADR appears exactly once, ordered numerically.
6. Accepted decisions are not rewritten. Changes go through a new ADR that
   amends or supersedes the old one, with reciprocal links once accepted.
7. Records `0001`–`0017` remain legacy records. Their existing status lines and
   wording are authoritative history. They are exempt from the new schema until
   materially changed and MUST NOT be bulk-rewritten with invented metadata.
8. `scripts/adr-check.py` validates the layout, identifiers, index, metadata,
   sections, relationships and links. `scripts/check.sh` runs it; a failure
   blocks completion.
9. `.github/pull_request_template.md` carries the mandatory architectural impact
   assessment so every change has to state whether a decision changed.

This decision governs the process, not the content of any other architectural
choice. It does not authorize a change to the deletion or containment policy, a
release, a tag or an external publication.

## 5. Rationale

The incremental option delivers the maintainer's actual goal — significant
future work leaves a usable record — without pretending that seventeen
free-form historical records can be reconstructed faithfully in one pass. The
template and policy give a new agent an unambiguous shape and a fixed checklist.
The validator makes the index and metadata mechanically consistent, which is
where drift is most likely. The legacy exemption keeps history honest: a record
that says `accepted (Session 05)` is not retroactively stamped with an authority
or date that was never recorded.

The trigger list is deliberately narrower than "every change". Millscale's
existing contract already asks for small, reviewable changes and evidence; a
mandatory ADR for a typo fix would create ritual records that future agents
learn to ignore. The non-trigger list keeps the decision valuable.

A single flat directory and global numbering avoid the component-directory
problem the Melodee migration had to undo. Millscale has crates, not independent
components with their own ADR histories, so scope belongs in metadata rather
than paths.

## 6. Binding architectural constraints and invariants

| Constraint ID | Required or prohibited behavior | Verification reference |
|---|---|---|
| ADR-0018-C01 | Every ADR MUST be a direct Markdown child of `design/adr/`; subdirectories, symlinks, duplicate indices and alternative ADR directories are prohibited. | V01 |
| ADR-0018-C02 | `README.md` MUST remain the policy and complete index; `0000-template.md` MUST remain the template; `0000` is permanently reserved. | V01, V02 |
| ADR-0018-C03 | Every new ADR MUST use the template's YAML front matter, heading and all fourteen sections; identifiers, statuses, dates, relationships and approval provenance MUST follow the policy. | V03 |
| ADR-0018-C04 | Significant work MUST record an architectural impact assessment and MUST create, amend or supersede an ADR when a consequential decision changes; routine work MUST NOT be forced to create one. | V04 |
| ADR-0018-C05 | Only the maintainer or an expressly delegated authority may accept, reject or supersede an ADR; an agent MUST NOT mark its own proposal Accepted. | V05 |
| ADR-0018-C06 | The index MUST list every real ADR exactly once, in numeric order, with a matching title and status, and MUST be updated in the same change. | V02 |
| ADR-0018-C07 | Established records MUST NOT be rewritten to match new code; changes MUST use amendment or supersession with reciprocal links for Accepted relationships. | V03, V06 |
| ADR-0018-C08 | `scripts/check.sh` MUST run the ADR validator and MUST fail on any finding; the fixed legacy set `0001`–`0017` MUST NOT be extended to new records. | V06 |

## 7. Consequences and trade-offs

### Positive consequences

- A future agent has one place to read the governance rules, one template to
  copy and one index to search.
- Significant decisions gain stable identifiers, constraints and verification
  references that outlive the change that introduced them.
- The index and metadata are checked mechanically, so missing or stale entries
  are caught before review.
- Historical records keep their original wording and are not retroactively
  legitimized or demoted.
- Pull requests must state whether an architectural decision changed, which
  makes silent architecture changes visible.

### Negative consequences and risks

- The fourteen-section template is heavier than the old free-form records.
  Mitigation: the policy explicitly limits when it is required; sections that
  genuinely do not apply are marked as such rather than padded.
- Two record styles coexist while `0001`–`0017` remain legacy. Mitigation: the
  policy requires a compliant new record for changes to those areas; a later
  migration can normalize them if the maintainer chooses.
- The validator checks structure, not the truth or quality of a decision.
  Mitigation: maintainer acceptance and independent review remain mandatory.
- Agents could still treat the impact assessment as a checkbox. Mitigation:
  `AGENTS.md` names the assessment fields and the report must cite reviewed
  records; reviewers must check the diff and evidence.
- The gate now depends on `python3` in development and CI. Mitigation: the
  script uses only the standard library and the CI image already provides
  Python.

### Compatibility and product behavior

This decision changes the engineering process only. It does not change runtime
behavior, file formats, configuration, CLI surface or packaging. Existing ADRs
remain valid and readable at their current paths. The root README link to
`design/adr/README.md` remains correct.

## 8. Security, privacy and data integrity

The ADR repository is version-controlled engineering text. It must not contain
secrets, credentials, personal media paths or private security-review material.
The policy preserves existing safety decisions (Trash and deletion, confirmation
defaults, containment) and makes them easier to find, which reduces the risk of
an agent changing them incidentally.

The main integrity risk is an agent claiming approval it does not have.
Constraints C05 and C08 make that an explicit review failure; the validator
rejects malformed acceptance metadata but cannot authenticate it. The
maintainer's direct instruction is recorded in the front matter and lifecycle
table rather than inferred from code.

## 9. Performance, memory and operational implications

No runtime impact. The validator is a linear scan of a small directory and a
few Markdown files; it adds negligible time to `scripts/check.sh`. It does add a
`python3` requirement to the local and CI gate, already satisfied on the
reference host and the Ubuntu CI runner. The policy adds a documentation step
to significant changes; it does not add background work, allocations or UI-thread
I/O.

## 10. Implementation, migration and recovery

Added in this change:

- `design/adr/0000-template.md` — mandatory format.
- `design/adr/README.md` — policy and complete index, replacing the previous
  short index.
- `design/adr/0018-adr-governance.md` — this record.
- `AGENTS.md` — mandatory ADR section and required reading.
- `CONTRIBUTING.md` — contributor-facing pointer to the policy.
- `.github/pull_request_template.md` — architectural impact assessment and
  evidence checklist.
- `scripts/adr-check.py` — deterministic structural validator.
- `scripts/check.sh` — runs the validator.

Migration is intentionally partial. `0001`–`0017` keep their paths and wording.
A future maintainer-reviewed change may add compliant front matter, but it must
preserve the original decision, status and dates and must not invent approval
evidence. Rollback is a normal revert of this change; no runtime state or data
migration is involved.

## 11. Verification and architectural fitness

| Verification ID | Constraint(s) | Test/check or review method | Expected result | Evidence/status |
|---|---|---|---|---|
| V01 | ADR-0018-C01, C02 | Run `python3 scripts/adr-check.py` on the repository; separately add a nested directory, a non-Markdown file and a duplicate identifier in a temporary copy | Pass on the repository; each mutation fails with a clear message | Passed — clean run reported 18 records; all three mutations failed |
| V02 | ADR-0018-C02, C06 | Validator parses the index and compares every row against the record's filename, heading and status; remove a row and duplicate a row in a temporary copy | Pass on the repository; missing and duplicate rows fail | Passed — missing and duplicate index rows both failed |
| V03 | ADR-0018-C03, C07 | Validator checks new-record front matter, all fourteen sections, dates and relationship IDs; remove a section, set an invalid status and add a new record without the template in a temporary copy | Pass on the repository; each mutation fails | Passed — missing section, invalid status and free-form new record all failed |
| V04 | ADR-0018-C04 | Review `AGENTS.md` and `.github/pull_request_template.md` for the trigger list, impact-assessment fields and report requirement | Both documents state the workflow and the non-trigger list consistently | Passed — reviewed; both documents carry the same fields and trigger/non-trigger split |
| V05 | ADR-0018-C05 | Review the policy and this record: agent proposals are `Proposed`; acceptance requires maintainer authority and a traceable reference | No rule allows an agent to self-accept; this record records the maintainer instruction | Passed — reviewed; policy permits agent-authored proposals only and this record cites the direct instruction |
| V06 | ADR-0018-C08 | Run `bash scripts/check.sh`; confirm the ADR step is present and the full gate passes | The ADR check runs and the gate passes | Passed — `bash scripts/check.sh` exited 0; ADR step reported 18 records, all Rust tests and the release build passed |

The validator cannot verify that a decision is semantically correct or that a
claimed approval is authentic. That limitation is stated in the policy and here
rather than hidden behind a green gate.

## 12. Related decisions and references

| Relationship | Reference | Explanation |
|---|---|---|
| Related | [ADR 0004](0004-performance-safety.md) | Establishes the evidence-driven performance and safety contract that this policy's verification sections preserve. |
| Related | [ADR 0017](0017-operation-journal-and-redo.md) | The latest legacy-style record before this policy; retained unchanged as history. |
| Requirement | [`AGENTS.md`](../../AGENTS.md) | Coding-agent contract; updated to make the ADR workflow mandatory. |
| Requirement | [`ACCEPTANCE-MATRIX.md`](../development/ACCEPTANCE-MATRIX.md) | Remains the single source of truth for verified state; ADRs record decisions, not verification claims. |
| Requirement | [`PERFORMANCE.md`](../PERFORMANCE.md) | Performance contracts that a new ADR must not silently weaken. |
| Policy | [`README.md`](README.md) | The normative governance policy and complete index. |
| Template | [`0000-template.md`](0000-template.md) | The mandatory record format. |
| Evidence | [`scripts/adr-check.py`](../../scripts/adr-check.py), [`scripts/check.sh`](../../scripts/check.sh) | Deterministic structural validation and gate integration. |

## 13. Decision authority and lifecycle history

| Date | Event | Authority | Reference / explanation |
|---|---|---|---|
| 2026-12-06 | Proposed | Coding agent | Drafted the incremental adoption of the Melodee ADR pattern for Millscale. |
| 2026-12-06 | Accepted | Project maintainer | Direct instruction in the 2026-12-06 session to put the ADR pattern into this repository, following the Melodee example. The instruction selected the direction; the agent authored the policy and template within it. |

## 14. As-built reconstruction and outstanding decisions

This is not an as-built reconstruction. It is a new governance decision.

Outstanding questions, none of which block this policy:

- Whether to backfill compliant front matter for `0001`–`0017` in a dedicated
  maintainer-reviewed change.
- Whether to add Git-baseline historical-integrity checks comparable to a full
  migration gate once the repository has more templated records.

The validator's structural checks are intentionally not a substitute for
maintainer acceptance or independent review.
