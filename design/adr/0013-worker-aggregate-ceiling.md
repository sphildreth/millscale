# ADR 0013 — Enforced aggregate decoder-worker address space

- Status: accepted (Session 05)
- Date: 2026-11-28
- Related: ADR 0006 (worker isolation), MS-108, MS-012, PERFORMANCE.md
- Supersedes: none

## Context

Per-worker `RLIMIT_AS` (512 MiB) and the scheduler's memory permits bound one
decoder and the number of queued jobs, but the sum across a configurable worker
pool was not bounded: eight workers could reserve 4 GiB of address space even
though the scheduler budget was 320 MiB. The scheduler permits are estimates, not
a hard process limit. MS-108 requires one machine-wide hard ceiling and fault
evidence.

## Decision

1. **One configured aggregate ceiling.** `worker_mem_mb` (default 1536 MiB) is the
   hard address-space budget for the decoder worker pool. It is stored in `config`,
   edited in Settings → Performance, and overridable for one run with
   `--worker-mem-mb`.
2. **Derive per-worker RLIMIT_AS.** Each worker is spawned with
   `RLIMIT_AS = clamp(worker_mem_mb / workers, 32 MiB, worker_as_mb)`.
   `workers × effective_per_worker ≤ effective_aggregate`, so the kernel enforces
   the ceiling by construction. The existing per-worker `worker_as_mb` remains an
   upper bound.
3. **A floor is explicit.** 32 MiB is the worker-side minimum for a usable process.
   If a user configures a ceiling below `workers × 32`, the effective ceiling is
   raised to that floor and the effective values are what the tests and diagnostics
   use. Defaults (3 × 512 MiB) are unchanged.
4. **Scheduler permits remain estimates.** The queue and estimated decode permits
   still schedule work; they do not replace the kernel limit. A decode that exceeds
   its worker's RLIMIT_AS aborts in the child and is reported as a contained crash.
5. **No new process supervisor.** Workers remain one process per concurrent decode,
   owned and reaped by the engine. No privileged cgroup setup, native helper or
   platform-specific daemon is introduced.

## Consequences

- Aggregate worker address space is bounded by configuration even when the worker
  count changes; a large worker count reduces each worker's ceiling.
- Very large requests can fail under a small aggregate ceiling. The failure is
  explicit and bounded; it is not hidden by in-process decoding.
- The default 4-worker/8-worker settings remain usable (256/192 MiB per worker at
  the default 1536 MiB aggregate), but a user who sets an extreme ceiling may need
  to reduce `workers`.
- The app's own RSS is separate from the worker ceiling; the <200 MiB integrated
  target is still tracked by MS-040/MS-108 evidence and is not claimed as met by
  this change.

## Alternatives rejected

- **Trust the scheduler estimate:** it is an admission heuristic and cannot stop a
  decoder from allocating beyond it.
- **One global cgroup:** requires privilege/platform setup and is not portable to
  the unprivileged launch model.
- **Serialize all decodes:** bounds memory but destroys gallery throughput and
  still gives no explicit configuration.
- **Lower every worker to 32 MiB:** breaks normal 4K/12 MP decodes.

## Verification

- Unit tests assert the division, floor and `effective_aggregate ≤ effective
  ceiling` across worker counts and per-worker overrides.
- An integration test spawns a worker with a 64 MiB ceiling and reads
  `/proc/<pid>/limits` to prove the kernel applied `RLIMIT_AS`; the existing OOM
  fault test proves an over-limit decode terminates only the worker.
- Re-run gallery/100k/RSS evidence with the default ceiling; report app and
  aggregate worker RSS separately. Do not claim the <200 MiB process target unless
  measured.
