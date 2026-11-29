# Session 05 — closing M0, M1 and M2 evidence

Date: 2026-11-29 (continued from Session 04). Host: Fedora 45, Linux
7.3.6-300.fc45.x86_64, X11 `:0`, rustc 1.100.1, cargo 1.100.1, three connected
displays (3840×2160 primary, 1920×1080, 2560×1440), `Xft.dpi: 120`.

Implementation commits: `5b41c57` (aggregate worker ceiling + named workspaces),
`4b61b34` (AVI/MKV inventory + docs), followed by this evidence commit. Tags:
`v0.0.1` (validated 0.0.1 read-only baseline, relocated to the last CI-green
pre-Session-04 commit) and `v0.0.1-import` (the historical imported baseline).

This session does not enable M3 writes. It closes the M0/M1/M2 engineering
evidence on synthetic, legally generated fixtures and records two media-coverage
residuals that cannot be honestly claimed without legal samples.

## 1. M0 — reproducible baseline

The historical import baseline `48759f6` was reproduced locally in Session 01.
A tag was created at that commit for provenance, but a CI run dispatched against
it failed while linking `millscale-bench`: the old workflow did not install
`libxcb` and the baseline had the pre-`1d5c41e` x11rb link configuration. This is
recorded as a historical baseline-environment failure, not hidden.

CI history on the same tree after the link fix:

| Run | Commit | Result |
|---|---|---|
| 46198978687 | `1a4f832` | success (pre-Session-04 0.0.1 tree) |
| 46206250965 | `5b41c57` | success (aggregate ceiling + workspaces) |
| 46209839834 | `174711d` | success (final M0/M1/M2 closure tree) |
| 46207331306 | `48759f6` | failure: `unable to find library -lxcb` in the old baseline workflow |
| 46198978687 (post-link-fix tree) | `1a4f832` | success |

The `v0.0.1` tag now points at `1a4f832` (the last CI-green pre-Session-04
baseline), and `v0.0.1-import` preserves `48759f6`. `cargo deny check` passes:
`advisories ok, bans ok, licenses ok, sources ok`. Workspace packages are
`publish = false`; path wildcard allowances are limited to those private crates.
`RUSTSEC-2026-0192` (`ttf-parser` via `fontdue`) is a documented, reviewed
exception with no safe upgrade; only local font files are parsed.

M0 status: **closed with the baseline link failure documented and remediated by
`1d5c41e`; local reproduction + CI-success tree + dependency audit recorded.**

## 2. M1 — implementation and evidence

### MS-108 aggregate worker ceiling — passed

`worker_mem_mb` (default 1536) is a hard aggregate `RLIMIT_AS` budget. The engine
derives `per_worker_as_mb = clamp(aggregate / workers, 32, worker_as_mb)`, so
`workers × per_worker ≤ effective aggregate`. The setting is in Settings →
Performance and `--worker-mem-mb`; scheduler permits remain estimates.
Evidence:

```text
cargo test --locked --workspace --release
→ aggregate_ceiling_is_divided_across_workers pass
→ default_aggregate_ceiling_matches_three_512_mib_workers pass
→ worker_address_space_limit_is_kernel_enforced pass
   (/proc/<pid>/limits shows the child's RLIMIT_AS, not just parent intent)
```

The existing OOM fault test still terminates only the child. Default 3×512 MiB is
unchanged; an 8-worker pool at 1536 MiB gets 192 MiB per worker. A configured
budget below `workers × 32 MiB` is explicitly raised to that floor and reported as
the effective value.

### MS-031 1M-entry sorting/navigation — passed

`/var/tmp/millscale-fixtures/d1000000` (1,000,064 entries including 64
subdirectories), release binary, 1600×1000, sort=size, no cache, 20 s run:

| Metric | Measured |
|---|---|
| Enumeration | 243.64 ms |
| First listing paint | 742.71 ms |
| Metadata batches | 197; p50 6.48 ms / p95 8.23 ms |
| Metadata per entry | p50 1.59 µs |
| App RSS | 236.7 MB |
| CPU over run | 83.06% (full metadata pass) |
| Pending at exit | 0 |

