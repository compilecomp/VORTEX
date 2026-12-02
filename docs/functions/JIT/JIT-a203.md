<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# flow_sensitive (JIT-a203)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/alias.rs`.

## Tier 1: Beginner

Implements `flow_sensitive`.

Why it exists: Strong updates kill false aliases that kill forwarding and elimination legality (catalogue 172, 179, 195).

If it fails: Cannot fail; phases without coverage answer from the base.

## Tier 2: Silicon Reality

Cost: O(ops * |sets|).

Assumptions: The operation list is one straight-line execution trace.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
