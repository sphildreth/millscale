# ADR 0005 — Keep the demonstrated renderer and separate backends

Status: proposed foundational decision; confirm at product kickoff.

## Context

The PoC demonstrated a lightweight Rust file browser and native thumbnail engine. The product must preserve the successful properties while addressing unverified safety, compatibility and resource behavior.

## Decision

Retain X11/x11rb software/damage rendering for the first foundation. Do not adopt GPU acceleration or a general GUI framework unless a measured need exists. Keep state/layout independent of platform-specific events and rendering.

## Consequences

Native Wayland is a later milestone; no X11-only long-term assumption. Rendering performance, accessibility, clipboard, text and scaling are tested. Final design is not locked by PoC styling.

## Verification

Track acceptance in the roadmap and implementation plan; evidence belongs in tests and benchmark reports.