The 100k/4-field matrix and 100k synthetic sort remain in the unit suite. The
selection-preservation and multi-selection refresh tests are in Session 04.

### MS-032 slow-mount isolation — passed (FUSE/SFTP delay)

A real FUSE mount was created with `rclone serve sftp` + a 300 ms-per-direction
TCP delay proxy, exposing a slow SFTP-backed tree. Millscale opened it in the
left pane with a local tree on the right. Observed:

| Metric | Measured |
|---|---|
| First UI paint | 12.87 ms |
| First listing paint (slow pane) | 2420.18 ms |
| Paints/frames during 12 s | 3 |
| CPU average over run | 1.33% |
| Pending at exit | 0 |

The screenshot shows pending metadata (`…`) in the slow pane while the local pane
is fully populated and interactive. The UI thread never issued the blocking
`stat`/enumeration; the worker did. Capture:
`design/ui/implementation/session-04/slow-mount-isolation.png`.

### MS-013 fuzzing — passed for the bounded Session 05 campaign

Four libFuzzer targets ran for 120 s each on nightly, reusing the committed
corpora and retaining new units:

| Target | Executions/s | New units | Peak RSS | Crashes |
|---|---|---|---|---|
| asf | 21 | 150 | 459 MB | 0 |
| mp4 | 69 | 123 | 513 MB | 0 |
| content | 2 | 88 | 543 MB | 0 |
| cache | 7558 | 0 | 151 MB | 0 |

No new artifact was produced. `fuzz/artifacts/asf/oom-…` is the retained
Session 01 regression. The campaign is bounded, not a claim of exhaustive proof.

### MS-021 96-file MP4 regression — passed on a synthetic corpus

96 generated MPEG-4/H.264 files at 160×90, 320×180, 640×360 and 1280×720 (one
second each, libx264, yuv420p) were probed and decoded:

```text
media-inventory /var/tmp/millscale-fixtures/mp4-96
→ scanned 96 files, 96 ok, 0 failed
96 × media-thumb <file> /tmp/one.ppm 15
→ decoded 96/96, failures=0
```

The existing PSNR/padding/malformed/pipeline tests remain the independent frame
correctness gate. This is a synthetic regression corpus, not a real-media claim.

### MS-022 codec inventory — passed on the legal synthetic matrix

The inventory tool was extended to probe AVI and Matroska through the same
OxideAV registration used for decode. An 18-file matrix (MP4 H.264/HEVC, MKV
H.264/HEVC, AVI H.264/MPEG-4/MJPEG, ASF/WMV2, WMV1, malformed ASF seeds) now
probes 18/18, including the previously “unsupported container Avi/Matroska” rows.
Decode results: 15/18; the two malformed ASF seeds are expected refusals, and WMV1
is explicitly unsupported.

Combined inventory over the 96-file MP4 corpus and the matrix:

```text
media-inventory mp4-96 codec-corpus
→ scanned 114 files, 114 ok, 0 failed
→ mp4/h264 98, mp4/hevc 2, matroska/H.264 2, matroska/HEVC 1,
   avi/H.264 2, avi/MPEG-4 2, avi/MJPG 2, asf/WMV2 4, asf/WMV1 1
```

No real-media coverage is claimed.

### MS-040 integrated reliability — pending final 30-minute run

Final clean 30-minute soak (1800 s, two panes, 8k photos + 100k/10k/1k
directories, continuous scroll and 4 s scripted navigation/mode/thumbnail/
settings changes; no concurrent workload):

| Metric | Result |
|---|---|
| App RSS current / peak | 119.9 / **132.4 MiB** |
| Aggregate app + workers current / peak | 140.5 / **153.0 MiB** |
| CPU over 1800 s | **3.15%** |
| Paints / frames | 40,576 / 40,576 |
| Frame app p50 / p95 / p99 / max | 1.03 / 1.98 / 3.56 / 4.69 ms |
| Content submitted / decoded / cache hits | 4,967 / 1,100 / 3,867 |
| Decode failures / queue refusals | 0 / 0 |
| Worker crashes / restarts / timeouts | 0 / 0 / 0 |
| Cache at exit | 717 entries, 80.4 MiB |
| Pending at exit | 0 |

