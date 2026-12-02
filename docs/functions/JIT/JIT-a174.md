<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# rta_targets (JIT-a174)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/devirt.rs`.

## Tier 1: Beginner

Implements `rta_targets`.

Why it exists: RTA refines CHA with instantiation facts (catalogue 121).

If it fails: Cannot fail.

## Tier 2: Silicon Reality

Cost: O(targets).

Assumptions: `allocated` is a sound over-approximation of instantiated classes; ownership maps to a class by the hierarchy parent chain (the owner id indexes the method function, so the class filter applies through the declaring class recorded here).

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
