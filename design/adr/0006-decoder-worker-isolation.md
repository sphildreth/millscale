# ADR 0006 — Decoder isolation in Millscale-owned worker processes

Status: accepted (Session 02)

## Context

Session 01 contained decoder panics with `catch_unwind` and bounded parser
allocations. That is not resource isolation: a decoder that aborts, exhausts
memory, or loops forever can still take the application down or leave a worker
thread permanently blocked. MS-012 requires enforceable containment without
depending on a separately installed helper, native codec libraries, or a
non-Rust runtime.

## Decision

Every image and video decode runs in a child process owned by Millscale.

1. **Same code, separate process.** The engine uses a sibling
   `decoder-worker` binary only when it is at least as new as the application
   binary; otherwise it re-executes the current binary with `--decoder-worker`.
   Both call the same `millscale-content` crate. No external thumbnailer is
   involved, and a stale worker can never speak an older IPC/cache version.
2. **Kernel limits before media access.** The child sets `RLIMIT_AS` (default
   512 MiB), `RLIMIT_CPU` (30/35 s), `RLIMIT_FSIZE=0`, `RLIMIT_CORE=0` and
   `RLIMIT_NOFILE=32` through `prlimit64`, then sets `PR_SET_PDEATHSIG(SIGKILL)`
   and re-checks its parent id to close the fork/prctl race.
3. **Bounded IPC.** Requests and responses are length-prefixed, versioned and
   capped (4 KiB path, 64-byte codec, 1 KiB error, 64 MiB payload). Pixel
   geometry must match payload length exactly.
4. **Deadline and recovery.** The parent reads with `recv_timeout`; on timeout,
   EOF, protocol violation or crash it kills and reaps the child, records the
   event and spawns a fresh worker for the next request. Spawn failures back off
   and fail closed; they never fall back to in-process decoding.
5. **Source identity and no symlink swap.** The child opens the entry with
   `O_NOFOLLOW`, validates size/mtime against the queued request, and decodes
   through the stable descriptor (`/proc/self/fd/N`).
6. **Shared concurrency.** The existing engine queue, wanted-set, generation
   checks and aggregate memory permits still decide how many jobs run. Each job
   maps to one isolated worker; workers are never shared across requests.

## Consequences

* A decoder abort, OOM or hang is contained. Fault-injection tests prove timeout,
  abort, address-space exhaustion, kill/reap and Engine recovery.
* Aggregate memory is application RSS plus descendant RSS. Diagnostics and
  telemetry report both; the engine's memory permits remain scheduling
  estimates, while `RLIMIT_AS` is the hard per-worker ceiling.
* IPC adds ~0.1–0.5 ms per decode and copies the thumbnail pixels once.
* The worker must be built and shipped together with the application. The
  self-exec fallback keeps `cargo run --release` working without a separate
  install step.
* Decoder faults on a poisoned file cause repeated worker restarts; the Engine
  backs off and reports the reason rather than looping tightly.
