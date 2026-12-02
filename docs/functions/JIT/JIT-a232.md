<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# guarded_devirtualization (JIT-a232)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/jit_spec.rs`.

## Tier 1: Beginner

Implements `guarded_devirtualization`.

Why it exists: Guards convert dynamic dispatch to direct calls where the profile proves one target dominates.

If it fails: Cannot fail; unproven sites stay generic.

## Tier 2: Silicon Reality

Cost: O(sites).

Assumptions: Receivers are nominal class ids paired with frequencies.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
