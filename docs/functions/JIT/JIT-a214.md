<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# slab_free_list_choice (JIT-a214)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/gc_opt.rs`.

## Tier 1: Beginner

Implements `slab_free_list_choice`.

Why it exists: Wrong pool choice costs either fragmentation or search time.

If it fails: Cannot fail; unknown profiles choose the free list.

## Tier 2: Silicon Reality

Cost: O(1).

Assumptions: The size-class spread is the observed maximum over min.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
