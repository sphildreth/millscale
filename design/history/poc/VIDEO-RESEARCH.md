# Video thumbnail support — verification report

> **CORRECTED — see [`VIDEO-ENGINE-POC.md`](VIDEO-ENGINE-POC.md).**
> This report claimed no pure-Rust WMV/VC-1 decoder exists. That was wrong: it
> came from keyword searches scoped to the OxideAV ecosystem, not an exhaustive
> crates.io check. `wmv-decoder` 0.2.0 (MPL-2.0) decodes WMV2 today, and its
> WMV3/WVC1 decoders exist but are untested here. The claim that seeking must be
> implemented ourselves is also wrong for MP4: `oxideav-mp4` exposes
> `Demuxer::seek_to`, verified at 0.07 ms on a real 1080p file. The FFmpeg
> recommendation below is **withdrawn** pending the work in `VIDEO-ENGINE-POC.md`.

**Purpose.** Video thumbnails are the go/no-go criterion. This document records what
was *tested*, not what is advertised, on the actual workload and on generated files
covering every codec in the brief.

**Verdict up front:** pure Rust can decode MP4/MKV H.264 and H.265, and there are
credible pure-Rust implementations for MPEG-4 Part 2, MJPEG, AVI and MKV. **No
pure-Rust VC-1 or WMV decoder exists at all**, and the one pure-Rust library that
decodes H.264 today exposes no timestamp seek, which makes it unusable for the
1–5 hour files that dominate the workload. A linked-FFmpeg decoder backend is
required to meet the stated requirement. **Approval is requested before it becomes
a dependency** (§7).

---

## 1. How this was verified

| Method | Detail |
|---|---|
| Source inspection | downloaded the published crates and read them |
| Build from source | each candidate compiled in a scratch project |
| Their own tests | `cargo test --release` executed where the crate ships suites |
| Real corpus | `/path/to/video-corpus-a`, `/path/to/video-corpus-b` — 98 videos, 243 GB |
| Synthetic matrix | ffmpeg-generated clips for every codec in the brief |
| Decode harness | `/tmp/vidprobe` (pure Rust) and `/tmp/ffbench` (linked FFmpeg) decode and time a frame |

The linked-FFmpeg harness was built **without root** by extracting the `ffmpeg-devel`
RPM to `/tmp/ffdev` and pointing `pkg-config` at it. Nothing was installed
system-wide.

### The actual workload, measured

| | |
|---|---|
| files | 98 (97 MP4, 1 AVI) |
| total size | 243 GB, average 2.5 GB |
| codecs | **100 % H.264** |
| resolutions | 76×1920×1080, 14×1280×720, 3×960×540, 3×3840×2160, 2×960×544 |
| durations | min 9 min, **median 61 min, max 319 min** |
| keyframe spacing (sampled) | every 0.8 s |

The median file is an hour long. **This is the single most important fact in this
document**: any pipeline that decodes from the start to reach a representative frame
is dead on arrival, and any decoder that cannot seek must be rejected regardless of
how correct it is.

---

## 2. Candidates, verified

### 2.1 `yscv-video` 0.2.0 — MIT OR Apache-2.0 — 50,486 LOC

Advertised: "H.264, HEVC, and AV1 video decoders, MP4/MKV container parsers… Pure
Rust, no FFmpeg."

**Tested on generated clips** (640×360, 5 s):

| file | result |
|---|---|
| `t_h264_mp4.mp4` | ✅ decodes, 5 frames in 11.7 ms |
| `t_h265_mp4.mp4` | ✅ decodes, 5 frames in 10.8 ms |
| `t_h264_mkv.mkv` | ❌ `container parse error: no moov box found` |
| `t_mjpeg_avi.avi` | ❌ same |
| `t_mpeg4_avi.avi` | ❌ same |
| `t_wmv1/wmv2.wmv` | ❌ same |

**Tested on the real corpus** (1920×1080, H.264):

| file | open | decode | note |
|---|---|---|---|
| 624 MB | 3.2 ms | **60.5 ms/frame** | |
| 2,233 MB | **1,244.9 ms** | 28.5 ms/frame | moov at end; sample table for a 40-min file |

Findings:

1. **MP4 H.264 and H.265 decoding genuinely works.** That is not a marketing claim;
   it produced frames.
