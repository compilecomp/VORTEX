<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# lower_bump_alloc (JIT-a213)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/gc_opt.rs`.

## Tier 1: Beginner

Implements `lower_bump_alloc`.

Why it exists: The bump path removes the allocator lock from the hot path.

If it fails: Cannot fail; non-fitting sizes take the slow path and degenerate inputs saturate instead of overflowing.

## Tier 2: Silicon Reality

Cost: O(1).

Assumptions: Alignment is a power of two; a zero alignment normalizes to byte alignment (the conservative 1-byte shape).

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
