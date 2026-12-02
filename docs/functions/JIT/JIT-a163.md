<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# split_index_sets (JIT-a163)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/loop_higher.rs`.

## Tier 1: Beginner

Implements `split_index_sets`.

Why it exists: Partitioning the range lets different optimizations apply per subrange (catalogue 109).

If it fails: None when no unit-step induction variable with a constant bound exists, or when the bound is outside the range.

## Tier 2: Silicon Reality

Cost: O(|body|).

Assumptions: The guard is `Lt(iv, ConstInt(k))` inside the body.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: None when no unit-step induction variable with a constant bound exists, or when the bound is outside the range.
