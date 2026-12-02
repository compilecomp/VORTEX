<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# call_graph (JIT-a169)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/callgraph.rs`.

## Tier 1: Beginner

Implements `call_graph`.

Why it exists: Summary fixpoints and clone decisions need callee-first order (catalogue 132, design 6.7 bottom-up summaries, line 8059).

If it fails: Dynamic sites contribute no edge; cannot fail.

## Tier 2: Silicon Reality

Cost: O(F + S) plus O(F + E) condensation.

Assumptions: Callee ids below the function count are edges; anything else is a foreign reference and is ignored.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Dynamic sites contribute no edge; cannot fail.
