<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# note_execution (DUALIS-a17)

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `crates/vortex-dualis/src/ta.rs`.

## Tier 1: Beginner

Implements `note_execution`.

Why it exists: Documented in the function's CEP block.

If it fails: refuses unknown methods; refused promotions stay in TA mode

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: PromotionRefused is the documented stripped-JIT fallback.
- Truncation: hotness arithmetic is u64; saturation is unreachable for tested inputs and saturating_add semantics apply.
- Wrapping: counter addition follows u64 overflow panics in debug and wrapping in release; the model keeps inputs bounded.
- Error codes: TaError::UnknownFunction, TaError::HookUnavailable.
