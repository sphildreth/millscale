# Import notes and verification record

This is a curated starting repository derived from the supplied `millscale-poc.zip`,
not a new greenfield implementation and not a production release. Original Git history
was not included in the ZIP. No remote repository was created and no tag was made.

## Imported

- All seven code components, root Cargo manifest and lockfile; existing versions unchanged.
- Seven small media test assets (three clips and four PPM references) reported as
  synthetic by the PoC. They are retained for tests, subject to provenance review.
- Historical eight design/benchmark docs plus README, text/JSON benchmark results,
  upstream patch, and guarded legacy scripts. Personal media-directory paths redacted.

## New or changed

- Active product README, PRD, SPEC, IMPLEMENTATION, ROADMAP, PERFORMANCE, five ADRs,
  coding-agent contract, dependency/fixture notices, standard license texts, Git
  ignore rules, CI checks and a local verification script.
- The only Rust source change is replacing personal hard-coded font directories with
  XDG_DATA_HOME/HOME-based lookup in gfx.rs. No performance-sensitive algorithm rewrite.
- Legacy scripts moved and gated; broad `pkill` removed from the comparison script.
- No generated thumbnail caches, build output or personal media were copied. Historical
  benchmarks retained only as text/JSON. See SHA256 source manifest for import traceability.

## Known source findings at import

1. `DiskCache::clear()` recursively removes child directories in the selected cache
   path; `sweep()` traverses shard directories and may delete files. Path ownership,
   symlink handling, cache namespace, exclusive temp writes and deletion safety need
   P0 hardening. Use --no-cache or a new disposable directory; never --clear-cache
   against existing paths. Cache index is keyed by path hash, not full dimensions;
   check collision/multi-size accounting. Duration field is outside the current header
   CRC range. These are static inspection findings, not reproduced exploits.
2. `App` and telemetry use fixed two-element arrays, despite the product requirement
   for future flexible panes. Refactor stable IDs first, not the renderer.
3. `asf_wmv.rs` still linearly decodes up to 2,000 frames. Long WMV files fail the
   budget; ASF index seeking is mandatory M1 work. MKV/AVI/HEVC/WMV1/WMV3/VC-1 are
   not demonstrated runtime support. Fragmented MP4 is explicitly unsupported.
4. Resource admission uses an estimate; it is not an enforced hard allocation budget.
   The release profile aborts on panic. Fuzzing and decoder containment are pending.
5. Startup font/cache work and /proc telemetry need a UI-thread audit. Raw syscall ABI
   is x86_64-specific. Unknown file types, non-UTF-8 names and size/date sorting require
   verification. The copy primitives have not been certified for destructive use.
6. Historical comparison scripts were not appropriate for everyday sessions; the
   legacy tools remain guarded. Use synthetic fixtures only for fault tests.

### Current disposition (Sessions 01–03)

This is not a current defect list. The evidence and exact measurements are in
[`development/SESSION-01.md`](development/SESSION-01.md),
[`development/SESSION-02.md`](development/SESSION-02.md) and
[`development/SESSION-03.md`](development/SESSION-03.md).

1. **Resolved by MS-010.** Ownership marker, symlink/foreign-directory refusal,
   scoped clearing, unique atomic writes, header-first bounded reads, header CRC
   coverage, frame-position cache keys and device/inode identity are implemented and
   tested. The 64-bit path-hash collision remains mitigated, not adversarial.
2. **Partially resolved by MS-030.** Pane state now uses stable `PaneId`/`TabId`
   vectors and supports one to four panes. A two-element telemetry array remains.
3. **Resolved for the supported paths.** ASF random access is bounded and indexed
   where the file provides a Simple Index. MKV, AVI, HEVC and AVI/MJPEG were added;
   WMV1 is explicitly refused; WMV3/VC-1 decoders are routed but untested; fragmented
   MP4 remains explicitly unsupported.
4. **Partially resolved by ADR 0006.** Decodes run in isolated worker processes with
   kernel limits, deadlines and crash/hang recovery, and the release profile uses
   `panic=unwind`. The machine-wide aggregate memory ceiling (MS-108) remains open;
   scheduler memory permits are still estimates.
5. **Partially addressed.** Raw syscalls remain x86_64-specific and startup font,
   mount and cache work still needs the full UI-thread audit recorded as MS-032.
   Raw-byte identity and filter/selection tests exist, but unknown metadata and
   global size/date sorting still lack end-to-end evidence. Destructive copy
   primitives remain uncertified and unavailable.
6. **Resolved.** Legacy scripts are moved and guarded; they are not part of the
   application or CI gate.

## Verification performed during preparation

- Inspected archive entries, manifests, source layout, selected code, benchmark docs,
  fixture names, test definitions and path references.
- Preserved Cargo.lock; did not fetch packages or change dependency versions.
- Checked text redactions, shell syntax, ZIP integrity and included-file manifest.
- **Not compiled or executed:** the preparation environment does not have Cargo/Rustc
  installed. No GUI run, benchmark reproduction, CI run, full security review or
  exhaustive dependency/license audit was performed. The font portability change and
  CI must be validated in M0 on Fedora. No claim of release readiness.

## Proposed import commands

From an existing empty GitHub clone, copy the contents of the extracted `millscale/`
folder (including dotfiles). Review `git status`, run `./scripts/check.sh`, then commit
with `git add -A && git commit -m "Import Millscale PoC and product foundation"`.
Push only after the owner confirms provenance and reviews the changes. Tag v0.0.1 only
after M0 passes; start M1 in a separate branch/PR. Do not use this ZIP as a Git history
replacement if an original valuable history is later recovered.
