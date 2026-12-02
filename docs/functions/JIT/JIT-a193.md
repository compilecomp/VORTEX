<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# marshalling_plan (JIT-a193)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/transform.rs`.

## Tier 1: Beginner

Implements `marshalling_plan`.

Why it exists: FFI/RPC packing overhead is padding (catalogue 150).

If it fails: Cannot fail; zero fields save nothing.

## Tier 2: Silicon Reality

Cost: O(fields log fields).

Assumptions: Fields are (size, alignment) in bytes; alignment is a power of two.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
