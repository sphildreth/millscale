# MillScale — Technical Specification

**Status:** draft, mirrors the PoC in `crates/`
**Companion docs:** `PRD.md` (why), `EXTENSIONS.md` (plugins and scripting)

---

## 0. Scope of this document

`crates/millscale-sys`, `millscale-io`, and `millscale-index` exist and are
benchmarked. `millscale-x11`, `millscale-text`, and `millscale-app` are specified
here and not yet written. Every performance claim below that says *measured* comes
from `crates/millscale-bench` on the development machine.

---

## 1. Invariants

These are not guidelines. A patch that violates one is rejected regardless of what
it enables.

| # | Invariant | Enforcement |
|---|---|---|
| I1 | **Enumeration never calls `statx`.** `d_type` is enough for a first paint. | code review + bench row `statx calls == 0` |
| I2 | **Only visible entries get metadata**, plus a bounded prefetch window. | stat queue is keyed by viewport distance |
| I3 | **No syscall on the UI thread** except X11 I/O and `read(eventfd)`. | UI thread has no `millscale-io` imports |
| I4 | **No per-entry allocation** during enumeration. One arena, reused buffers. | `parse_into` takes `&mut NameTable` |
| I5 | **No per-row widget.** Rows are drawn, not constructed. | no toolkit |
| I6 | **Same-device move is `renameat2`.** Never a copy when a rename suffices. | `same_device()` check, tested |
| I7 | **No `fsync` per file.** Writeback is paced, not forced. | code review |
| I8 | **No user-supplied code on the hot path.** | `EXTENSIONS.md` rule zero |
| I9 | **No recursive `inotify`.** Watch visible directories only. | watch registry keyed by path |

---

## 2. Crate layout

```
millscale/                      workspace
├── crates/
│   ├── millscale-sys/          raw syscalls, ABI constants, statx, TSC timing
│   │                           deps: none
│   ├── millscale-io/           enumeration, metadata, walk, copy, move, delete
│   │                           deps: millscale-sys
│   ├── millscale-index/        arenas, fold keys, sort, viewport
│   │                           deps: millscale-io
│   ├── millscale-text/         fontdb + swash, glyph atlas                    [P2]
│   ├── millscale-x11/          x11rb, SHM surface, input, XDND                [P2]
│   ├── millscale-app/          event loop, panes, keymap, op queue  [bin: millscale]
│   └── millscale-bench/        the harness that keeps everyone honest
└── docs/
```

### Dependency policy

| Allowed | Why |
|---|---|
| `x11rb` | pure-Rust X11 protocol over the socket; no `libxcb` |
| `fontdb`, `swash` (or `skrifa`+`zeno`) | parse system font metadata and rasterize, without linking `fontconfig`/`harfbuzz` |
| `std` | threading, mpsc, allocation |

| Forbidden | Why |
|---|---|
| any `-sys` crate, anything with a `build.rs` that runs `pkg-config` | breaks the single-binary, no-C-deps constraint |
| GTK / glib / Qt / SDL / winit | C or heavyweight; also I5 |
| `wgpu`, `vulkano` | 150 crates to draw rectangles |
| `tokio`, `async-std` | an async runtime for an event loop we already have |
| `walkdir`, `notify`, `glob` | they build paths and allocate per entry; that is exactly what we are avoiding |
| `libc`, `nix`, `rustix` | we already have the syscalls; see §3 |

---

## 3. Syscall layer (`millscale-sys`)

Every syscall is inline asm on x86_64:

```rust
asm!("syscall", inlateout("rax") n => ret, in("rdi") a1, ..., lateout("rcx") _, lateout("r11") _);
```

Constants are transcribed by hand from the uapi headers, with the `statx`
struct's 256-byte size asserted at compile time. Rationale: the ABI *is* the
architecture here, and a bindings crate would hide the very cost we are measuring.

### Contract

- Every wrapper returns `SysResult<T>`, where `-4095..=-1` becomes `Errno`.
- No wrapper allocates.
- Paths are `*const u8`, NUL-terminated. **Never** a `PathBuf` in the hot path.
- `openat2(dirfd, name, RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS)` is the only way
  to descend; a fallback to `openat` exists for kernels/sandboxes that refuse it.

### Minimum kernel

5.15 for `openat2` + `statx` + `renameat2` + `copy_file_range`. `io_uring` is
used opportunistically (batch `statx`/`unlinkat`), never required.

---

## 4. Enumeration (`millscale-io::dirent`)

