# Historical records

Material kept as evidence of what was true at a recorded date. **None of it is
current state**, and none of it should be used to decide what is or is not
implemented.

Current status lives in
[`../development/ACCEPTANCE-MATRIX.md`](../development/ACCEPTANCE-MATRIX.md).
Requirements, specification and roadmap sequencing live in `design/`.

| Directory | Contents |
|---|---|
| [`poc/`](poc/) | Imported proof-of-concept material and its provenance |
| [`status/`](status/) | [`ROADMAP-STATUS-LOG.md`](status/ROADMAP-STATUS-LOG.md) — the per-session status tables removed from `design/ROADMAP.md` on 2026-12-02 |

## Why `status/` exists

`design/ROADMAP.md` carried eight "Status after Session NN" tables inline. They
were dated correctly but read as current state, and by the time they were moved
the code had overtaken several of them — the Session 07 table lists the Wayland
window backend as "not started" after it had shipped and been independently
evidenced.

Moving them here keeps the evidence (what was believed, on what date, against
what commit) while removing the implication that it is still true. Where records
in this directory disagree with each other, the later one wins. Where they
disagree with the acceptance matrix, the matrix wins.
