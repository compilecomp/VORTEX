<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# scalar_replacement (JIT-a181)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/memory.rs`.

## Tier 1: Beginner

Implements `scalar_replacement`.

Why it exists: Fresh non-escaping objects need no memory at all (design 6.3 fresh regions; catalogue 130/131).

If it fails: Uncovered reads are counted (allocs_partial) and left untouched; branching state chains stop the linear walk and the allocation is reported as partial.

## Tier 2: Silicon Reality

Cost: O(state chain * fields) per allocation.

Assumptions: The allocation has exactly one footprint bit; field accesses follow the crate-root offset convention; rewritten load results do not feed control-class nodes directly.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Uncovered reads are counted (allocs_partial) and left untouched; branching state chains stop the linear walk and the allocation is reported as partial.
