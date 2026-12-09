---
id: ADR-0020
title: "Bzip2 archive extraction through the native archive pipeline"
status: Accepted
record_kind: decision
scope: cross-component
components:
  - archive
  - gui
categories:
  - archive
  - dependencies
  - file-formats
  - extraction-safety
summary: "Add a pure-Rust bzip2 decoder so tar.bz2 archives extract and browse and plain .bz2 files decompress through the existing bounded archive pipeline, without bzip2 creation."
date_recorded: "2026-12-08"
date_proposed: "2026-12-08"
date_accepted: "2026-12-08"
date_rejected: null
date_superseded: null
decision_authority: "Project maintainer"
decision_reference: "Direct maintainer instruction in the 2026-12-08 session: add the ability to untar and unbz2 a file to a directory, and enable the Extract archive command for .bz2 and .tar.bz2 files."
status_authority: "Project maintainer"
status_reference: "Direct maintainer instruction in the 2026-12-08 session: add the ability to untar and unbz2 a file to a directory, and enable the Extract archive command for .bz2 and .tar.bz2 files."
supersedes: []
superseded_by: []
amends:
  - ADR-0010
amended_by: []
refines:
  - ADR-0004
related_adrs:
  - ADR-0010
  - ADR-0017
  - ADR-0018
legacy_ids: []
qualification: "Accepted direction; implemented and verified by the 2026-12-08 pre-commit gate (10/10 gates, 360 tests) and the named archive/ops/app tests. No release, packaging or throughput claim is made."
---

# ADR 0020 — Bzip2 archive extraction through the native archive pipeline

## 1. Context and problem statement

ADR 0010 established the first-party archive engine and deliberately kept the
`zip` crate's bzip2 feature off. The shipped format set is ZIP, TAR, tar.gz and
tar.zst creation/extraction, plus read-only browsing and selective extraction.
A `.tar.bz2` archive and a plain `.bz2` compressed file are currently rejected
as unsupported, and the **Extract archive…** command stays disabled for both.

Users still receive bzip2 data: upstream release tarballs are commonly
`.tar.bz2`, and individual logs or documents are distributed as `.bz2`. The
maintainer asked for both cases to be extracted to a directory through the
existing command, with pure-Rust dependencies and no external `bzip2`/`tar`
process. That changes the accepted format set and the dependency boundary, so a
new decision is required. ADR 0010's provision that bzip2 compression features
"stay off" is the specific provision this record amends.

A plain `.bz2` file has no archive index. "Extract" therefore means decompressing
its single payload into the chosen destination directory, while `.tar.bz2`
means decompressing a TAR stream and extracting its entries. The two cases must
not be conflated: the extension selects the interpretation.

## 2. Requirements and decision drivers

| Requirement or constraint | Source/reference | Impact on this decision |
|---|---|---|
| Add untar and unbz2 extraction to a directory | Direct maintainer instruction, 2026-12-08 | `.tar.bz2` must use the TAR pipeline; plain `.bz2` must produce its single decompressed file |
| Enable **Extract archive…** for `.bz2` and `.tar.bz2` | Direct maintainer instruction, 2026-12-08 | Command availability must distinguish extractable bzip2 files from browsable archives |
| No native C/C++ codec or compression backend, no external process | [`AGENTS.md`](../../AGENTS.md), ADR 0004, ADR 0010 | Select a pure-Rust bzip2 decoder and prove no native backend enters the graph |
| One plan/validate/execute/report pipeline | ADR 0010, [`design/SPEC.md`](../SPEC.md) | Reuse `Plan::extract`, temporary staging, conflict handling, cancellation and undo rather than adding a second write path |
| Extraction is an untrusted-input boundary | ADR 0010, [`design/SPEC.md`](../SPEC.md) | Keep traversal, entry-count, per-entry and total-byte limits; derive and validate the plain `.bz2` output name |
| Formats and capabilities shown in the UI must be honest | [`design/SPEC.md`](../SPEC.md), [`docs/archives.md`](../../docs/archives.md) | Do not advertise browsing for a plain `.bz2`; do not offer bzip2 creation |
| Minimal, audited dependencies | [`AGENTS.md`](../../AGENTS.md), [`THIRD_PARTY.md`](../../THIRD_PARTY.md) | Audit `bzip2` and its pure-Rust backend, update `deny.toml` and third-party notices |

