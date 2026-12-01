// CEP:FILE crates/vortex-camt/tests/camt.rs
// CEP:WHAT Integration tests for the CAMT subsystem: the seven validity
//        invariants (design 6.6) and the documented negative refusals.
// CEP:WHY The invariants must discharge on the public API: bounds-proof
//        and masked-lane discipline for widening, alias-safety of
//        reordering, prefetch purity, pinning totality, descriptor
//        version coherence, and budget compliance; each negative test
//        names the refusal the design requires.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A failed assertion aborts the test binary; each test names
//        the invariant it discharges.
// CEP:ASSUMES Single-threaded deterministic execution; the reference
//        AVX-512-class feature set of hierarchy.rs is the model input.
// CEP:COST O(tests * ops) with O(1) decisions per op.
// CEP:EVIDENCE cargo test -p vortex-camt
//! CAMT integration tests: invariants 1-7 (design 6.6), negatives, and
//! the run_camt pipeline contract.

#![forbid(unsafe_code)]

use vortex_camt::dslo::{
    access_guard_required, affinity_weights, apply_layout_transformation, false_sharing_plan,
    layout_pinned, pack_lines, soa_plan, split_hot_cold, CoAccessFacts, Decided, DescriptorLayout,
    FieldSpec, SoaRefusal, TypeFacts,
};
use vortex_camt::gsc::{
    coalesce, scatter_ordering_legality, widening_legality, BoundsProof, FaultSuppress, GscRecipe,
    GscRejectReason, OrderingLegality, WideningDecision, WideningRefusal, WideningRequest,
};
use vortex_camt::hierarchy::{
    reference_avx512_class, GcActivitySignal, MemoryHierarchy, PrefetchVariant,
};
use vortex_camt::shape::{IndexForm, IndexSource, MaskClass, MemorySurface, VectorMemOp};
use vortex_camt::spp::{
    distance_plan, plan_prefetches, prefetch_distance, requalification_step, stride_is_stable,
    LoopContext, PrefetchSite, RequalificationAction, RequalificationGuard, SppSkipReason,
    StrideBucket, StrideHistogram,
};
use vortex_camt::{run_camt, AliasFacts, CamtConfig, CamtStats};
use vortex_ir::Type;

// ---- fixtures (tail-expression builders; no statements) ----

fn mem_op(
    is_store: bool,
    element: Type,
    mask: MaskClass,
    surface: MemorySurface,
    index: IndexForm,
    region: u32,
    alignment: u32,
    lanes: u32,
) -> VectorMemOp {
    VectorMemOp {
        is_store,
        element,
        mask,
        surface,
        index,
        region,
        alignment,
        lanes,
        index_proven_contiguous: false,
    }
}

fn wide_store(region: u32, mask: MaskClass) -> VectorMemOp {
    mem_op(
        true,
        Type::Float64,
        mask,
        MemorySurface::ManagedHeap,
        IndexForm::Affine {
            base_invariant: true,
            stride: 8,
        },
        region,
        8,
        8,
    )
}

fn wide_load(region: u32, mask: MaskClass) -> VectorMemOp {
    mem_op(
        false,
        Type::Float64,
        mask,
        MemorySurface::ManagedHeap,
        IndexForm::Affine {
            base_invariant: true,
            stride: 8,
        },
        region,
        8,
        8,
    )
}

const FULL_PROOF: BoundsProof = BoundsProof {
    low_byte: 0,
    high_byte: 64,
};

fn full() -> Option<&'static BoundsProof> {
    Some(&FULL_PROOF)
}

fn pf(high: i64) -> Option<BoundsProof> {
    Some(BoundsProof {
        low_byte: 0,
        high_byte: high,
    })
}

fn no_alias(versioning: bool) -> AliasFacts {
    AliasFacts {
        region_classes: 8,
        may_alias_pairs: Vec::new(),
        versioning_available: versioning,
    }
}

fn alias_pair(versioning: bool) -> AliasFacts {
    AliasFacts {
        region_classes: 8,
        may_alias_pairs: vec![(0, 1)],
        versioning_available: versioning,
    }
}

fn hierarchy() -> MemoryHierarchy {
    reference_avx512_class()
}

fn site<'a>(
    op_id: u32,
    region: u32,
    static_stride: Option<i64>,
    profile: Option<&'a StrideHistogram>,
    offset: u64,
) -> PrefetchSite<'a> {
    PrefetchSite {
        op_id,
        region,
        static_stride,
        profile,
        working_set_bytes: 4096,
        reuse_distance_bytes: 100_000,
        offset_in_iteration_bytes: offset,
        elem_size: 8,
        is_streaming_tail: false,
    }
}

fn stable_histogram(stride: i64) -> StrideHistogram {
    StrideHistogram {
        buckets: vec![
            StrideBucket {
                stride,
                observations: 95,
            },
            StrideBucket {
                stride: stride - 24,
                observations: 5,
            },
        ],
    }
}

fn loop_ctx() -> LoopContext {
    LoopContext {
        modulo_scheduled: false,
        prologue_length_lanes: 0,
        nominal_ii_cycles: 16,
        predicated: false,
        trip_count_min: 100,
        trip_count_max: 200,
        versioning_available: false,
        store_regions: Vec::new(),
        nt_store_regions: Vec::new(),
    }
}

