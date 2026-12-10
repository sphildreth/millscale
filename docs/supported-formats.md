# Supported formats

Millscale decodes content in-process with pure Rust crates. Container recognition
alone is not a support claim: a format is listed as supported only when the native
decoder path and tests exist.

## Images (thumbnails and previews)

| Format | Extensions | Notes |
|---|---|---|
| JPEG | `.jpg`, `.jpeg` | EXIF orientation, embedded thumbnail and reduced-scale JPEG paths; full decode is bounded |
| PNG | `.png` | Bounded dimensions and allocation |
| WebP | `.webp` | First still frame |
| GIF | `.gif` | Thumbnails use the first frame; Quick Look/F3 play the animation (up to 256 frames, 64 MP total, frames scaled to 1600 px) |
| BMP | `.bmp` | Bounded |
| TIFF | `.tif`, `.tiff` | Bounded |
| SVG | `.svg` | Pure-Rust `usvg`/`resvg` parse and rasterise; source capped at 8 MiB, external fonts/images are not fetched, output clipped to the thumbnail box |
| JPEG XL | `.jxl` | Pure-Rust `jxl-oxide`; one still keyframe, bounded to 64 MP, sRGB output |
| AVIF | `.avif` | Pure-Rust `avif-rust`; still image, bounded to 64 MP, RGBA8. Some AV1 encoder bitstreams are rejected with a terminal reason rather than a corrupt image |
| HEIC/HEIF | `.heic`, `.heif` | Pure-Rust `heifer`; still image, bounded to 64 MiB/64 MP, sRGB RGBA8 |

PNG, WebP, GIF, TIFF and SVG keep straight alpha (`0xAARRGGBB`, cache version 9) and
composite live over the active theme surface instead of a baked background.
No native image library, codec helper or thumbnailer executable is used. Images
larger than 64 megapixels or allocations above the decoder budget are rejected with
a visible reason. EXIF orientation is applied before display.

## Documents (first page)

| Format | Extensions | Notes |
|---|---|---|
| PDF | `.pdf` | First page rasterised with pure-Rust `hayro`; source capped at 64 MiB, render scale capped, output clipped to the requested box. No Poppler/MuPDF/Ghostscript at runtime. |
| DOCX, XLSX, PPTX | `.docx`, `.xlsx`, `.pptx` | **Text preview only** in Quick Look: bounded ZIP/XML extraction of document runs / shared strings / slide 1. Layout, images, formulas, comments and thumbnails are not rendered. |

## Audio (embedded cover art)

| Format | Extensions | Notes |
|---|---|---|
| MP3, FLAC, Ogg/Opus, MP4 audio, AAC, WAV, WavPack, APE, MPC, AIFF | `.mp3`, `.flac`, `.ogg`, `.oga`, `.opus`, `.m4a`, `.aac`, `.wav`, `.wv`, `.ape`, `.mpc`, `.aiff`, `.aif` | Tag metadata is read with `lofty`; title/artist/album/duration and cover dimensions appear in Quick Look's metadata column, and the embedded cover is the thumbnail/preview. No audio is decoded or played, and a file without cover art reports that instead of a retry loop. Covers are capped at 8 MiB and 64 MP. |

## Video (one representative still)

| Container / codec | Status |
|---|---|
| MP4/MOV + H.264 (AVC) | Supported: purpose-built MP4 demuxer, sample-table bounds, multi-slice reconstruction, aligned planes, YUV-plane resize before RGB. `.mov` is the same ISO-BMFF family and is tested |
| MP4 + HEVC (H.265) | Supported: OxideAV HEVC decoder over the generic container path; 8-bit 4:2:0 |
| Matroska/MKV + H.264 | Supported: OxideAV demuxer, keyframe seek, bounded packet read |
| Matroska/MKV + HEVC | Supported: 8-bit 4:2:0 |
| AVI + H.264 | Supported: Annex-B packets through the generic path |
| AVI + MPEG-4 Part 2 | Supported: decoder is 8-bit 4:2:0 |
| AVI + MJPEG | Supported: each packet is a complete JPEG; a reduced-resolution JPEG IDCT is used before the final bilinear resize |
| ASF/WMV2 | Supported: Simple Index random access; bounded unindexed fallback; keyframe only |
| ASF/WMV1 | Supported for keyframe thumbnails through a dedicated WMV1 picture-header path plus the MS-MPEG4 v3 macroblock layer. P pictures are not decoded (the thumbnail path only decodes keyframes); multi-slice and Advanced Intra Coding streams report an explicit error instead of a corrupt picture |
| ASF/WMV3, VC-1 | Keyframe extraction verified against FFmpeg on public test samples at 50.9/50.1 dB PSNR (real samples are not redistributed); B-frames, interlaced and additional profiles remain outside the tested matrix |
| MPEG-TS + H.264 | Supported: 188-byte packet sync detection, OxideAV MPEG-TS demuxer and the generic H.264 path; keyframe only |
| WebM + VP9 | Supported: Matroska demux plus the pure-Rust `vp9dec` decoder; 8-bit 4:2:0, bounded packet read |
| WebM + VP8 | Supported: Matroska demux plus the pure-Rust `vp8-decoder`; 8-bit 4:2:0, bounded packet read |
| WebM + AV1 | Not supported (no AV1 decoder in this build) |
| Fragmented MP4 | Not supported (explicit error) |

