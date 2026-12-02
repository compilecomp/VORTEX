<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# loop_prefetch_plan (JIT-a167)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/loop_higher.rs`.

## Tier 1: Beginner

Implements `loop_prefetch_plan`.

Why it exists: Strided streams prefetch exactly; geometry bounds the lead (catalogue 114).

If it fails: Non-strided or out-of-range accesses get no hint.

## Tier 2: Silicon Reality

Cost: O(accesses).

Assumptions: Eight-byte elements (ELEMENT_BYTES); the loop trip count exceeds the lead; strides fit u64 when scaled.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Non-strided or out-of-range accesses get no hint.
