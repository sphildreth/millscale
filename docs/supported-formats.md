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
| GIF | `.gif` | First frame; no animation playback |
| BMP | `.bmp` | Bounded |
| TIFF | `.tif`, `.tiff` | Bounded |

No external image library, codec helper or thumbnailer executable is used. Images
larger than 64 megapixels or allocations above the decoder budget are rejected with
a visible reason. EXIF orientation is applied before display.

## Video (one representative still)

| Container / codec | Status |
|---|---|
| MP4 + H.264 (AVC) | Supported: purpose-built MP4 demuxer, sample-table bounds, multi-slice reconstruction, aligned planes, YUV-plane resize before RGB |
| ASF/WMV2 | Supported: Simple Index random access; bounded unindexed fallback; keyframe only |
| ASF/WMV1 | Not claimed. The container is recognised, but the IDCT path can overflow on the fixture and is rejected as a contained decode error |
| ASF/WMV3, VC-1 | Not claimed or tested in this build |
| MP4 + HEVC | Not supported |
| Fragmented MP4 | Not supported (explicit error) |
| AVI, Matroska (MKV/WebM), MOV, MPEG | Container sniffing only; thumbnails report unsupported |

Symbolic links are listed with their own type and are never followed by the media or
text preview pipeline; open the link target explicitly with the desktop if a preview
is required. Properties reports the link's own metadata.

Video thumbnails use one independently decodable picture near a configurable
percentage of the duration (default 15%). There is **no playback**, audio decode,
timeline scrubber, transcoding or full-file read. Duration is shown when reported by
the container; codec is shown when the decoder reports it. Cached images retain
source dimensions and duration; codec is not stored in the cache.

ASF random access:

- The Simple Index is parsed from top-level ASF objects with seeks, so an index at
  the end of a large file is found without reading the data section.
- Indexed extraction seeks directly to the keyframe packet; unindexed extraction
  estimates the packet, backs off a bounded window and scans forward.
- Hard limits: 4096 packets, 192 keyframes, 96 MiB scanned, 32 MiB per media object,
  16 MiB packet size, 1 MiB extradata.
- Malformed or oversized indexes are rejected; decode errors are bounded and
  contained. A 10-minute synthetic WMV2 file extracts at 75% in ~6.7 ms reading
  52 packets (indexed) or 64 packets (index stripped), matching FFmpeg's YUV planes.

## Text previews

Regular text files get a bounded 64 KiB head preview in Quick Look. Binary files
(NUL bytes), directories and special files are refused with a reason. No hash,
directory size or full-file scan is performed automatically.

## Colour policy

- MP4/H.264: BT.709 for height > 576, BT.601 otherwise; limited/full range from VUI
  when signalled.
- ASF/WMV2: BT.601 limited range.
- YUV planes are scaled before conversion to RGB; no repeated RGB resizes.

## Cache variants

Thumbnails are cached per source identity, requested size **and** video frame
position. Changing thumbnail size or frame position creates a separate cache entry;
old entries age out under the budget. Deleting the cache is always safe.
