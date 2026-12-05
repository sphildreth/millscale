# MS-115 search evidence (2026-12-04)

All fixtures are synthetic and were generated under the ignored `.cache/perf/`
tree. No personal file, home path, cache or Trash directory was read.

- `bench.txt` — `target/release/millscale --search-bench …` twice per workload:
  `tree100k` (100,000 files in 1,000 directories), `content20k` (20,000 files,
  ≈79 MiB, every 10th containing `needle`) and `content100k` (five hardlinked
  copies of `content20k`). Source page cache was warm. The 100k content run hits
  the 5,000-result cap after 50,296 entries.
- `name-script.jsonl` / `name-dump.json` — headless Weston, 1600×1000, four-file
  tree: `Ctrl+Shift+F`, type `needle`, Enter, two results, Enter reveals
  `needle.txt`.
- `content-script.jsonl` / `content-dump.json` — same window on `content20k`:
  enable **Search inside files** and start; 2,000 results.
- `ui-frames-script.jsonl` / `ui-frames-dump.json` — same window on
  `content100k`: content search while 20 scripted wheel steps run. 5,000 results,
  64 application frames, p50 7.38 / p95 8.72 / p99 10.60 / max 14.14 ms.

Reproduce from the repository root after `cargo build --release`; the harness
arguments are in `SESSION-12.md`. No query or result path is present in the
telemetry dumps.
