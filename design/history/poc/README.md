# MillScale

**mill scale** *(n.)* — the brittle oxide flake on hot-rolled steel; the layer of
overhead that has to be broken off before the metal is worth anything.

A dual-pane file browser whose first requirement is throughput. This repository is
currently **a performance experiment, not a product**: it exists to determine
whether building MillScale is worth the effort. It may be discarded.

Read [`docs/POC-RESULTS.md`](POC-RESULTS.md) for the evidence.

```bash
cargo run --release                                    # browse $PWD vs $HOME
cargo run --release -- --left ~/Pictures --right ~/src  # explicit panes
```

Read-only. No file operations, by design.

---

## Controls

| Key | Action |
|---|---|
| `Tab` | switch pane |
| `↑` `↓` `Home` `End` `PgUp` `PgDn` | move |
| `Enter` / double-click | descend |
| `Backspace` | parent directory |
| `t` | cycle detailed → thumbnail grid → preview (per pane) |
| `s` / `S` | cycle sort key (name → size → date) / reverse |
| `r` | rescan |
| `F1` | metrics panel |
| `q` / `Esc` | quit |
| mouse wheel | scroll |

Useful flags: `--mode detailed|thumbs|preview`, `--sort name|size|date`,
`--cache-dir DIR`, `--cache-mb N`, `--no-cache`, `--clear-cache`,
`--content-workers N`, `--content-queue N`, `--content-mem-mb N`,
`--rescan-every MS`, `--scroll-bench SECS`, `--exit-after SECS`, `--dump FILE`.
`--help` lists them.

Content engine benchmarks and fault injection:

```bash
cargo run --release --bin thumbbench -- --dir ~/Pictures --cold --warm --faults
```


## What it does

- Two independently navigable panes, each with its own directory, sort, mode, and
  scroll position.
- Virtualised listings: only visible rows are composed; scrolling is a server-side
  X11 `CopyArea` plus one strip repaint.
- Detailed listing: name, type, size, modification time.
- Thumbnail grid and full-pane preview modes, per pane, decoded **in-process** by
  compiled-in Rust: JPEG, PNG, WebP, GIF, BMP, TIFF. No external thumbnailer, no
  thumbnail service, no plugin, no CLI tool. See
  [`docs/CONTENT-ENGINE.md`](CONTENT-ENGINE.md).
- Embedded EXIF thumbnails are used when they are big enough, EXIF orientation is
  honoured, and JPEGs are decoded at reduced resolution (1/2, 1/4, 1/8) when that
  is all the size requires.
- A MillScale-owned persistent thumbnail cache that repairs itself: corrupted
  entries are detected by CRC and regenerated, replaced images are detected by
  size+mtime and regenerated, deleted caches are simply rebuilt. There is no
  "clear your cache" step.
- No filesystem work on the UI thread; obsolete work is abandoned on navigation and
  on fast scrolling.
- Live telemetry in the status bar, and a full metrics panel on `F1`: enumeration
  time, metadata cost, header-probe time, scan→paint latency, frame times, RSS,
  CPU, thumbnail cache size and hit rate, pending work.

## What it does not do

No copy/move/delete, no plugins, no scripting, no configuration screen, no
packaging, no remote filesystems, no theming. No icons beyond type badges, no
drag-and-drop, no `inotify`, no clipboard. Non-UTF-8 names render as `?`. Dates are
UTC. Content covers six still-image formats plus **native video thumbnails** for MP4/H.264
and WMV2 — decoded in-process by pure Rust (`millscale-media`), with duration badges,
full-pane previews and the same self-healing cache. Unsupported containers (AVI,
MKV, WMV1) render an explicit placeholder with the reason. No video playback, no
PDF/font previews, and GIF shows its first frame only. Details:
[`docs/VIDEO-ENGINE-POC.md`](VIDEO-ENGINE-POC.md).

## Measured, on this machine

Ryzen 9 3900X, kernel 7.3.4, btrfs `compress=zstd:1`, NVMe, X11/Cinnamon.
Full tables and caveats: [`docs/POC-RESULTS.md`](POC-RESULTS.md).

