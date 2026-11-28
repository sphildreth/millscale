# Pure-Rust video thumbnail engine — first working results

**Status:** working prototypes, no FFmpeg/C in the runtime, nothing integrated into
the GUI. Two standalone executables in `/tmp` (see §6) prove the approach on real
files.

**Correction to `VIDEO-RESEARCH.md`:** that document claimed no pure-Rust WMV/VC-1
decoder exists. That was wrong — it came from keyword searches scoped to the
OxideAV ecosystem, not an exhaustive crates.io check. `wmv-decoder` 0.2.0
(published 2026-10-08, MPL-2.0, 27,259 LOC, `github.com/xmoezzz/siglus_rs`) exists
and works for WMV2. `wedeo` 0.2.0 also exists. The earlier conclusion is withdrawn.

---

## 1. What works today

### 1.1 MP4 + H.264, pure Rust — `oxideav-mp4` + `oxideav-h264`

Tested on a real 1080p file from `/path/to/video-corpus-b` (624 MB):

| phase | ms |
|---|---|
| container open / parse | 24.4 |
| keyframe lookup (`seek_to`) | **0.07** |
| packet read | 0.06 |
| decode one keyframe (I-slice, `reconstruct_slice` + `NoRefs`) | 88.6 |
| YUV420 → RGB (scalar) | 11.9 |
| resize to 160×90 (`fast_image_resize`, SIMD) | 1.4 |
| **total** | **126.4** |

Seeking works. `Demuxer::seek_to(stream_index, pts)` exists and lands on the
keyframe at/after the target in 70 µs — the earlier claim that OxideAV has no
seeking was confusion with `yscv-video` and is withdrawn.

**Bug found and fixed in our integration:** decoded pictures are macroblock-aligned
(1080 lines occupy 68 MBs = 1088 rows). Allocating the *cropped* size makes
OxideAV's deblocker index one row past the plane
(`range start index 2075036 out of range for slice of length 2073600`). Allocate
`pic_width_in_mbs()*16 × ceil(h/16)*16` and crop on read.

### 1.2 WMV2, pure Rust — `wmv-decoder` 0.2.0

Full pipeline: ASF parse → decode → YUV → resize → PPM.

| file | resolution | open | decode | yuv→rgb | resize |
|---|---|---|---|---|---|
| `t_wmv2_1280x720.wmv` | 1280×720, 20 s | 4.8 ms | 333 ms (97 frames) | 4.6 ms | 1.8 ms |
| `t_wmv2_640x360.wmv` | 640×360, 10 s | 2.1 ms | 45 ms (49 frames) | 1.2 ms | 0.5 ms |

### 1.3 Correctness against the reference oracle

Full-resolution PSNR against `ffmpeg -ss 3.2 -frames:v 1` on the same frame:

