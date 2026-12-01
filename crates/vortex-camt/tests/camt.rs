// CEP:FILE crates/vortex-camt/tests/camt.rs
// CEP:WHAT Integration tests for the CAMT subsystem: the seven validity
//        invariants (design 6.6).
// CEP:WHY The invariants must discharge on the public API: bounds-proof
//        and masked-lane discipline for widening, alias-safety of
//        reordering, prefetch purity, pinning totality, descriptor
//        version coherence, and budget compliance.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A failed assertion aborts the test binary; each test names
//        the invariant it discharges.
// CEP:ASSUMES Single-threaded deterministic execution; the reference
//        AVX-512-class feature set of hierarchy.rs is the model input.
// CEP:COST O(tests * ops) with O(1) decisions per op.
// CEP:EVIDENCE cargo test -p vortex-camt
//! CAMT integration tests: invariants 1-7 (design 6.6).

#![forbid(unsafe_code)]

use vortex_camt::dslo::{
    access_guard_required, affinity_weights, apply_layout_transformation, false_sharing_plan,
    layout_pinned, soa_plan, CoAccessFacts, Decided, DescriptorLayout, FieldSpec, TypeFacts,
};
use vortex_camt::gsc::{
    coalesce, scatter_ordering_legality, widening_legality, BoundsProof, FaultSuppress, GscRecipe,
    GscRejectReason, OrderingLegality, WideningDecision, WideningRequest,
};
use vortex_camt::hierarchy::{
    reference_avx512_class, GcActivitySignal, MemoryHierarchy, PrefetchVariant,
};
use vortex_camt::shape::{IndexForm, MaskClass, MemorySurface, VectorMemOp};
use vortex_camt::spp::{
    distance_plan, plan_prefetches, prefetch_distance, requalification_step, LoopContext,
    PrefetchSite, RequalificationAction, RequalificationGuard, SppSkipReason, StrideBucket,
    StrideHistogram,
};
use vortex_camt::AliasFacts;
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
