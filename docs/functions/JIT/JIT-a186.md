<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# context_sensitive_summaries (JIT-a186)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/summary.rs`.

## Tier 1: Beginner

Implements `context_sensitive_summaries`.

Why it exists: Context sensitivity keeps specializations separate (catalogue 138).

If it fails: Dynamic actuals use the None cell and share the base entry; cannot fail.

## Tier 2: Silicon Reality

Cost: O(sites log contexts).

Assumptions: Constant contexts come from ConstInt actuals only.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Dynamic actuals use the None cell and share the base entry; cannot fail.
