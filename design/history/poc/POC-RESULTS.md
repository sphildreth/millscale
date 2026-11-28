# MillScale PoC — results and findings

**What this is.** A read-only, graphical, dual-pane browser built to answer one
question: *is a file manager whose first requirement is throughput worth building?*
It is not the product. It may be thrown away. What follows is the evidence it was
built to produce.

Everything here was measured on the development machine:

| | |
|---|---|
| CPU | AMD Ryzen 9 3900X (12C/24T) |
| Kernel | 7.3.4-300.fc45.x86_64 |
| Filesystem | btrfs, `compress=zstd:1`, NVMe |
| Session | X11, Cinnamon, 8320×2160 desktop |
| Rust | 1.100.0, `--release`, LTO, `codegen-units=1` |

Reproduce with `scripts/bench.sh` (see `BENCHMARKS.md`).

---

## 1. Headline numbers

### Scaling, detailed listing (warm cache)

| entries | enumerate p50 | enumerate p95 | scan→painted listing | frame p50 | frame p99 | RSS peak |
|---|---|---|---|---|---|---|
| 1,000 | 0.33 ms | 0.56 ms | **15.3 ms** | 2.1 ms | 6.4 ms | 53 MB |
| 10,000 | 2.63 ms | 2.69 ms | **19.5 ms** | 2.0 ms | 9.1 ms | 54 MB |
| 100,000 | 24.4 ms | 28.0 ms | **40.4 ms** | 2.2 ms | 6.9 ms | 62 MB |
| 1,000,000 | 250 ms | 265 ms | **298 ms** | 2.5 ms | 7.5 ms | 185 MB |

Enumeration is linear at **≈250 ns/entry** end to end (`getdents64` + record parse
+ fold + name sort), consistent with the engine microbenchmark. The 1M case is the
only one where the user waits long enough to notice, and 250 ms of it is the kernel
handing us a million names.

### 8,000 high-resolution photographs, thumbnail listing

| | warm | cold (data evicted) |
|---|---|---|
| enumerate p50 | 2.07 ms | 1.99 ms |
| header probe p50 | **0.095 ms** | **0.684 ms** |
| scan→painted listing | 15.4 ms | 16.8 ms |
| frame p50 / p99 | 0.36 / 5.05 ms | 0.36 / 4.97 ms |
| RSS peak | 168 MB | 152 MB |
| CPU (run average) | 12.6 % | 13.1 % |

Under continuous scrolling with decoding in flight: frame p50 **1.68 ms**, p99
**4.48 ms**, RSS peak **281 MB**, CPU **312 %** of one core (three decode workers
plus the UI thread). The cache budget is 256 MB by default.

The header probe is the only place where cold vs warm is dramatic — **7×** — and
that is the honest shape of it: evicting file *data* changes image reads, not
directory enumeration.

## 2. Where the time actually goes

- **Enumeration dominates at scale.** 250 ms for 1M entries is 84 % of the 298 ms
  to a painted listing. There is nothing to optimise here short of not enumerating
  a million entries eagerly, which is a design question, not a syscall question.
- **Metadata stayed cheap and on-screen only.** `statx` cost 2.2–2.7 µs/entry in
  the application, against 1.5 µs single-threaded and 105 ns with 16 threads in the
  engine benchmark. The gap is **batch size**: the GUI requests ~40 names at a time
  because that is what fits on screen, so per-batch overhead (thread wakeup, dirfd
  open) is amortised over 40 instead of 4,000. Batching more, or keeping a
  persistent dirfd per pane, is the obvious 2–3× win. This was not optimised, and
  is recorded as a finding.
- **Painting is not the bottleneck.** A full-window repaint costs ~2 ms p50 and
  ~7 ms p95 at 1600×900; scrolling costs less because it is a server-side
  `CopyArea` plus one strip. The frame budget is not close to being threatened by
  anything graphical at these sizes.
- **Decoding is the photo cost, and it is parallel.** CPU at 312 % during
  thumbnail scroll is three cores of JPEG decode. That is what decoding 8,000
  photographs costs; the interesting question is cache budget, not speed.

## 3. Head-to-head with Nemo, same 100,000-entry directory

Two different measurements, because the two programs offer different things to
measure.

### Syscall profile (5 s, `strace -f -c`, same fixture)

| | MillScale | Nemo | ratio |
|---|---|---|---|
| total syscalls | **186** | 90,089 | 484× |
| `newfstatat` | 3 | **80,060** (71,645 errors) | 26,686× |
| `statx` | 121 | 6,646 | 55× |
| `openat` | 51 | 3,055 | 60× |
| `getdents64` | 10 | 201 | 20× |

