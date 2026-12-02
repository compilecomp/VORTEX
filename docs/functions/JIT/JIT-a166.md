<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# distribute_loop (JIT-a166)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/loop_higher.rs`.

## Tier 1: Beginner

Implements `distribute_loop`.

Why it exists: Separating independent statements enables fusion, vector- ization, and register pressure relief (catalogue 113).

If it fails: Cyclic statement groups stay together and are reported as one group; the pass cannot fail.

## Tier 2: Silicon Reality

Cost: O(S + d) condensation over the statement digraph.

Assumptions: Dependence directions follow program order (from dependence_distances); the given statements cover every dependence endpoint.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Cyclic statement groups stay together and are reported as one group; the pass cannot fail.