2. **MKV is advertised but not reachable.** The README lists an "EBML demuxer with
   frame index" and the source contains `mkv.rs`, but no public MKV reader exists —
   only `Mp4VideoReader` is exported. This is exactly the "advertised ≠ implemented"
   failure mode the brief warned about.
3. **No AVI, no ASF/WMV, no VC-1, no MPEG-4 Part 2.**
4. **No timestamp seek.** The public API is `open()`, `next_frame()`, `seek_start()`
   (rewind to zero). The sample table is internal and `h264_decoder` is a *private*
   module (`mod h264_decoder;`), so a caller cannot jump to a keyframe or feed NALs
   into the decoder directly. For a 61-minute file, a frame at 15 % is ~27,000
   decodes away — roughly 20 minutes of CPU for one thumbnail.
5. **Open is not cheap on big files**: 1.2 s to parse the moov of a 2.2 GB
   recording. Usable only off the UI thread and cached.
6. Version 0.2.0, 3,850 downloads. The README claims "4.5× faster than ffmpeg
   (measured Apr 2026, pending re-measurement)" — an unverified claim in an
   otherwise real library, which is a caution about the project's maturity.

### 2.2 OxideAV (`oxideav-*`) — MIT

A large ecosystem of small, single-purpose pure-Rust codec crates. Sizes and test
status of the ones that matter:

| crate | version | LOC | status |
|---|---|---|---|
| `oxideav-h264` | 0.1.12 | **173,115** | ✅ **1,952 tests pass across 85 suites** |
| `oxideav-h265` | 0.0.18 | 99,673 | downloaded, not integration-tested |
| `oxideav-mpeg4video` | 0.1.11 | 75,444 | downloaded, not integration-tested |
| `oxideav-avi` | 0.0.11 | 56,575 | downloaded, not integration-tested |
| `oxideav-mkv` | 0.0.12 | 68,856 | downloaded, not integration-tested |
| `oxideav-mjpeg` | 0.1.16 | — | exists |
| `oxideav-vp8`, `oxideav-theora` | — | — | **explicitly "scaffold pending clean-room"** |
| VC-1 / WMV1 / WMV2 / WMV3 / ASF | — | — | **do not exist** |

`oxideav-h264` is the most credible pure-Rust H.264 decoder found: CABAC and CAVLC,
MBAFF, byte-exactness gates, and a public API
(`H264Decoder::process_nal`, `process_avcc`, `process_annex_b`, `active_sps`). Its
own test suite passes locally.

Two caveats that matter for a product:

* **The framework is not a drop-in reader.** `oxideav-avi` and `oxideav-mkv` register
  into a `ContainerRegistry`; the high-level `oxideav` facade is 0.0.6 and describes
  itself as having a "future high-level decode/encode invoke API". Wiring a
  container → packet → decoder → frame pipeline is application work we would own.
* **Every version is 0.0.x/0.1.x.** The API is not stable, and this is a
  fast-moving one-maintainer-per-crate ecosystem.

### 2.3 `remade_ffmpeg_rs`

**Does not exist on crates.io.** No package, no repository, no search results. It
cannot be evaluated and should be dropped from consideration.

### 2.4 Other candidates checked

| crate | finding |
|---|---|
| `h264`, `h265` | placeholder crates at **0.0.0** — "RESERVED. Open for adoption" |
| `openh264` (Cisco) | real H.264 decoder, **C**, BSD-3; a middle path if only H.264 is needed |
| `h264-reader` | bitstream parser only, no reconstruction |
| `mp4parse`, `mp4`, `matroska`, `ebml-iterable` | container parsing, useful, no decode |
| `symphonia` | containers + **audio only** |
| `dav1d`, `rav1e` | AV1 (C decoder bindings / pure-Rust encoder) — not our codecs |
| `av-codec` (rust-av) | partial, unmaintained relative to need |

**No crate on crates.io decodes VC-1, WMV1, WMV2 or WMV3.**

### 2.5 Linked FFmpeg (`ffmpeg-next` 9.1 → `ffmpeg-sys-next`)

Built locally against `libavcodec.so.63` / `libavformat.so.63` / `libavutil.so.61` /
`libswscale.so.10` (already present on this machine as runtime libraries; only the
headers were missing, fetched via `dnf download ffmpeg-devel` without root).