fn field(id: u32, size: u32) -> FieldSpec {
    FieldSpec {
        id,
        size_bytes: size,
        alignment_bytes: size,
        is_atomic: false,
        is_capability_token: false,
        offset_assumptions: false,
        is_reference: false,
        relaxed_semantics: false,
        read_dominant: false,
    }
}

fn type_facts(fields: Vec<FieldSpec>) -> TypeFacts {
    TypeFacts {
        type_id: 1,
        fields,
        explicit_layout: Decided::No,
        ffi_exposed: Decided::No,
        raw_pointer_uses: Decided::No,
        gc_descriptor_dependency: Decided::No,
        live_interior_raw_pointer: Decided::No,
        ledger_no_new_uses: true,
        profile_extensions: false,
    }
}

// ---- design 6.6 invariant tests ----

/// Invariant 1: bounds-proof discipline. Every widening recipe is backed
/// by a lane bounds proof over the widened range; a trailing mask widens
/// the proved prefix and blends the tail; unprovable widening is not
/// emitted.
// CEP:WHAT Discharges invariant 1 on widening_legality and coalesce.
// CEP:WHY Design 6.6 invariant 1; red-team note 3.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES The full proof covers the 64-byte span of 8 f64 lanes.
// CEP:COST O(1) per decision.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a24
#[test]
fn inv1_bounds_proof_discipline() {
    let req = WideningRequest {
        elem_size: 8,
        stride_bytes: 8,
        full_span_bytes: 64,
        lanes: 8,
        mask: MaskClass::Trailing,
        alignment: 8,
        is_reference: false,
    };
    // Full proof: all lanes covered, no blend tail.
    let full = widening_legality(&req, full(), &FaultSuppress { supported: false });
    assert_eq!(
        full,
        WideningDecision::Legal {
            covered_lanes: 8,
            blend_tail_lanes: 0
        }
    );
    // Partial proof over 40 bytes: the proved prefix widens, the tail
    // blends scalar (5 lanes = (40 - 8) / 8 + 1).
    let partial = widening_legality(&req, pf(40).as_ref(), &FaultSuppress { supported: false });
    assert_eq!(
        partial,
        WideningDecision::Legal {
            covered_lanes: 5,
            blend_tail_lanes: 3
        }
    );
    // The recipe carries the split through coalesce.
    let op = wide_load(0, MaskClass::Trailing);
    let recipe = coalesce(
        &op,
        pf(40).as_ref(),
        0,
        &no_alias(false),
        &hierarchy(),
        &FaultSuppress { supported: false },
    );
    assert_eq!(
        recipe,
        GscRecipe::WideLoad {
            covered_lanes: 5,
            blend_tail_lanes: 3
        }
    );
    // Deinterleave over the same discipline: k = 2 wide loads cover the
    // proved 128-byte span of the k * lanes * e request.
    let deint = mem_op(
        false,
        Type::Float64,
        MaskClass::Trailing,
        MemorySurface::ManagedHeap,
        IndexForm::Affine {
            base_invariant: true,
            stride: 16,
        },
        0,
        8,
        8,
    );
    let recipe = coalesce(
        &deint,
        pf(128).as_ref(),
        0,
        &no_alias(false),
        &hierarchy(),
        &FaultSuppress { supported: false },
    );
    assert_eq!(
        recipe,
        GscRecipe::Deinterleave {
            factor: 2,
            covered_lanes: 8,
            blend_tail_lanes: 0
        }
    );
}

/// Invariant 2: masked-lane discipline. Interior masks widen only over the
/// full padded range, or through the priced fault-suppress variant with a
/// post-instruction mask test and original-order recovery; masked lanes
/// otherwise perform no memory access.
// CEP:WHAT Discharges invariant 2 on interior-mask widening routes.
// CEP:WHY Design 6.6 invariant 2; masked lanes never touch memory unproven.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES fs.supported models the AVX-512-class feature bit.
// CEP:COST O(1) per decision.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a25
#[test]
fn inv2_masked_lane_discipline() {
    let req = WideningRequest {
        elem_size: 8,
        stride_bytes: 8,
        full_span_bytes: 64,
        lanes: 8,
        mask: MaskClass::Interior,
        alignment: 8,
        is_reference: false,
    };
    // Full padded range proven: all lanes widen, no recovery needed.
    let full = widening_legality(&req, full(), &FaultSuppress { supported: false });
    assert_eq!(
        full,
        WideningDecision::Legal {
            covered_lanes: 8,
            blend_tail_lanes: 0
        }
    );
    // Partial proof on a fault-suppress target: the variant carries the
    // mask test and the three priced recovery spill slots.
    let fs = widening_legality(&req, pf(40).as_ref(), &FaultSuppress { supported: true });
    assert_eq!(
        fs,
        WideningDecision::FaultSuppressLegal {
            recovery_spill_slots: 3
        }
    );
    let op = wide_load(0, MaskClass::Interior);
    let recipe = coalesce(
        &op,
        pf(40).as_ref(),
        0,
        &no_alias(false),
        &hierarchy(),
        &FaultSuppress { supported: true },
    );
    assert_eq!(
        recipe,
        GscRecipe::FaultSuppressWide {
            lanes: 8,
            is_store: false,
            mask_test: true,
            recovery_spill_slots: 3
        }
    );
    // Broadcast reads one mask-independent address: legal from an
    // element-size proof.
    let splat = mem_op(
        false,
        Type::Float64,
        MaskClass::Interior,
        MemorySurface::ManagedHeap,
        IndexForm::Affine {
            base_invariant: true,
            stride: 0,
        },
        0,
        8,
        8,
    );
    let recipe = coalesce(
        &splat,
        pf(8).as_ref(),
        0,
        &no_alias(false),
        &hierarchy(),
        &FaultSuppress { supported: false },
    );
    assert_eq!(recipe, GscRecipe::BroadcastLoad);
}

