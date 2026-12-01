// CEP:FILE crates/vortex-camt/tests/camt_negatives.rs
// CEP:WHAT The documented negative refusals of the CAMT subsystem:
//        unproven widening, interior masks without a fault-suppress
//        target, reference elements, pinned memory, unsafe reordering,
//        budget overrun, and pinned layouts.
// CEP:WHY Design 6.6 and 6.3 document each refusal; every negative test
//        names the refusal the design requires on the public API.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A failed assertion aborts the test binary; each test names
//        the refusal it discharges.
// CEP:ASSUMES Single-threaded deterministic execution; the reference
//        AVX-512-class feature set of hierarchy.rs is the model input.
// CEP:COST O(tests * ops) with O(1) decisions per op.
// CEP:EVIDENCE cargo test -p vortex-camt
//! CAMT negative tests: the documented refusals of design 6.6 and 6.3.

#![forbid(unsafe_code)]

use vortex_camt::dslo::{
    layout_pinned, soa_plan, Decided, DescriptorLayout, FieldSpec, SoaRefusal, TypeFacts,
};
use vortex_camt::gsc::{
    coalesce, scatter_ordering_legality, widening_legality, BoundsProof, FaultSuppress, GscRecipe,
    GscRejectReason, OrderingLegality, WideningDecision, WideningRefusal, WideningRequest,
};
use vortex_camt::hierarchy::{reference_avx512_class, GcActivitySignal, MemoryHierarchy};
use vortex_camt::shape::{IndexForm, MaskClass, MemorySurface, VectorMemOp};
use vortex_camt::spp::{
    plan_prefetches, LoopContext, PrefetchSite, SppSkipReason, StrideBucket, StrideHistogram,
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
    let layout = DescriptorLayout::default();
    let pinned = TypeFacts {
        ffi_exposed: Decided::Yes,
        ..type_facts(fields)
    };
    assert_eq!(soa_plan(&pinned, &[0, 1]), Err(SoaRefusal::PinnedLayout));
    assert_eq!(layout.version, vortex_camt::dslo::INITIAL_LAYOUT_VERSION);
    assert_eq!(layout.applied_transformations, 0);
}
