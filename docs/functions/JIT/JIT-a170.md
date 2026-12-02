<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# modref_summaries (JIT-a170)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/callgraph.rs`.

## Tier 1: Beginner

Implements `modref_summaries`.

Why it exists: DCE, write-barrier annotation, and hoisting consume the summaries (catalogue 133).

If it fails: The summaries over-approximate, never under-approximate; recursion converges by bounded member re-sweeps.

## Tier 2: Silicon Reality

Cost: O((F + N) * rounds), rounds = largest SCC size + 1.

Assumptions: Footprint bits encode the region classes of direct effects; structural StatePhi nodes are excluded from the scan; the bottom_up order of the call graph is callee-first.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: The summaries over-approximate, never under-approximate; recursion converges by bounded member re-sweeps.
