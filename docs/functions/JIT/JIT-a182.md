<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# lto_link (JIT-a182)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/summary.rs`.

## Tier 1: Beginner

Implements `lto_link`.

Why it exists: Whole-program optimization needs one symbol table (catalogue 134).

If it fails: Duplicate strong symbols are reported, never silently merged; cannot fail.

## Tier 2: Silicon Reality

Cost: O(units * exports).

Assumptions: Unit order is the link order.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Duplicate strong symbols are reported, never silently merged; cannot fail.
