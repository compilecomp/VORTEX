<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# allocation_sinking (JIT-a195)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/memory_low.rs`.

## Tier 1: Beginner

Implements `allocation_sinking`.

Why it exists: Delaying allocation until first use keeps fast paths free (catalogues 152, 153).

If it fails: Branching chains end the walk and yield distance 0; cannot fail.

## Tier 2: Silicon Reality

Cost: O(chain) per allocation.

Assumptions: Single-footprint-bit allocations; the crate-root field conventions for data consumers.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Branching chains end the walk and yield distance 0; cannot fail.