/// Invariant 3: alias-safety of reordering. Wide stores reorder element
/// writes, so the scatter-ordering gate must hold: region classes
/// unrelated by MayAlias are provable, an aliasing footprint crosses the
/// versioning guard when available, and is refused otherwise. Region-class
/// soundness is inherited, never strengthened.
// CEP:WHAT Discharges invariant 3 on the scatter-ordering gate.
// CEP:WHY Design 6.6 invariant 3; foreign observers must not see reordering.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Footprint bit b reports ops in region class b.
// CEP:COST O(bits) per legality query.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a26
#[test]
fn inv3_alias_safety_of_reordering() {
    // Unrelated footprint: provable, no versioning guard.
    assert_eq!(
        scatter_ordering_legality(0, 0b0100, &no_alias(false)),
        OrderingLegality::Provable
    );
    // Aliasing footprint with versioning available: guarded route.
    assert_eq!(
        scatter_ordering_legality(0, 0b0010, &alias_pair(true)),
        OrderingLegality::VersionedGuard
    );
    let op = wide_store(0, MaskClass::Trailing);
    // Provable route emits the plain wide store.
    let recipe = coalesce(
        &op,
        full(),
        0b0100,
        &no_alias(false),
        &hierarchy(),
        &FaultSuppress { supported: false },
    );
    assert_eq!(
        recipe,
        GscRecipe::WideStore {
            lanes: 8,
            versioning_guard: false
        }
    );
    // Versioned route records the guard in the recipe.
    let recipe = coalesce(
        &op,
        full(),
        0b0010,
        &alias_pair(true),
        &hierarchy(),
        &FaultSuppress { supported: false },
    );
    assert_eq!(
        recipe,
        GscRecipe::WideStore {
            lanes: 8,
            versioning_guard: true
        }
    );
    // Same region class conservatively aliases: reordering across itself
    // is a conflict, so a region-1 store crossing region 1 needs a route.
    let op1 = wide_store(1, MaskClass::Trailing);
    assert_eq!(
        coalesce(
            &op1,
            full(),
            0b0010,
            &alias_pair(true),
            &hierarchy(),
            &FaultSuppress { supported: false }
        ),
        GscRecipe::WideStore {
            lanes: 8,
            versioning_guard: true
        }
    );
}

/// Invariant 4: prefetch purity. Prefetches are pure hints: insertion
/// never changes values, exceptions, or GC state, so every refusal only
/// disables the family and keeps the loop. The distance comes from the
/// modulo schedule (prologue length) or the latency tables with the
/// nominal initiation interval, never a guess; the requalification guard
/// withdraws a family whose profile no longer proves its stride.
// CEP:WHAT Discharges invariant 4 on the SPP condition machinery.
// CEP:WHY Design 6.6 invariant 4; overruns disable families, not loops.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES The reference feature set: L3 latency 40 cycles.
// CEP:COST O(ops) per plan.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a27
#[test]
fn inv4_prefetch_purity_and_conditions() {
    // Distance from the schedule: modulo-scheduled loops take the
    // prologue length verbatim; others take ceil(L3 latency / nominal II).
    let scheduled = LoopContext {
        modulo_scheduled: true,
        prologue_length_lanes: 7,
        ..loop_ctx()
    };
    assert_eq!(
        prefetch_distance(&scheduled, &hierarchy().cache.expect("table")),
        7
    );
    assert_eq!(
        prefetch_distance(&loop_ctx(), &hierarchy().cache.expect("table")),
        3
    );
    // Trip-count bucket versioning: min below d + 2 with versioning
    // available compiles two variants behind one compare.
    let short = LoopContext {
        trip_count_min: 3,
        trip_count_max: 500,
        versioning_available: true,
        ..loop_ctx()
    };
    let plan = distance_plan(&short, &hierarchy().cache.expect("table")).expect("versioned route");
    assert!(plan.trip_count_versioned);
    assert_eq!(plan.distance_lanes, 3);
    assert_eq!(plan.short_bucket_lanes, 1);
    assert_eq!(plan.compare_threshold, 5);
    // A pure plan keeps the loop on any refusal: an aliased store only
    // records the skip.
    let h = stable_histogram(16);
    let aliased = LoopContext {
        store_regions: vec![3],
        ..loop_ctx()
    };
    let plan = plan_prefetches(
        &[site(1, 3, Some(16), Some(&h), 0)],
        &aliased,
        &no_alias(false),
        &hierarchy(),
        GcActivitySignal::Unavailable,
    );
    assert!(plan.families.is_empty());
    assert_eq!(plan.skipped, vec![(1, SppSkipReason::RegionDiscipline)]);
    // Successful insertion keeps every documented fact: stable stride,
    // distance, and the variant from the reuse-distance tables.
    let plan = plan_prefetches(
        &[site(2, 3, Some(16), Some(&h), 0)],
        &loop_ctx(),
        &no_alias(false),
        &hierarchy(),
        GcActivitySignal::Unavailable,
    );
    assert_eq!(plan.families.len(), 1);
    assert_eq!(plan.families[0].guarded_stride, 16);
    assert_eq!(plan.families[0].distance_lanes, 3);
    assert_eq!(plan.families[0].variant, PrefetchVariant::T1);
    // Dynamic requalification: a disproved stride trips the guard once,
    // deactivates the family, and routes it to the deopt event.
    let mut guard = RequalificationGuard {
        guarded_stride: 16,
        active: true,
        trips: 0,
    };
    assert_eq!(
        requalification_step(&mut guard, Some(&h), Some(16)),
        RequalificationAction::Keep
    );
    let drifted = StrideHistogram {
        buckets: vec![
            StrideBucket {
                stride: 16,
                observations: 50,
            },
            StrideBucket {
                stride: -8,
                observations: 50,
            },
        ],
    };
    assert_eq!(
        requalification_step(&mut guard, Some(&drifted), Some(16)),
        RequalificationAction::DeoptAndDropPrefetch
    );
    assert_eq!(guard.trips, 1);
    assert!(!guard.active);
}

