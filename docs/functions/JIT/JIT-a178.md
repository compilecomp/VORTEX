<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# specialize_function (JIT-a178)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/specialize.rs`.

## Tier 1: Beginner

Implements `specialize_function`.

Why it exists: Cloning turns constant knowledge into folded code (catalogues 126, 127); items 140 and 148 reuse this engine.

If it fails: Typed SpecializeError; the module is untouched on error.

## Tier 2: Silicon Reality

Cost: O(|callee|).

Assumptions: The crate-root formal convention; state chains re-root to the clone's Start, preserving verifier invariants 2 and 4.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Typed SpecializeError; the module is untouched on error.