| entries | enumerate p50 | scan→painted listing | frame p50 | frame p99 | RSS peak |
|---|---|---|---|---|---|
| 1,000 | 0.33 ms | 15.3 ms | 2.1 ms | 6.4 ms | 53 MB |
| 10,000 | 2.63 ms | 19.5 ms | 2.0 ms | 9.1 ms | 54 MB |
| 100,000 | 24.4 ms | 40.4 ms | 2.2 ms | 6.9 ms | 62 MB |
| 1,000,000 | 250 ms | 298 ms | 2.5 ms | 7.5 ms | 185 MB |

8,000 photographs, thumbnail grid, full GUI (1600×900):

| | cold thumbnail cache | warm thumbnail cache |
|---|---|---|
| first thumbnail visible | **33.8 ms** | **21.1 ms** |
| viewport complete | **207.7 ms** | **21.1 ms** |
| decoded / cache hits | 59 / 14 | 0 / 59 |
| peak RSS | 60 MB | 57 MB |

Engine alone (no GUI): first thumbnail **5.75 ms** cold, **0.12 ms** warm; viewport
complete 202.9 ms cold, **1.57 ms** warm; 47.6 MiB read from storage cold, **0** warm.
Under continuous scrolling with decoding in flight: frame p50 1.68 ms / p99 4.48 ms.

Same 100,000-entry directory, 5-second syscall profile:

| | MillScale | Nemo |
|---|---|---|
| total syscalls | **186** | 90,089 |
| `newfstatat` | 3 | 80,060 (71,645 failed) |
| window mapped (external stopwatch) | **20 ms** | 490 ms |

## Layout

```
Cargo.toml                 workspace root *is* the app package (`cargo run`)
crates/
  millscale-sys/           raw syscalls via inline asm; zero dependencies
  millscale-io/            getdents64 scan, statx pool, walker, copy ladder
  millscale-index/         name arena, fold keys, sort, viewport model
  millscale-bench/         nanosecond harness + fixtures + cache evictor
  millscale-content/       the native content engine (lib) + thumbbench
  millscale-gui/           the X11 application (sources; built by the root package)
docs/                      PRD, SPEC, EXTENSIONS, BENCHMARKS, POC-RESULTS
scripts/                   bench.sh, compare.sh, report.py
```

Dependencies, deliberately: `x11rb`, `image`, `jpeg-decoder`, `fast_image_resize`,
`fontdue`. Nothing else. No C libraries, no GTK, no async runtime, no external
processes in the content path.

## Design rules that survived the experiment

1. Enumeration never calls `statx`; `d_type` is enough for a first paint.
2. Only visible entries get metadata.
3. No syscall on the UI thread.
4. No per-entry allocation; one arena, one reused 512 KiB buffer.
5. No per-row widget; rows are drawn.
6. Same-device move is `renameat2` (specified, not implemented — read-only).
7. No `fsync` per file.

## Documentation

| Document | Contents |
|---|---|
| [`docs/CONTENT-ENGINE.md`](CONTENT-ENGINE.md) | **the native content engine**: decoder ladder, limits, cache format, fault results |
| [`docs/VIDEO-ENGINE-POC.md`](VIDEO-ENGINE-POC.md) | **pure-Rust video thumbnails**: the `millscale-media` crate, oracle-verified correctness gates, and corpus-wide measurements |
| [`docs/VIDEO-RESEARCH.md`](VIDEO-RESEARCH.md) | earlier (partly superseded) survey of pure-Rust codecs and the FFmpeg trade-off |
| [`docs/POC-RESULTS.md`](POC-RESULTS.md) | **measured evidence**, findings, what broke, what is unresolved |
| [`docs/BENCHMARKS.md`](BENCHMARKS.md) | how to reproduce, metric definitions, Nemo comparison protocol |
| [`docs/PRD.md`](PRD.md) | product requirements, success metrics, priorities |
| [`docs/SPEC.md`](SPEC.md) | architecture, syscall contracts, threading, NFS/SMB |
| [`docs/EXTENSIONS.md`](EXTENSIONS.md) | plugins, actions, scripting, and why not `dlopen`/WASM |

## License

MIT OR Apache-2.0
