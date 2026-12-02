<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# solve_andersen (JIT-a201)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/alias.rs`.

## Tier 1: Beginner

Implements `solve_andersen`.

Why it exists: L2 needs field-sensitive inclusion facts within the class-2 budget; bounded rounds make the cost deterministic (design 6.4).

If it fails: Cannot fail; exhaustion sets truncated and facts widen.

## Tier 2: Silicon Reality

Cost: O(R n^2 / w) time with R = ANDERSEN_ROUNDS.

Assumptions: Locations mentioned by constraints are numbered densely.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