Symbolic links are listed with their own type and are never followed by the media or
text preview pipeline; open the link target explicitly with the desktop if a preview
is required. Properties reports the link's own metadata.

Video thumbnails use one independently decodable picture near a configurable
percentage of the duration (default 15%). There is **no playback**, audio decode,
timeline scrubber, transcoding or full-file read. Duration and codec are stored in
the cache alongside source dimensions, so a warm entry shows the same metadata as a
fresh decode.

8-bit 4:2:0 is the supported pixel layout for the generic HEVC/MPEG-4/H.264 path.
10-bit, 4:2:2 and 4:4:4 sources are refused with an explicit reason rather than
converted incorrectly. A frame with a short or malformed plane is never resized or
published.

## Explicitly unsupported

These formats have no license-compatible, pure-Rust decoder in this build. They
produce a **terminal** "no preview" result, are not retried automatically, and
never fall back to a native library, FFmpeg or an external thumbnailer:

- **Camera RAW** (`.raw`, `.dng`, `.cr2`, `.nef`, `.arw`, `.raf`, …): the available
  Rust RAW libraries are LGPL/AGPL and are excluded by the dependency licence
  policy.
- **WebM AV1** (`.webm` with an AV1 track): no AV1 decoder is included in this
  build; VP8 and VP9 tracks are supported.
- **Office rasterisation**: DOCX/XLSX/PPTX get a bounded text preview only; there
  is no page/sheet/slide rasteriser or thumbnail.

Unsupported formats are listed in the acceptance matrix and are not silently
treated as decoded content.

## Decoder containment

Every image and video decode runs in a Millscale-owned child process. The child
applies `RLIMIT_AS` (512 MiB by default), `RLIMIT_CPU`, `RLIMIT_FSIZE=0`,
`RLIMIT_NOFILE` and `RLIMIT_CORE=0` before touching media, and asks the kernel to
kill it if the application dies. The parent enforces a wall-clock deadline, kills
and reaps a hung process, validates every IPC length and pixel geometry, and starts
a fresh worker for the next request. Unsupported or failed decodes are reported,
never published as a successful thumbnail.

The worker opens the source with `O_NOFOLLOW` and decodes through the stable file
descriptor, so a path replaced while a request is queued is refused instead of
being published under another file's cache identity.

ASF random access:

- The Simple Index is parsed from top-level ASF objects with seeks, so an index at
  the end of a large file is found without reading the data section.
- Indexed extraction seeks directly to the keyframe packet; unindexed extraction
  estimates the packet, backs off a bounded window and scans forward.
- Hard limits: 4096 packets, 192 keyframes, 96 MiB scanned, 8 MiB per media object
  (16 MiB packet size, 1 MiB extradata in the vendored parser).
- Malformed or oversized indexes are rejected; decode errors are bounded and
  contained. A 10-minute synthetic WMV2 file extracts at 75% in ~6.7 ms reading
  52 packets (indexed) or 64 packets (index stripped), matching FFmpeg's YUV planes.

## Text previews

Regular text files get a bounded 512 KiB head preview in Quick Look. Binary files
(NUL bytes), directories and special files are refused with a reason. No hash,
directory size or full-file scan is performed automatically.

## Colour policy

- MP4/H.264: BT.709 for height > 576, BT.601 otherwise; limited/full range from VUI
  when signalled.
- ASF/WMV2: BT.601 limited range.
- YUV planes are scaled before conversion to RGB; no repeated RGB resizes.

## Cache variants

Thumbnails are cached per source identity, requested size **and** video frame
position. The header records source size, modification time, path hash,
device/inode identity, kind, duration, source dimensions, codec text, payload
length and CRCs. A cache version
bump (decoder behaviour change) makes old entries miss and self-heal. Changing
thumbnail size or frame position creates a separate cache entry; old entries age out
under the budget. Deleting the cache is always safe; a new instance recreates it.

## Viewer-only formats

Quick Look and F3 render these natively without external tools:
- Markdown (`.md`, `.markdown`), including fenced Mermaid diagrams rendered offline as Unicode diagrams
- Mermaid (`.mmd`, `.mermaid`)
- JSON (tree, pretty and raw), JSONL and NDJSON
- Source files (`.rs`, `.py`, `.js`, `.ts`, `.sh`, `.c`, `.h`, `.toml`, `.yaml`, `.css`, `.html`, `.go`, `.java`, `.rb`) with keyword/string/comment/number highlighting
- Plain UTF-8 text

Mermaid diagrams, JSON views and highlighted source render in the system
monospace face when one is available (DejaVu Sans Mono, Liberation Mono, Noto
Sans Mono or FreeMono), falling back to the proportional face. Text previews are
bounded to 512 KiB; larger files show the first bounded portion, mark it
`truncated at 512 KiB`, and never block the UI thread. The raw document is
retained for exact clipboard copies.