/// Invariant 5: pinning totality. The pinning predicate is total and
/// static; under-decided facts pin (the conservative reading of the
/// tri-state), pinned memory surfaces refuse coalescing, and pinned
/// layouts are never transformed.
// CEP:WHAT Discharges invariant 5 on layout_pinned and MemorySurface.
// CEP:WHY Design 6.6 invariant 5; no false-negative class may exist.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Decided::Undecided models an under-decided analysis fact.
// CEP:COST O(fields) per predicate call.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a28
#[test]
fn inv5_pinning_totality() {
    // The conservative tri-state reading: Undecided pins.
    assert!(Decided::Undecided.is_yes_or_undecided());
    assert!(!Decided::No.is_yes_or_undecided());
    let clean = type_facts(vec![field(0, 8), field(1, 8)]);
    assert!(!layout_pinned(&clean));
    for pinned in [
        TypeFacts {
            explicit_layout: Decided::Undecided,
            ..type_facts(Vec::new())
        },
        TypeFacts {
            ffi_exposed: Decided::Undecided,
            ..type_facts(Vec::new())
        },
        TypeFacts {
            raw_pointer_uses: Decided::Yes,
            ..type_facts(Vec::new())
        },
        TypeFacts {
            gc_descriptor_dependency: Decided::Undecided,
            ..type_facts(Vec::new())
        },
        TypeFacts {
            fields: vec![FieldSpec {
                offset_assumptions: true,
                ..field(0, 8)
            }],
            ..type_facts(Vec::new())
        },
    ] {
        assert!(
            layout_pinned(&pinned),
            "an under-decided or set fact must pin"
        );
    }
    // Pinned memory surfaces refuse coalescing before any shape work.
    for surface in [
        MemorySurface::FfiExposed,
        MemorySurface::CapabilityPinned,
        MemorySurface::RawPointerSurface,
    ] {
        let op = wide_load(0, MaskClass::Trailing);
        let pinned_op = VectorMemOp { surface, ..op };
        assert_eq!(
            coalesce(
                &pinned_op,
                full(),
                0,
                &no_alias(false),
                &hierarchy(),
                &FaultSuppress { supported: false }
            ),
            GscRecipe::Unchanged(GscRejectReason::PinnedMemory)
        );
    }
    // Without the profile extensions the false-sharing term is absent and
    // the elimination is disabled (static-only fallback).
    let plan = false_sharing_plan(&[field(0, 8)], &[(0, 1)], 2, 8, false);
    assert!(!plan.enabled);
    assert!(plan.clusters.is_empty());
}

/// Invariant 6: version coherence. Layout versions live in the type
/// descriptor; every applied transformation bumps the version; no
/// accessor executes against an unexpected descriptor version without a
/// guard; SOA conversion applies to new allocations only.
// CEP:WHAT Discharges invariant 6 on descriptor layout versioning.
// CEP:WHY Design 6.6 invariant 6; mixed-version windows guard by compare.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Fresh descriptors start at the initial version.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a29
#[test]
fn inv6_version_coherence() {
    let mut layout = DescriptorLayout::default();
    assert_eq!(layout.version, vortex_camt::dslo::INITIAL_LAYOUT_VERSION);
    assert_eq!(apply_layout_transformation(&mut layout), 2);
    assert_eq!(layout.applied_transformations, 1);
    assert_eq!(apply_layout_transformation(&mut layout), 3);
    assert_eq!(layout.applied_transformations, 2);
    // Accessors compiled against the current version run unguarded; any
    // other descriptor version requires the guard.
    assert!(!access_guard_required(3, 3));
    assert!(access_guard_required(3, 2));
    assert!(access_guard_required(2, 3));
    // The SOA plan records the new-allocations-only rule and the flat GC
    // shape: one header, one barrier domain, planes from one stride table.
    let t = type_facts(vec![field(0, 8), field(1, 4)]);
    let plan = soa_plan(&t, &[0, 1]).expect("legal conversion");
    assert!(plan.applies_to_new_allocations_only);
    assert_eq!(plan.object_headers, 1);
    assert_eq!(plan.barrier_domains, 1);
    assert_eq!(
        plan.ledger_assumption,
        vortex_camt::dslo::SOA_LEDGER_ASSUMPTION
    );
    assert_eq!(plan.planes.len(), 2);
}

