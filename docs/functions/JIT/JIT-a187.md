<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# partial_evaluate (JIT-a187)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/transform.rs`.

## Tier 1: Beginner

Implements `partial_evaluate`.

Why it exists: Partial evaluation turns compile-time inputs into folded code (catalogue 139).

If it fails: Sites without a proven-constant formal are skipped and counted; fold counters report what the pipeline removed.

## Tier 2: Silicon Reality

Cost: O(sites * (callee + fold sweeps)).

Assumptions: The lattice comes from ipcp on the same module; clones are appended, callers keep calling the original unless redirected separately.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Sites without a proven-constant formal are skipped and counted; fold counters report what the pipeline removed.
