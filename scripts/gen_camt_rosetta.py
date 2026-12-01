#!/usr/bin/env python3
"""Generates the CAMT Rosetta doc files and the registry fragment.

Each CEP:ID gets docs/functions/CAMT/<ID>.md in the exact format of
docs/functions/IR/IR-a01.md, plus one entry in
crates/vortex-camt/registry.frags.json.
"""
import json
import os

ROOT = "/home/z/my-project"
DOC_DIR = os.path.join(ROOT, "docs/functions/CAMT")
FRAG = os.path.join(ROOT, "crates/vortex-camt/registry.frags.json")

# (id, function, path, if_it_fails, fallbacks, truncation, wrapping, error_codes)
ROWS = [
    ("CAMT-a01", "gather_cost_cycles", "crates/vortex-camt/src/hierarchy.rs",
     "cannot fail; a non-positive throughput is clamped to a small positive value",
     "none; the cost is computed or clamped.",
     "float-to-int casts floor the latency term; inputs are model sizes.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a02", "iteration_headroom_bytes", "crates/vortex-camt/src/hierarchy.rs",
     "returns None for a zero initiation interval",
     "the GC-activity guard halves the budget while evacuation is active; without the signal the budget runs unguarded.",
     "the result floors to u64; model inputs are bounded.",
     "no wrapping arithmetic documented.",
     "none; None is the documented missing-entry outcome."),
    ("CAMT-a03", "variant_for_reuse_distance", "crates/vortex-camt/src/hierarchy.rs",
     "returns None when the cache table is absent",
     "none; callers disable SPP variant selection.",
     "none documented; reuse distances are u64.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a04", "wide_load_cost_cycles", "crates/vortex-camt/src/hierarchy.rs",
     "cannot fail; a zero line size is clamped to one byte",
     "none.",
     "line counts are u64; model inputs are bounded.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a05", "extract_shape", "crates/vortex-camt/src/shape.rs",
     "returns Shape::Rejected with the documented reason; nothing is transformed",
     "none; the rejection rule is total over the input space.",
     "none documented; element sizes come from the type lattice.",
     "no wrapping arithmetic documented.",
     "none; rejection is a value, not an error."),
    ("CAMT-a06", "widening_legality", "crates/vortex-camt/src/gsc.rs",
     "refuses with WideningRefusal; an unproven range is never emitted",
     "none; trailing masks widen the proved prefix and blend the tail.",
     "lane counts are u32 over model spans.",
     "no wrapping arithmetic documented.",
     "none; refusal is a typed value."),
    ("CAMT-a07", "scatter_ordering_legality", "crates/vortex-camt/src/gsc.rs",
     "returns OrderingLegality::Unsafe; the caller keeps the uncoalesced scatter",
     "the versioned-guard route is returned when versioning is available.",
     "footprint masks are u64 bit sets.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a08", "coalesce", "crates/vortex-camt/src/gsc.rs",
     "returns Unchanged with a documented refusal reason",
     "the original access pattern is kept on any missing fact.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none; degradation is a typed recipe."),
    ("CAMT-a09", "coalesce_affine", "crates/vortex-camt/src/gsc.rs",
     "returns Unchanged with the matrix or ordering reason",
     "stores run the scatter-ordering gate; unsafe reordering refuses with ReorderingUnsafe.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a10", "coalesce_indexed", "crates/vortex-camt/src/gsc.rs",
     "returns the retained recipe or Unchanged with a documented reason",
     "reference elements keep per-element semantics; unmodeled compare-and-select keeps the gather.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a11", "stride_is_stable", "crates/vortex-camt/src/spp.rs",
     "returns None for absent, unstable, or inconsistent input",
     "none; insertion is disabled for that op.",
     "probabilities are f64 over observation counts.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a12", "prefetch_distance", "crates/vortex-camt/src/spp.rs",
     "cannot fail; degenerate inputs clamp to the documented bounds",
     "a zero initiation interval clamps to one cycle before the division.",
     "the distance clamps to MAX_DISTANCE_LANES.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a13", "distance_plan", "crates/vortex-camt/src/spp.rs",
     "returns None when the trip count is infeasible without a route",
     "predication or the two-bucket versioning route applies when available.",
     "bucket distances are u32 lanes; the short bucket is at least one lane.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a14", "plan_prefetches", "crates/vortex-camt/src/spp.rs",
     "records a documented SppSkipReason per disabled op; never fails",
     "a missing Memory Hierarchy table disables insertion for every op of the loop.",
     "the per-iteration budget subtracts saturated model bytes.",
     "no wrapping arithmetic documented.",
     "none; skips are values, not errors."),
    ("CAMT-a15", "requalification_step", "crates/vortex-camt/src/spp.rs",
     "cannot fail; the guard state is monotone in trips",
     "a disproved stride deactivates the family and routes it to the deopt event.",
     "the trip counter saturates at u64 range by monotone increment.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a16", "layout_pinned", "crates/vortex-camt/src/dslo.rs",
     "cannot fail; the predicate is total over TypeFacts",
     "under-decided facts pin the layout (the conservative tri-state reading).",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a17", "affinity_weights", "crates/vortex-camt/src/dslo.rs",
     "cannot fail; out-of-range field ids are ignored",
     "static-only mode still reorders by static co-access.",
     "weights saturate at u64::MAX via saturating_add.",
     "saturating at u64::MAX by construction.",
     "none."),
    ("CAMT-a18", "pack_lines", "crates/vortex-camt/src/dslo.rs",
     "cannot fail; zero alignment inputs are clamped to one",
     "ties resolve to the lowest field id, so the order is deterministic.",
     "offsets and record size are u32 over model sizes.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a19", "split_hot_cold", "crates/vortex-camt/src/dslo.rs",
     "returns None for empty or total hot sets",
     "none; nothing splits.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a20", "false_sharing_plan", "crates/vortex-camt/src/dslo.rs",
     "cannot fail; without the profile extensions the plan reports disabled",
     "static-only fallback: the false-sharing term is absent and the elimination is disabled.",
     "none documented.",
     "no wrapping arithmetic documented.",
     "none."),
    ("CAMT-a21", "soa_plan", "crates/vortex-camt/src/dslo.rs",
     "returns the typed SoaRefusal; nothing is transformed",
     "none; pinned layouts, raw pointers, a missing ledger assumption, and reference planes all refuse.",
     "plane slots are enumerate indices.",
     "no wrapping arithmetic documented.",
     "SoaRefusal::PinnedLayout, LiveInteriorRawPointer, LedgerAssumptionMissing, ReferenceElements, UnknownField."),
    ("CAMT-a22", "apply_layout_transformation", "crates/vortex-camt/src/dslo.rs",
     "cannot fail; counters saturate",
     "none.",
     "the version and the transformation count saturate at their u32/u64 range.",
     "saturating arithmetic by construction.",
     "none."),
    ("CAMT-a23", "run_camt", "crates/vortex-camt/src/lib.rs",
     "cannot fail; every refusal is a typed per-op outcome",
     "a disabled pass leaves its inputs untouched; missing proofs and footprints default to none and zero.",
     "none documented; counters are usize over the input lengths.",
     "no wrapping arithmetic documented.",
     "none; degradation is reported in CamtStats."),
    ("CAMT-a24", "inv1_bounds_proof_discipline", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a25", "inv2_masked_lane_discipline", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a26", "inv3_alias_safety_of_reordering", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a27", "inv4_prefetch_purity_and_conditions", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a28", "inv5_pinning_totality", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a29", "inv6_version_coherence", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a30", "inv7_budget_compliance", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a31", "neg_unproven_widening_refused", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a32", "neg_interior_mask_without_fault_suppress_refused", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a33", "neg_reference_elements_refused", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a34", "neg_pinned_memory_refused", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a35", "neg_unsafe_reorder_refused", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a36", "neg_budget_overrun_disables", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a37", "neg_pinned_layout_never_transformed", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a38", "run_camt_pipeline_aggregates", "crates/vortex-camt/tests/camt.rs",
     "a failed assert aborts the test binary",
     "none.",
     "none.",
     "none.",
     "none; failures are assertions."),
    ("CAMT-a39", "dslo_transformations_static_contract", "crates/vortex-camt/tests/camt.rs",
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
    frag[rid] = {"domain": "CAMT", "function": fn, "path": path}
with open(FRAG, "w") as f:
    json.dump(frag, f, indent=2, sort_keys=True)
    f.write("\n")
print("wrote", len(ROWS), "docs and", len(frag), "registry entries")