Generated clips — **every codec in the brief decodes**:

| clip | codec | seek+decode |
|---|---|---|
| `t_h264_mp4.mp4` | h264 | 5.2 ms |
| `t_h265_mp4.mp4` | hevc | 7.2 ms |
| `t_mjpeg_avi.avi` | mjpeg | 1.5 ms |
| `t_mpeg4_avi.avi` | mpeg4 (Xvid tag) | 1.7 ms |
| `t_wmv1_wmv.wmv` | wmv1 | 1.3 ms |
| `t_wmv2_wmv.wmv` | wmv2 | 2.1 ms |
| `t_h264_mkv.mkv` | h264 | 4.2 ms |

*(VC-1 could not be encoded locally — this ffmpeg build ships no VC-1/WMV3 encoder.
`libavcodec` contains a VC-1 decoder; that path remains untested here and needs a
real-world sample.)*

Real corpus — **seek to 14 % of the file, decode exactly one frame**:

| file | duration | target | landed at | time | read |
|---|---|---|---|---|---|
| 3,699 MB | 2,519 s | 360 s | 359.4 s | **71.5 ms** | 0 KiB (cached) |
| 624 MB | 2,055 s | 294 s | 292.3 s | **43.3 ms** | 0 KiB |
| 2,465 MB | 9,418 s | 1,345 s | 1,345.0 s | **79.7 ms** | 0 KiB |
| 2,233 MB | — | — | — | 67.7 ms | 220 KiB (cold) |
| **3,072 MB AVI** | 10,612 s | 1,516 s | 1,513.6 s | **96.2 ms** | 316 KiB (cold) |

The 3 GB AVI — H.264 in an AVI container, the one file pure Rust cannot open at
all — costs 96 ms and 316 KiB to thumbnail. **Cost is independent of file size and
duration**, which is the property the workload demands.

Binary size cost: 550 KB on disk, plus dynamic links to `libavcodec`,
`libavformat`, `libavutil`, `libswscale`.

---

## 3. Capability matrix

| Requirement | yscv-video | OxideAV | FFmpeg-linked |
|---|---|---|---|
| **MP4 H.264** | ✅ decode, ❌ seek | ✅ (tested suite) | ✅ seek+decode 43–72 ms |
| **MP4 H.265** | ✅ decode, ❌ seek | ✅ | ✅ 7 ms (clip) |
| **MKV H.264/H.265** | ❌ despite README | ✅ crate exists, untested | ✅ 4 ms (clip) |
| **AVI MPEG-4 P2 / DivX / Xvid** | ❌ | ✅ crate exists, untested | ✅ 1.7 ms (clip) |
| **AVI MJPEG** | ❌ | ✅ mjpeg crate | ✅ 1.5 ms (clip) |
| **WMV1 / WMV2** | ❌ | ❌ **no crate** | ✅ 1.3–2.1 ms |
| **WMV3 / VC-1** | ❌ | ❌ **no crate** | ✅ in libavcodec, untested |
| **Seek to a timestamp** | ❌ | we would build it | ✅ `av_seek_frame` |
| **Long-file cost** | O(duration) | O(duration) unless we build seek | **O(1)** |

**Pure Rust today: 3 of the 4 priority groups, with seek and container plumbing we
would have to write ourselves, and an absolute blocker on WMV/VC-1.**

---

## 4. Trade-offs

| | Pure Rust (yscv + OxideAV) | Linked FFmpeg |
|---|---|---|
| Codec coverage | WMV/VC-1 **impossible** | complete |
| Seek | build it ourselves per container | `av_seek_frame`, all containers |
| Reliability today | yscv 0.2.0 (3.8k downloads); OxideAV all 0.0/0.1 | 20+ years, billions of files |
| Correctness risk | two immature implementations + our glue | low |
| Maintenance | we own seek, containers, format quirks, and the libraries' churn | we own a thin wrapper |
| Binary size | ~0 | +550 KB binary, +~40 MB of .so on disk |
| Build | `cargo build` | needs `ffmpeg-devel` (headers) at build time |
| C code | none | yes — the reason for the rule |
| Licensing | MIT/Apache-2.0 (clean) | **LGPL-2.1+** for libavcodec; **GPL** if the build enables GPL codecs. Linking + distributing requires LGPL compliance (dynamic linking, notices, ability to relink) |
| Security surface | smaller, but immature parsers | large C surface, but heavily fuzzed |
| Debuggability | full source | opaque; we fix nothing, we upgrade |

