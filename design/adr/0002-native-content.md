# ADR 0002 — Native media and self-healing cache

Status: proposed foundational decision; confirm at product kickoff.

## Context

The PoC demonstrated a lightweight Rust file browser and native thumbnail engine. The product must preserve the successful properties while addressing unverified safety, compatibility and resource behavior.

## Decision

Use the existing independent millscale-media and content engine for images/videos. All required content support is shipped and owned by Millscale; no FFmpeg/FFI codec libraries, external thumbnailers, plugins or desktop thumbnail services at runtime. FFmpeg is allowed only as a development/test oracle.

## Consequences

Implement missing demux/seek/codec functionality in Rust using specifications and compatible licenses. A built-in isolated worker remains native functionality. Own cache lifetime, correctness, safety and resource limits; unsupported formats must be explicit.

## Verification

Track acceptance in the roadmap and implementation plan; evidence belongs in tests and benchmark reports.
