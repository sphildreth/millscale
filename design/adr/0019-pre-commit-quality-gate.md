---
id: ADR-0019
title: "One pre-commit quality gate with interactive progress"
status: Accepted
record_kind: decision
scope: platform
components:
  - repository
categories:
  - governance
  - quality-gate
  - tooling
summary: "Make one Python pre-commit runner own the required gate list, with optional rich progress and a plain CI fallback."
date_recorded: "2026-12-06"
date_proposed: "2026-12-06"
date_accepted: "2026-12-06"
date_rejected: null
date_superseded: null
decision_authority: "Project maintainer"
decision_reference: "Direct maintainer instruction in the 2026-12-06 session: add scripts/do-precheck.py as the project-specific pre-commit quality gate and use the rich library for progress bars."
status_authority: "Project maintainer"
status_reference: "Direct maintainer instruction in the 2026-12-06 session: add scripts/do-precheck.py as the project-specific pre-commit quality gate and use the rich library for progress bars."
supersedes: []
superseded_by: []
amends: []
amended_by: []
refines: []
related_adrs:
  - ADR-0004
  - ADR-0018
legacy_ids: []
qualification: "Runner, rich progress, check.sh delegation and documentation added; full gate and failure-path checks executed."
---

# ADR 0019 — One pre-commit quality gate with interactive progress

## 1. Context and problem statement

Before this decision, `scripts/check.sh` was the repository's local and CI gate.
It checked the ADR repository, dependency metadata, formatting, clippy, locked
tests and the release build with a sequence of shell commands. CI invokes it
directly, and the root documentation tells contributors to run it before
committing.

That arrangement had four gaps for a pre-commit quality gate:

1. It had no repository-level credential scan, no shell-syntax check and no
   pending-diff whitespace check, so those defects could reach the remote.
2. Its output was plain and started no visible progress, which made the long
   clippy/test/build phase look stalled on an interactive terminal.
3. A separate Python pre-commit script would duplicate the command list and
   drift from CI unless one definition owned both paths.
4. The Melodee project already demonstrated the useful pattern: one root Python
   gate that runs every required check, with optional `rich` progress on a
   terminal and byte-stable plain output for CI. The maintainer asked for the
   same pattern here, specific to Millscale.

The repository is Linux-first, offline once dependencies are cached, and has no
Python runtime dependency. A development-only progress library is acceptable,
but the gate must still run without it.

## 2. Requirements and decision drivers

| Requirement or constraint | Source/reference | Impact on this decision |
|---|---|---|
| One local pre-commit gate must run every required check before a remote push | Direct maintainer instruction, 2026-12-06 | The runner must own the full gate list and fail fast |
| CI and local pre-commit must not drift | [`scripts/check.sh`](../../scripts/check.sh), [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml) | `check.sh` delegates to the same runner instead of repeating commands |
| Existing required gates must be preserved | [`scripts/check.sh`](../../scripts/check.sh) before this change | ADR, dependency metadata, format, clippy, tests and release build remain mandatory |
| The gate must reject secrets, shell syntax errors and whitespace errors | [`AGENTS.md`](../../AGENTS.md), repository safety rules | Add credential, shell-syntax and pending-diff checks |
| Interactive progress must not change CI logs | Melodee pattern; CI logs are plain text | `rich` is optional and disabled when stdout is not a terminal or `--ci` is set |
| The gate must not require network or personal paths | [`AGENTS.md`](../../AGENTS.md) | All commands are local; scans read repository content only |
| Development dependencies stay minimal | [`AGENTS.md`](../../AGENTS.md) | Only `rich` is added, in `requirements-dev.txt`, and the gate works without it |

## 3. Alternatives considered

