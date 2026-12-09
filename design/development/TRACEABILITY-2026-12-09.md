# Acceptance traceability pass — 2026-12-09

Status: **partial**. This record repairs identifiers and the backlog join; it
does **not** claim the 74 unticked roadmap acceptance bullets have been walked.

## Repaired

- The matrix rows formerly numbered `MS-204` (viewer formats) and `MS-205`
  (themes) are now `VWR-1` and `THEME-1`. `MS-204` now names the native archive
  engine and `MS-205` names Open in Terminal, matching the roadmap's definitions.
- Added matrix rows for MS-109..MS-114, MS-201, MS-206, MS-207, MS-208, MS-210
  and MS-108. Where the only evidence is a dated session record, the row says so
  instead of promoting it to an executable test.
- Corrected `REQUIREMENTS-RECONCILIATION.md` §7: MS-108 is implemented under
  ADR 0013 and is no longer an open M1 item.
- `THEME-1` now records seven themes, including High Contrast.

## Not done

- The 74 `- [ ]` bullets under the daily-driver backlog in `design/ROADMAP.md`
  were not executed one by one. Ticking them requires running the named tests,
  measurements or artifacts; citing a session summary is not evidence. They
  therefore remain unticked.
- No per-bullet evidence table was created for MS-109..MS-114 and
  MS-201/206/207/208/210 beyond the rows above. The rows are summaries of
  existing tests, not a fresh execution.

## Consequence

`MS-14` remains open. The identifier and join defects are fixed, but the
per-bullet re-verification is still required before the items can be called
fully evidenced.
