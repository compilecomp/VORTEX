<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# cache_aware_layout (JIT-a197)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/memory_low.rs`.

## Tier 1: Beginner

Implements `cache_aware_layout`.

Why it exists: Layout by frequency minimizes lines per object sweep (catalogue 156).

If it fails: Cannot fail.

## Tier 2: Silicon Reality

Cost: O(fields log fields).

Assumptions: Fixed slot size 8; line_size is a power of two.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
