<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# whole_program_devirt (JIT-a189)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/transform.rs`.

## Tier 1: Beginner

Implements `whole_program_devirt`.

Why it exists: Global type facts collapse dispatch beyond one function's view (catalogue 143).

If it fails: Sites with unknown receiver types or methods stay dynamic and are counted by the engine.

## Tier 2: Silicon Reality

Cost: O(sites * targets).

Assumptions: method_of maps site nodes to method ids; allocated is the RTA instantiated set; vti maps function index to receiver facts.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Sites with unknown receiver types or methods stay dynamic and are counted by the engine.
