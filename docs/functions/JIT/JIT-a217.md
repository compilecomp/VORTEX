<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# cycle_collection_roots (JIT-a217)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/gc_opt.rs`.

## Tier 1: Beginner

Implements `cycle_collection_roots`.

Why it exists: Cycles keep refcounts positive forever; trial deletion finds the suspects without a full collector pass.

If it fails: Cannot fail; empty graphs have no roots.

## Tier 2: Silicon Reality

Cost: O(nodes + edges).

Assumptions: References are indices into the same node slice.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
