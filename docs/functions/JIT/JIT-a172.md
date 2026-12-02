<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# inline_sites (JIT-a172)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural.rs`.

## Tier 1: Beginner

Implements `inline_sites`.

Why it exists: Inlining is the enabling transform of the interprocedural family (catalogue 116); the partial plan keeps cold joins out of the splice (catalogue 117).

If it fails: Rejections are counted per reason and the site is left untouched; the driver never partially applies a splice.

## Tier 2: Silicon Reality

Cost: O(sites * callee size).

Assumptions: size_threshold bounds the callee node count; sites whose results feed control-class nodes directly are rejected by the splice (a verifier constraint documented at the crate root).

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Rejections are counted per reason and the site is left untouched; the driver never partially applies a splice.
