<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# field_reorder (JIT-a196)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/memory_low.rs`.

## Tier 1: Beginner

Implements `field_reorder`.

Why it exists: Packing removes inter-field padding (catalogue 154).

If it fails: Cannot fail.

## Tier 2: Silicon Reality

Cost: O(fields log fields).

Assumptions: Alignments are powers of two; struct_size is the old size.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
