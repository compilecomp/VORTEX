<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# partial_escape_facts (JIT-a180)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural/memory.rs`.

## Tier 1: Beginner

Implements `partial_escape_facts`.

Why it exists: PEA keeps fast paths allocation-free even when some branch escapes the object (catalogue 129, Graal-style path facts).

If it fails: Allocations with an unguarded escape consumer are reported in `always`; the analysis never claims conditionality without a guard.

## Tier 2: Silicon Reality

Cost: O(seeds * |N|).

Assumptions: Guard discovery walks ctrl-input ancestry; effectful nodes placed by the builder without ctrl edges have empty guard sets and count as unconditional escapes.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Allocations with an unguarded escape consumer are reported in `always`; the analysis never claims conditionality without a guard.
