<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# sccp_interprocedural (JIT-a190)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/transform.rs`.

## Tier 1: Beginner

Implements `sccp_interprocedural`.

Why it exists: Constants across calls kill loads and branches (catalogue 144).

If it fails: Sites without consumers, impure sites, or unevaluable bodies are skipped; nothing is replaced by a guess.

## Tier 2: Silicon Reality

Cost: O(F * expression size + sites).

Assumptions: The lattice comes from ipcp; purity from the catalogue 133 summaries.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Sites without consumers, impure sites, or unevaluable bodies are skipped; nothing is replaced by a guess.