| Alternative | Advantages | Disadvantages and risks | Disposition |
|---|---|---|---|
| Keep `scripts/check.sh` as the only gate | No new code or dependency | No credential/shell/whitespace checks; no progress; contributors must remember flags; no shared gate inventory | Rejected |
| Add a separate Python script that repeats the shell gate commands | Rich UI possible without touching `check.sh` | Two command lists drift; a local pass would not prove CI's gate | Rejected |
| Keep `check.sh` as the single command list and have Python shell out to it as one opaque step | No duplication | No per-gate progress; a single spinner for the whole gate; hard to report which gate failed | Rejected |
| Make the Python runner canonical and have `check.sh` delegate to it | One gate list for local and CI; per-gate progress; failure output preserved | `check.sh` becomes a thin wrapper; its old inline commands move into Python | Selected |
| Make `rich` a hard requirement | Simpler code paths | Breaks minimal-dependency expectations and CI environments without the package | Rejected |

## 4. Decision

1. `scripts/do-precheck.py` is the canonical pre-commit quality-gate runner.
   It owns the ordered gate inventory:
   - toolchain (rustc, cargo, rustfmt, clippy);
   - pending-diff whitespace (`git diff --check HEAD`);
   - shell syntax for every tracked or untracked non-ignored `*.sh` (`bash -n`);
   - credential scan over tracked and untracked non-ignored text files;
   - ADR governance (`scripts/adr-check.py`);
   - dependency metadata (`scripts/generate-about-deps.sh --check`);
   - formatting (`cargo fmt --all -- --check`);
   - clippy with warnings denied;
   - locked workspace tests;
   - locked release build of the binaries.
2. `scripts/check.sh` is a thin wrapper that delegates to
   `python3 scripts/do-precheck.py --ci`, so CI and the local pre-commit gate run
   the same inventory with the same commands.
3. The runner stops at the first failing gate, prints the failing command's
   output and exits non-zero. A local partial invocation (`--only`) prints a
   `PARTIAL` verdict and never claims the full gate passed.
4. `rich` supplies interactive progress bars, spinners and a summary table when
   stdout is a terminal. `requirements-dev.txt` pins it. Without `rich`, or when
   `--ci`/`--no-rich` is used, the runner prints a stable plain-text progress log
   and the same verdicts.
5. The credential scan deliberately uses a narrow, high-confidence pattern set
   (private-key blocks, AWS access keys, GitHub/Slack tokens, Google API keys).
   It excludes itself and binary files and never prints matching content.
6. The runner does not replace release qualification, packaging, signing,
   publishing or fuzzing. It is a structural local/CI gate.

## 5. Rationale

Delegating `check.sh` to the Python runner is what makes "the same gate before a
push" true rather than aspirational. A separate Python command list would be
easy to introduce and just as easy to forget when a new gate is added. One list
also gives one place to add the next required check.

The rich UI is deliberately a presentation layer, not a dependency of the
verdict. CI logs stay deterministic and free of escape codes, while a
contributor on a terminal gets a live view of a multi-minute clippy/test/build
run. This mirrors how the Melodee gate degrades to plain text.

The additional hygiene gates are cheap relative to the Rust build and catch
classes of accidental commit that the existing build gate cannot see. A narrow
credential scan avoids the usual failure mode of secret scanning: noisy
patterns that make the gate untrustworthy.

## 6. Binding architectural constraints and invariants

| Constraint ID | Required or prohibited behavior | Verification reference |
|---|---|---|
| ADR-0019-C01 | `scripts/do-precheck.py` MUST be the single ordered gate inventory; `scripts/check.sh` MUST delegate to it and MUST NOT maintain a second command list. | V01, V07 |
| ADR-0019-C02 | Every gate listed in §4 MUST run unless the operator explicitly selects a partial `--only` invocation; a full run MUST include all of them. | V01 |
| ADR-0019-C03 | The runner MUST stop at the first failing gate, print that gate's captured output and exit non-zero; it MUST NOT report a pass after a failure. | V04, V05, V06 |
| ADR-0019-C04 | `rich` MUST be optional. Non-terminal output and `--ci` MUST be plain text with the same verdicts; a missing `rich` MUST NOT fail the gate. | V02, V03 |
| ADR-0019-C05 | The credential scan MUST inspect tracked and untracked non-ignored text files, exclude binary files and itself, use high-confidence patterns, and MUST NOT print matching content. | V05 |
| ADR-0019-C06 | Shell syntax MUST be checked for every tracked or untracked non-ignored `*.sh` file with `bash -n`; a failure MUST include the file and parser output. | V04 |
| ADR-0019-C07 | The pending-diff check MUST reject whitespace errors in staged and unstaged changes before a commit. | V06 |
| ADR-0019-C08 | The runner MUST not add network operations of its own and MUST NOT read personal media, cache, Trash or home-directory content. Cargo may use its normal locked/cached dependency behavior. | Review of commands and scan roots |