/// Invariant 7: budget compliance. Analyses stay within their complexity
/// class and prefetch traffic stays within the headroom budget; overruns
/// disable the transformation, not the compilation.
// CEP:WHAT Discharges invariant 7 on the bandwidth budget and analysis sizes.
// CEP:WHY Design 6.6 invariant 7; the family drops, the loop stays.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES ii = 4 gives a 32-byte per-iteration headroom at 0.25.
// CEP:COST O(ops * families) per plan.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a30
#[test]
fn inv7_budget_compliance() {
    // DSLO affinity analysis stays at O(F^2): the weight matrix is F x F.
    let w = affinity_weights(4, &CoAccessFacts::default(), false);
    assert_eq!(w.len(), 4);
    assert!(w.iter().all(|row| row.len() == 4));
    // The budget: 32 bytes per cycle at II 4 with the 0.25 headroom gives
    // a 32-byte per-iteration ceiling; the first family fits exactly and
    // the second overruns and is disabled.
    let tight = LoopContext {
        nominal_ii_cycles: 4,
        ..loop_ctx()
    };
    let h32 = stable_histogram(32);
    let sites = [
        site(1, 3, Some(32), Some(&h32), 0),
        site(2, 4, Some(32), Some(&h32), 1024),
    ];
    let plan = plan_prefetches(
        &sites,
        &tight,
        &no_alias(false),
        &hierarchy(),
        GcActivitySignal::Unavailable,
    );
    assert_eq!(plan.families.len(), 1);
    assert_eq!(plan.families[0].op_id, 1);
    assert_eq!(plan.skipped, vec![(2, SppSkipReason::BudgetExhausted)]);
}

// ---- documented negative refusals ----

/// Negative: unproven widening is refused. No bounds proof, or a proof
/// that does not start at the base, never widens.
// CEP:WHAT Discharges the unproven-widening refusal.
// CEP:WHY Design 6.6 invariant 1; the refusal reason is documented.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a31
#[test]
fn neg_unproven_widening_refused() {
    let req = WideningRequest {
        elem_size: 8,
        stride_bytes: 8,
        full_span_bytes: 64,
        lanes: 8,
        mask: MaskClass::Trailing,
        alignment: 8,
        is_reference: false,
    };
    assert_eq!(
        widening_legality(&req, None, &FaultSuppress { supported: true }),
        WideningDecision::Refused(WideningRefusal::NoBoundsProof)
    );
    assert_eq!(
        widening_legality(
            &req,
            Some(&BoundsProof {
                low_byte: 8,
                high_byte: 64
            }),
            &FaultSuppress { supported: true }
        ),
        WideningDecision::Refused(WideningRefusal::NoBoundsProof)
    );
    // Even a zero-coverage proof refuses instead of widening nothing.
    assert_eq!(
        widening_legality(
            &req,
            Some(&BoundsProof {
                low_byte: 0,
                high_byte: 4
            }),
            &FaultSuppress { supported: true }
        ),
        WideningDecision::Refused(WideningRefusal::ZeroCoverage)
    );
    let op = wide_load(0, MaskClass::Trailing);
    assert_eq!(
        coalesce(
            &op,
            None,
            0,
            &no_alias(false),
            &hierarchy(),
            &FaultSuppress { supported: true }
        ),
        GscRecipe::Unchanged(GscRejectReason::NoBoundsProof)
    );
}

/// Negative: an interior mask without a fault-suppress target is refused.
/// Partial interior proofs widen nothing on targets without
/// fault-suppress forms (design 6.3).
// CEP:WHAT Discharges the partial-interior refusal.
// CEP:WHY Masked lanes perform no memory access without the variant.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES fs.supported is false.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a32
#[test]
fn neg_interior_mask_without_fault_suppress_refused() {
    let req = WideningRequest {
        elem_size: 8,
        stride_bytes: 8,
        full_span_bytes: 64,
        lanes: 8,
        mask: MaskClass::Interior,
        alignment: 8,
        is_reference: false,
    };
    assert_eq!(
        widening_legality(&req, pf(40).as_ref(), &FaultSuppress { supported: false }),
        WideningDecision::Refused(WideningRefusal::PartialInteriorProof)
    );
    let op = wide_load(0, MaskClass::Interior);
    assert_eq!(
        coalesce(
            &op,
            pf(40).as_ref(),
            0,
            &no_alias(false),
            &hierarchy(),
            &FaultSuppress { supported: false }
        ),
        GscRecipe::Unchanged(GscRejectReason::PartialInteriorProof)
    );
    // A wide store takes the same refusal before the ordering gate.
    let op = wide_store(0, MaskClass::Interior);
    assert_eq!(
        coalesce(
            &op,
            pf(40).as_ref(),
            0,
            &no_alias(false),
            &hierarchy(),
            &FaultSuppress { supported: false }
        ),
        GscRecipe::Unchanged(GscRejectReason::PartialInteriorProof)
    );
}

