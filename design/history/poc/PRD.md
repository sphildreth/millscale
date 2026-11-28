# MillScale — Product Requirements

**Status:** draft. A read-only graphical PoC now exists and has been measured;
see [`POC-RESULTS.md`](POC-RESULTS.md) for the evidence and for what it did *not* prove.
**Owner:** — (single maintainer, for now)
**Platform:** Linux x86_64, Cinnamon/X11 on Fedora (primary), GTK-agnostic by design
**Name:** *mill scale* is the brittle oxide flake on hot-rolled steel — the layer of
overhead that has to be broken off before the metal is worth anything.

---

## 1. Problem

Every graphical file manager on Linux makes the same three mistakes:

1. **It calls `stat()` on files it has not been asked to display.** A directory
   listing arrives from the kernel with names *and* types in one `getdents64`
   pass. Most managers throw that away and immediately pay one metadata syscall
   per entry.
2. **It does its filesystem work on the UI thread**, so the interface is exactly
   as fast as the slowest mount the user has ever touched.
3. **It reimplements copying badly** — no reflink, no sparse-file awareness, no
   `copy_file_range`, no cancellation, and an `fsync` per file.

The result, measured on the development machine (20,002 files, btrfs, NVMe):

| Tool | Cost per entry |
|---|---|
| `ls -l` | **5,855 ns** |
| `find -maxdepth 1` | 627 ns |
| MillScale enumeration (names + types, no stat) | **188 ns** |

A 31× spread on the same directory, same page cache, same disk. That spread is
product, not benchmarking.

## 2. Vision

A dual-pane (Orthodox File Manager) file manager for Linux where **the primary
feature is throughput**: reading directories, deleting trees, and moving data at
whatever rate the hardware and the kernel allow — and never slower because of the
file manager itself.

Graphical, because the user works in a Cinnamon desktop all day. Keyboard-driven,
because the OFM genre is a keyboard genre. Fast, because that is the entire point.

## 3. Users

| Persona | What they do | What they need |
|---|---|---|
| **The operator** (primary) | Moves 100 GB trees between local disks and NFS/SMB shares; deletes build artifacts; rsync-shaped work by hand | Honest progress, cancellation, no UI freezes, moves that are actually O(1) |
| **The MC refugee** | Used Midnight Commander for 20 years, wants a graphical one that isn't slower | F5/F6, Tab between panes, type-ahead, quick filter, extension rules |
| **The storage admin** | Mounts shares, checks what's eating space, fixes permissions | Share management, correct metadata preservation, `du`-class insight without blocking |
| **The developer** | Navigates source trees, wants to diff/preview/grep | Fast large-directory handling, instant preview, no spinner |

Explicitly **not** the target user: someone who wants a photo-organizing,
cloud-syncing, thumbnail-pinterest application. That product exists and it is
called Nautilus.

## 4. Non-goals

- Not cross-platform. Linux only. `openat2` and `renameat2` are load-bearing.
- Not a Wayland-first application. X11 first (the maintainer runs Cinnamon).
- Not a cloud client. No Google Drive, no S3, no WebDAV.
- Not a sync engine. No two-way reconciliation, no conflict resolution trees.
- Not an archive manager. Archive browsing is a P2 via a helper, not a core engine.
- Not a11y-complete in v1. AT-SPI is a P2.

## 5. Success metrics

These are release gates, not aspirations. The benchmark harness
(`crates/millscale-bench`) is the arbiter, and a regression on any P0 metric blocks
a release.

### 5.1 Reading

| Metric | Target | Reference |
|---|---|---|
| First paint, 200k-entry directory | **< 150 ms** | Nemo unusable; `ls -l` ≈ 1.2 s |
| Enumeration cost per entry | **≤ 250 ns** | measured 188 ns @ 20k |
| `statx` calls for a first paint | **0** | N/A |
| Concurrent `statx` throughput | **≤ 150 ns/entry** with N threads | measured 105 ns @ 16 threads |
| Sorting 200k names | **< 8 ms** | `strcoll` ≈ 300 ms |
| Visible-window computation per frame | **< 1 ns** | measured 0.46 ns |
| Scrolling frame budget | **< 2 ms CPU** | — |