```rust
struct Ent { off: u32, len: u32, dtype: u8 }   // 12 bytes
struct NameTable { names: Vec<u8>, ents: Vec<Ent> }  // names NUL-terminated
```

- Read buffer: **512 KiB**, caller-owned, one per pane, reused for the process
  lifetime. (glibc uses 32 KiB; the difference is measurable above ~50k entries.)
- `getdents64` is read in a loop until 0; each buffer is walked by `d_reclen`, and
  names are appended to the arena with a trailing NUL so they can be handed
  straight to `statx`/`openat` with no copy.
- The directory fd's position persists, so `scan()` **rewinds** with
  `lseek(fd, 0, SEEK_SET)` before reading. This is not optional: without it a
  rescan silently returns nothing. (The bench harness caught this.)
- `.` and `..` are skipped at parse time.
- `DT_UNKNOWN` entries are counted and exposed via `Ent::is_unknown()`; only those
  are eligible for an eager `statx`.

**Measured:** 188 ns/entry end-to-end, 7.7 ns/entry for the parse itself.
The 180 ns difference is `btrfs`'s own readdir, and it is the floor.

### Arena sizing

`names.len() / n_entries` measured at **9 B/entry** for 8-character names.
Budget: `capacity = entries * 24` bytes for names, `entries * 12` for `Ent`.

---

## 5. Metadata (`millscale-io::statx`)

```rust
statx(dirfd, name, AT_SYMLINK_NOFOLLOW | AT_STATX_DONT_SYNC, STATX_BASIC_STATS, &mut stx)
```

- `AT_STATX_DONT_SYNC` is mandatory: on network filesystems it suppresses the
  forced revalidation round trip, which is the difference between a 100 ns
  dcache hit and a 500 µs LAN round trip.
- One `statx` per entry, ever. No `stat`+`lstat`+`access`+`open` sequences.
- A 16-thread pool, default `min(16, nproc/2)`.
  **Measured: 1,140 ns (1 thread) → 105 ns (16 threads).** 10.9×.
- Queue ordering is by distance from the viewport top, so the rows the user is
  looking at arrive first, and a fast scroll cancels outstanding work.

### Generation counters

Every scan bumps `pane.generation`. Stat workers capture the generation they were
spawned for and drop results whose generation is stale. No locks on the UI side.

---

## 6. Traversal (`millscale-io::walk`)

Relative-fd walk, per depth level:

```rust
openat2(dirfd, child, &OpenHow { flags: O_RDONLY|O_DIRECTORY|O_CLOEXEC,
                                 resolve: RESOLVE_BENEATH|RESOLVE_NO_MAGICLINKS })
```

- No path construction, no `PATH_MAX`, no repeated resolution from `/`.
- A per-depth `NameTable` pool avoids allocating per directory.
- Child names are copied into a 256-byte stack buffer before recursion, because
  recursion reuses the per-depth table.
- Symlinks are counted, never followed.
- `MAX_DEPTH = 128`; exceeding it increments an error counter, never panics.

**Measured:** 211 ns/node.

---

## 7. Copy engine (`millscale-io::copy`)

### The ladder

| Tier | Call | Precondition | Cost model |
|---|---|---|---|
| 0 | `ioctl(FICLONE)` | same fs, fs supports reflink, dst empty | measured **3.4 ms / 64 MiB** on btrfs+zstd — *not* free |
| 1 | `copy_file_range` loop, 1 MiB | any | measured 3.6 ms / 64 MiB, page-cache resident |
| 2 | `SEEK_DATA`/`SEEK_HOLE` + tier 1 per extent | sparse | must not densify |
| 3 | `preadv`/`pwritev` + `O_DIRECT` | page-cache-hostile | P2 |

Tier selection is a **runtime capability probe, cached per `st_dev`**, not a
compile-time assumption. The PoC disproved the folklore: on a Fedora-default
`compress=zstd:1` btrfs volume, cloning 64 MiB costs 3.8 ms (`strace`-verified),
essentially the same as a kernel copy. A file manager that always tries reflink
first and *does not measure* will not be faster than `cp`.

### Rules

- `fallocate(FALLOC_FL_KEEP_SIZE)` before streaming, so progress is accurate and
  the allocator is not guessing.
- `posix_fadvise(POSIX_FADV_SEQUENTIAL)` on the source;
  `DONTNEED` on huge files after completion, so a 500 GB copy does not evict the
  user's working set.
- Parallelism is **across files**, never within one file. Parallel chunks contend
  on btrfs extents and lose.