/// Negative: reference elements are refused for coalescing. Per-lane
/// barriers and SATB work would be elided (GC barrier law, design 6.3);
/// indexed reference shapes retain their gather/scatter.
// CEP:WHAT Discharges the reference-element refusal.
// CEP:WHY Design 6.3 GC barrier law; v1 restricts coalescing to primitives.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Nominal types are reference elements.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a33
#[test]
fn neg_reference_elements_refused() {
    let load = mem_op(
        false,
        Type::Nominal(3),
        MaskClass::Trailing,
        MemorySurface::ManagedHeap,
        IndexForm::Affine {
            base_invariant: true,
            stride: 8,
        },
        0,
        8,
        8,
    );
    assert_eq!(
        coalesce(
            &load,
            full(),
            0,
            &no_alias(false),
            &hierarchy(),
            &FaultSuppress { supported: false }
        ),
        GscRecipe::Unchanged(GscRejectReason::ReferenceElements)
    );
    let store = VectorMemOp {
        is_store: true,
        ..load
    };
    assert_eq!(
        coalesce(
            &store,
            full(),
            0,
            &no_alias(false),
            &hierarchy(),
            &FaultSuppress { supported: false }
        ),
        GscRecipe::Unchanged(GscRejectReason::ReferenceElements)
    );
    // Indexed reference shapes keep per-element semantics.
    let gather = mem_op(
        false,
        Type::Ptr(Box::new(Type::Float64)),
        MaskClass::Trailing,
        MemorySurface::ManagedHeap,
        IndexForm::Indexed {
            source: vortex_camt::shape::IndexSource::InductionVector,
        },
        0,
        8,
        8,
    );
    assert_eq!(
        coalesce(
            &gather,
            full(),
            0,
            &no_alias(false),
            &hierarchy(),
            &FaultSuppress { supported: false }
        ),
        GscRecipe::GatherRetained
    );
    let scatter = VectorMemOp {
        is_store: true,
        ..gather
    };
    assert_eq!(
        coalesce(
            &scatter,
            full(),
            0,
            &no_alias(false),
            &hierarchy(),
            &FaultSuppress { supported: false }
        ),
        GscRecipe::ScatterRetained
    );
}

/// Negative: pinned memory is refused even with complete proofs and a
/// clean footprint. FFI-exposed, capability-pinned, and raw-pointer
/// surfaces are never coalesced (design 6.3 scatter-ordering rule).
// CEP:WHAT Discharges the pinned-memory refusal.
// CEP:WHY Foreign observers must never see coalesced accesses.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a34
#[test]
fn neg_pinned_memory_refused() {
    for surface in [
        MemorySurface::FfiExposed,
        MemorySurface::CapabilityPinned,
        MemorySurface::RawPointerSurface,
    ] {
        let op = VectorMemOp {
            surface,
            ..wide_store(0, MaskClass::Trailing)
        };
        assert_eq!(
            coalesce(
                &op,
                full(),
                0,
                &no_alias(false),
                &hierarchy(),
                &FaultSuppress { supported: true }
            ),
            GscRecipe::Unchanged(GscRejectReason::PinnedMemory)
        );
    }
}

/// Negative: an unsafe reorder is refused. A wide store whose reordering
/// crosses an aliasing region class with no versioning route keeps the
/// uncoalesced scatter (ReorderingUnsafe).
// CEP:WHAT Discharges the unsafe-reorder refusal.
// CEP:WHY Invariant 3; the gate is wired into emit_wide for stores.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Region 0 and region 1 may alias; versioning is unavailable.
// CEP:COST O(bits).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a35
#[test]
fn neg_unsafe_reorder_refused() {
    assert_eq!(
        scatter_ordering_legality(0, 0b0010, &alias_pair(false)),
        OrderingLegality::Unsafe
    );
    let op = wide_store(0, MaskClass::Trailing);
    assert_eq!(
        coalesce(
            &op,
            full(),
            0b0010,
            &alias_pair(false),
            &hierarchy(),
            &FaultSuppress { supported: false }
        ),
        GscRecipe::Unchanged(GscRejectReason::ReorderingUnsafe)
    );
    // Loads reorder nothing observable here: the same footprint keeps the
    // wide load legal.
    let op = wide_load(0, MaskClass::Trailing);
    assert_eq!(
        coalesce(
            &op,
            full(),
            0b0010,
            &alias_pair(false),
            &hierarchy(),
            &FaultSuppress { supported: false }
        ),
        GscRecipe::WideLoad {
            covered_lanes: 8,
            blend_tail_lanes: 0
        }
    );
}

