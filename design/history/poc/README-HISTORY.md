# Historical proof-of-concept record

These documents and textual benchmark results are retained from the uploaded PoC.
They are **historical evidence**, not active specifications or current guarantees.
The early README/PRD/SPEC and video research contain superseded design choices,
incorrect initial claims and old commands. Media-directory names were redacted.
The final media phase is recorded in VIDEO-ENGINE-POC.md. Generated cache binaries
and thumbnails are intentionally absent.

Legacy scripts have moved to `scripts/legacy-poc/`. They are guarded by
`MILLSCALE_LEGACY_BENCH_OK=1` because they can remove benchmark cache data, open GUI
windows and manipulate test processes. The comparison script no longer uses broad
`pkill` calls and refuses existing Nemo/Millscale processes. Review scripts and run
only in an isolated session with freshly generated disposable fixtures/output paths.
Never run fault injection on a personal media directory or shared cache; it mutates
cache files and test fixtures. Do not run as root or globally evict caches.

Old relative links/commands may refer to the original workspace layout. The new
product documents in `docs/` are authoritative proposals; M0 must reverify the data.
