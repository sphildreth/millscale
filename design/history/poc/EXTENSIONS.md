# MillScale — Extensions: plugins, actions, and scripting

**Status:** design decision, not yet implemented
**Related:** `PRD.md` §6, `SPEC.md` §1 (invariants)

---

## 1. Rule zero

> **No user-supplied code runs on the hot path.**

"Hot path" means: enumeration, sorting, viewport computation, painting a row,
scrolling, and the per-file loop of a copy or delete. Everything on that path is
compiled Rust that the maintainer wrote and the benchmark gates.

This is not conservatism, it is the product thesis. A 200k-entry directory that
renders in 150 ms has a budget of 750 ns per entry for *everything*. A plugin
call — even a fast in-process one — costs 50–500 ns of indirection, and a
subprocess call costs 50–500 µs. One `column_provider` plugin invoked per row
would multiply first-paint time by 10×.

So the extension surfaces are chosen to sit **off** the hot path by construction:
on user action, on first view of a file type, or on demand.

---

## 2. What people actually mean by "plugin"

Four different things get called plugins in a file manager. They need four
different mechanisms, and conflating them is why file managers end up with a
scripting runtime in the paint loop.

| Surface | Invocation rate | Mechanism |
|---|---|---|
| **Actions** — "open this with that", "send to", "run my script on the selection" | user presses a key | Tier A: declarative rule → argv, no interpreter |
| **Content** — preview, thumbnail, syntax highlight, archive listing, extra column | once per file viewed | Tier B: helper process over a pipe |
| **Transform** — batch rename, custom sort key | once per user command | Tier C: tiny expression language (or scripting) |
| **Orchestrate** — "sync these two panes with these rules", "copy only files matching X and Y" | once per job | Tier C: same language, full host API |

Nothing else is a plugin. Specifically, *"a plugin that decides whether a file is
visible while you scroll"* is not going to exist, because it would violate rule zero.

---

## 3. Tier A — declarative actions (the MC extension file, done right)

Midnight Commander's extension file is the most successful file-manager extension
mechanism ever shipped, and it is **declarative**: patterns and conditions select
an argv template. No interpreter, no startup cost, no sandbox, and it covers the
overwhelming majority of real use.

MillScale adopts it with a modern file format:

```toml
# ~/.config/millscale/actions.toml
[[action]]
name    = "Extract here"
match   = { ext = ["zip", "tar.gz", "tgz", "xz"] }
command = ["sh", "-c", "aunpack -- \"$1\"", "sh", "%f"]
pane    = "both"          # both | source | target | current
refresh = true            # rescan the pane afterwards

[[action]]
name    = "Diff with other pane"
match   = { type = "file" }
require = { other_pane_selection = "file" }
command = ["meld", "%f", "%t"]

[[action]]
name    = "Copy to project"
match   = { glob = "*.rs", max_size = "10MiB" }
command = ["cp", "--reflink=auto", "%f", "~/src/project/"]

[[action]]
name    = "Open as root"
match   = { any = true }
command = ["pkexec", "millscale", "%d"]
```

### Substitutions

| Token | Meaning |
|---|---|
| `%f` | first selected file (absolute) |
| `%F` | all selected files, one argv element each |
| `%d` | current directory of the invoking pane |
| `%t` | other pane's current directory |
| `%%` | literal `%` |

Substitution is **argv expansion, never shell interpolation**. `%F` becomes N argv
elements. A filename containing `; rm -rf /` is inert because no shell parses it.
The example above that uses `sh -c` does so explicitly and passes the filename as
`$1`, which is the user opting in, not the system silently doing it.

### Why this comes first

- Zero cost when unused (parsed lazily, on first keypress that needs it).
- Nothing to sandbox: it is an `execve`, which the OS already sandboxes.
- Language-agnostic: the "plugin" is `meld`, `gimp`, `python3`, or a shell one-liner.
- Testable: a rule is data, so the test suite can validate every shipped rule.
- Matches what users already have in `~/.config/mc/mc.ext`.

---

## 4. Tier B — content helpers (out of process, always)

Previews, thumbnails, archive listings, and extra columns need to *decode hostile
input*. A malformed JPEG, a crafted 7z, or a parser bug must not be able to take
down the file manager — and cannot be allowed to read the user's SSH keys while
it fails.

### Protocol

The app spawns a helper binary on demand; helper and app talk over a socketpair
with length-prefixed frames. No shared memory, no `dlopen`, no ABI coupling.

