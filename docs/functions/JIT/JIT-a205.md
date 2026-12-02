<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# assign_program (JIT-a205)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/regions.rs`.

## Tier 1: Beginner

Implements `assign_program`.

Why it exists: ET-SoN construction and every memory pass need bounded classes.

If it fails: Cannot fail; overflow merges classes in the fixed sequence.

## Tier 2: Silicon Reality

Cost: O(n^2 / w) for the matrix over capped classes.

Assumptions: Site keys are unique; escape facts over-approximate.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