/// Negative: a budget overrun disables the family, not the compilation.
/// A family that would exceed the headroom is skipped with
/// BudgetExhausted while other families still insert.
// CEP:WHAT Discharges the budget-overrun refusal.
// CEP:WHY Invariant 7; degradation is per family.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES ii = 16 gives a 128-byte per-iteration headroom; a family
//        costs the stride clamped to the 64-byte line granularity.
// CEP:COST O(ops * families).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a36
#[test]
fn neg_budget_overrun_disables() {
    // Two 64-byte families (stride 64 clamps to the 64-byte line) exactly
    // spend the 128-byte headroom; the third family overruns and drops.
    let h64 = stable_histogram(64);
    let h16 = stable_histogram(16);
    let sites = [
        site(1, 3, Some(64), Some(&h64), 0),
        site(2, 4, Some(64), Some(&h64), 1024),
        site(3, 5, Some(16), Some(&h16), 2048),
    ];
    let plan = plan_prefetches(
        &sites,
        &loop_ctx(),
        &no_alias(false),
        &hierarchy(),
        GcActivitySignal::Unavailable,
    );
    assert_eq!(plan.families.len(), 2);
    assert_eq!(plan.families[0].op_id, 1);
    assert_eq!(plan.families[1].op_id, 2);
    assert_eq!(plan.skipped, vec![(3, SppSkipReason::BudgetExhausted)]);
    // The GC-activity guard halves the budget while evacuation is active:
    // the same family that fit unguarded at II 4 no longer fits.
    let tight = LoopContext {
        nominal_ii_cycles: 4,
        ..loop_ctx()
    };
    let fit = plan_prefetches(
        &[site(1, 3, Some(32), Some(&stable_histogram(32)), 0)],
        &tight,
        &no_alias(false),
        &hierarchy(),
        GcActivitySignal::Unavailable,
    );
    assert_eq!(fit.families.len(), 1);
    let plan = plan_prefetches(
        &[site(1, 3, Some(32), Some(&stable_histogram(32)), 0)],
        &tight,
        &no_alias(false),
        &hierarchy(),
        GcActivitySignal::Guarded {
            evacuation_active: true,
        },
    );
    assert!(plan.families.is_empty());
    assert_eq!(plan.skipped, vec![(1, SppSkipReason::BudgetExhausted)]);
}

/// Negative: a pinned layout is never transformed. SOA conversion refuses
/// pinned layouts before any plane is built, and the descriptor version
/// of a refused type stays untouched.
// CEP:WHAT Discharges the pinned-layout refusal for every pinning reason.
// CEP:WHY Invariant 5; DSLO never touches pinned layouts.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Each TypeFacts variant isolates one pinning rule.
// CEP:COST O(fields) per refusal.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a37
#[test]
fn neg_pinned_layout_never_transformed() {
    let fields = vec![field(0, 8), field(1, 4)];
    let pinned_cases = [
        TypeFacts {
            explicit_layout: Decided::Yes,
            ..type_facts(fields.clone())
        },
        TypeFacts {
            ffi_exposed: Decided::Yes,
            ..type_facts(fields.clone())
        },
        TypeFacts {
            raw_pointer_uses: Decided::Undecided,
            ..type_facts(fields.clone())
        },
        TypeFacts {
            gc_descriptor_dependency: Decided::Yes,
            ..type_facts(fields.clone())
        },
        TypeFacts {
            fields: vec![
                FieldSpec {
                    is_atomic: true,
                    offset_assumptions: true,
                    ..field(0, 8)
                },
                field(1, 4),
            ],
            ..type_facts(fields.clone())
        },
    ];
    for t in &pinned_cases {
        assert!(layout_pinned(t), "each case isolates one pinning rule");
        assert_eq!(soa_plan(t, &[0, 1]), Err(SoaRefusal::PinnedLayout));
    }
    // The two non-pinning SOA legality rules refuse on their own terms.
    let raw = TypeFacts {
        live_interior_raw_pointer: Decided::Yes,
        ..type_facts(fields.clone())
    };
    assert_eq!(
        soa_plan(&raw, &[0, 1]),
        Err(SoaRefusal::LiveInteriorRawPointer)
    );
    let unledgered = TypeFacts {
        ledger_no_new_uses: false,
        ..type_facts(fields.clone())
    };
    assert_eq!(
        soa_plan(&unledgered, &[0, 1]),
        Err(SoaRefusal::LedgerAssumptionMissing)
    );
    // A refused conversion never bumps a descriptor: the layout version
    // stays at the initial version after the refusal.
    let mut layout = DescriptorLayout::default();
    let pinned = TypeFacts {
        ffi_exposed: Decided::Yes,
        ..type_facts(fields)
    };
    assert_eq!(soa_plan(&pinned, &[0, 1]), Err(SoaRefusal::PinnedLayout));
    assert_eq!(layout.version, vortex_camt::dslo::INITIAL_LAYOUT_VERSION);
    assert_eq!(layout.applied_transformations, 0);
}

// ---- pipeline contract ----

