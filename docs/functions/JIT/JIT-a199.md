<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# barrier_annotation (JIT-a199)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/memory_low.rs`.

## Tier 1: Beginner

Implements `barrier_annotation`.

Why it exists: Barrier-free stores on fresh objects are the classic fast path (catalogue 160, design 6.7 consumers).

If it fails: Loads are opaque sinks, so the derivation check never claims more than the seed conservatism proves.

## Tier 2: Silicon Reality

Cost: O(stores * pure subgraph).

Assumptions: Store values sit in the last data slot; escape facts come from the catalogue 128 pass.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Loads are opaque sinks, so the derivation check never claims more than the seed conservatism proves.
