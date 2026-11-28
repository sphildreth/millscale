# ADR 0001 — Rust-native Linux-first architecture

Status: proposed foundational decision; confirm at product kickoff.

## Context

The PoC demonstrated a lightweight Rust file browser and native thumbnail engine. The product must preserve the successful properties while addressing unverified safety, compatibility and resource behavior.

## Decision

Linux x86_64 first; keep the measured syscall/IO/index code. The application and content decoders are pure Rust; normal OS interfaces and Rust std are allowed. Any new dependency or native exception needs measured justification and explicit approval.

## Consequences

Avoid new toolkit, runtime and codec dependencies by default; audit unsafe syscall ABI and compare alternatives when needed. Portability is incremental; do not claim other architectures yet.

## Verification

Track acceptance in the roadmap and implementation plan; evidence belongs in tests and benchmark reports.
