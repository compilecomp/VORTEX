<!-- GENERATED FILE
Generator: scripts/gen_pass_ipc_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# perform_inline (JIT-a171)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-ipc/src/interprocedural.rs`.

## Tier 1: Beginner

Implements `perform_inline`.

Why it exists: Splicing preserves ET-SoN validity by construction: shifted footprints keep invariant 2, formals keep invariant 1, and the Identity rewrite keeps effect sets exact (invariant 6).

If it fails: Typed InlineError for every unsupported shape; rejected sites leave both graphs untouched.

## Tier 2: Silicon Reality

Cost: O(|callee| plus consumers of the site).

Assumptions: The callee is straight-line (no Region/Phi/StatePhi/If/ Throw), calls nothing, and touches memory only through its own Allocate nodes; the arena order of the callee is topological, so a base node precedes the accesses on it.

Evidence: cargo test -p vortex-passes-ipc

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: Typed InlineError for every unsupported shape; rejected sites leave both graphs untouched.