## 7. Consequences and trade-offs

### Positive consequences

- A contributor has one command to run before committing.
- Local and CI gate lists cannot drift because `check.sh` delegates.
- Credentials, shell syntax errors and whitespace errors are caught before the
  remote.
- The long Rust phase shows progress on a terminal instead of appearing stalled.
- CI keeps plain, stable output without installing `rich`.
- Failure evidence names the exact gate and command.

### Negative consequences and risks

- `scripts/check.sh` is no longer self-contained; reading it no longer shows the
  command list. Mitigation: the runner is small, lists every command in its
  module docstring, and `--list` prints the inventory.
- The gate now depends on Python 3 and `git` in addition to Cargo. Mitigation:
  both are already required by the ADR validator and repository tooling; the
  runner reports a missing tool clearly.
- The credential scan can produce a false positive on a legitimate fixture.
  Mitigation: patterns are narrow and the output names only the file and
  signature label; a fixture can be reviewed or the pattern refined deliberately.
- The scan reads the first 4 MiB of each text file. A credential later in a very
  large file would be missed; this is a bounded scan, not a forensic audit.
- A failing first gate hides later failures. Mitigation: fix the first failure
  and rerun; this is intentional fail-fast behavior.

### Compatibility and product behavior

This decision changes repository tooling only. It does not change runtime
behavior, file formats, configuration, CLI surface, packaging or release
process. `scripts/check.sh` remains the CI entrypoint and still passes the same
Rust gates; its output format changes from `== ... ==` sections to the runner's
plain progress log. `make` targets in other projects are not affected because
this repository has no root Makefile.

## 8. Security, privacy and data integrity

The new credential scan is the security-relevant part. It reads repository text
files, excludes the script that embeds the signatures, skips NUL-containing
binaries, and reports only file names and signature categories. It never opens
the operator's real home directory, Trash or cache; the scan root is the
repository and the file list comes from `git ls-files`.

The runner executes only repository-local commands and the installed Rust
toolchain. It does not fetch, install, publish or sign anything. Output is
captured per gate, so a failing command's output is visible without a separate
log file. No secret values are added to the repository or printed by the scan.

## 9. Performance, memory and operational implications

The scans and whitespace check are linear over the tracked text files and finish
in well under a second on the reference checkout. The Rust gates dominate: clippy,
tests and the release build take seconds when cached and minutes on a cold
target. The rich UI adds negligible overhead; plain mode allocates captured
output per gate. The runner stores no state between runs and leaves build
artifacts in the normal Cargo target directory.

## 10. Implementation, migration and recovery

Added or changed in this decision:

- [`scripts/do-precheck.py`](../../scripts/do-precheck.py) — the runner.
- [`scripts/check.sh`](../../scripts/check.sh) — delegates to the runner with
  `--ci`.
- [`requirements-dev.txt`](../../requirements-dev.txt) — optional pinned `rich`.
- [`AGENTS.md`](../../AGENTS.md), [`README.md`](../../README.md),
  [`CONTRIBUTING.md`](../../CONTRIBUTING.md) and
  [`.github/pull_request_template.md`](../../.github/pull_request_template.md) —
  contributor instructions and the pre-commit command.
- [`design/adr/README.md`](README.md) — policy note and index entry.
- [`scripts/adr-check.py`](../../scripts/adr-check.py) — recognizes the delegated
  gate integration.

Migration is immediate: `check.sh` continues to be the CI command. Rollback is a
normal revert of this decision and its files; no data or runtime migration is
involved. The old inline `check.sh` commands remain documented in this ADR and in
the runner's module docstring.

