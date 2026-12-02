<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# heap_bitmap_ops (JIT-a216)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/gc_opt.rs`.

## Tier 1: Beginner

Implements `heap_bitmap_ops`.

Why it exists: Word-parallel marking is the fast path of evacuation.

If it fails: Out-of-range addresses report no state change.

## Tier 2: Silicon Reality

Cost: O(1) per operation.

Assumptions: Words are 64 bits little-endian; base is word aligned.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Out-of-range addresses report no state change.
