<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# eh_table_optimize (JIT-a191)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/transform.rs`.

## Tier 1: Beginner

Implements `eh_table_optimize`.

Why it exists: Smaller tables mean faster unwinding (catalogue 146).

If it fails: Overlapping entries are kept as-is (merged only when adjacent and equal-pad); cannot fail.

## Tier 2: Silicon Reality

Cost: O(entries log entries).

Assumptions: Ranges are half-open; referenced_pads lists live pads.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Overlapping entries are kept as-is (merged only when adjacent and equal-pad); cannot fail.