## 3. Alternatives considered

| Alternative | Advantages | Disadvantages and risks | Disposition |
|---|---|---|---|
| Keep bzip2 unsupported | No new dependency or format claim | Does not satisfy the maintainer request; common release tarballs remain unusable | Rejected |
| Shell out to `bzip2`/`tar` | Small code change, handles every variant | External runtime dependency, unsafe argument surface, no shared progress/cancellation, violates ADR 0010 | Rejected |
| Enable the C `bzip2-sys` backend | Mature upstream C implementation | Native C library and build dependency; violates the pure-Rust boundary | Rejected |
| Use `bzip2` 0.6 with its default `libbz2-rs-sys` backend | Pure Rust, maintained rust-lang/Trifecta crate, read and write streams available, no build script in the resolved backend | Adds a new dependency and a bzip2-specific licence (`bzip2-1.0.6`) to the allowlist | Selected |
| Decode only tar.bz2 and leave plain `.bz2` unsupported | Smaller scope | Explicitly fails half of the maintainer request ("unbz2") | Rejected |
| Decode only plain `.bz2` and leave tar.bz2 unsupported | Smaller scope | Explicitly fails half of the maintainer request ("untar"); `.tar.bz2` is the common case | Rejected |
| Treat every `.bz2` as a possible TAR and auto-detect | One command path | Extension is the documented contract; guessing changes failure modes and makes output naming ambiguous | Rejected |
| Add bzip2 creation as well | Symmetric with ZIP/tar.gz/tar.zst | Not requested, expands the encoder surface, and would require new creation UI and tests | Out of scope |

## 4. Decision

1. **Dependency.** Add `bzip2` 0.6 to the workspace and to
   `millscale-archive`, using its default `libbz2-rs-sys` backend. The
   `bzip2-sys` feature MUST remain disabled so no native libbz2 enters the
   build. The `bzip2` crate is MIT/Apache-2.0; `libbz2-rs-sys` is
   `bzip2-1.0.6`, a permissive BSD-style licence added to `deny.toml` and
   recorded in `THIRD_PARTY.md`.
2. **Tar.bz2.** `millscale-archive` accepts `.tar.bz2`, `.tbz2` and `.tbz`
   as bzip2-compressed TAR streams. Whole extraction, listing, bounded entry
   preview and selective extraction use the same TAR parser, safety checks,
   limits and reporting as `.tar`, `.tar.gz` and `.tar.zst`.
3. **Plain `.bz2`.** A file ending in `.bz2` (and not a supported TAR alias) is
   a single compressed payload. Extraction decompresses it into the staged
   destination directory under the source name with the `.bz2` suffix removed,
   with chunked reads, cancellation checks and the existing per-entry/total
   byte bounds. The output name is validated with the same relative-path rules;
   an unsafe or empty derived name is refused.
4. **Public stream boundary.** `millscale_archive::open_tar_stream` opens the
   decompressed TAR stream for the supported TAR family so the GUI listing
   worker uses the archive crate's format selection instead of duplicating
   decoder construction.
5. **Command behaviour.** **Extract archive…** is available for ZIP, TAR,
   tar.gz, tar.zst, tar.bz2 and plain `.bz2` files. **Inspect archive…** is
   available for the TAR family including tar.bz2, but not for a plain `.bz2`,
   which has no entries; the disabled reason points to **Extract archive…**.
   The destination prompt defaults to the archive name with the recognised
   suffix removed.
6. **Unchanged safety and lifecycle.** Extraction still stages in a temporary
   directory and commits by rename through the operation worker. Conflict
   handling, cancellation, undo, symlink/device refusal, entry-count and byte
   limits and completion reporting are unchanged. No archive I/O runs on the UI
   thread.