```
→ { "v": 1, "op": "thumbnail", "path": "/x/y.jpg", "max_px": 256, "mtime_ns": 123 }
← { "v": 1, "ok": true, "w": 256, "h": 171, "fmt": "argb8888", "bytes": 175104 }
← <raw pixels>
```

Rules:

- **Versioned request/response.** A helper that does not speak `v` is refused, not
  guessed at.
- **The helper declares capabilities** at handshake: `{ "mime": ["image/*"], "ops":
  ["thumbnail","preview"] }`. Routing is by declared capability, never by filename
  guessing in the app.
- **Kill on timeout** (default 2 s for a thumbnail, 10 s for a preview). A hung
  helper is a failed preview, not a hung application.
- **Restart on crash**, with an exponential backoff and a per-helper failure count
  that eventually disables it for the session.
- **Cache the result** keyed by `(path, mtime_ns, size, helper_version)`, in the
  freedesktop thumbnail cache location when the output is a thumbnail, so MillScale
  and Nemo share thumbnails instead of each doing their own work.
- **Sandbox**: `Landlock` (unprivileged, no root) restricting the helper to read the
  requested path and write nothing, plus `seccomp` denying `socket`/`execve` for
  decoders. Both are syscalls, so no extra dependency.

### Latency budget

| Op | Budget | Notes |
|---|---|---|
| capability handshake | 5 ms | once per session per helper |
| thumbnail, cached | 0 (never call) | checked in-process first |
| thumbnail, generated | ≤ 150 ms | off-thread; row shows a placeholder until it lands |
| preview | ≤ 250 ms | cancellable; superseded request aborts the old one |
| archive listing | ≤ 500 ms | streamed, first 200 entries shown immediately |

**Never block a paint on a helper.** The row paints with a placeholder and
receives a damage rect when the result arrives.

### Shipped helpers (all out-of-process)

- `millscale-thumb` — images via `image`/`resvg`, video via `ffmpeg` if present,
  PDF via `mutool` if present. Missing helper = missing feature, never a crash.
- `millscale-archive` — listing and extraction via `libarchive`-compatible
  `bsdtar`/`7z`, because writing our own archive parsers is a decade of CVEs.
- `millscale-hash` — checksums, out of process so a huge file doesn't stall anything.

---

## 5. Tier C — scripting

### What is genuinely needed

Ranked by real demand, from what OFM users actually write:

1. **Batch rename** — `s/old/new/`, numbering, date stamps, case transforms. 80% of
   all "scripting" requests.
2. **Conditional copy/move** — "copy only files newer than X and smaller than Y".
3. **Custom columns** — "show the git status of this file".
4. **Sync jobs** — "mirror these two trees with these exclusions".

Items 1 and 2 do not need a scripting language. They need *expressions*.

### 5.1 Batch rename: a small expression language, not a runtime

```
%n                      original name, no extension
%e                      extension
%c                      counter (with %03c format)
%{mtime:%Y-%m-%d}       strftime
%s/foo/bar/g             regex substitution
%{lower}  %{upper}      case transform
```

Deterministic, total (every input produces an output or a clear error), evaluated
in microseconds, previewed live in the dialog before anything is renamed. No
interpreter in the binary, no sandbox needed, no session state to leak.

This is more useful than a general interpreter for renaming, because it *cannot*
do something surprising with your files.

### 5.2 Orchestration: optional embedded interpreter

For "sync these trees with these rules", the honest choices:

| Option | Dep | Sandbox | Latency | Verdict |
|---|---|---|---|---|
| **Rhai** | pure Rust | yes (`no_module`, host functions only, operation budget) | ~µs per call | **chosen** |
| Lua (`mlua`) | C Lua, or `rlua` unsafe | partial | fast | violates the no-C rule |
| Rune | pure Rust | yes | fast | smaller ecosystem, less stable |
| Steel (Scheme) | pure Rust | partial | fast | niche |
| `sh -c` | none | no | ms | fine for Tier A actions, unacceptable for per-file logic |
| WASM | `wasmtime`/`wasmi` | excellent | µs–ms | see §6 |

**Rhai**, because it is pure Rust, embeddable with no runtime, supports an
operation budget (so `while true {}` terminates), and exposes exactly the host
functions we choose. It is **off by default**, enabled per-user with an explicit
config toggle, and scripts live in `~/.config/millscale/scripts/`.

Host API surface (deliberately tiny):