- Cancellation is an `AtomicBool` checked every 1 MiB. Progress is bytes written,
  never a re-`stat`.
- Metadata: `fchmod`, `fchown` (best effort), `utimensat`, `listxattr`/`getxattr`
  through a readable fd (`O_PATH` fds fail `fgetxattr`), preserving
  `system.posix_acl_*` and `security.capability`.
- **Never** copy `security.selinux`; the kernel labels the destination. Copying a
  label from an untrusted source is a security bug on Fedora.
- No `fsync` per file. Optional `sync_file_range` pacing; `fsync` only if the user
  explicitly asks for durability.

---

## 8. Move and delete

### Move

```
if same_device(src_dir_st, dst_dir_st):
    renameat2(dirfd_src, name, dirfd_dst, name, RENAME_NOREPLACE)
else:
    copy ladder → verify → unlinkat(src)
```

`st_dev` is compared **once per operation** from the two directory `statx` calls,
not per file. Target: **< 5 ms for any size**, met by construction.

`RENAME_NOREPLACE` rather than a pre-check-plus-rename race.

> Measured reality check: on this btrfs volume `renameat2` costs **24 µs** per file.
> That is the kernel's transaction cost, not ours. Moving 100k files is ~2.4 s of
> unavoidable kernel time; MillScale's job is to emit those renames in a deep
> `io_uring` queue and never add to it.

### Delete

- Recursive: relative-fd walk emitting `unlinkat(fd, name, 0)` then
  `unlinkat(fd, name, AT_REMOVEDIR)` bottom-up.
- `io_uring` batching when available; per-file syscall otherwise.
- Trash: same-fs delete is `renameat2` into `~/.local/share/Trash/files`, which
  makes trashing a 100 GB tree a **sub-10 ms** operation. `.trashinfo` is written
  by us per the freedesktop spec.
- No `rm -rf` shelling out, ever: no progress, no cancellation, no error recovery.

> Measured: `unlinkat` on btrfs is 24.5 µs/file. On btrfs this is ~10× ext4. Users
> will notice, and the honest answer is "your filesystem is the bottleneck",
> surfaced in the UI rather than hidden.

---

## 9. Threading model

```
┌─────────────── UI thread ───────────────┐
│ poll(x11_fd, wakeup_eventfd)            │
│ input → keymap → command                 │
│ paint dirty rows → SHM PutImage          │
└───────▲──────────────────────────┬──────┘
        │ mpsc<UiEvent>            │ commands
┌───────┴──────────┐     ┌─────────▼─────────┐
│ scan worker /pane│     │ stat pool (N)      │
│ getdents64 only  │     │ viewport-ordered   │
└──────────────────┘     └────────────────────┘
┌──────────────────┐     ┌────────────────────┐
│ op worker        │     │ watch thread       │
│ copy/move/delete │     │ inotify, 2 dirs    │
└──────────────────┘     └────────────────────┘
```

- Exactly one UI thread. It never calls into `millscale-io`.
- `std::sync::mpsc` for results; `eventfd` to wake the poll loop. No async runtime.
- The op worker is one-at-a-time per pane, so two panes can move in parallel but a
  single pane cannot have two operations fighting.
- All long operations expose: `CancellationToken` (atomic), `Progress` (atomic
  counters), and a bounded error log.

---

## 10. Rendering (`millscale-x11`)

Deliberately boring:

- **MIT-SHM** shared memory segment as the back buffer; `XShmPutImage` of the
  dirty **bounding box** per frame. Fallback: `PutImage`.
- 32-bit ARGB. A 4K full repaint is 33 MB of blits ≈ 3 ms; with damage rects it is
  normally tens of KB.
- Rows are drawn: `y = i * row_h - scroll_y`. Only `Viewport::window()` is visited.
- **Glyph atlas:** 8-bit alpha masks packed into 512×512 pages, LRU. Text is an
  alpha blit, not a shaped-per-frame operation.
- **Text:** `fontdb` for discovery (reads `/etc/fonts` and font dirs directly, no
  `fontconfig` linkage), `swash` for shaping and rasterization, cache keyed by
  `(font_id, size_px, glyph_id)`.
- Icons: freedesktop theme index parsed once at startup, mmap'd PNG/SVG, scaled to
  the row height, cached as ARGB. SVG rasterization via `resvg` (pure Rust) on
  first use only.
- No compositing, no GPU, no animations beyond smooth scrolling.

