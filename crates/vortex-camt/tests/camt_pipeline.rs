// CEP:FILE crates/vortex-camt/tests/camt_pipeline.rs
// CEP:WHAT The run_camt pipeline contract and the DSLO static
//        transformation contract: aggregation with input order, config
//        toggles, deterministic packing, hot/cold splitting, and
//        replication.
// CEP:WHY Callers and the verifier rely on order and counters; design
//        6.5 transformations 1-3 need deterministic static inputs.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A failed assertion aborts the test binary; each test names
//        the contract it discharges.
// CEP:ASSUMES Single-threaded deterministic execution; proofs and
//        footprints are parallel to ops.
// CEP:COST O(tests * ops * families).
// CEP:EVIDENCE cargo test -p vortex-camt
//! CAMT pipeline tests: run_camt aggregation and DSLO transformations.

#![forbid(unsafe_code)]

use vortex_camt::dslo::{
    affinity_weights, false_sharing_plan, pack_lines, split_hot_cold, CoAccessFacts, FieldSpec,
};
use vortex_camt::gsc::{BoundsProof, GscRecipe, GscRejectReason};
use vortex_camt::hierarchy::{reference_avx512_class, GcActivitySignal, MemoryHierarchy};
use vortex_camt::shape::{IndexForm, MaskClass, MemorySurface, VectorMemOp};
use vortex_camt::spp::{LoopContext, PrefetchSite, StrideBucket, StrideHistogram};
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

fn no_alias(versioning: bool) -> AliasFacts {
    AliasFacts {
        region_classes: 8,
        may_alias_pairs: Vec::new(),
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