7. **No bzip2 creation.** No compress-to-bzip2 command, UI or encoder path is
   added. `.tar.bz2` and `.bz2` are extraction/read formats only.

## 5. Rationale

`bzip2` 0.6 is the maintained rust-lang/Trifecta stream crate, and its default
backend is a pure-Rust port of libbz2 with no build script in the resolved
package. Selecting the crate with default features is therefore both the
smallest manifest change and the pure-Rust choice; enabling `bzip2-sys` is the
only way to get the C backend, and the dependency audit must keep that feature
out. The alternative of a shell-out would repeat exactly the runtime and safety
problems ADR 0010 was written to avoid.

Routing tar.bz2 through the existing TAR parser is important because the safety
work is format-independent: traversal checks, non-regular-entry skipping, header
size checks, entry-count limits and temporary staging already exist and are
tested. A second extraction implementation for bzip2 would be a new trust
boundary. Plain `.bz2` is different only in that it has one payload and no
metadata; bounding the decompressed bytes and validating the derived filename is
the whole safety contract.

Separating the extractable set from the browsable set keeps the UI honest. A
plain `.bz2` cannot be listed or selectively extracted because it has no entry
index; showing an empty or fabricated listing would be worse than directing the
user to the extract command.

## 6. Binding architectural constraints and invariants

| Constraint ID | Required or prohibited behavior | Verification reference |
|---|---|---|
| ADR-0020-C01 | The resolved dependency graph MUST use the pure-Rust `libbz2-rs-sys` backend. `bzip2-sys`, native libbz2 and an external bzip2 process MUST NOT be introduced. | V01, V05 |
| ADR-0020-C02 | `.tar.bz2`, `.tbz2` and `.tbz` MUST be treated as TAR streams and MUST use the existing traversal, link/device, entry-count and byte-limit checks and temporary staging. | V02, V06 |
| ADR-0020-C03 | A plain `.bz2` MUST decompress exactly one payload into the staged destination; the derived output name MUST be a safe relative path and the decompressed byte count MUST be bounded with cancellation checks. | V03 |
| ADR-0020-C04 | **Extract archive…** MUST be enabled for ZIP, TAR, tar.gz, tar.zst, tar.bz2 and plain `.bz2`; **Inspect archive…** MUST be enabled for the TAR family including tar.bz2 and MUST remain disabled for plain `.bz2` with an explanatory reason. | V07 |
| ADR-0020-C05 | No bzip2 creation command, encoder path or format-creation claim MAY be added by this decision. | Review of commands, plans and documentation |
| ADR-0020-C06 | The new dependency's licences MUST be recorded in `THIRD_PARTY.md` and accepted by `deny.toml`; no licence gate MAY be weakened beyond the specific `bzip2-1.0.6` allowance. | V01, V04 |
| ADR-0020-C07 | Extraction MUST continue to run on the operation worker with progress, cancellation, conflict handling and undo, and MUST report skipped entries rather than claiming complete success. | V06 |

## 7. Consequences and trade-offs

### Positive consequences

- Common `.tar.bz2` release archives can be browsed and extracted without an
  external tool.
- A plain `.bz2` file can be decompressed through the same destination prompt,
  conflict handling, temporary staging and undo as other archive extraction.
- The format support is visible and consistent in the context menu, palette and
  command availability reasons.
- The dependency stays pure Rust and the existing safety pipeline is reused.

### Negative consequences and risks

- One new direct dependency and one new allowed licence expression.
- bzip2 decompression is slower than gzip or zstd; no throughput parity is
  claimed.
- The plain `.bz2` path adds one single-payload reader that must enforce its own
  bound; the tests cover the limit and cancellation checks.
- `.tbz2`/`.tbz` aliases add extension surface and must stay documented.
- No bzip2 creation means the format support is intentionally asymmetric.

### Compatibility and product behavior

