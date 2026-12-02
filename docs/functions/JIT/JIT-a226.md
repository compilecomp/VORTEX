<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# eliminate_allocation (JIT-a226)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/mem_opt.rs`.

## Tier 1: Beginner

Implements `eliminate_allocation`.

Why it exists: The allocation and its metadata cost disappear entirely.

If it fails: Refuses and changes nothing when legality fails.

## Tier 2: Silicon Reality

Cost: O(consumers).

Assumptions: allocation_eliminable was consulted first.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Refuses and changes nothing when legality fails.
