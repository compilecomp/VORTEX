<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# devirtualize (JIT-a173)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/devirt.rs`.

## Tier 1: Beginner

Implements `devirtualize`.

Why it exists: A direct call enables inlining and constant propagation (catalogues 118, 119).

If it fails: Polymorphic sites stay dynamic and are counted; the rewrite is a pure data-edge redirect, so validity is kept.

## Tier 2: Silicon Reality

Cost: O(sites + candidates).

Assumptions: `candidates` maps site Invoke nodes to provable target sets; the module owns every site node in the map.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Polymorphic sites stay dynamic and are counted; the rewrite is a pure data-edge redirect, so validity is kept.
