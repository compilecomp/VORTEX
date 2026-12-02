<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# thinlto_plan (JIT-a183)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/summary.rs`.

## Tier 1: Beginner

Implements `thinlto_plan`.

Why it exists: ThinLTO scales LTO by importing only what inlining needs (catalogue 135).

If it fails: Callees without summaries are skipped; cannot fail.

## Tier 2: Silicon Reality

Cost: O(F * sites).

Assumptions: The module is post-link (one function table).

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Callees without summaries are skipped; cannot fail.
