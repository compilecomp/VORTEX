<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# object_inlining_plan (JIT-a227)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/mem_opt.rs`.

## Tier 1: Beginner

Implements `object_inlining_plan`.

Why it exists: Inlining removes the inner header and one indirection.

If it fails: Cannot fail; ambiguity returns the None plan.

## Tier 2: Silicon Reality

Cost: O(accesses).

Assumptions: Field accesses are the complete access set of the inner.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