| colour matrix used | PSNR |
|---|---|
| BT.709 (crate's `for_unspecified_source` heuristic for ≥576 lines) | 24.49 dB |
| **BT.601** | **48.95 dB** |

The decoder is correct; the *policy* was wrong. WMV files almost always leave
`color_space` unspecified, and the de-facto convention (which ffmpeg follows) is
BT.601 regardless of height. A 24 dB error is a visible colour shift on saturated
content — exactly the kind of defect that only shows up against an oracle. Our
converter now uses BT.601 when the stream does not declare a matrix.

Frame alignment was confirmed independently: sweeping the reference timestamp gave
15.4 / 15.6 / 17.3 / **24.5** / 15.7 / 15.3 dB at 3.00…3.32 s, so 3.20 s is
unambiguously the same frame.

## 2. What does not work, precisely

| Gap | Evidence | Nature |
|---|---|---|
| **WMV1** | ASF reader selects the stream (`FourCC WMV1` is accepted), then frame 4 fails: `Invalid data: WMV2: tcoeff VLC underrun` | WMV1 is routed into the WMV2 decode path. The container accepts it; the decoder cannot decode it. |
| **ASF keyframe seeking** | 97 frames decoded sequentially to reach 3.2 s of a 20 s clip | ASF packet access is sequential only. A 1-hour WMV would need ~17,000 frame decodes. |
| **WMV3 / WVC1** | `Wmv3Decoder` and `Wvc1Decoder` exist and are public | **Untested** — this ffmpeg build has no WMV3/VC-1 *encoder*, so no fixture could be generated. Needs a real sample. |
| **H.264 decode speed** | 88.6 ms per 1080p keyframe | OxideAV is ~2× slower than the FFmpeg reference (43–72 ms). Needs profiling before it is a problem. |

## 3. Dependency audit (the requirement that matters)

`cargo tree` for the video-only build:

```
wthumb
├── fast_image_resize 5.5  (cfg-if, document-features, num-traits, thiserror)
└── wmv-decoder 0.2.0      (byteorder, log, thiserror)
```

- **9 crates total**, all pure Rust.
- **No `-sys` crate, no `links =` key, no `cc`/`bindgen` build dependency.**
- **No `.c`, `.cpp`, `.h` or `.m` file in any dependency source.**
- `wmv-decoder`'s own `ffi.rs` is a C ABI it *exports* (behind a feature), not an
  FFI dependency. `video-only` disables audio and the wgpu/cpal desktop binaries.

Licensing: `wmv-decoder` is **MPL-2.0** (file-level copyleft — modifications to its
files must be published, but it can be combined with our MIT/Apache code).
`oxideav-*` is MIT. Both are compatible with a closed or open MillScale; the MPL
file-level obligation is the one to track.

## 4. Effort estimates for the remaining gaps

| Work | Approach | Estimate |
|---|---|---|
| ASF random access | Parse the File Properties object for `packet_size`, then either the Simple Index object (`0x33000800…`) or binary-search packet send-times and scan forward for the key-frame flag. Both are spec work, no reference code needed. | **2–4 days** |
| WMV1 decode | The crate already contains MSMPEG-4 tables (`na_msmpeg4_*`). WMV1 is H.263-style intra + MPEG-4-v2 motion; needs a real decode path and its own VLC tables. Contribute upstream. | **1–2 weeks** |
| WMV3/WVC1 verification | Obtain licensed sample files, run the existing decoders, compare against ffmpeg like WMV2. | **1–2 days** |
| H.264 decode speed | Profile `reconstruct_slice`/deblock; OxideAV already has a `simd` module. Target: match FFmpeg's 43–72 ms. | **3–5 days** |
| Thumbnail policy | Representative-frame selection beyond "first keyframe ≥15 %": score candidates by decode size/variance, avoid black/title frames. | **2–3 days** |

## 5. What this proves

1. The pure-Rust path is **not blocked on FFmpeg** for MP4/H.264 (already working,
   with O(1) seeking) or WMV2 (working and verified at 48.95 dB).
2. The remaining work is **ordinary format engineering**, not a research problem:
   ASF indexing, one missing codec path, and performance tuning.
3. The correctness method works: an oracle comparison caught a 24 dB colour error
   and a frame-alignment question that no amount of "it looks fine" would have
   found.

## 6. Reproducing

```bash
# MP4/H.264 — pure Rust, on the real corpus
cd /tmp/vthumb && cargo run --release -- <file.mp4>

# WMV2 — pure Rust, with a reference comparison
cd /tmp/wthumb && cargo run --release -- <file.wmv> out.ppm 15
ffmpeg -ss 3.2 -i <file.wmv> -frames:v 1 ref.png
ffmpeg -i out.ppm -i ref.png -lavfi psnr -f null -
```

Fixtures were generated with ffmpeg (`-c:v wmv1`, `-c:v wmv2`, `-c:v libx264`,
`-c:v libx265`) purely as test inputs; nothing in the pipeline calls ffmpeg.

---

# Phase 2 — `crates/millscale-media`

The prototypes now live in the repository as a library crate with a benchmark
binary, an inventory binary and automated correctness tests.

```
crates/millscale-media/
  src/lib.rs          public API: thumbnail(), ThumbParams, Container sniffing
  src/mp4_h264.rs     MP4 + H.264 via OxideAV (seek → one keyframe → planes)
  src/asf_wmv.rs      ASF/WMV via wmv-decoder (bounded sequential for now)
  src/color.rs        YUV→RGB with explicit matrix/range policy
  src/resize.rs       SIMD plane scaling + aspect fit
  src/inventory.rs    header-only metadata probe
  src/metrics.rs      phase timings, physical I/O, CPU, RSS
  src/bin/            media-thumb, media-bench, media-inventory
  tests/correctness.rs 10 automated gates
  fixtures/           3 clips + 4 committed reference PPMs
```

## Automated gates (all passing)

| Test | Gate |
|---|---|
| `mp4_h264_decode_matches_reference` | native-res PSNR ≥ 45 dB (measured **51.13 dB**) |
| `wmv2_decode_matches_reference` | native-res PSNR ≥ 45 dB (measured **51.67 dB**) |
| `thumbnail_pipeline_is_sane` | thumbnail PSNR ≥ 24 dB after scaling |
| `malformed_input_fails_cleanly` | 6 malformed/truncated inputs error, never panic |
| `wmv_sequential_decode_is_bounded` | refuses, never unbounded |
| `inventory_reports_metadata_without_decoding` | dims/codec/duration correct |
| `container_sniffing`, `color_matrix_policy_is_documented`, `wmv1_is_a_known_gap` | unit-level |

No test needs ffmpeg, a native library or the network: references are committed PPMs.

## Real corpus, all 97 files

Inventory (header-only, read-only, **4.5 s for 243 GB**):

| | |
|---|---|
| parsed | **93** |
| failed | **4** (3 MP4s + 1 AVI) |
| container / codec | 100 % MP4 / H.264 |
| resolutions | 72×1080p, 13×720p, 3×2160p, 3×540p, 2×544p |
| duration | 10 min … **320 min**, median 64 min |

**93/93 parsed files produced a thumbnail**, one decoded frame each:

| metric | p50 | p95 | p99 | max |
|---|---|---|---|---|
| total | **83.3 ms** | 190.5 ms | 281.5 ms | 349.6 ms |
| container open/parse | 26.1 ms | **115.1 ms** | — | 295.7 ms |
| keyframe seek | 0.13 ms | 0.50 ms | — | 1.29 ms |
| decode 1 frame | 48.8 ms | 98.4 ms | — | 210.6 ms |
| scale + colour | **0.67 ms** | 0.85 ms | — | 3.55 ms |
| bytes read | 360 KiB | 3.9 MiB | — | 10.4 MiB |

Peak RSS 68 MiB, CPU 91 % of one core, wall 8.7 s for the whole corpus.

**Frames decoded per file: exactly 1.** The invariant holds on real data.

## Performance experiment: scale YUV before converting

The original pipeline converted 1920×1080 to RGB and then scaled: **11.9 ms**.
Scaling the Y, Cb and Cr planes to 160×90 first and converting once: **0.67 ms**.
An 18× reduction on the dominant non-decode cost, with no correctness loss
(native-res PSNR unchanged at 51 dB).

## Profile shift

After that change the bottleneck moved. At p95, **container parsing (115 ms) now
costs more than decoding (98 ms)**. That is the next optimization target: lazy
`moov` metadata, positional reads, and skipping sample-table materialization for
tracks we do not need.

## New finding: parser rejects 3 valid files

`oxideav-mp4` fails with `truncated box header` on three files that ffprobe reads
without complaint. Their top-level structure is ordinary:

```
ftyp | moov | free(8) | mdat(1.14 GB)
ftyp | free(965 KB) | free(8) | mdat(1.49 GB) | mdat(31 B) | moov(at end)
ftyp | moov | mdat(1.45 GB)
```

So the rejection is inside `moov` parsing, not the top-level scan. This is a
robustness bug to fix upstream (or vendor with a patch); until then those three
files do not thumbnail.

## Still open

1. **ASF index-based seek** — the WMV path is capped at 2,000 sequential frames.
2. **WMV1** — container accepts it, decoder fails (`WMV2: tcoeff VLC underrun`).
3. **MKV/H.264, MP4/HEVC, AVI/MPEG-4, AVI/MJPEG** — demux/decode wiring.
4. **Fuzz targets** for the container parsers.
5. The `moov` robustness fix above.

---

# Phase 3 — parser reliability, measured correctness, corpus-wide benchmark

## Inventory reconciliation: it is 97, not 98

`96 × .mp4 + 1 × .avi`. My earlier "98 files" was an arithmetic slip; the inventory
had it right all along (93 parsed + 3 rejected MP4 + 1 AVI = 97). The reference
figure for every subsequent claim is **96 MP4 + 1 AVI**.

## The three rejected MP4s: root cause, and a fix

They are not malformed. Each ends with 1–2 bytes of padding after its last
top-level box:

| file | last box ends | file size | padding |
|---|---|---|---|
| AllOver30 | 1,144,607,780 | 1,144,607,781 | **1** |
| FamilySwap | 1,488,427,634 | 1,488,427,636 | **2** |
| PureMature | 1,450,952,548 | 1,450,952,549 | **1** |

`oxideav-mp4` 0.0.11 `read_box_header` returns
`Err("MP4: truncated box header")` whenever a read returns 0 part-way through an
8-byte header. Correct for a genuine truncation; wrong for trailing padding, which
ISO/IEC 14496-12 does not forbid and real muxers emit.

**Fix, without forking:** `mp4_reader::BoxReader` computes the end of the last
complete top-level box and clamps length/seek to it, so the parser sees a clean
stream. **Upstream patch written to `contrib/oxideav-mp4-trailing-padding.patch`**
(two-line change, keeps strict validation for real truncation).

**Regression gate:** `trailing_padding_is_tolerated` appends 1..7 zero bytes to the
fixture and requires successful probe + thumbnail for each.

Result: **96/96 MP4 files parse and thumbnail** (was 93/96). The only remaining
failure is the AVI, reported explicitly as `unsupported: container Avi`.

## Corpus benchmark, 96 files

| metric | p50 | p95 | p99 | max |
|---|---|---|---|---|
| **total** | **78.9 ms** | 159.1 ms | 220.3 ms | 290.1 ms |
| container open | 16.0 ms | 95.1 ms | 172.8 ms | 235.1 ms |
| keyframe seek | 0.11 ms | 0.57 ms | 1.09 ms | 1.12 ms |
| decode 1 frame | 48.4 ms | 97.3 ms | 195.9 ms | 207.9 ms |
| scale + colour | 0.67 ms | 0.80 ms | 2.59 ms | 2.61 ms |
| bytes read | 8 KiB | 124 KiB | 244 KiB | 244 KiB |

96/96 succeeded, **exactly one frame decoded per file**, 69 MiB peak RSS.

## Cold vs warm, measured properly

`media-bench --cold` evicts each file with `POSIX_FADV_DONTNEED` before extraction,
so the distinction does not depend on what ran previously. Same 20 files:

| | cold | warm |
|---|---|---|
| total p50 | 112.4 ms | 97.8 ms |
| container open p50 | 17.2 ms | 10.1 ms |
| bytes read p50 | 2118 KiB | 0 KiB |

Decoding dominates in both cases; the container parse is the part that the page
cache actually helps.

## The ~26 dB thumbnail PSNR: resolved with evidence

The original figure was not a pipeline defect. Proven in three steps:

1. **The committed references were different frames.** ffmpeg's own full-res
   reference, scaled by ffmpeg, matched its own thumbnail reference at only
   **24.3 dB** — impossible if both came from one frame.
2. **Re-baselined** the thumbnail references as `ffmpeg scale(our full-res decode)`,
   so the comparison isolates the scaler.
3. **Isolated the scaler.** Our thumbnail vs ffmpeg's scaling of the *same* decode:

| content | PSNR | SSIM |
|---|---|---|
| `testsrc2` synthetic (saturated bars + 1-px dither) | 22.7 dB | 0.844 |
| real 1080p frame from the corpus | **36.3 dB** | **0.990** |

The synthetic fixture is a pathological case for comparing downscale kernels; on
real content the result is visually equivalent.

Kernel and chroma experiments, all measured, all reverted where they lost:

| variant | PSNR (fixture) |
|---|---|
| Bilinear (chosen) | 22.70 dB |
| CatmullRom | 23.11 dB |
| Lanczos3 | 23.04 dB |
| Gaussian | 22.40 dB |
| bilinear chroma interpolation | 22.27 dB (SSIM 0.789, worse) |

CatmullRom is marginally better; Bilinear is kept for speed since the difference is
0.4 dB on the worst-case content and the conversion is already 0.67 ms.

## Gates now in place

| Gate | Threshold |
|---|---|
| native-res MP4/H.264 vs reference | PSNR ≥ 45 dB (measured 51.1) |
| native-res WMV2 vs reference | PSNR ≥ 45 dB (measured 51.7) |
| thumbnail pipeline | PSNR ≥ 22 dB (measured floor, justified above) |
| trailing padding 1..7 bytes | parses and thumbnails |
| malformed/truncated inputs | error, never panic |
| WMV sequential | bounded |
| inventory metadata | exact dims/codec/duration |

---

# Phase 4 — graphical integration

`cargo run --release -- --left <video dir> --mode thumbs` now shows native video
thumbnails in both panes, with duration badges and full-pane previews.

## What was wired

* `millscale-content` gained `video.rs`: container sniffing, decode via
  `millscale-media`, and the same worker pool / queue / memory governor / cache the
  image path already used. One pool serves both panes.
* Cache format bumped to **v3** (kind + duration in the header). A decoder change
  invalidates old entries by version, which is the self-healing contract.
* Duration badge drawn on each tile; failures render an explicit placeholder and the
  reason is kept per entry (interned) and shown in the preview caption.
* Settling: CPU falls to 0 % once the viewport is populated (measured).

## Three real bugs found by running it

1. **Green bands on many tiles.** The keyframe is a *multi-slice* picture and the
   decoder stopped after the first slice, leaving the remaining macroblock rows
   unwritten (green = zeroed chroma). Fixed by reconstructing every slice into one
   picture with `reconstruct_slice_no_deblock` and deblocking once at the end.
2. **Warm cache never hit.** The header CRC was computed before the `kind` byte was
   written, so every entry failed validation and self-healed itself away. Ordering
   fixed; the self-healing correctly *reported* the corruption.
3. **`kind` not set on previews**, so video captions had no duration.

## Also corrected: my own oracle

An 18 dB comparison turned out to be my mistake: `ffmpeg -ss 310` lands ~9 frames
before the frame at 310.31 s that we decode. Sweeping at 33 ms steps gives a sharp
peak of **39.0 dB at exactly our timestamp** — the decode was right all along.
Lesson recorded: an oracle must be verified before it is believed.

## Measured on the real directories (33 + 64 videos, mostly 1–5 h)

| | cold cache | warm cache |
|---|---|---|
| first thumbnail | 130–141 ms | **18 ms** |
| viewport complete (72 tiles, 2 panes) | 2.8–5.9 s | **18 ms** |
| decoded | 72 | **0** |
| cache hits | 8 | **72 (94–100 %)** |
| peak RSS | 406–520 MB | **57–90 MB** |
| CPU after settling | 0 % | 0 % |
| frame time p50 / p99 | 0.65 / 5.9 ms | 0.68 / 4.3 ms |

## Memory: cause found, bounded, not solved

Peak RSS on a cold browse is dominated by `oxideav-mp4` materialising the full
sample table, which scales with duration:

| file | duration | peak RSS (single decode) |
|---|---|---|
| 1,091 MB | ~50 min | 30 MB |
| 1,331 MB | ~64 min | 43 MB |
| — | 279 min | 167 MB |
| — | **319 min** | **280 MB** |

The engine now reserves `clamp(file_size/8, 24 MiB, 300 MiB)` per video so the
existing budget bounds concurrency: peak dropped 520 → **406 MB**, at the cost of
viewport time 4.3 → 5.9 s because large files serialise. The real fix is lazy
sample-table parsing (item 6), which removes both the memory and the time cost.

## Still open

1. ASF random access (the WMV path is still bounded-sequential).
2. Fuzz targets for the two container parsers.
3. Lazy MP4 sample-table parsing — now the top memory *and* latency item.
4. Codec expansion (MKV/H.264, MP4/HEVC, AVI/MPEG-4, AVI/MJPEG, WMV3/VC-1, WMV1).

## Scale test: 3,000 video entries, continuous scrolling

Real directories hold 97 videos, so scale was validated with 3,000 symlinked entries
(90 % WMV2, 10 % MP4/H.264; content duplicated, machinery identical):

| metric | |
|---|---|
| enumeration | 1.5 ms |
| first thumbnail | **26 ms** |
| viewport populated | **213 ms** |
| scroll frames | 2,673 |
| scroll frame `p50` / `p99` | **0.35 ms / 0.83 ms** |
| decoded / cache hits | 2,568 / 294 |
| peak RSS | 227 MB |
| CPU during scrolling | 329 % (three decode workers) |

Scrolling stays sub-millisecond per frame while decoding runs on the workers: the
UI thread never blocks, and obsolete work is abandoned (`dropped_stale` grows with
scroll speed).

## Definition of done

```bash
cargo run --release -- --left /path/to/video-corpus-a --mode thumbs
```

Both panes show native video thumbnails with duration badges, full-pane previews,
94–100 % warm cache hits, and CPU settles to 0 % once the viewport is populated.

## Remaining work

| Item | State |
|---|---|
| ASF random access | **not implemented** — bounded-sequential only |
| Fuzz targets | not implemented |
| Lazy MP4 sample tables | identified as the dominant cold-memory and cold-latency cost |
| MKV / HEVC / AVI / WMV3 / VC-1 / WMV1 | not implemented (AVI and WMV1 report explicit diagnostics) |

---

# Phase 5 — lazy MP4 parsing (P0)

`crates/millscale-media/src/mp4_demux.rs`: a purpose-built demuxer that replaces
`oxideav-mp4` for extraction, so `oxideav-h264` is now used only for the bitstream.

## What it does differently

| | before (`oxideav-mp4`) | after (ours) |
|---|---|---|
| `moov` handling | read whole, materialise per-sample structs for every track | parsed by **seeking**; container payloads never buffered |
| tracks parsed | all | **first video track only** — audio/subtitle/hint never touched |
| per-sample cost | ~struct per sample (tens of bytes) | 4 B size + 4 B chunk-first + 8 B chunk offset |
| `stts` / `stsc` | expanded | **run-length** tables, binary-searched |
| fragmented files | partially handled | explicit `Unsupported("fragmented MP4")` |
| trailing padding | rejected (needed a workaround reader) | naturally tolerated |
| bounds | implicit | explicit caps on `moov`, samples, chunks, table entries, sample size |

Correctness is unchanged: the same multi-slice reconstruction path, and the same
frames come out (39.00 dB against the oracle at the exact timestamp before and after).

`oxideav-mp4` and `oxideav-core` are now **gone from the dependency tree**.
`millscale-media` depends on: `oxideav-h264`, `wmv-decoder`, `fast_image_resize`,
`millscale-sys` — still no `-sys`, no `links=`, no C sources.

## Memory: targets met

Single-file extraction peak RSS (cold), same three files as before:

| video | before | after | target |
|---|---|---|---|
| 45 min | 30 MB | **14.2 MB** | < 50 MiB ✅ |
| 271 min | 167 MB | **44.2 MB** | ✅ |
| 319 min (9.5 GB) | 280 MB | **46.7 MB** | ✅ |

Integrated GUI, two panes, 97 real videos:

| | before | after |
|---|---|---|
| peak RSS, cold | 406–520 MB | **139 MB** |
| peak RSS, warm | 57–90 MB | 187 MB |
| viewport complete, cold | 2.8–5.9 s | **1.71 s** |
| CPU average, cold | 73 % | **23 %** |
| first thumbnail | 130–141 ms | 132 ms |
| frame p50 / p99 | 0.65 / 5.9 ms | 0.39 / 5.0 ms |

The target of < 200 MiB for two-pane browsing is met with margin. What remains is
the sample arrays themselves (≈10 B/sample), which are inherent to random access;
growth is now linear in *sample count*, not in parser structures.

## Corpus: 96/96, container parsing 2–3.5× faster

| metric | before | after |
|---|---|---|
| total p50 / p95 / p99 | 78.9 / 159.1 / 220.3 ms | **65.0 / 123.6 / 192.8 ms** |
| open p50 / p95 / max | 16.0 / 95.1 / 235.1 ms | **8.6 / 31.5 / 68.1 ms** |
| peak RSS, whole run | 69 MB | 60 MB |

## Still open

| Item | State |
|---|---|
| **ASF random access** | **still not implemented** — bounded-sequential only, refuses with a budget error |
| Resource accounting | still file-size-proportional for video; per-decode measurement now gives the real numbers to model from |
| Fuzz targets | not implemented |
| Streaming table payloads | `stsz`/`stco` are read in one block; streaming them would remove the last 2× transient |
| Codec expansion | MKV/H.264, MP4/HEVC, AVI, WMV3/VC-1, WMV1 |