### 5.2 Moving

| Metric | Target |
|---|---|
| Same-device move, any size | **< 5 ms** (one `renameat2`, verified by `st_dev` compare) |
| Cross-device move, 20 GB | **≥ 2.5 GB/s** on NVMe, ≥ 90% of `cp` |
| Tree copy, 100k small files | **≥ 1.15× `cp -a`** |
| Sparse file copy | **must not densify** (verified by comparing `st_blocks`) |
| Metadata preservation | mode, owner, times, xattrs, ACLs, capabilities — verified by test |

### 5.3 Deleting

| Metric | Target |
|---|---|
| Recursive delete, 100k files | **≥ 1.0× `rm -rf`** (parity is the floor; we win on trash moves) |
| Trash a 100 GB directory | **< 10 ms** (same-fs `renameat2` into `.local/share/Trash`) |
| Cancellation latency | **< 100 ms** from keypress |

### 5.4 Everything else

| Metric | Target |
|---|---|
| Cold start → first paint | **< 60 ms** |
| Resident memory | **< 200 B/entry** + glyph/icon caches |
| Idle CPU | 0.0% (event-driven, no polling) |
| Network shares | **zero synchronous metadata round trips per entry** |

## 6. Requirements

### P0 — v1 cannot ship without these

**Navigation and view**
- R1. Two panes, independent directory, sort, filter, and hidden-file state.
- R2. Tab switches panes. Enter descends. Backspace ascends. Type-ahead jump.
- R3. Fixed-row-height virtualized list; only visible rows are painted.
- R4. Sort by name/size/mtime/type, ascending/descending, directories grouped.
- R5. Quick filter within the pane (`/`), type-ahead select in the pane.
- R6. Tabs per pane, bookmarks, `Ctrl+H` hidden files, `Ctrl+R` rescan.

**File operations**
- R7. Copy, move, delete, rename, mkdir, and the ability to cancel any of them.
- R8. Same-device move is `renameat2`; never a copy when a rename suffices.
- R9. Copy ladder: reflink → sparse-aware kernel copy → kernel copy. Method
  chosen at runtime by capability probe, cached per mount.
- R10. Conflict handling: overwrite / skip / rename / keep both, with "apply to all".
- R11. Trash via the freedesktop spec; same-fs trash is a rename.
- R12. Undo journal for the last N operations (rename back, un-trash).

**Environment**
- R13. Never block the UI thread on a syscall. Ever.
- R14. Correct on btrfs, ext4, XFS, NFSv3/v4, and SMB3.
- R15. Understands `d_type == DT_UNKNOWN` (some FUSE/NFS) by falling back to
  `statx` *only for those entries*.
- R16. Mount and unmount network shares from inside the application.
- R17. Credentials never written to disk in plaintext; kernel keyring preferred.

### P1 — v1.1

- R18. Preview pane: text, hex, image (out-of-process), directory summary.
- R19. Recursive search with streaming results and cancellation.
- R20. Batch rename with a small expression language (no embedded interpreter).
- R21. User-defined actions via declarative rules (see `EXTENSIONS.md`).
- R22. Directory sizes computed on demand, cancellable, never on open.
- R23. Synchronise panes / compare panes.

### P2 — later

- R24. Archive browsing via helper process (libarchive-compatible protocol).
- R25. sftp/ssh destinations.
- R26. Optional embedded scripting (Rhai), off by default.
- R27. AT-SPI accessibility.
- R28. Wayland backend.

## 7. Constraints