**Measured:** visible-window computation is **0.46 ns/frame**. There is no layout
pass because there is no layout.

### Damage tracking

Each pane maintains a dirty row range. A stat result marks one row dirty. The
paint step unions dirty rectangles, clamps to the viewport, and issues one blit.

---

## 11. Input model

- Keyboard: `x11rb` `GetKeyboardMapping` at startup to build `keycode → keysym`;
  own modifier state machine. (No `libxkbcommon` — it is C, and we need a keymap
  table, not an IME.)
- Keymap: `Tab` pane switch, `Enter` descend, `Backspace` ascend, `F5` copy,
  `F6` move, `F7` mkdir, `F8` delete, `F9`/`F10` menu/quit, `Ctrl+H` hidden,
  `Ctrl+R` rescan, `/` filter, `Space` preview, type-ahead jump, `Ins`/`+` select.
- Clipboard: `PRIMARY` and `CLIPBOARD` with `text/uri-list` — implemented directly;
  file copy/paste between MillScale and Nemo is a P0 compatibility requirement.
- Drag and drop: **XDND** (X11). This is the single largest piece of surface we
  must hand-write, and the reason we do not use a toolkit: `x11rb` exposes the
  protocol, so `XdndEnter`/`XdndPosition`/`XdndDrop`/`XdndSelection` are explicit
  rather than behind three abstraction layers.
- Mouse: click, ctrl-click, shift-click range, double-click open, wheel with
  pixel-precise deltas.

---

## 12. Network filesystems

### 12.1 Discovery

- `/proc/self/mountinfo` (field 5 is the mount point, octal-escaped — must be
  decoded) joined with `/proc/self/mounts` for options.
- `statfs` `f_type` identifies the filesystem: `NFS_SUPER_MAGIC = 0x6969`,
  `CIFS_MAGIC_NUMBER = 0xFF534D42`, `SMB2_MAGIC_NUMBER = 0xFE534D42`.
- Per-mount capability record, probed once:

```rust
struct MountCaps {
    dev: (u32, u32),
    kind: MountKind,          // Local | Nfs | Smb | Fuse | Unknown
    reflink: bool,            // FICLONE actually succeeded on a scratch file
    hole_aware: bool,         // SEEK_HOLE returned something sane
    server_copy: bool,        // copy_file_range moved data in one call
    noatime: bool,
    attr_cache_ms: u32,       // from actimeo/acregmax/actimeo, else 0
}
```

The probe is how the copy ladder stops guessing. It is cached per `st_dev` for the
process lifetime and invalidated on remount.

### 12.2 What we require the mount to look like (documented, not enforced)

**NFS**
```
rsize=1048576,wsize=1048576,nconnect=8,hard,proto=tcp,
lookupcache=positive,ac,noatime
```
- `nconnect=8` is the single biggest win for parallel small-file work: it gives
  independent TCP connections instead of serialising on one.
- `lookupcache=positive` avoids revalidating every negative/positive dentry.
- `hard` (default) over `soft`: `soft` silently returns `EIO` and corrupts copies.
- NFSv4.2 server-side `COPY`: `copy_file_range` on a 4.2 mount moves data
  server-side, zero bytes on the wire to the client. The `server_copy` probe
  detects this; when true, tier 1 is preferred over tier 0 unconditionally.
- `readdirplus`: the kernel's NFS client fetches attributes in the same RPC when
  they are needed. Because I1 forbids `statx` during enumeration, we get the
  readdirplus benefit only for the *visible* rows we then stat — which is exactly
  the right trade.

**SMB3**
```
vers=3.1.1,multichannel,nobrl,mapposix,cache=loose,actimeo=30
```
- `multichannel` = multiple TCP connections, the SMB equivalent of `nconnect`.
- `copy_file_range` on cifs issues `FSCTL_SRV_COPYCHUNK` — server-side copy,
  limited to the same share. Probed, not assumed.
- `nobrl` avoids byte-range lock round trips that break some applications.
- `cache=loose` reduces revalidation chatter; documented trade-off in freshness.

### 12.3 Health and failure

- Per-mount **circuit breaker**: after N consecutive `ETIMEDOUT`/`ESTALE`/`EHOSTDOWN`,
  mark the mount degraded, stop issuing metadata work, show a banner, and keep the
  rest of the UI alive. This is the anti-Nemo behaviour.
- All network operations are cancellable and have their own timeout — a hung
  share must never hang the window.
