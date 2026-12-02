<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# escape_analysis (JIT-a179)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/memory.rs`.

## Tier 1: Beginner

Implements `escape_analysis`.

Why it exists: Non-escaping is the gate for 151, 130, and the barrier annotation of 160 (design 6.3, line 7992).

If it fails: The result over-approximates true escape: flows through memory are caught at the storing node, loads are opaque sinks, so no true escape can be missed.

## Tier 2: Silicon Reality

Cost: O(|N| * |E|) worst case over the backward walks.

Assumptions: Pure-class nodes are transparent for value flow; ArraySet is pure in this IR and therefore also transparent, while its value operand is additionally a seed (conservative).

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: The result over-approximates true escape: flows through memory are caught at the storing node, loads are opaque sinks, so no true escape can be missed.
