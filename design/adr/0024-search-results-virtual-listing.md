---
id: ADR-0024
title: "Actionable search results as a virtual listing with saved searches"
status: Accepted
record_kind: decision
scope: cross-component
components:
  - gui
  - io
categories:
  - search
  - ui
  - data-identity
summary: "Present streamed search hits as a virtual listing that supports normal selection/actions with revalidation, plus saved queries"
date_recorded: "2026-12-09"
date_proposed: "2026-12-09"
date_accepted: "2026-12-09"
date_rejected: null
date_superseded: null
decision_authority: "Steven Hildreth (maintainer)"
decision_reference: "Direct maintainer instruction in the DSH session, 2026-12-09"
status_authority: "Steven Hildreth (maintainer)"
status_reference: "Direct maintainer instruction in the DSH session, 2026-12-09"
supersedes: []
superseded_by: []
amends: []
amended_by: []
refines: []
related_adrs:
  - ADR-0016
legacy_ids: []
qualification: "Accepted 2026-12-09; implementation in progress."
---

# ADR 0024 — Actionable search results as a virtual listing with saved searches

## 1. Context and problem statement

Search streams hits into an overlay. Enter reveals a file or opens its parent;
there is no multi-select, copy/move/trash, drag, saved search or history. The
results disappear when the overlay closes, so search is a finder rather than a
workspace.

## 2. Requirements and decision drivers

- Keep the bounded on-demand worker; no index, daemon or background scan.
- Results must be selectable and usable with the operations that make sense,
  without treating a stale hit as current.
- Identity must be stable: a path alone is not enough when a file is replaced.
- Saved searches and history are small persisted records, not result caches.
- No plugin, external `find`/`rg`, or unbounded memory.

## 3. Alternatives considered

1. Keep the overlay and add a "reveal" action only. Too limited.
2. Copy all hits into a temporary directory. Rejected: duplicates data and
   breaks identity.
3. A persistent index. Explicit non-goal.
4. A virtual listing whose entries are revalidated at operation time. Chosen.

## 4. Decision

- Search results become a read-only virtual listing with the same selection
  affordances as a directory. Each entry carries its root, relative path and
  captured identity (size, mtime, inode where available).
- Operations on the virtual selection revalidate each entry immediately before
  acting; a changed/missing entry fails that item and reports it.
- The listing is closed and discarded with the search; no result cache.
- Saved searches store the query criteria (and optional name) in the config
  directory; history is a bounded list of recent queries.
- Trash/move/copy are allowed only if the virtual entry still resolves to the
  same identity; otherwise the operation refuses that item.

## 5. Rationale

The existing search engine already streams and bounds. The new work is identity
and operation guarding, not a second walker. Revalidation is the same rule file
operations already use for path-based plans.

## 6. Binding architectural constraints and invariants

- No index, daemon, persistent result cache or external search process.
- The virtual listing never claims a stale entry is current; identity is checked
  at action time.
- Selection is by stable entry identity, not screen position.
- The hit/visited/time limits remain unchanged.
- Saved searches contain no credentials or filesystem snapshots.

## 7. Consequences and trade-offs

### Positive consequences

- Search results become usable with the normal file-operation surface.
- Repeated queries can be named and replayed.

### Negative consequences and risks

- Operations on results may fail more often than in a normal directory because
  files change during a search; the report must be item-specific.
- A virtual listing complicates navigation and selection identity; tests must
  cover stale, replaced, deleted and cross-filesystem entries.

### Compatibility and product behavior

Current search behavior remains; the overlay gains a result workspace. Closing
still cancels and discards results.

## 8. Security, privacy and data integrity

Results are local paths read by the same bounded worker. No content is cached.
Operations revalidate and never act on a path whose identity changed. Saved
queries are plain config records.

## 9. Performance, memory and operational implications

The result list is bounded by the existing 5,000-hit cap. Identity capture adds a
few stat fields per hit. No new background work.

## 10. Implementation, migration and recovery

Implement in `search.rs` (identity), `app.rs` (virtual tab state), `model.rs`
(selection) and `ops.rs` (revalidation). Saved searches use config version 4 or
an additive key; no migration of old sessions.

## 11. Verification and architectural fitness

Tests: multi-select in results, copy/trash with revalidation, a replaced/deleted
entry reported item-specifically, saved-search round trip, history bound, and the
existing search suite. Full gate required.

## 12. Related decisions and references

- ADR-0016 — bounded recursive search.
- `docs/search.md`.

## 13. Decision authority and lifecycle history

Proposed 2026-12-09 by the coding agent; accepted 2026-12-09 by direct maintainer instruction from Steven Hildreth.

## 14. As-built reconstruction and outstanding decisions

Nothing is implemented. The maintainer must accept the virtual-listing model
(including the operation guard) before implementation.

