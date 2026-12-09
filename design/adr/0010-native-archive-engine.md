# ADR 0010 — Native archive engine and dependency boundary

- Status: accepted for ZIP/TAR/tar.gz/tar.zst create/extract (Session 07); browsing without extraction remains; bzip2 extraction and tar.bz2 browsing amended by ADR 0020 (2026-12-08)
- Date: 2026-11-28
- Related: R18, MS-201, MS-204, THIRD_PARTY.md, ADR 0001, ADR 0004, ADR 0020
- Amended by: [ADR 0020](0020-bzip2-archive-extraction.md) — replaces only the "bzip2 stays off" provision and adds tar.bz2/plain .bz2 extraction
- Supersedes: none

## Context

Millscale has no archive support. The requirement asks for ZIP and TAR creation,
extraction and browsing, including tar.gz and tar.zst, integrated with the existing
file-operation architecture: asynchronous execution, progress, cancellation, conflict
resolution and protection against traversal, symlink escapes, overwrites and
resource exhaustion.

The project contract forbids native C/C++ codec libraries, FFI codec wrappers,
external thumbnailers and an FFmpeg runtime, and requires minimal justified
dependencies. Compression is not video decoding, but silently adding a C zstd or
zlib backend would violate the spirit of the dependency rule and make the build
story worse. Extraction is also a write path, so it may not bypass the M3 safety
model just because the destination is "inside" an archive.

## Decision

1. **Pure-Rust libraries only, selected by audit.** Candidate crates are `zip`
   (ZIP), `tar` (TAR), `flate2` with its Rust backend (gzip/deflate) and `ruzstd`
   (Zstandard). Features are chosen explicitly so no default feature pulls a native
   backend, a system library or an unexpected build script. `zip` compression
   features unrelated to the target set (bzip2, lzma, xz, deflate64 writing) stay
   off. If an audited pure-Rust encoder cannot deliver tar.zst creation within the
   resource gates, MS-204 ships tar.zst extraction only and reports the limitation;
   it does not swap in the C `zstd` crate.
2. **One operation pipeline.** Archive create/extract/list run through MS-201's
   plan → validate → execute → report model, with explicit conflict policy,
   cancellation and a final summary that includes skipped and failed entries.
   Extraction does not get a second ad-hoc write path.
3. **Extraction is an untrusted-input boundary.**
   - Reject absolute paths, `..` components, NUL, empty names, platform escape
     forms and names that normalise outside the destination.
   - Do not create device nodes, FIFOs or sockets. Do not restore setuid/setgid
     bits. Preserve ordinary permissions/mtime only where safe and configured.
   - Symlinks and hardlinks are validated before creation; links whose target
     escapes the extraction root are refused. A conservative default refuses link
     entries entirely until an explicit tested policy allows safe internal links.
   - Bound entry count, per-entry size, total uncompressed bytes, compression
     ratio, path depth and wall-clock time. Limits are reported when hit; a
     "successful" extraction that skipped entries is never reported as complete.
4. **No partial trust.** Each output is written to a unique temporary path and
   committed by rename after validation, or the whole extraction is staged in a
   private temporary directory and atomically moved into place where the platform
   semantics allow. Cancellation, ENOSPC, permission errors and decoder failures
   leave no partially trusted destination. Temporary state is cleaned up.
5. **Browsing without extraction.** Listing reads the ZIP central directory or TAR
   index with bounded reads and bounded memory, then exposes a virtual listing.
   It never extracts to a temporary directory just to show names. Archive contents
   are not treated as a browsable filesystem for file operations until the
   corresponding extraction/copy action is designed.
6. **Concurrency and resources.** No archive I/O on the UI thread. Jobs are
   cancellable, respect the global scheduler's queue/byte limits and do not use
   decoder worker processes (they are filesystem operations, not media decodes).
   Progress is measured in bytes/entries and can be throttled.
7. **Provenance.** Fixtures are synthetic and redistributable. The dependency
   audit records versions, features, licenses, build scripts and native-code checks
   in `THIRD_PARTY.md`; `deny.toml` is updated before merge. Cargo.lock stays
   authoritative.

## Consequences

- Archive support adds a meaningful dependency surface. That is why it is gated on
  an explicit audit and a separate backlog item, not folded into "misc commands".
- Pure-Rust zstd compression may be slower than libzstd. The acceptance evidence
  reports measured throughput rather than assuming parity.
- The conservative symlink policy reduces convenience for legitimate archives but
  removes the classic extraction escape. A later, tested opt-in can relax it.
- The same pipeline serves "extract here", "extract to new directory" and "extract
  to…"; only the destination selection differs.
- Archive browsing does not imply mounting archives or watching changes inside
  them.

## Alternatives rejected

- **Shell out to `unzip`/`tar`/`7z`:** external runtime dependency, unsafe argument
  surface, inconsistent progress/cancellation and no portable error model.
- **Link system `libzstd`/`libz`:** violates the native-library boundary and
  complicates packaging.
- **Extract into a cache directory and browse that:** writes untrusted content to a
  disposable location, bypasses conflict handling and can exhaust disk silently.
- **Allow `..` normalisation with a warning:** one missed case escapes the
  destination; refusal is safer.
- **Use a general archive/plugin framework:** unnecessary abstraction and a plugin
  runtime the product explicitly does not need.

## Verification

- Traversal/escape fixtures: `../`, absolute, `C:\`, NUL, encoded separators,
  symlink-to-outside, hardlink-to-outside, device/FIFO, nested directories.
- Bomb fixtures: high ratio, huge declared size, excessive entry count, deep paths;
  assert limits trigger before unbounded allocation/write and are reported.
- Lifecycle: cancel during create/extract, ENOSPC, read-only destination, existing
  files under each conflict decision, success summary with skipped/failed counts.
- Browsing: corrupt central directory/index, truncated archive, unsupported
  compression method; bounded memory and no UI-thread I/O.
- Dependency: `cargo tree -e features`, license and build-script review recorded in
  THIRD_PARTY.md; `cargo deny check` passes.
- Measured create/extract throughput, peak RSS and cancellation latency on a
  synthetic multi-GB tree (cold cache), reported as measured, not estimated.

## Addendum — read-only browsing and selective extraction (2026-12-06)

The archive engine now also supports a read-only browser. It reuses the same
parser and safety rules:

- `read_entry` reopens the archive, reads only one entry and truncates at a
  caller-supplied byte cap; images are decoded in the worker with strict
  dimension and allocation limits.
- `extract_selected` takes an explicit entry-index allowlist, validates each
  selected path with `safe_relative_path`, skips links/devices/FIFOs, applies
  the same entry/size/total limits and returns the created paths so undo can
  remove only what the operation created.
- The app captures archive size and modification time when listing. Preview and
  selective extraction refuse a changed archive instead of applying stale entry
  indices.
- Browsing never writes to the archive and never extracts the whole archive to
  answer a preview.
