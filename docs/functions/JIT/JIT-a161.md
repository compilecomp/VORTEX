<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# dependence_distances (JIT-a161)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/loop_analysis.rs`.

## Tier 1: Beginner

Implements `dependence_distances`.

Why it exists: Catalogue 111 (polyhedral dataflow) and every legality gate in the loop family (108, 110, 112, 113) consume these distances.

If it fails: Pairs on different bases, or with no integer solution in range, produce no dependence; non-uniform solutions produce a None distance; the function never fails.

## Tier 2: Silicon Reality

Cost: O(p^2) pairs with O(1) arithmetic per pair.

Assumptions: Strides and offsets are element counts; accesses sharing a base may conflict, accesses on distinct bases never do.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Pairs on different bases, or with no integer solution in range, produce no dependence; non-uniform solutions produce a None distance; the function never fails.