```
fs.stat(path) / fs.readdir(path)
pane.current(), pane.other(), selection()
op.copy(src, dst, opts) / op.move / op.delete / op.mkdir
ui.progress(done, total), ui.log(msg)
cancel_check()          -> bool
```

No direct syscalls, no `exec`, no environment access, no path escape beyond the
operation budget. A script cannot reach the engine's internals; it calls the same
public operations the UI calls, so it inherits cancellation, progress, and error
reporting for free.

**Latency contract:** a script invocation is permitted to cost milliseconds,
because it runs once per *job*, not per file. If a script needs per-file logic on
a 100k-file tree, the design answer is "use the expression language or a Tier B
helper", not "make the hot path callable".

---

## 6. Rejected: in-process plugins and WASM

### `dlopen` native plugins — rejected

- **ABI instability.** Rust has no stable ABI. A plugin built against a different
  compiler version is undefined behaviour, not a compile error. Every Rust project
  that ships `dylib` plugins eventually pins the compiler, at which point users
  can't build plugins.
- **No isolation.** A plugin panic unwinds through our frames; with
  `panic = abort` it kills the process. A segfault in a plugin is a data-loss-grade
  bug during a move.
- **This is the top-priority file manager.** It will be pointed at corrupt files
  and hostile archive names. Handing that memory to third-party code with no
  boundary is not a trade we make for a fast "open with".
- Tier A already covers the use case with `execve`.

### WASM — rejected for now, revisited later

- Adds `wasmi`/`wasmtime` plus Cranelift-sized dependency mass to a program whose
  entire dependency policy is "almost nothing".
- A JIT or interpreter in a file manager is a security surface and a startup cost
  for a feature that Tier A covers more simply.
- The one place it would genuinely win — untrusted *content* transformers with
  fine-grained resource limits — is already solved by a subprocess with `Landlock`
  and a timeout, which requires no new dependency at all.
- **Revisit if** a real ecosystem of content transformers appears that cannot be
  expressed as a helper binary. Not before.

### The single allowed exception

If, and only if, a measurement shows that a hot content path cannot afford a
process boundary — realistically: syntax highlighting for a preview pane, where
you want sub-100 µs turnaround — then and only then may a **statically linked,
first-party, compiled-in** component live in-process. That is not a plugin
mechanism; it is a feature we ship. It must appear in the benchmark table with a
budget, like everything else.

---

## 7. Security model

| Surface | Untrusted input | Boundary |
|---|---|---|
| Tier A action | filenames | argv expansion, no shell, `execve` |
| Tier B helper | file *contents* | separate process, `Landlock` + `seccomp`, timeout, kill on hang |
| Tier C script | the script author (the user) | Rhai `no_module`, op budget, host API only |
| Credentials | — | kernel keyring; never argv, never a world-readable file |
| Thumbnail cache | other apps' output | validated dimensions before blit; never blind `mmap` + trust |

Filenames are the most under-rated attack surface in a file manager: they can
contain newlines, ANSI escapes, RTL overrides (`U+202E`), and 255 bytes of
anything. All UI text goes through a sanitiser that strips control characters and
isolates bidi overrides before painting. This is a P0 requirement, not a plugin
concern — but it matters more once extensions exist, because extensions print
filenames too.

---

## 8. Startup and cost budget

| Event | Budget |
|---|---|
| parse `actions.toml` | lazily, on first use — 0 at startup |
| scan `scripts/` | lazily — 0 at startup |
| capability handshake with helpers | on first preview — 0 at startup |
| **total startup cost of the extension system when unused** | **0 ms** |

If enabling scripting changes cold start by more than 5 ms, that is a bug.

---

## 9. Versioning

- `actions.toml` and the helper protocol carry an explicit `v`. Unknown versions
  are refused with a clear message, never silently misinterpreted.
- Scripts declare `// requires millscale >= 0.2`.
- Deprecations get one release of warnings, then removal.
- Nothing in the extension surface may change the performance contract; the
  benchmark gate runs with all extensions enabled.

---

## 10. Summary of decisions

| Decision | Rationale |
|---|---|
| Actions are declarative argv rules | covers MC's 90%, zero cost, nothing to sandbox |
| Content is out-of-process | hostile input is the threat model |
| Rename uses an expression language | deterministic, previewable, no interpreter |
| Orchestration uses opt-in Rhai | pure Rust, budgeted, host-API only |
| No `dlopen` plugins | no stable ABI, no isolation, `panic=abort` |
| No WASM for now | dependency mass for a solved problem |
| Nothing on the hot path | this is the product |