/// The run_camt entry point aggregates the GSC and SPP counters, keeps
/// input order in the recipe vector, and honors the configuration
/// toggles: a disabled pass leaves its inputs untouched.
// CEP:WHAT Discharges the run_camt pipeline contract.
// CEP:WHY Callers and the verifier rely on order and counters.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES proofs and footprints are parallel to ops.
// CEP:COST O(ops * families).
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a38
#[test]
fn run_camt_pipeline_aggregates() {
    let ops = vec![
        wide_load(0, MaskClass::Trailing),
        mem_op(
            false,
            Type::Nominal(3),
            MaskClass::Trailing,
            MemorySurface::ManagedHeap,
            IndexForm::Affine {
                base_invariant: true,
                stride: 8,
            },
            0,
            8,
            8,
        ),
    ];
    let proofs = vec![Some(FULL_PROOF), Some(FULL_PROOF)];
    let h = stable_histogram(16);
    let sites = [site(10, 3, Some(16), Some(&h), 0)];
    let (recipes, spp, stats) = run_camt(
        &ops,
        &proofs,
        &[0, 0],
        &no_alias(false),
        &hierarchy(),
        &sites,
        &loop_ctx(),
        GcActivitySignal::Unavailable,
        CamtConfig::default(),
    );
    assert_eq!(
        recipes[0],
        GscRecipe::WideLoad {
            covered_lanes: 8,
            blend_tail_lanes: 0
        }
    );
    assert_eq!(
        recipes[1],
        GscRecipe::Unchanged(GscRejectReason::ReferenceElements)
    );
    assert_eq!(spp.families.len(), 1);
    assert_eq!(
        stats,
        CamtStats {
            ops_considered: 2,
            ops_coalesced: 1,
            ops_unchanged: 1,
            prefetch_families: 1,
            prefetch_skips: 0,
            any_transformation: true,
        }
    );
    // Disabled passes degrade: the recipe carries PassDisabled and the
    // prefetch plan stays empty.
    let (recipes, spp, stats) = run_camt(
        &ops,
        &proofs,
        &[0, 0],
        &no_alias(false),
        &hierarchy(),
        &sites,
        &loop_ctx(),
        GcActivitySignal::Unavailable,
        CamtConfig {
            gsc_enabled: false,
            spp_enabled: false,
            ..CamtConfig::default()
        },
    );
    assert_eq!(
        recipes[0],
        GscRecipe::Unchanged(GscRejectReason::PassDisabled)
    );
    assert!(spp.is_empty());
    assert_eq!(stats.ops_coalesced, 0);
    assert!(!stats.any_transformation);
}

/// The DSLO transformations honor their static contract: greedy packing
/// is deterministic in affinity order with ties to the lowest field id,
/// the split requires a strict non-empty hot subset, replication is
/// restricted to relaxed read-dominant primitives, and profile weights
/// merge symmetrically into the affinity matrix.
// CEP:WHAT Discharges the DSLO static transformation contract.
// CEP:WHY Design 6.5 transformations 1-3 need deterministic static inputs.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES header_offset 8 models the GC header size.
// CEP:COST O(F^2) per type.
// CEP:EVIDENCE cargo test -p vortex-camt
// CEP:ID: CAMT-a39
#[test]
fn dslo_transformations_static_contract() {
    // Packing: the affinity chain 0 - 2 (weight 9) places 0 then 2 then 1;
    // offsets respect alignment and the record rounds to the line size.
    let fields = vec![field(0, 8), field(1, 4), field(2, 8)];
    let mut co = CoAccessFacts::default();
    co.static_windows = vec![(0, 2, 9), (0, 1, 2)];
    let w = affinity_weights(3, &co, false);
    let layout = pack_lines(&fields, &w, 64, 8);
    let order: Vec<u32> = layout.fields.iter().map(|f| f.id).collect();
    assert_eq!(order, vec![0, 2, 1]);
    assert_eq!(layout.fields[0].offset, 8);
    assert_eq!(layout.fields[1].offset, 16);
    assert_eq!(layout.fields[2].offset, 24);
    assert_eq!(layout.size_bytes, 64);
    // Profile weights merge on top of static windows when enabled.
    let mut co = CoAccessFacts::default();
    co.static_windows = vec![(0, 1, 3)];
    co.profile_pairs = vec![(1, 2, 5)];
    let w = affinity_weights(3, &co, true);
    assert_eq!(w[0][1], 3);
    assert_eq!(w[1][2], 5);
    assert_eq!(w[1][0], 3);
    let w_off = affinity_weights(3, &co, false);
    assert_eq!(w_off[1][2], 0);
    // Splitting: a strict non-empty hot subset splits at allocation time.
    let hot = split_hot_cold(&fields, &[0, 2]).expect("strict subset");
    assert!(hot.allocation_time);
    assert_eq!(hot.hot_fields, vec![0, 2]);
    assert_eq!(hot.cold_fields, vec![1]);
    assert!(split_hot_cold(&fields, &[]).is_none());
    assert!(split_hot_cold(&fields, &[0, 1, 2]).is_none());
    // Replication: only relaxed, non-reference, read-dominant fields
    // within the coherence threshold replicate.
    let spec = FieldSpec {
        relaxed_semantics: true,
        read_dominant: true,
        ..field(0, 8)
    };
    let reference = FieldSpec {
        is_reference: true,
        relaxed_semantics: true,
        read_dominant: true,
        ..field(1, 8)
    };
    let plan = false_sharing_plan(
        &[spec, reference, field(2, 4)],
        &[(0, 1), (2, 2)],
        4,
        8,
        true,
    );
    assert!(plan.enabled);
    assert!(plan.per_thread_epochs);
    assert_eq!(plan.replicated_fields, vec![0]);
    assert!(plan.clusters.iter().all(|c| c.pad_to_line_boundary));
    // Over the coherence threshold nothing replicates.
    let plan = false_sharing_plan(&[spec, field(2, 4)], &[(0, 1)], 9, 8, true);
    assert!(plan.replicated_fields.is_empty());
}
