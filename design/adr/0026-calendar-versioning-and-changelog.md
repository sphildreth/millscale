---
id: ADR-0026
title: "Calendar versioning and a maintained product changelog"
status: Accepted
record_kind: decision
scope: cross-component
components:
  - packaging
  - repository
categories:
  - release
  - governance
summary: "Adopt CalVer YYYY.M.D with a same-day .N suffix, make the root package authoritative, enforce version consistency in the gate, and require CHANGELOG.md updates with the change."
date_recorded: "2026-12-09"
date_proposed: "2026-12-09"
date_accepted: "2026-12-09"
date_rejected: null
date_superseded: null
decision_authority: "Steven Hildreth (maintainer)"
decision_reference: "Direct maintainer instruction on 2026-12-09: 'Proceed to implement calver for this project and add instructions for updating version.'"
status_authority: "Steven Hildreth (maintainer)"
status_reference: "Direct maintainer instruction on 2026-12-09, recorded in this session."
supersedes: []
superseded_by: []
amends: []
amended_by: []
refines: []
related_adrs:
  - ADR-0019
  - ADR-0025
legacy_ids: []
qualification: "Accepted and implemented 2026-12-09; `scripts/set-version.py --check` is part of the pre-commit gate. No release, tag or package was published."
---

# ADR 0026 — Calendar versioning and a maintained product changelog

## 1. Context and problem statement

Millscale's product version is `0.0.1`, inherited from the imported proof of
concept. The root `Cargo.toml`, `[workspace.package]`, the GUI mirror and the RPM
spec can each carry a version, so a partial edit can produce a build whose About
dialog, package filename and documentation disagree. The project also has no
product-level changelog: session records and ADRs describe engineering history,
but users and packagers have no single list of what changed.

The maintainer selected calendar versioning and a changelog in place. Without the
decision, version changes remain ad hoc and a release candidate can silently
carry inconsistent metadata.

## 2. Requirements and decision drivers

| Requirement or constraint | Source/reference | Impact on this decision |
|---|---|---|
| The product version must be unambiguous and traceable to a date | Maintainer instruction 2026-12-09 | CalVer removes semantic-version planning from a project that releases by date |
| Every user-visible change must be listed | Maintainer instruction 2026-12-09 | `CHANGELOG.md` is mandatory and updated in the same commit |
| A partial version edit must fail before commit | `AGENTS.md` pre-commit contract | Add a version-consistency gate and a check mode |
| The package version must remain valid for Cargo, Debian and RPM | Existing packaging (`design/PACKAGING.md`) | Use dotted numeric CalVer; no hyphens or leading `v` in package metadata |
| No release, tag or upload without maintainer approval | `AGENTS.md` milestone approval trail | A version bump prepares a candidate only |

## 3. Alternatives considered

| Alternative | Advantages | Disadvantages and risks | Disposition |
|---|---|---|---|
| Keep SemVer at `0.0.1`/`0.1.0` | Familiar to Rust consumers | No released API contract; the project releases daily and the version number carries no useful date | Rejected by maintainer |
| CalVer `YYYY.M.D` with same-day suffix | Date is visible in About, packages and tags; valid for Cargo/Debian/RPM | A same-day rebuild needs a suffix; date must use one timezone | Selected |
| Derive the version from the git commit date automatically | No manual bump | Builds from a dirty tree and rebuilds would change version unpredictably; packaging templates need a stable source | Rejected |
| Keep the changelog only in session records | No new file | Not product-facing; packagers and users cannot find it | Rejected |

## 4. Decision

Millscale adopts CalVer `YYYY.M.D`, using the release date in
`America/Chicago`. A second release on the same day appends `.1`, `.2`, and so
on. The root `millscale` package version is authoritative; workspace crates use
`version.workspace = true`. `contrib/millscale.spec` carries the same value as a
fallback and the RPM scripts pass it explicitly.

`CHANGELOG.md` is the product changelog. Every user-visible, packaging, security
or behavior change adds an entry under `## [Unreleased]` in the same commit. When
the product version moves, those entries are moved under
`## [<version>] - <release date>`.

`scripts/set-version.py` updates the authoritative fields, refreshes
`Cargo.lock` and regenerates the About dependency metadata. Its `--check` mode
runs in the pre-commit gate. Tagging, publishing, signing and uploads remain
outside this decision and require explicit maintainer approval.

## 5. Rationale

CalVer matches a project that ships by date and has no stable library API to
promise. A single authoritative field plus a consistency gate removes the
failure mode where About, the RPM spec and `Cargo.toml` disagree. The changelog
gives users and packagers the same product view that the engineering records
give maintainers, without duplicating ADR or session detail.

