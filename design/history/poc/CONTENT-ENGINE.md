# Native content engine

Thumbnails and previews produced entirely inside the process: compiled-in Rust
decoders, no external thumbnailer, no desktop thumbnail service, no dynamically
loaded plugin, no ImageMagick or ffmpeg CLI. This is the part of MillScale that
existing Linux file managers do worst, so it is the part the PoC had to prove.

Code: `crates/millscale-content/` (four modules, no UI dependency).

---

## 1. What is compiled in

| Role | Component | Notes |
|---|---|---|
| JPEG, PNG, GIF, BMP, TIFF, WebP | `image` 0.25 | all six formats enabled as features |
| Reduced-resolution JPEG | `jpeg-decoder` 0.3 | IDCT at 1/2, 1/4, 1/8 |
| Resizing | `fast_image_resize` 5 | SIMD (AVX2/SSE4.1) convolution |
| EXIF | **ours** | `probe.rs`, ~120 lines |

`kamadak-exif` was evaluated and rejected: it parses EXIF but does not expose the
*file offset* of the embedded thumbnail, which is exactly what is needed to avoid
reading a 12-megapixel file to obtain a 160×120 image. Only two tags are required
(orientation, and IFD1's JPEG offset/length), so the parser is small and returns
`None` rather than guessing whenever the structure does not add up.

## 2. The decoder ladder

Ordered by how much work each rung avoids. The choice is made per file, from the
header alone.

```
probe (128 KiB head read, no pixels)
  ├─ embedded EXIF thumbnail present and large enough?
  │     → decode 160×120 JPEG; read ~6 KiB instead of ~200 KiB
  ├─ JPEG?
  │     → jpeg-decoder with IDCT scale ≥ target
  │       1/8 of 2400×1800 = 300×225, i.e. 1/64th of the pixels and memory
  └─ anything else
        → full decode under a hard allocation limit, then SIMD resize
  → EXIF orientation (post-resize: the transform commutes with the scale)
  → ARGB buffer, aspect-fitted, alpha composited over the card colour
```

Measured mix over the fixture (25% of images carry an injected EXIF thumbnail plus
orientation, mirroring a camera JPEG):

| Run | exif | jpeg-scaled | full | cache hit |
|---|---|---|---|---|
| cold (288 images) | 72 (25%) | 216 | 0 | 0 |
| warm (288 images) | 0 | 0 | 0 | 288 |

Adding the EXIF rung cut time-to-first-thumbnail from **9.01 ms to 1.86 ms**
(4.8×) and reduced bytes read per image from ~200 KiB to ~6 KiB for that quarter
of the set.

## 3. Limits — enforced, not documented

| Limit | Default | Where enforced | On violation |
|---|---|---|---|
| Decode workers | 3 | `Engine::new` | — |
| Queue depth | 256 | `Engine::submit` | submission refused; caller retries next tick |
| Total decoder memory | 320 MiB | `MemoryBudget` permit, per request | worker blocks; **UI thread never blocks** |
| Source pixels | 64 MP | before any allocation | request failed with backoff |
| Single decoded allocation | 320 MiB | `image::Limits` | decoder refuses |
| Embedded thumbnail | 1 MiB | probe | ignored, falls through to next rung |
| Header read | 128 KiB | probe | truncates; parser sees a short buffer |
| Cache entry size | = cache budget | `DiskCache::put` | not cached |
| Cache total | 256 MiB (configurable) | LRU eviction on write | oldest entry deleted |

A malformed or hostile file can therefore cost at most one worker's attention and
a bounded allocation. It cannot crash the process, and it cannot exhaust memory:
25 deliberately malformed files plus a PNG header claiming 65535×65535 were all
rejected in under a millisecond each with no crash.

## 4. Cooperative abandonment

Two independent mechanisms, because they answer different questions:

* **Generation** — bumped on navigation. A worker drops a stale request *before*
  the first `open()`, so changing directory cancels queued work rather than
  queueing behind it.
* **Wanted set** — replaced on every scheduling tick with the identifiers in the
  viewport plus a one-screen prefetch window. A request for a cell that scrolled
  away is dropped at the same point.

Tested by rapid scrolling: 1,440 submissions across 40 viewports, **1,296 dropped
as stale**, and the final viewport still completed. No request for a cell that was
never displayed reached the filesystem.

The scheduling order matters and is easy to get wrong: the wanted set must be
published *before* requests are submitted, because workers consult it immediately.
The first version of the GUI submitted first and rendered placeholders forever.

## 5. The cache

MillScale-owned, in `$XDG_CACHE_HOME/millscale/thumbs`, sharded by the first byte
of the path hash:

```
<dir>/<ss>/<pathhash:016x>-<w>x<h>.mst
```

Entry format — 60-byte header, then raw little-endian `0x00RRGGBB` pixels:

| Field | Purpose |
|---|---|
| magic `MST1`, version | identify, and invalidate across format changes |
| target `w`×`h`, payload `w`×`h` | catch a geometry mismatch |
| source size + mtime | catch a **replaced** image |
| path hash | catch a filename-hash collision |
| payload length | catch truncation |
| CRC32 of header | catch header damage |
| CRC32 of payload | catch payload damage |

### Self-healing by construction

There is no invalidation protocol and no "clear your cache" instruction, because
neither is needed:

* **Filename = path hash only.** A changed source produces a different key in the
  same file, which is detected as *stale* and immediately regenerated, overwriting
  the old entry. No orphan accumulates.
* **Any validation failure deletes the file** and returns a miss. Corruption is
  repaired by the next visitor, not by the user.
* **Writes are atomic** (`write temp → fsync → rename`), so an interrupted write
  leaves a `.tmp` that a startup sweep removes after an hour, never a half-entry.
* **Budget is enforced on write** by LRU eviction over an in-memory index, so a
  100k-photo collection cannot grow without bound.

Measured fault behaviour (all from `thumbbench --faults`):

| Fault | Result |
|---|---|
| 288 cache files overwritten with garbage | 36 requested; **36 detected corrupt, 36 regenerated**, 0 failures |
| entire cache directory deleted | 36 misses, 36 writes, all served |
| image replaced with different content | 1 **stale** detected, 1 regenerated |
| 25 malformed files + bogus 64-gigapixel PNG | all rejected cleanly, **no crash**, < 1 ms each |
| transient failure then file fixed | **recovered** (no permanent suppression) |
| rapid scroll, 1,440 submissions | 1,296 stale dropped, final viewport complete |

Transient failures are never terminal: a failed entry retries with exponential
backoff (2 s, 4 s, 8 s, 16 s, …), and after six attempts the interval is capped at
120 s — still retried, because a file may be replaced, a mount may return, or a
decoder may gain support.

## 6. Results — 8,000 photographs

Engine level (`thumbbench`, 144×98 cells, 3 workers, source data cache evicted with
`POSIX_FADV_DONTNEED`):

| | cold (empty cache) | warm (populated) |
|---|---|---|
| time to first thumbnail | **5.75 ms** | **0.12 ms** |
| viewport complete (36 cells) | **202.9 ms** (5.64 ms/image) | **1.57 ms** (0.04 ms/image) |
| throughput | 177 images/s | 22,627 images/s |
| disk reads from storage | 47.6 MiB | **0 MiB** |
| process CPU | 191 % (3 workers) | 236 % over a 10 ms window |
| peak RSS | 9 MiB (engine) | 8 MiB |

Application level (full GUI, 1600×900, cold source cache):

| | cold thumbnail cache | warm thumbnail cache |
|---|---|---|
| first thumbnail visible | **33.8 ms** | **21.1 ms** |
| viewport complete | **207.7 ms** | **21.1 ms** |
| images decoded | 59 | 0 |
| cache hits | 14 | 59 |
| failures | 0 | 0 |
| peak RSS | 60 MB | 57 MB |
| run-average CPU | 11.4 % | 0.8 % |

The GUI figure is larger than the engine figure because it starts at navigate and
includes directory enumeration, the `statx` batch for the viewport, scheduling and
the paint. The engine's 5.75 ms is time from submission to the first decoded image.

### Scroll responsiveness

Continuous scrolling with thumbnails decoding in flight: frame p50 **1.68 ms**,
p99 **4.48 ms** at 281 MB RSS and 312 % CPU — that CPU is three cores of JPEG
decode, which is what decoding 8,000 photographs costs.

## 7. Memory

| Scenario | Peak RSS |
|---|---|
| engine, 288 cold decodes of 3–8 MP JPEGs | 9 MB |
| GUI, 8,000 photos, thumbnails | 57–60 MB |
| GUI, continuous scroll with decode in flight | 281 MB |

The last figure is the thumbnail cache (256 MiB budget) plus the in-flight decoder
working set, and it is bounded by both. Lower `--cache-mb` to trade cache for
memory; lower `--content-mem-mb` to trade decode concurrency for memory.

## 8. What this does not do

Deliberately out of scope for the PoC, and named so nobody assumes otherwise:

- **No video, PDF, or font thumbnails.** Six image formats, as specified.
- **GIF animates to its first frame only.**
- **No colour management.** CMYK JPEGs fall back to the general decoder.
- **EXIF orientation only for JPEG and TIFF.** WebP/PNG orientation (rare) is
  ignored.
- **Previews decode the full image**, then resize. A progressive preview rung
  would reduce time-to-usable-preview on very large files.
- **No cache sharing between machines or users**, and no age-based expiry beyond
  LRU (entries that are never revisited are evicted by budget, not by time).
- **The in-memory index is per-process.** Two instances do not coordinate eviction;
  they may each hold a view of the same directory. Harmless (the format is atomic),
  but not shared bookkeeping.
