<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# prefetch_insertion (JIT-a198)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/memory_low.rs`.

## Tier 1: Beginner

Implements `prefetch_insertion`.

Why it exists: Predictable streams prefetch exactly; partial filtering keeps unpredictable streams scalar (catalogues 157, 158).

If it fails: None when the stream has no constant nonzero stride or the partial filter rejects it.

## Tier 2: Silicon Reality

Cost: O(stream).

Assumptions: Offsets are byte offsets in execution order; elements are 8 bytes.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: None when the stream has no constant nonzero stride or the partial filter rejects it.
