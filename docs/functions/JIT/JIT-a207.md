<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# assign_graph (JIT-a207)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/regions.rs`.

## Tier 1: Beginner

Implements `assign_graph`.

Why it exists: Downstream passes and CAMT consume these facts per design 6.8.

If it fails: Cannot fail; unresolvable addresses map to U and degrade.

## Tier 2: Silicon Reality

Cost: L0/L1 linear in edges; L2 O(R n^2 / w); matrix O(n^2).

Assumptions: Valid_IR input; Load = [address], Store = [address, value].

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