Nemo issues 90,089 syscalls where MillScale issues 186, and 71,645 of Nemo's are
`newfstatat` *failures* — it is asking about things that are not there. This is
the stat storm the whole design is organised around avoiding, visible at the
kernel boundary rather than inferred.

### External stopwatch (time to window, time to first paint)

Measured by screenshotting the window from outside, so neither program's own
instrumentation is trusted. Coarse: each screenshot costs ~150–200 ms.

| | window mapped | first non-uniform frame |
|---|---|---|
| MillScale | **20–25 ms** | 509–526 ms |
| Nemo | 480–510 ms | 1,243–1,280 ms |

MillScale maps a window ~20× sooner. The first-paint column is dominated by the
screenshot overhead common to both, so treat it as "Nemo is roughly 2.5× slower to
first paint" rather than as absolute latency. MillScale's own precise figure for
the same workload is **40 ms** scan→painted listing.

> Caveat worth stating: this compares a 4-dependency PoC against a mature
> application with icons, GVfs, an extension system, and a sidebar. It is a
> comparison of *what each program asks the kernel for*, not of features.

## 3a. Native content engine

Added after the first round of results, because "unreliable, fragmented thumbnails"
is one of the stated motivations for the project. Decoding, EXIF, orientation,
resizing and caching are all in-process; there is no external thumbnailer, no
thumbnail service, no plugin and no CLI tool in the path. Details in
[`CONTENT-ENGINE.md`](CONTENT-ENGINE.md).

### 8,000 photographs, engine level (144×98 cells, 3 workers)

| | cold (empty cache, source data evicted) | warm (populated) |
|---|---|---|
| time to first thumbnail | **5.75 ms** | **0.12 ms** |
| viewport complete (36 cells) | **202.9 ms** (5.64 ms/image) | **1.57 ms** (0.04 ms/image) |
| throughput | 177 images/s | 22,627 images/s |
| disk reads from storage | 47.6 MiB | **0 MiB** |
| peak RSS (engine) | 9 MiB | 8 MiB |

### Same collection, full GUI (1600×900)

| | cold | warm |
|---|---|---|
| first thumbnail visible | 33.8 ms | 21.1 ms |
| viewport complete | 207.7 ms | 21.1 ms |
| decoded / cache hits | 59 / 14 | 0 / 59 |
| peak RSS | 60 MB | 57 MB |
| run-average CPU | 11.4 % | 0.8 % |

### Decoder paths

25% of the fixture images carry an EXIF thumbnail plus orientation, mirroring a
camera JPEG. Of 288 cold decodes: **72 via the embedded EXIF thumbnail, 216 via
reduced-resolution JPEG (1/8 IDCT), 0 full decodes.** Adding the EXIF rung alone
moved time-to-first-thumbnail from 9.01 ms to 1.86 ms.

### Fault injection — all pass

| Fault | Result |
|---|---|
| 288 cache files overwritten with garbage | 36 detected corrupt, 36 regenerated, 0 failures |
| cache directory deleted | rebuilt, all served |
| image replaced | stale detected, regenerated |
| 25 malformed files + 65535×65535 PNG | rejected cleanly, no crash |
| transient failure, file then fixed | recovered — never permanently suppressed |
| rapid scroll, 1,440 submissions | 1,296 stale dropped; final viewport still completed |

The only measurable cost the cache imposes is on a *cold* run: 47.6 MiB of source
reads and ~5.6 ms per image. Warm, it removes decoding entirely (0 disk reads,
0.04 ms per image) and drops application CPU from 11.4 % to 0.8 %.

## 4. What the PoC found wrong (in itself)

The measurements were worth more than the code, because they caught things that
code review did not:

1. **Font discovery was costing 5,043 `statx` calls at startup.** Walking
   `/usr/share/fonts` and calling `is_dir()` on every entry. Replacing it with known
   paths plus a `d_type` walk cut total startup syscalls from **5,330 to 128**
   (41×). Found by the `strace` comparison, not by reading the code.
2. **A crash when switching to thumbnails mid-navigation** — the thumbnail array was
   cleared while the previous listing was still on screen. Found by running it.
3. **First-paint telemetry was measuring the wrong pane** (the default `$HOME` pane
   instead of the measured one), which made 1M entries look like they painted in
   27 ms.
4. **`--scroll-bench` never exited** unless `--exit-after` was also given, so early
   benchmark runs were silently truncated.
5. **Enumeration re-read an empty directory** in the engine harness because a
   directory fd's position persists and `scan` did not rewind.
6. **The content engine's "wanted" set was published after submission**, so the
   first tick's requests were all discarded by workers as unwanted — the grid
   rendered placeholders forever. Fixed by splitting scheduling into
   declare-then-submit.
