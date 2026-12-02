<!-- GENERATED FILE
Generator: scripts/gen_pass_memory_docs.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# context_sensitive_summaries (JIT-a204)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-passes-memory/src/alias.rs`.

## Tier 1: Beginner

Implements `context_sensitive_summaries`.

Why it exists: Barrier elimination and safepoint maps consume Mod; CAMT and the vectorizer consume Ref (design 6.7 consumers).

If it fails: Cannot fail; the fixed point is monotone over finite sets.

## Tier 2: Silicon Reality

Cost: O(V * (E + n) * |sets|) over the bounded fixed point.

Assumptions: Formal locations are numbered 1_000_000 and above so the projection distinguishes them from caller locals.

Evidence: cargo test -p vortex-passes-memory

## Silent Failure Checklist

- Fallbacks: none beyond the routes documented in the CEP:FAILURE field.
- Truncation: none documented; integer narrowing is governed by the CEP:ASSUMES field.
- Wrapping: arithmetic uses saturating or checked operations per the CEP:FAILURE field.
- Error codes: none; the function declares no failure points.