## 11. Verification and architectural fitness

| Verification ID | Constraint(s) | Test/check or review method | Expected result | Evidence/status |
|---|---|---|---|---|
| V01 | ADR-0019-C01, C02 | Run `python3 scripts/do-precheck.py --no-rich` on the repository | All ten gates run in order and report PASS | Passed — 10/10 gates, 347 tests, release build |
| V02 | ADR-0019-C04 | Run the same command with output piped and with `--ci` | Plain text, no escape codes, same PASS verdict | Passed — `bash scripts/check.sh` and `--no-rich` both passed |
| V03 | ADR-0019-C04 | Run through a pseudo-terminal with `--only adr` and `rich` installed | Progress bar/spinner and summary table appear; exit 0 | Passed — PTY run rendered the rich table and ✓ marker |
| V04 | ADR-0019-C03, C06 | In a disposable git repository, add `scripts/bad.sh` containing `if then` and run `--only shell-syntax` | Gate fails and prints the file and parser output | Passed — failure reported `scripts/bad.sh` and non-zero exit |
| V05 | ADR-0019-C03, C05 | In a disposable git repository, add a file containing a synthetic AWS key and run `--only secret-scan` | Gate fails, names the file and signature, and prints no key content | Passed — failure named `leak.txt: AWS access key` |
| V06 | ADR-0019-C03, C07 | In a disposable git repository, stage a file with trailing whitespace and run `--only pending-diff` | Gate fails with the whitespace location | Passed — failure reported `diff.txt:1: trailing whitespace` |
| V07 | ADR-0019-C01 | Inspect `scripts/check.sh` and run it | It delegates to `do-precheck.py --ci`; the full gate passes | Passed — `bash scripts/check.sh` exited 0 |
| V08 | ADR-0019-C08 | Review every command and scan root in the runner | Commands are local; scans use repository paths only; no network operation is added | Passed — review; no added network or personal-path access |

The gate's structural checks do not prove that every future check is sufficient;
they prove the current inventory runs and fails closed. Release qualification
remains separate.

## 12. Related decisions and references

| Relationship | Reference | Explanation |
|---|---|---|
| Related | [ADR 0004](0004-performance-safety.md) | The gate preserves the evidence-driven quality and safety expectations that predate this tooling change. |
| Related | [ADR 0018](0018-adr-governance.md) | Establishes the ADR policy that this gate runs and indexes. |
| Requirement | [`AGENTS.md`](../../AGENTS.md) | Coding-agent contract; now names the pre-commit gate and delegation. |
| Requirement | [`CONTRIBUTING.md`](../../CONTRIBUTING.md) | Contributor instructions for the pre-commit command. |
| Evidence | [`scripts/do-precheck.py`](../../scripts/do-precheck.py), [`scripts/check.sh`](../../scripts/check.sh) | The runner and the CI wrapper. |
| Dependency | [`requirements-dev.txt`](../../requirements-dev.txt) | Optional pinned `rich` for interactive progress. |

## 13. Decision authority and lifecycle history

| Date | Event | Authority | Reference / explanation |
|---|---|---|---|
| 2026-12-06 | Proposed | Coding agent | Drafted the single-runner design from the maintainer's request and the Melodee pattern. |
| 2026-12-06 | Accepted | Project maintainer | Direct instruction in the 2026-12-06 session to add `scripts/do-precheck.py` as the project-specific pre-commit gate with `rich` progress. |

## 14. As-built reconstruction and outstanding decisions

This is not an as-built reconstruction. It is a new quality-gate decision.

Outstanding questions, none of which block this gate:

- Whether to add `cargo deny check licenses`/`advisories` to the required gate.
  It is installed on the reference host but not in CI today.
- Whether to add a packaging (`build-deb.sh`/`check-deb.sh`) gate for release
  work. The current gate deliberately stops at the release build.
- Whether CI should install `rich`. It does not need to; plain output is the
  intended CI contract.

The runner is a structural gate. Maintainer and independent review remain
required for release qualification and for judging whether a passing gate is
sufficient evidence for a particular change.
