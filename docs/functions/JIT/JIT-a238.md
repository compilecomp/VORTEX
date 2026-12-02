<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# parallel_legality_plan (JIT-a238)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/jit_spec.rs`.

## Tier 1: Beginner

Implements `parallel_legality_plan`.

Why it exists: Parallelism legality is the memory-side gate the scheduling crate builds on.

If it fails: Cannot fail; blocking dependences keep the loop sequential or distribute it.

## Tier 2: Silicon Reality

Cost: O(dep).

Assumptions: Dependence groups are statement indices per SCC.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
