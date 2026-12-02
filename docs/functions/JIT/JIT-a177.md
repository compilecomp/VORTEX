<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# interprocedural_dce (JIT-a177)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural.rs`.

## Tier 1: Beginner

Implements `interprocedural_dce`.

Why it exists: Whole-program reachability kills dead code beyond one function (catalogue 125).

If it fails: Cannot fail; conservative roots only shrink removal.

## Tier 2: Silicon Reality

Cost: O(F + S).

Assumptions: Roots are the is_root handles; the call graph reflects the module before removal.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
