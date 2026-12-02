<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# write_barrier_elimination (JIT-a209)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/gc_opt.rs`.

## Tier 1: Beginner

Implements `write_barrier_elimination`.

Why it exists: Young-to-young stores never enter a remembered set, and non-escaping fields are unreachable by the collector, so their barriers are pure overhead.

If it fails: Cannot fail; unknown generations keep the barrier.

## Tier 2: Silicon Reality

Cost: O(sites).

Assumptions: Target generations over-approximate the true generation.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
