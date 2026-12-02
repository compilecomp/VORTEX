<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# andersen_may_alias (JIT-a202)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/alias.rs`.

## Tier 1: Beginner

Implements `andersen_may_alias`.

Why it exists: Downstream passes reorder memory only on sound no-alias facts.

If it fails: Cannot fail; unknown offsets collapse to the base cell.

## Tier 2: Silicon Reality

Cost: O(|pt|) per query by bounded DFS.

Assumptions: The facts were produced by solve_andersen.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
