#!/usr/bin/env python3
"""Generates the PHOENIX Rosetta doc files and the registry fragment.

Each CEP:ID gets docs/functions/PHOENIX/<ID>.md in the exact format of
docs/functions/IR/IR-a01.md, plus one entry in
crates/vortex-phoenix/registry.frags.json.
"""
import json
import os

ROOT = "/home/z/my-project"
DOC_DIR = os.path.join(ROOT, "docs/functions/PHOENIX")
FRAG = os.path.join(ROOT, "crates/vortex-phoenix/registry.frags.json")

# (id, function, path, if_it_fails, fallbacks, truncation, wrapping, error_codes)
ROWS = [
    ("PHOENIX-a01", "plan_transfers", "crates/vortex-phoenix/src/stub.rs",
     "a missing source variable or unbound slot refuses with the certificate failure; nothing is mapped",
     "none; the plan is resolved or refused.",
     "none documented; slot ids are u32.",
     "no wrapping arithmetic documented.",
     "T0Reason::CertificateFailed."),
    ("PHOENIX-a02", "emit_stub", "crates/vortex-phoenix/src/stub.rs",
     "refuses anchors without a derivable expectation or with a multi-frame continuation",
     "none; the stub is emitted or refused.",
     "none documented; target slots are enumerate indices.",
     "no wrapping arithmetic documented.",
     "StubError::AnchorNotResumable, StubError::SlotPlanIncomplete, StubError::DuplicateTarget."),
    ("PHOENIX-a03", "build_migration_map", "crates/vortex-phoenix/src/anchor.rs",
     "refuses construction when a resumable anchor fails stub emission; the map is not built",
     "none; the map is complete or refused.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "MapError::Stub wrapping StubError."),
    ("PHOENIX-a04", "decide", "crates/vortex-phoenix/src/anchor.rs",
     "cannot fail; every unmatched state yields a defined T0 reason",
     "certified re-entry or T0 materialization; there is no fourth outcome.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; the decision is total (invariant 1)."),
    ("PHOENIX-a05", "migrate_frames", "crates/vortex-phoenix/src/migrate.rs",
     "cannot fail; every frame receives a defined outcome and refusals are recorded",
     "barrier frames defer; predicate failures keep natural-exit residency; both are recorded.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; outcomes are defined per frame (invariants 3 and 5)."),
    ("PHOENIX-a06", "recount", "crates/vortex-phoenix/src/residency.rs",
     "cannot fail; residency is recounted from the full snapshot",
     "none; the record is replaced with the recount result.",
     "none documented; counts are u64.",
     "counts add over the snapshot; inputs are bounded by live frames.",
     "none."),
    ("PHOENIX-a07", "compose_decision", "crates/vortex-phoenix/src/anchor.rs",
     "cannot fail; untranslated anchors yield NoMappedAnchor",
     "a T0 decision in the first map stays T0; certified decisions continue through the second map.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("PHOENIX-a08", "request_swap", "crates/vortex-phoenix/src/pipeline.rs",
     "refuses unknown functions, in-flight swaps, undrained residency, invalid units, static-validation failures, and map failures; every failure aborts before visible state changes",
     "none; the gate releases on abort.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "SwapError::UnknownFunction, SwapInFlight, DrainPending, InvalidUnit, StaticValidation, Map."),
    ("PHOENIX-a09", "publish", "crates/vortex-phoenix/src/pipeline.rs",
     "refuses when the table entry vanished; otherwise the flip cannot fail",
     "none; the flip is one atomic word store.",
     "none documented; epochs are u32 inside the packed word.",
     "epoch increments use saturating_add at u32 range.",
     "SwapError::UnknownFunction."),
    ("PHOENIX-a10", "at_safepoint", "crates/vortex-phoenix/src/pipeline.rs",
     "cannot fail; outcomes are defined per frame and reclamation follows the recount",
     "unmapped functions are untouched; barrier frames defer; T0 is the universal fallback.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("PHOENIX-a11", "invariant1_totality_and_coverage_gaps", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a12", "invariant2_state_equivalence_certificates", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a13", "invariant3_barrier_deferral_recorded", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a14", "invariant4_publication_atomicity_interleaved", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a15", "invariant5_no_monitor_migration", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a16", "invariant6_region_locality", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a17", "negative_drain_refusal_and_serialization", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a18", "negative_static_validation_aborts", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a19", "negative_stub_emission_refusals", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a20", "negative_certificate_mismatch_refuses_reentry", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a21", "scenario_natural_exit_preserves_results", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a22", "scenario_cert_mismatch_routes_t0", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a23", "scenario_atomic_publication", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a24", "residency_triple_gates_reclaim", "crates/vortex-phoenix/tests/phoenix.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("PHOENIX-a25", "chaining_composes_decisions", "crates/vortex-phoenix/tests/phoenix.rs",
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
    doc = HEADER.format(fn=fn, id=rid, path=path, fails=fails,
                        fallbacks=fb, truncation=tr, wrapping=wr, errors=er)
    with open(os.path.join(DOC_DIR, rid + ".md"), "w") as f:
        f.write(doc)
    frag[rid] = {"domain": "PHOENIX", "function": fn, "path": path}
with open(FRAG, "w") as f:
    json.dump(frag, f, indent=2, sort_keys=True)
    f.write("\n")
print("wrote", len(ROWS), "docs and", len(frag), "registry entries")
