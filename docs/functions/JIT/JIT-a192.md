<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# speculative_devirt_plan (JIT-a192)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/transform.rs`.

## Tier 1: Beginner

Implements `speculative_devirt_plan`.

Why it exists: Speculation converts hot polymorphic sites without breaking the cold path (catalogue 149).

If it fails: Sites without a dominant bias are skipped.

## Tier 2: Silicon Reality

Cost: O(sites).

Assumptions: bias maps site nodes to (dominant bias, hot target, guard class); bias >= 0.9 counts as dominant.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Sites without a dominant bias are skipped.