The honest reading: pure Rust is *nearly* there for the workload that actually exists
on this machine (100 % MP4 H.264) but not for the workload as specified (WMV, AVI,
MKV), and even for MP4 it cannot seek, so it can only thumbnail the first frame.

---

## 5. What I recommend, and what I need approved

**Recommended architecture — hybrid, app-owned pipeline, FFmpeg as the codec layer:**

```
our code (pure Rust)                      codec library
────────────────────                      ─────────────
container index: keyframe table,          FFmpeg (optional feature `ffmpeg`)
  duration, dimensions, rotation            - avformat: demux, seek
representative-frame policy                 - avcodec: decode exactly one frame
  (14% in, nearest keyframe)                - swscale: resize to cell
ffmpeg via a *bounded* wrapper
persistent self-healing cache  ← reuse the existing millscale-content cache
viewport-driven scheduling     ← reuse the existing content engine
```

Concretely: a `VideoDecoder` trait with two implementations —
`Mp4RustDecoder` (yscv-video, no new C dependency, works today for MP4 H.264/H.265,
**first-frame only** until we build seek) and `FfmpegDecoder` (everything, seek
included). The pipeline, cache, scheduling and abandonment stay ours and stay
identical to the image path; only the "bytes → pixels" step is delegated.

**The decision I need from you:**

1. **Approve linking FFmpeg (`ffmpeg-next`) as a required dependency** for video
   thumbnails? It is the only option that covers WMV/VC-1 and time-based seeking.
   Consequences: LGPL-2.1+ obligations on redistribution, a build-time dependency on
   `ffmpeg-devel`, ~40 MB of shared libraries at runtime (or bundling), and C in the
   codebase — a deliberate exception to the "pure Rust, no C" rule, contained to one
   module behind one trait.
2. If not approved: the deliverable is **MP4/H.264/H.265 thumbnails only, first frame
   only, no seek** — which I do not think meets your definition of done, and which
   would still need ~500 lines of MP4 keyframe-index work to become representative.

Alternative middle path, if the LGPL is the sticking point: link **OpenH264**
(Cisco, BSD-3, the decoder Chrome ships) for H.264 only, and accept no WMV/VC-1.

---

## 6. Proposed next steps once decided

1. `crates/millscale-video`: container index (MP4 `stss`/`stco`/`stsz`, AVI `idx1`,
   ASF) → keyframe table → representative-frame policy → decoder trait.
2. Wire into the existing content engine (bounded workers, memory permits,
   generation-based abandonment, viewport + prefetch) — the image path needs no
   changes.
3. Extend the persistent cache with a video entry type: key = path + mtime + size +
   target + **policy version**, so a policy change invalidates old thumbnails.
4. Duration overlay drawn by the existing canvas, not baked into the cache.
5. Fixtures: ~3,000 files from ~60 masters across the codec matrix, with varied
   resolution, duration, keyframe spacing, faststart on/off, audio track present,
   and a subset with broken indexes.
6. Measure: cold/warm, first thumbnail, viewport completion, bytes read, CPU,
   peak/sustained RSS, frame times, cache reliability, and **success rate per codec**
   — including the failure modes that matter here (malformed, truncated, missing
   index, navigated away mid-decode, rapid scroll).

## 7. What I have *not* done

Stated plainly, so nothing above is over-read:

- I have **not** integration-tested `oxideav-h265`, `oxideav-mpeg4video`,
  `oxideav-avi`, `oxideav-mkv` or `oxideav-mjpeg`. Their LOC and absence of stubs
  are evidence of substance, not of correctness on real files.
- I have **not** tested VC-1 or WMV3 decoding with any decoder; no local encoder
  could produce a sample.
- I have **not** built the video pipeline yet. This document is the decision input,
  not the deliverable.
- The FFmpeg harness lives in `/tmp/ffbench` as a benchmark, not in the repository,
  and no dependency has been added to `Cargo.toml`.