| Constraint | Consequence |
|---|---|
| **Performance is the top product requirement** | Every feature answers "what does this cost on the hot path?" |
| **Pure Rust, no C libraries** | No GTK, no glib, no fontconfig linkage, no libxcb. `x11rb` + `fontdb` + `swash`. |
| **Single static binary preferred** | Startup budget and deployment simplicity. |
| **X11 first** | MIT-SHM rendering; XDND drag-and-drop; EWMH hints. |
| **SELinux enforcing (Fedora)** | Never copy `security.selinux` blindly; let the kernel relabel. |
| **Kernel ≥ 5.15** | `openat2`, `copy_file_range`, `statx`, `renameat2`, `io_uring`. |
| **Fedora btrfs defaults** | `compress=zstd:1` changes the reflink cost model (see §8). |

## 8. Findings already established by the PoC

Measured, this machine, 20,002 files, btrfs, `compress=zstd:1`, 3.793 GHz TSC:

| Operation | Cost | Note |
|---|---|---|
| `getdents64` + parse | 188 ns/entry | the kernel's own btrfs readdir is the floor |
| dirent record parse (CPU only) | 7.7 ns/entry | |
| ASCII casefold | 8.0 ns/entry | |
| fold + full sort | 15.1 ns/entry | |
| `statx`, single thread | 1,140 ns/entry | |
| `statx`, 16 threads | **105 ns/entry** | 10.9× — parallelism is not optional |
| `openat2` + `close` | 2,520 ns | |
| `renameat2` (btrfs, 20k-entry dir) | 24,065 ns | **surprisingly expensive** |
| `unlinkat` (btrfs) | 24,487 ns | |
| `FICLONE` 64 MiB, clean file | **3,397 ns/… = 3.40 ms** | reflink is *not* free here |
| `copy_file_range` 64 MiB | 3.55 ms | page-cache resident |
| `walk_tree` per node | 211 ns | |

Three conclusions that shape the design:

1. **The `statx` storm is the whole ballgame.** 1.14 µs × 200k entries = 228 ms of
   pure metadata, worse than the entire enumeration. Parallelism recovers 10×.
   Never stat what isn't visible.
2. **On Fedora's btrfs, reflink is not instant.** `strace` confirms
   `FICLONE` on a clean 64 MiB file takes 3.8 ms. The "copy_file_range is free"
   folklore holds for large uncompressed extents, not for `compress=zstd:1`.
   The copy engine must **measure at runtime per mount** and pick the cheapest
   tier, not assume tier 0 wins.
3. **`rename` and `unlink` on btrfs cost ~24 µs per file.** A 100k-file move is
   2.4 s of pure kernel time and MillScale cannot improve it — but it must not
   *add* to it, and it must batch through `io_uring` and keep the queue deep.

## 9. Risks

| Risk | Likelihood | Mitigation |
|---|---|---|
| Scope creep toward "Nautilus but fast" | High | Non-goals list is normative; every PR cites a requirement |
| Embedded scripting dragging the hot path down | Medium | `EXTENSIONS.md` rule zero: nothing user-supplied on the hot path |
| X11 handwriting taking longer than the engine | Medium | Engine is GUI-free; the shell is replaceable |
| btrfs/SELinux corner cases in metadata copy | High | Conformance test matrix per filesystem, run in CI on loopback images |
| NFS/SMB attribute caching making benchmarks lie | High | Always benchmark cold *and* warm; document `actimeo`/`acregmax` |
| One maintainer | Certain | Ruthless P0 discipline; no feature without a benchmark row |

## 10. Open questions

1. Does X11-only cost us the Fedora 45 default if it moves to Wayland-only?
   (Cinnamon is X11 today; a Wayland backend is P2 but the engine must not assume X.)
2. Do we support in-process Rust plugins at all, or is out-of-process universal?
   (`EXTENSIONS.md` argues for out-of-process only, with one exception.)
3. Is a persistent on-disk index ever justified? Current answer: **no** — an index
   that can go stale is worse than a 188 ns/entry scan.
4. Minimum kernel: 5.15 (Ubuntu 22.04) or 6.1? `openat2` sets 5.6 as the floor.