- No polling. `inotify` does not work over NFS/SMB in any useful way, so network
  mounts get a manual refresh plus a slow (30 s) opportunistic re-scan of the
  visible directory **only while the window has focus**.

### 12.4 Mounting and credentials

- v1 mounts through the system (`mount.nfs`/`mount.cifs` via a privileged helper);
  the app never has `CAP_SYS_ADMIN`.
- Credentials: prefer the **kernel keyring** (`keyctl add user`, `cifscreds`),
  which keeps secrets out of user files. If a credentials file is unavoidable:
  mode `0600`, and the app never echoes the password into argv (visible in `ps`).
- Kerberos (`sec=krb5`) is the recommended NFS path and is supported by delegation.
- **P2:** a direct userspace SMB2 client in Rust, for shares you cannot mount and
  for the nconnect/multichannel-equivalent parallelism we control ourselves.
  Attractive because it removes `cifs.ko` and root from the picture; deferred
  because correctness of a hand-rolled SMB3 client is a large project.

---

## 13. Error model

- `SysResult<T>` end to end; no `unwrap` on anything that can fail because of
  filesystem state.
- A per-file failure inside a tree operation **records and continues**; it never
  aborts the operation. The result is a summary: copied, skipped, failed, with
  reasons.
- `panic = abort` in release. A panic is a bug, and a half-finished move is worse
  than a crash.
- Every user-visible error carries: the path, the errno name, and the operation.

---

## 14. Performance gates

Run `millscale-bench --files 200000 --rounds 7` before every release. Tripwires:

| Row | Ceiling |
|---|---|
| `getdents64 + parse (per entry)` | 300 ns |
| `dirent record parse (per entry)` | 15 ns |
| `fold + sort (per entry)` | 30 ns |
| `statx, N threads (per entry)` | 200 ns |
| `statx calls during first paint` | **0** |
| `visible-window computation` | 2 ns |
| `same-device move` | 5 ms regardless of size |
| `walk_tree (per node)` | 400 ns |

Cold-cache runs (`echo 3 > /proc/sys/vm/drop_caches`) are recorded separately and
never used to hide a warm-cache regression.

---

## 15. Testing

| Layer | Method |
|---|---|
| dirent parser | unit tests on synthetic buffers, including malformed `d_reclen` (must not read out of bounds) |
| copy engine | conformance matrix on loopback `btrfs`/`ext4`/`xfs` images: xattrs, ACLs, capabilities, sparse (compare `st_blocks`), mtime, mode, large file, empty file, 0-byte, symlink |
| move | same-device must be one `renameat2` (verified via `strace` in CI); cross-device must preserve metadata |
| delete | 100k-file tree, cancellation at 50%, no partial corruption |
| walk | symlink loops, unreadable directories, `MAX_DEPTH` |
| symbolics | 100k random names incl. emoji, RTL, 255-byte names |
| fuzz | the dirent and path parsers (cargo-fuzz) |
| perf | `millscale-bench` gate above |

---

## 16. Compatibility matrix

| Filesystem | Enumeration | Reflink | Sparse | Notes |
|---|---|---|---|---|
| btrfs | ✅ 188 ns/e | ⚠️ 3.8 ms/64 MiB with `zstd` | ✅ | `nodatacow` (`chattr +C`) changes everything |
| ext4 | ✅ | ❌ (no FICLONE) | ✅ | unlink ~2 µs, ~10× faster than btrfs |
| XFS | ✅ | ✅ (real reflink) | ✅ | the case where tier 0 actually wins |
| NFSv3 | ✅ | ❌ | ⚠️ | attribute cache dependent |
| NFSv4.2 | ✅ | ❌ | ⚠️ | server-side `COPY` when available |
| SMB3 | ✅ | ❌ | ❌ | `COPYCHUNK` server-side |
| FUSE | ⚠️ `DT_UNKNOWN` | ❌ | ⚠️ | falls back to `statx` for classification only |

---

## 17. Non-designs

Recorded so they are not re-litigated:

1. **No persistent index.** A stale index is worse than a 188 ns/entry scan.
2. **No `tokio`.** We have an event loop; it polls two fds.
3. **No toolkit**, not even GTK4 — `PRD.md` §7.
4. **No plugins on the hot path** — `EXTENSIONS.md` §1.
5. **No `strcoll`.** Fold once, compare bytes.
6. **No per-row widgets**, no layout pass.
7. **No `fsync` per file.**
8. **No recursive `inotify`.** Two visible directories and their parents.
9. **No thumbnail generation in-process.** A decoder crash must not take down the
   file manager.
