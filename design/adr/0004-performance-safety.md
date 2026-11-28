# ADR 0004 — Performance is a contract, not a reason to weaken safety

Status: proposed foundational decision; confirm at product kickoff.

## Context

The PoC demonstrated a lightweight Rust file browser and native thumbnail engine. The product must preserve the successful properties while addressing unverified safety, compatibility and resource behavior.

## Decision

Reproduce measured baselines and use objective tests, including independent media oracles, fuzz and endurance. No blocking filesystem work on UI path, no unbounded resource use, no silent failures. Correctness and data integrity outrank microbenchmarks.

## Consequences

Report distributions, actual vs estimated limits and full denominators. Validate cache and decoder trust boundaries before daily use. Destructive file operations remain disabled until audited and tested.

## Verification

Track acceptance in the roadmap and implementation plan; evidence belongs in tests and benchmark reports.