## 6. Binding architectural constraints and invariants

| Constraint ID | Required or prohibited behavior | Verification reference |
|---|---|---|
| ADR-0026-C01 | The product version MUST be `YYYY.M.D[.N]` using America/Chicago and MUST be a valid Cargo/RPM/Debian version. | V01 |
| ADR-0026-C02 | The root `Cargo.toml` `[package].version` MUST be authoritative; workspace members MUST inherit it and MUST NOT carry a divergent version. | V01 |
| ADR-0026-C03 | `contrib/millscale.spec` and the RPM scripts MUST use the same version as the root package. | V01 |
| ADR-0026-C04 | A user-visible, packaging, security or behavior change MUST update `CHANGELOG.md` under `[Unreleased]` in the same commit. | V02 |
| ADR-0026-C05 | Version bumps MUST regenerate About metadata and `Cargo.lock`; a partial edit MUST fail the gate. | V01 |
| ADR-0026-C06 | No tag, package upload, signing or publication may occur from this decision alone. | V03 |

## 7. Consequences and trade-offs

### Positive consequences

- Date-visible version in About, package names and tags.
- One version source and a gate that catches partial edits.
- A product changelog users and packagers can follow.

### Negative consequences and risks

- Multiple releases in one day need a `.N` suffix.
- The date is tied to one timezone; contributors elsewhere must use the policy.
- Changelog discipline is manual; the gate can check consistency, not whether a
  behavior change was described.

### Compatibility and product behavior

Existing `0.0.1` tags, package artifacts and screenshots remain historical
evidence. The current version becomes `2026.12.9` (candidate). No stored user
data or configuration format changes.

## 8. Security, privacy and data integrity

Version and changelog edits are documentation and build metadata; they do not
touch user data. The version string is constrained to digits and dots, which
also keeps it safe for package filenames and tags. No credentials are involved.

## 9. Performance, memory and operational implications

The consistency check is a short Python read of three files and adds negligible
gate time. `set-version.py` runs `cargo metadata --offline` and the existing
About generator; it does not add a runtime dependency.

## 10. Implementation, migration and recovery

- `scripts/set-version.py` — set/check the version and refresh generated
  metadata.
- `scripts/do-precheck.py` — runs `--check` as the `version` gate.
- `CHANGELOG.md` — product changelog.
- `AGENTS.md` and `design/PACKAGING.md` — agent and maintainer instructions.
- `contrib/millscale.spec`, `scripts/repro-rpm.sh`,
  `scripts/cleanroom-rpm.sh` — use the same version.

Rollback is a normal version edit; historical entries stay in the changelog.

## 11. Verification and architectural fitness

| Verification | Method | Status |
|---|---|---|
| V01 version consistency | `python3 scripts/set-version.py --check` and the `version` gate | Executed 2026-12-09 |
| V02 changelog review | Commit review confirms `CHANGELOG.md` has the change under `[Unreleased]` or a dated heading | Process check; no executable test |
| V03 no release claim | Confirm no tag/package upload was performed; `design/PACKAGING.md` states the approval boundary | Review |

## 12. Related decisions and references

| Relationship | Reference | Explanation |
|---|---|---|
| Related | [ADR-0019](0019-pre-commit-quality-gate.md) | The version-consistency gate extends the pre-commit inventory defined by ADR-0019. |
| Related | [ADR-0025](0025-gui-library-and-headless-harness.md) | The GUI mirror package inherits the root version; About metadata is regenerated on every bump. |
| Requirement | [AGENTS.md](../../AGENTS.md) | Coding-agent contract now requires changelog and CalVer updates. |
| Requirement | [design/PACKAGING.md](../PACKAGING.md) | Maintainer packaging procedure and release boundary. |
| Evidence | [CHANGELOG.md](../../CHANGELOG.md) | Product changelog and the first CalVer entry. |

## 13. Decision authority and lifecycle history

| Date | Event | Authority | Reference / explanation |
|---|---|---|---|
| 2026-12-09 | Proposed | Coding agent | Authored in response to the maintainer's instruction to add a changelog and implement CalVer. |
| 2026-12-09 | Accepted | Steven Hildreth (maintainer) | Direct instruction: "Proceed to implement calver for this project and add instructions for updating version." |

## 14. As-built reconstruction and outstanding decisions

This is an ordinary decision record, not an as-built reconstruction. The
implementation is the files listed in section 10. Open follow-up: whether to
backfill the CalVer policy into historical release records; historical
`0.0.1` artifacts remain evidence and are not rewritten. No other decision is
outstanding.
