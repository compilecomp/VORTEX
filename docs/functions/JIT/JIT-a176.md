<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# ipcp (JIT-a176)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/constant_prop.rs`.

## Tier 1: Beginner

Implements `ipcp`.

Why it exists: Constants across calls feed cloning, evaluation, and dead code removal (catalogues 123, 124).

If it fails: Conflicting constants collapse to Top; the sweep is bounded and deterministic (rounds = 2 * functions + 2).

## Tier 2: Silicon Reality

Cost: O(rounds * sites * args).

Assumptions: Actual evaluation walks ConstInt, the pure integer ops, and TupleExtract formal reads only.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Conflicting constants collapse to Top; the sweep is bounded and deterministic (rounds = 2 * functions + 2).
