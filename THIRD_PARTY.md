# Dependency and fixture provenance

First-party code is licensed MIT; the canonical text is [LICENSE](LICENSE). The
maintainer must confirm ownership and licensing before publication. No first-party
Apache-2.0 license text is supplied and none is claimed.
Cargo.lock remains the authoritative dependency resolution. The earlier PoC reports
pure-Rust video dependencies `oxideav-h264`, `oxideav-core`, `oxideav-mkv`,
`oxideav-avi`, `oxideav-mp4`, `oxideav-h265`, `oxideav-mpeg4video` (all MIT),
`wmv-decoder` (MPL-2.0, video-only), `jpeg-decoder` (MIT, built without its optional
Rayon feature so a decoder worker cannot fail thread-pool creation under OS limits)
and `fast_image_resize`; verify exact versions, feature graph, licenses, build scripts
and source provenance in M0. MPL-2.0 may require making covered source files and
modifications available on distribution; obtain appropriate notices and review actual
redistribution obligations. Do not assume Rust translations of C libraries are free
of the original license. Native system interfaces/toolchain are distinct from codec
FFI. No FFmpeg runtime dependencies are authorized.

The media fixtures in `crates/millscale-media/fixtures/` were described by the PoC as
synthetic FFmpeg-generated clips and reference PPMs. Exact generation commands and
rights were not independently verified. Preserve for private reproducible testing;
confirm provenance before public distribution, or regenerate equivalent legal assets
and rebaseline the correctness tests with matching frame timestamps. A reference
scaled from our own decoded output tests resizing, not independent decode correctness.

M0 audit commands (run with the Rust toolchain installed):

```bash
cargo tree --locked --workspace -e features
cargo metadata --locked --format-version 1
cargo tree --locked -p millscale-media
```

Audit transitive packages and build scripts, not merely direct dependency names.
Record actual dependency/license inventory and required notices before release.

## Vendored `wmv-decoder` safety patch

`wmv-decoder 0.2.0` (MPL-2.0) is vendored at `vendor/wmv-decoder` and selected
through `[patch.crates-io]`. The upstream algorithm and tables are unchanged. The
only modifications are bounds checks in `src/asf.rs` for container-declared
allocation sizes that upstream trusted:

| Field | Limit |
|---|---|
| ASF packet size (`max/min_pktsize`) | ≤ 16 MiB, non-zero |
| Video/audio extradata (`fmt_data_size`, `cb_size`) | ≤ 1 MiB |
| Reassembled media object (`packet_obj_size`) | ≤ 8 MiB |

Rationale: a fuzz-discovered malformed ASF packet declared a ~2.3 GiB media
object; upstream called `Vec::resize` before any check and the process aborted on
allocation failure. The bounds turn that into a normal decode error. The vendored
copy's MPL-2.0 text is included at `vendor/wmv-decoder/LICENSE`; the full patched
source is in this repository, satisfying source-availability obligations. This
should be offered upstream and removed once a fixed release is available. The
decoder can still panic on malformed bitstreams (for example WMV2 IDCT arithmetic
overflow); those panics are contained at the Millscale decode boundary and
covered by regression fixtures.

## Session 02 format fixtures

These synthetic FFmpeg outputs were added for the Session 02 format tests and UI
captures. They contain only generated test patterns (no personal media) and are
committed so the correctness tests need no FFmpeg at run time:

```bash
ffmpeg -f lavfi -i testsrc2=size=320x180:rate=15:duration=1 -an -c:v libx264 -pix_fmt yuv420p mkv_h264_320x180_1s.mkv
ffmpeg -f lavfi -i testsrc2=size=320x180:rate=15:duration=1 -an -c:v libx264 -pix_fmt yuv420p avi_h264_320x180_1s.avi
ffmpeg -f lavfi -i testsrc2=size=320x180:rate=15:duration=1 -an -c:v mpeg4  -pix_fmt yuv420p avi_mpeg4_320x180_1s.avi
ffmpeg -f lavfi -i testsrc2=size=320x180:rate=15:duration=1 -an -c:v mjpeg  -pix_fmt yuvj420p avi_mjpeg_320x180_1s.avi
ffmpeg -f lavfi -i testsrc2=size=320x180:rate=15:duration=1 -an -c:v libx265 -pix_fmt yuv420p -tag:v hvc1 mp4_hevc_320x180_1s.mp4
```

The original WMV1/oversized-object fuzz fixture declared FourCC `WMV1`; because
WMV1 is now refused before packet parsing, the fixture was rewritten to declare
`WMV2` so the ASF allocation-bound regression still exercises the vendored parser.
Its SHA-256 prefix is `e9076e5b999ebbc0`.

## Fuzz-generated regression fixtures

`crates/millscale-media/fixtures/asf_oversized_object.wmv` and
`asf_wmv2_idct_panic.wmv` are minimized/sanitized mutations of the synthetic
FFmpeg-generated fixture, retained solely to keep the bounds and panic-containment
tests honest. They contain no personal data. Generate them again from the
synthetic seed; do not substitute user files.

## Session 05 dependency and fixture notes

- Workspace packages are marked `publish = false`; path dependencies are pinned by
  `Cargo.lock`. `cargo deny check` allows wildcard workspace paths only for these
  private packages.
- `RUSTSEC-2026-0192` (`ttf-parser` unmaintained via `fontdue`) is an explicit,
  documented exception in `deny.toml`: no maintained pure-Rust drop-in provides the
  same API, and only locally supplied font files are parsed. Re-review when
  `fontdue` changes its parser dependency or when text rendering is replaced.
- Session 05's larger synthetic corpus is generated, not redistributed:
  96 MP4/H.264 files at 160×90–1280×720, an 18-file MP4/HEVC/MKV/AVI/WMV matrix,
  8,000 generated photo copies, and 1M empty directory entries. Commands and
  counts are recorded in `design/development/SESSION-05.md`; no personal media is
  used. WMV1 remains explicitly unsupported; WMV3/VC-1 remain unverified because
  no legally distributable sample was available.

## Session 07 archive dependencies

These crates were added for first-party ZIP/TAR/tar.gz/tar.zst operations. They are
pure Rust at the application boundary; no external `zip`, `tar`, `gzip`, `zstd`,
FFmpeg or native archive library is invoked at runtime.

| Crate | Use | License/feature note |
|---|---|---|
| `zip` | ZIP read/write | MIT; default features disabled; `deflate-flate2-zlib-rs` selected to avoid native zlib |
| `tar` | TAR reader/writer | MIT/Apache-2.0; pure Rust |
| `flate2` | gzip/deflate | MIT/Apache-2.0; `rust_backend` only |
| `ruzstd` | Zstandard read/write | MIT; pure Rust |

`cargo deny check` passes after the addition. The archive implementation enforces
traversal, link, entry-count, per-entry and total-size bounds; see
`design/development/SESSION-07.md`.

## Viewer dependencies (2026-11-29)

- `serde_json` (MIT OR Apache-2.0): bounded JSON parsing for the tree/formatted
  viewer and JSONL validation. No preserve-order/arbitrary-precision features;
  parser recursion follows serde_json's default limit.
- `mermaid-text` (MIT): pure-Rust Mermaid-to-Unicode layout for Markdown fences
  and standalone `.mmd` files. It has no filesystem/network access. Its
  transitive `chrono` dependency is unmaintained (RUSTSEC-2026-0543) and is used
  only for Gantt date arithmetic; this is a documented exception in `deny.toml`,
  not a vulnerability waiver. Viewer input is bounded to 512 KiB. Revisit if a
  maintained text renderer becomes available.
