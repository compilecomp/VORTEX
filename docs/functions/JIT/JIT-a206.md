<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# escape_facts_for_graph (JIT-a206)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/regions.rs`.

## Tier 1: Beginner

Implements `escape_facts_for_graph`.

Why it exists: Fresh-region projection needs over-approximate escape input.

If it fails: Cannot fail; unknown consumers mark the site Unknown.

## Tier 2: Silicon Reality

Cost: O(|N| * edges).

Assumptions: Load = [address], Store = [address, value] data layouts.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