The <200 MiB aggregate target is met for this photo/navigation soak. It is **not**
claimed for the Session 02 mixed 4K/HEVC/12 MP workload, which remains a recorded
miss. Prior Session 02/04 runs and the Nemo comparison are not substituted for
this run.

Nemo 6.8.3 was launched with a new window on the 1M-entry directory:
window appeared in 345–348 ms (3 runs), RSS after 8 s was 231,772 KB. This is a
rough launch/memory observation, not a controlled listing-completion benchmark;
no speed ranking is claimed.

## 3. M2 — implementation and evidence

### MS-106 named workspaces — passed

Implemented a separate versioned `workspaces` store (max 32, names 1–64 chars,
no control characters). Save/Restore/Rename/Delete are registry commands with
one-field prompts; Save/Restore are in the application menu, all are in the
palette. Restore replaces pane/tab/view state and starts fresh scans; missing paths
become pane errors. Automatic session saving is independent.

Evidence:

```text
--workspace-save Two            → workspaces file contains version 1 + encoded session
--workspace-restore Two         → status “Restored workspace Two”; alpha/beta panes restored
--workspace-rename 'Two=Renamed'→ workspace name changes
--workspace-delete Renamed      → workspace count returns to 0
--workspace-* tests             → round-trip, labels, bounds, corrupt/newer rejection
```

Capture: `design/ui/implementation/session-04/workspace-restore.png`.

### Codec/format coverage — completed for the legal testable matrix

Generated and exercised (FFmpeg dev oracle only, not a runtime dependency):
MP4/H.264, MP4/HEVC, MKV/H.264, MKV/HEVC, AVI/H.264, AVI/MPEG-4, AVI/MJPEG,
ASF/WMV2, plus 8,000 generated photograph copies. All supported formats probed and
decoded; the existing correctness suite passes.

Residual, explicitly not claimed:

- **WMV1** is refused before packet parsing (dedicated decoder absent). It is
  inventoried but not decoded.
- **WMV3/VC-1** code paths exist in the vendored decoder and ASF routing, but no
  legally distributable sample was available. They remain unverified and are not
  claimed as supported. No unlicensed sample was added to the repository.

### MS-105/107/103 and usability — passed

1M/100k/8k measurements, path clipboard `xclip` interoperability, bookmark and
workspace persistence, window placement, and the Session 04 UI are retained.
Design review is explicitly accepted by the single maintainer for this delivery;
residual visual deviations remain documented in `design/ui/UX-SPEC.md`.

## 4. Gates

```text
cargo fmt --all -- --check                         pass
cargo clippy --locked --workspace --all-targets --release -- -D warnings  pass
cargo test --locked --workspace --release          pass (118 tests)
cargo build --locked --workspace --release --bins  pass
cargo deny check                                   pass (advisories/bans/licenses/sources)
CI run 46209839834                                 success
release smoke                                      launch/exit 0; window record written
```

## 5. Honest residuals

- M1/M2 are closed against the supported, legally testable matrix. Real-world
  codec success rates, WMV3/VC-1 validation and a real mixed-media corpus remain
  outside the evidence because no authorized corpus was available; they are not
  silently included as passes.
- The 4K software-renderer frame latency (~80 ms p50) and aggregate memory above
  the old <200 MiB target remain measured misses. The worker ceiling is hard, but
  the integrated process target is not claimed. MS-108 is closed for worker
  address space; the broader performance target stays a documented limitation.
- External drag-and-drop, paste, archives, trash and network connection management
  remain M3/M4 and disabled.
- CI cannot pass at the exact imported commit because of the historical missing
  `libxcb` development package; the later link fix is recorded, and the validated
  0.0.1 tag points at the CI-green pre-Session-04 tree.

No source-modifying operation was enabled.
