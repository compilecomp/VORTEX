<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# memory_coalescing (JIT-a222)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/mem_opt.rs`.

## Tier 1: Beginner

Implements `memory_coalescing`.

Why it exists: One wide access replaces two narrow ones on the hot path.

If it fails: Cannot fail; unmergeable pairs keep.

## Tier 2: Silicon Reality

Cost: O(sites).

Assumptions: Sites are sorted by offset within the same base.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
