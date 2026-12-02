<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# lower_zero_cost_abstraction (JIT-a225)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/mem_opt.rs`.

## Tier 1: Beginner

Implements `lower_zero_cost_abstraction`.

Why it exists: Abstraction wrappers must not survive optimization.

If it fails: Cannot fail; cycles are left untouched.

## Tier 2: Silicon Reality

Cost: O(|N| * edges) per pass to the fixed point.

Assumptions: Identity nodes carry exactly one data input.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
