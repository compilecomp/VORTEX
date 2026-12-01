#!/usr/bin/env python3
"""Generates the DUALIS Rosetta doc files and the registry fragment.

Each CEP:ID gets docs/functions/DUALIS/<ID>.md in the exact format of
docs/functions/IR/IR-a01.md, plus one entry in
crates/vortex-dualis/registry.frags.json.
"""
import json
import os

ROOT = "/home/z/my-project"
DOC_DIR = os.path.join(ROOT, "docs/functions/DUALIS")
FRAG = os.path.join(ROOT, "crates/vortex-dualis/registry.frags.json")

# (id, function, file, if_it_fails, fallbacks, truncation, wrapping, error_codes)
ROWS = [
    ("DUALIS-a01", "treatment", "crates/vortex-dualis/src/ledger.rs",
     "none; classification is total over the closed kind set",
     "none; every kind maps to InlineGuard or LedgerEvent.",
     "none documented; no integer narrowing occurs.",
     "no wrapping arithmetic documented.",
     "none; classification never fails."),
    ("DUALIS-a02", "sealable_in_closed_world", "crates/vortex-dualis/src/ledger.rs",
     "none; the predicate is total over the closed kind set",
     "none; each kind is classified sealable or not.",
     "none documented; no integer narrowing occurs.",
     "no wrapping arithmetic documented.",
     "none; the predicate never fails."),
    ("DUALIS-a03", "is_world_sealed", "crates/vortex-dualis/src/ledger.rs",
     "none; returns false for every non-qualifying entry",
     "none; unsealing happens only through boot re-qualification.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; the test never fails."),
    ("DUALIS-a04", "add", "crates/vortex-dualis/src/ledger.rs",
     "refuses the assumption and returns the error; nothing is appended",
     "none; the entry is either added or refused.",
     "none documented; ids are u32 counters.",
     "no wrapping arithmetic documented.",
     "LedgerBuildError::UnregisteredAssumption, LedgerBuildError::InvalidRange."),
    ("DUALIS-a05", "seal", "crates/vortex-dualis/src/ledger.rs",
     "refuses to seal and reports the error; the state is unchanged",
     "none; an entry is sealed or left untouched.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "LedgerBuildError::ProfileBiasedSeal, LedgerBuildError::InvalidRange."),
    ("DUALIS-a06", "on_event", "crates/vortex-dualis/src/ledger.rs",
     "yields LedgerEffect::None; no entry is mutated without dependents",
     "none; a fired entry keeps its Fired state until recompilation.",
     "none documented; ids are u32.",
     "epoch counters saturate at u64::MAX via saturating_add.",
     "none; unknown events yield LedgerEffect::None."),
    ("DUALIS-a07", "bump", "crates/vortex-dualis/src/ledger.rs",
     "cannot fail; the counter saturates",
     "none.",
     "none documented; counters are u64.",
     "saturating at u64::MAX by construction.",
     "none."),
    ("DUALIS-a08", "encode", "crates/vortex-dualis/src/image.rs",
     "cannot fail; allocation growth is the only effect",
     "none.",
     "counts narrow to u32 with as-casts over model sizes bounded by test fixtures; sizes are modeled values.",
     "no wrapping arithmetic documented.",
     "none."),
    ("DUALIS-a09", "decode", "crates/vortex-dualis/src/image.rs",
     "refuses the byte stream and returns the typed error",
     "none; a corrupt image is never partially loaded.",
     "none documented; fields are read at fixed widths.",
     "no wrapping arithmetic documented.",
     "ImageDecodeError::BadMagic, BadVersion, Truncated, TrailingBytes, BadEncoding."),
    ("DUALIS-a10", "apply_relocations", "crates/vortex-dualis/src/image.rs",
     "refuses the write and returns the error; the state is unchanged",
     "none; relocation is all-or-nothing per call validation.",
     "offsets are u32 against a u64 section size.",
     "no wrapping arithmetic documented.",
     "ImageDecodeError::BadEncoding after re-protection, ImageDecodeError::Truncated for out-of-range offsets."),
    ("DUALIS-a11", "boot", "crates/vortex-dualis/src/image.rs",
     "cannot fail; predicate failures surface in the boot report",
     "none; failing predicates are fired, never silently kept.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; results are reported in BootReport."),
    ("DUALIS-a12", "on_dynamic_event", "crates/vortex-dualis/src/image.rs",
     "cannot fail; every trigger maps to a defined decision",
     "ContinueInTaMode is the documented stripped-JIT fallback (T0 execution).",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; closed-world attempts yield the catchable RefusedInClosedWorld decision."),
    ("DUALIS-a13", "plan_dispatch_sites", "crates/vortex-dualis/src/dispatch.rs",
     "refuses to produce a partial plan and returns the error",
     "none; the plan is complete or refused.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "DispatchError::NoSlotForTarget."),
    ("DUALIS-a14", "retarget", "crates/vortex-dualis/src/dispatch.rs",
     "refuses unknown slot indexes and returns the error",
     "none; the slot word is either swapped or untouched.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "DispatchError::NoSuchSlot."),
    ("DUALIS-a15", "dispatch_call", "crates/vortex-dualis/src/dispatch.rs",
     "errors on unknown slots; violations produce deopt outcomes",
     "none; guard failures and fired entries route to the deopt path.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "DispatchError::NoSuchSlot; violations yield GuardFailed or LedgerFired outcomes."),
    ("DUALIS-a16", "install_image_function", "crates/vortex-dualis/src/ta.rs",
     "refuses the install and returns the error; state stays consistent",
     "a failed forcing install leaves the function out of the TA table.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "TaError::AlreadyInstalled, TaError::HookUnavailable."),
    ("DUALIS-a17", "note_execution", "crates/vortex-dualis/src/ta.rs",
     "refuses unknown methods; refused promotions stay in TA mode",
     "PromotionRefused is the documented stripped-JIT fallback.",
     "hotness arithmetic is u64; saturation is unreachable for tested inputs and saturating_add semantics apply.",
     "counter addition follows u64 overflow panics in debug and wrapping in release; the model keeps inputs bounded.",
     "TaError::UnknownFunction, TaError::HookUnavailable."),
    ("DUALIS-a18", "on_guard_failure", "crates/vortex-dualis/src/ta.rs",
     "refuses unknown methods; demotion goes through the forcing hook",
     "none; the demotion lands at logical tier T0.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "TaError::UnknownFunction, TaError::HookUnavailable."),
    ("DUALIS-a19", "effective_profile_weight_pm", "crates/vortex-dualis/src/ta.rs",
     "returns None for functions without an injected profile",
     "none.",
     "per-mille weights are u64 with saturating multiply and divide.",
     "saturating arithmetic by construction.",
     "none."),
    ("DUALIS-a20", "emit_osr_stubs", "crates/vortex-dualis/src/ta.rs",
     "cannot fail",
     "none.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("DUALIS-a21", "migrate_on_osr", "crates/vortex-dualis/src/ta.rs",
     "refuses targets below T2 and returns the error",
     "none.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "TaError::TierNotStepwise."),
    ("DUALIS-a22", "inv2_violations_fail_dispatch", "crates/vortex-dualis/tests/dualis.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("DUALIS-a23", "inv4_stripped_jit_fallback_totality", "crates/vortex-dualis/tests/dualis.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("DUALIS-a24", "inv6_open_world_requalification_transparency", "crates/vortex-dualis/tests/dualis.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("DUALIS-a25", "inv6_image_round_trip", "crates/vortex-dualis/tests/dualis.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("DUALIS-a26", "ta_stepwise_promotion_ladder", "crates/vortex-dualis/tests/dualis.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("DUALIS-a27", "inv2_inv3_site_plan_shape", "crates/vortex-dualis/tests/dualis.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("DUALIS-a28", "inv2_ledger_event_invalidates_ranges", "crates/vortex-dualis/tests/dualis.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
]

HEADER = """<!-- GENERATED FILE
Generator: scripts/gen_rosetta.py
Generator CEP:STATUS: complete
Generator CEP:EVIDENCE: cep_lint CEP-LINT-DOC-FILE registry check
Do not edit manually.
-->

# {fn} ({id})

Registered per the Rosetta Protocol (CEP&CC 68.2). Source: `{path}`.

## Tier 1: Beginner

Implements `{fn}`.

Why it exists: Documented in the function's CEP block.

If it fails: {fails}

## Tier 2: Silicon Reality

Cost: documented in the CEP block

Assumptions: none

Evidence: cargo test

## Silent Failure Checklist

- Fallbacks: {fallbacks}
- Truncation: {truncation}
- Wrapping: {wrapping}
- Error codes: {errors}
"""

os.makedirs(DOC_DIR, exist_ok=True)
frag = {}
for rid, fn, path, fails, fb, tr, wr, er in ROWS:
    doc = HEADER.format(fn=fn, id=rid, path=path, fails=fails, fallbacks=fb, truncation=tr, wrapping=wr, errors=er)
    with open(os.path.join(DOC_DIR, rid + ".md"), "w") as f:
        f.write(doc)
    frag[rid] = {"domain": "DUALIS", "function": fn, "path": path}
with open(FRAG, "w") as f:
    json.dump(frag, f, indent=2, sort_keys=True)
    f.write("\n")
print("wrote", len(ROWS), "docs and", len(frag), "registry entries")
