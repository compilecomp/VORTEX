<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# monitor::acquire_exclusive (BABEL-a09)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/monitor.rs`.

## Tier 1: Beginner

Implements `monitor::acquire_exclusive`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_MONITOR_CONTENDED when shared or exclusive holds exist

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: none; the deterministic model refuses instead of parking.
- Truncation: none documented.
- Wrapping: no wrapping arithmetic documented.
- Error codes: VomError kind KIND_MONITOR_CONTENDED.
