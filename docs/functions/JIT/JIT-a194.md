<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# stack_promotion (JIT-a194)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/memory_low.rs`.

## Tier 1: Beginner

Implements `stack_promotion`.

Why it exists: A non-escaping allocation keeps its distinct fresh region, which is what enables stack promotion (design 6.3, item 151).

If it fails: Cannot fail; conservative loop exclusion only shrinks the promoted set.

## Tier 2: Silicon Reality

Cost: O(allocs + loop bodies).

Assumptions: The loops come from find_loops over the same graph.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