7. **A cache hit returned the *requested* dimensions instead of the stored ones.**
   Because images are aspect-fitted, the buffers were smaller than requested and
   the blitter read past them — a crash on the second run. Found by running it
   warm, which no unit test would have done.
8. **Directories were being sent to the decoder and retried forever** (70 failures
   per viewport in `~/Pictures`). A directory has no thumbnail; that check now
   happens before submission.
9. **EXIF thumbnails were never used**: the parser was handed the `Exif\0\0`
   prefix instead of the TIFF block, so it silently rejected every file. Only
   visible because the benchmark reports the decode-path mix.

Each of these would have been invisible in a "does it compile" review.

## 4a. What the content engine did not solve

- **Thumbnails are still work.** 5.6 ms per image cold is JPEG decoding; the cache
  removes it on revisit but the first visit to 8,000 photographs is ~3 minutes of
  CPU spread over three cores.
- **A cold viewport takes 200 ms to fill**, of which ~85 % is decode. That is
  visible as a grid of placeholders resolving; progressive/low-quality-first
  decoding would improve the *perception* without reducing the work.
- **Memory scales with the cache budget**, not with the image count, but 281 MB
  while scrolling is real and may be too much for a file manager on a small machine.
- **No video, PDF or font previews** — and video is where "fragmented thumbnail
  architecture" actually bites in a real desktop. A verification study of pure-Rust
  video decoding, measured on the real corpus, is in
  [`VIDEO-RESEARCH.md`](VIDEO-RESEARCH.md). Summary: MP4 H.264/H.265 decode works in
  pure Rust but cannot seek (so it can only thumbnail the *first* frame of a 1-hour
  file), MKV is advertised but unreachable, and **no pure-Rust VC-1/WMV decoder
  exists** — so video needs a linked-FFmpeg codec backend, which is pending
  approval.

## 5. What is not built

Deliberately absent, per the brief: file operations of any kind (read-only),
plugins, scripting, configuration UI, packaging, remote protocols, theming. The
content engine covers six still-image formats only.

Also absent because the PoC did not need it:

- MIT-SHM uploads (PutImage + `CopyArea` was enough; the numbers above are without
  it, so there is headroom).
- Icons from the icon theme (type badges only).
- Drag and drop, clipboard.
- `inotify` (no live updates from other programs).
- Non-UTF-8 filenames render as `?`.
- Dates are UTC.
- The right pane defaults to `$HOME`.

## 6. What the numbers say about the question

Positive evidence:

- The architecture holds. On-screen-only metadata, zero `statx` during enumeration,
  and virtualised painting produce a listing in 15–40 ms for directories up to
  100k, and ~300 ms at 1M — where 84 % of that is the kernel's own readdir.
- Headroom is large. Frame times sit at 2–7 ms against a 16.7 ms budget while
  decoding images on three cores.
- The syscall gap against Nemo is 484×, and it is structural, not a micro-win.

Negative or unresolved evidence:

- **At 1M entries the file manager is not the bottleneck and cannot be.** 250 ms of
  enumeration is the kernel. Making that feel fast is a UX problem (progressive
  display, remembering scroll position, not blocking on the full scan), not a
  performance problem.
- **Metadata batching in the app is 25× off its own engine.** The engine does
  105 ns/entry with 16 threads; the app does 2,500 ns/entry with ~40-entry batches.
  That is a real, fixable regression and it suggests the "bounded pool" design needs
  a persistent per-pane dirfd and larger batches before it is credible at scale.
- **Memory is not impressive**: 185 MB for 1M entries and up to 281 MB while
  browsing photos. Not disqualifying, but a file manager using a quarter gigabyte
  needs to be worth it.
- **The GUI is ~5k lines for a read-only browser with no file operations.** The
  remaining 80 % of a real file manager (copy/move with conflict UI and undo,
  drag-and-drop, icons, search, tabs, shares) is where the effort actually lives.
  This PoC says nothing about whether *that* is worth it.

## 7. Suggested next experiment

Before committing to a product, spend one more cycle on the two questions the PoC
made sharpest:

1. **Fix metadata batching and re-measure.** Target < 500 ns/entry in the
   application. If that holds, the "bounded worker pool" story is real; if it does
   not, the threading model is wrong and the product plan inherits the problem.
2. **Try the 1M case with progressive display** (paint the first 2,000 names as soon
   as they arrive, stream the rest). If a 1M-entry directory *feels* instant, the
   performance thesis survives contact with real use; if it still feels slow, the
   bottleneck is elsewhere and no amount of syscall work fixes it.
