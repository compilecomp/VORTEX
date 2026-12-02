<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# rvo_plan (JIT-a188)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/transform.rs`.

## Tier 1: Beginner

Implements `rvo_plan`.

Why it exists: Returned fresh objects need no copy when constructed in place (catalogue 141).

If it fails: Only direct returns (the allocation in the Return's data) qualify; others are not reported.

## Tier 2: Silicon Reality

Cost: O(F * |N|).

Assumptions: Escape facts computed per function graph.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Only direct returns (the allocation in the Return's data) qualify; others are not reported.
