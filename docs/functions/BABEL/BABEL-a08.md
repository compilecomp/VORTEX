<!-- GENERATED FILE
Generator: scripts/gen_babel_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cargo test -p vortex-babel
Do not edit manually.
-->

# monitor::acquire_shared (BABEL-a08)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-babel/src/monitor.rs`.

## Tier 1: Beginner

Implements `monitor::acquire_shared`.

Why it exists: Documented in the function's CEP block.

If it fails: returns KIND_MONITOR_CONTENDED when an exclusive hold exists

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test -p vortex-babel

## Silent Failure Checklist

- Fallbacks: fat escalation models the side table on thin-count exhaustion.
- Truncation: the shared count uses a bounded bit field and escalates at the limit.
- Wrapping: count increments wrap only at the documented escalation bound.
- Error codes: VomError kind KIND_MONITOR_CONTENDED.
