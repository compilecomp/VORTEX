<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# compress_oop (JIT-a215)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/gc_opt.rs`.

## Tier 1: Beginner

Implements `compress_oop`.

Why it exists: Compressed oops halve reference traffic inside the bounded heap; the bound check decides partial application.

If it fails: None for in-range references; out-of-range returns None and the caller keeps the uncompressed form.

## Tier 2: Silicon Reality

Cost: O(1).

Assumptions: The heap base is 4 GiB aligned times the shift.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: None for in-range references; out-of-range returns None and the caller keeps the uncompressed form.
