# ADR 0003 — Flexible multi-pane state

Status: proposed foundational decision; confirm at product kickoff.

## Context

The PoC demonstrated a lightweight Rust file browser and native thumbnail engine. The product must preserve the successful properties while addressing unverified safety, compatibility and resource behavior.

## Decision

Default to two panes but decouple state from fixed left/right positions. Stable pane IDs, explicit active and target panes; one global resource pool/cache. Design for one to four visible panes.

## Consequences

Refactor with existing two-pane GUI intact first. Later add splits and workspaces. A transfer destination must be clear before a write; hidden panes do not generate thumbnail work.

## Verification

Track acceptance in the roadmap and implementation plan; evidence belongs in tests and benchmark reports.