This is an additive format change. Existing ZIP, TAR, tar.gz and tar.zst
behaviour is unchanged. The new extractable command availability broadens what
**Extract archive…** accepts; **Inspect archive…** gains tar.bz2 but still
refuses plain `.bz2`. Configuration, session, cache and journal formats do not
change. No stored data migrates.

## 8. Security, privacy and data integrity

Bzip2 input is untrusted. The dependency is a memory-safe Rust decoder with no
network, filesystem or process access. TAR extraction keeps every existing
boundary: absolute paths, `..`, NUL and platform escapes are rejected;
symlinks, hardlinks, devices and FIFOs are skipped and reported; per-entry and
total uncompressed byte limits apply; output is staged in a private temporary
directory and committed only after success.

The plain `.bz2` output name is derived from the selected file name, not from
untrusted stream content. It is checked by the same relative-path validator, so
a name that normalises to `.`/`..` or contains a separator cannot escape the
destination. Decompression stops at the configured byte cap. Cancellation and
decoder errors remove the temporary tree and leave no partially trusted
destination. No credentials, personal paths or media are involved, and the
decoder writes only beneath the operation's staged destination.

## 9. Performance, memory and operational implications

Bzip2 decoding is CPU-heavy relative to gzip. The parser streams data, the
plain `.bz2` path uses a bounded 64 KiB read buffer, and TAR listing skips entry
bodies without buffering them. No new worker type or concurrency model is
introduced; extraction continues to run on the existing operation worker and
listing on the existing bounded archive-list worker.

No throughput measurement is claimed by this record. The existing archive limits
(`100_000` entries, 64 GiB total, 8 GiB per entry by default) are the hard
bounds, and the completion report continues to show skipped entries.

## 10. Implementation, migration and recovery

Affected crates and files:

- `Cargo.toml` and `crates/millscale-archive/Cargo.toml` — add the workspace
  `bzip2` dependency.
- `crates/millscale-archive/src/lib.rs` — add `open_tar_stream`, the tar.bz2
  branch, single-payload `.bz2` extraction and tests.
- `crates/millscale-gui/src/ops.rs` — list tar.bz2 through the archive crate's
  stream boundary and add extraction tests.
- `crates/millscale-gui/src/app.rs` and `commands.rs` — separate extractable
  and browsable command availability, add prompt default suffixes, update
  descriptions and add command tests.
- `docs/archives.md`, `docs/file-operations.md`, `docs/getting-started.md`,
  `docs/keyboard-shortcuts.md`, `README.md`, `design/PRD.md`,
  `design/SPEC.md`, `design/IMPLEMENTATION.md`,
  `design/development/ACCEPTANCE-MATRIX.md`, `THIRD_PARTY.md`, `deny.toml` and
  `design/adr/README.md` — format, dependency, behaviour and evidence records.
- `crates/millscale-gui/src/about/deps_generated.rs` — regenerated from the
  locked metadata.

There is no data migration or configuration change. Rollback is a normal revert
of the dependency, code and documentation; previously extracted files are
ordinary files and are not tracked by the application.

## 11. Verification and architectural fitness

