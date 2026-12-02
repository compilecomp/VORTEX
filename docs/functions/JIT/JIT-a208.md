<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# publish_camt_facts (JIT-a208)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/regions.rs`.

## Tier 1: Beginner

Implements `publish_camt_facts`.

Why it exists: CAMT joins alias facts into coalescing and prefetch legality.

If it fails: Cannot fail; an empty partition yields a one-class fact set.

## Tier 2: Silicon Reality

Cost: O(|R|^2).

Assumptions: The partition is current for the graph CAMT reads.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
