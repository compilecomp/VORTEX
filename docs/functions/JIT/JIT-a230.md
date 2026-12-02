<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# ic_update (JIT-a230)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/jit_spec.rs`.

## Tier 1: Beginner

Implements `ic_update`.

Why it exists: Call sites specialize as profiles accumulate.

If it fails: Cannot fail; duplicates do not grow the set.

## Tier 2: Silicon Reality

Cost: O(history).

Assumptions: Receivers are nominal class ids.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