| Verification ID | Constraint(s) | Test/check or review method | Expected result | Evidence/status |
|---|---|---|---|---|
| V01 | C01, C06 | `cargo tree -e features -p millscale-archive`, `cargo deny check licenses`, and review of the resolved graph | Only `libbz2-rs-sys` backs `bzip2`; no `bzip2-sys`; licence checks pass | Passed — `bzip2 feature "default"` → `libbz2-rs-sys`; `cargo tree -i bzip2-sys` reported no matching package; `cargo deny check licenses` → `licenses ok` |
| V02 | C02 | `millscale-archive` tests creating a synthetic tar.bz2 and extracting and selectively reading it | Entries land correctly; traversal/limit/skip behaviour is shared with TAR | Passed — `tar_bz2_extracts_reads_and_selects_like_other_tar_archives` |
| V03 | C03 | `millscale-archive` tests extracting a plain `.bz2`, including a limit-trigger and an unsafe derived name | Payload is written under the stripped name; over-limit and unsafe names are refused without an escaping file | Passed — `plain_bz2_decompresses_to_its_stripped_name`, `plain_bz2_preserves_a_non_utf8_output_name`, `plain_bz2_is_bounded_cancellable_and_rejects_an_unsafe_name` |
| V04 | C06 | Inspect `THIRD_PARTY.md` and `deny.toml`; run the pre-commit dependency gate | New dependency and licence are recorded; only `bzip2-1.0.6` is added | Passed — `THIRD_PARTY.md` "Bzip2 extraction dependency" and `deny.toml`; dependency-metadata gate current |
| V05 | C01 | Review the bzip2 features and resolved `Cargo.lock`; reject `bzip2-sys` | No native bzip2 package or build script in the graph | Passed — resolved graph contains `bzip2 0.6.0` and `libbz2-rs-sys 0.2.2` only |
| V06 | C02, C07 | `ops::tests` extraction tests and the operation worker path | Staged extraction, conflict handling, cancellation and undo remain in force | Passed — `tar_bz2_and_plain_bz2_extract_through_the_operation_pipeline`; full locked tests 360 passed |
| V07 | C04 | `app::tests` command-availability tests for `.bz2`, `.tar.bz2` and unrelated names | Extract is enabled where required; Inspect is enabled for tar.bz2 and disabled for plain `.bz2` with a reason | Passed — `extract_archive_accepts_bzip2_names_and_keeps_browsing_entry_indexed` |

The final evidence is recorded in
[`ACCEPTANCE-MATRIX.md`](../development/ACCEPTANCE-MATRIX.md) as `ARCH-2` and in
the changed test names. A passing local gate does not replace independent review
or release qualification.

## 12. Related decisions and references

| Relationship | Reference | Explanation |
|---|---|---|
| Amends | [ADR 0010](0010-native-archive-engine.md) | Replaces only the provision that bzip2 features stay off and that the shipped set is limited to ZIP/TAR/tar.gz/tar.zst; all other archive-engine constraints remain binding. |
| Refines | [ADR 0004](0004-performance-safety.md) | Extraction safety and bounded resource use remain mandatory. |
| Related | [ADR 0017](0017-operation-journal-and-redo.md) | Extraction remains undoable by removing only the created paths. |
| Related | [ADR 0018](0018-adr-governance.md) | This record follows the mandatory ADR format and index policy. |
| Requirement | [`design/PRD.md`](../PRD.md), [`design/SPEC.md`](../SPEC.md) | R18 and the archive contract are updated for bzip2 extraction. |
| Evidence | [`design/development/ACCEPTANCE-MATRIX.md`](../development/ACCEPTANCE-MATRIX.md) | `ARCH-2` records the executed verification. |
| Dependency | [`THIRD_PARTY.md`](../../THIRD_PARTY.md), [`deny.toml`](../../deny.toml) | bzip2 and libbz2-rs-sys licence/feature audit. |

## 13. Decision authority and lifecycle history

| Date | Event | Authority | Reference / explanation |
|---|---|---|---|
| 2026-12-08 | Proposed | Coding agent | Drafted after the maintainer requested untar/unbz2 extraction and Extract archive enablement. |
| 2026-12-08 | Accepted | Project maintainer | Direct instruction in the 2026-12-08 session to add the ability to untar and unbz2 a file to a directory and enable the Extract archive command for `.bz2` and `.tar.bz2` files. |

## 14. As-built reconstruction and outstanding decisions

This is not an as-built reconstruction. It is a new decision amending ADR 0010.

Outstanding follow-ups, none of which block this change:

- Whether to offer bzip2 creation later. It is deliberately out of scope here.
- Whether to add a dedicated fuzz target for bzip2 payloads. The existing
  archive fuzz target now includes `tar.bz2` and `bz2` extensions, but a
  bzip2-specific campaign was not run by this change.
- Whether `.tbz2`/`.tbz` should remain aliases. They are accepted for parity with
  the existing `.tgz`/`.tzst` aliases.
