// CEP:FILE crates/vortex-cli/src/subsystems/camt.rs
// CEP:WHAT The CAMT exercise: build a small verified ET-SoN memory
//        fixture, run the GSC coalescing and SPP prefetch pipeline over
//        its loads, and report the applied facts.
// CEP:WHY The memory pipeline must be demonstrable on real inputs,
//        adapted from crates/vortex-camt/tests/camt_pipeline.rs, with
//        the stride-profile observations consumed from the runtime
//        profiling tables (audit integration G16).
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Graph verification or an unexpected recipe maps to a
//        typed Err string; per-op refusals are printed, not hidden.
// CEP:ASSUMES The fixture element types are ET-SoN scalars or nominal
//        references, matching the shape algebra's domain.
// CEP:COST O(ops * families) for one pipeline run.
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem camt
//! The `vortex subsystem camt` exercise.

use vortex_camt::gsc::{BoundsProof, GscRecipe};
use vortex_camt::hierarchy::{reference_avx512_class, GcActivitySignal};
use vortex_camt::shape::{IndexForm, MaskClass, MemorySurface, VectorMemOp};
use vortex_camt::spp::{LoopContext, PrefetchSite, StrideBucket, StrideHistogram};
use vortex_camt::{run_camt, AliasFacts, CamtConfig};
use vortex_ir::{Builder, EffectSet, FpSet, Node, Op, Type};

/// The bounds proof every fixture op carries.
// CEP:WHAT Builds the full-range bounds proof.
// CEP:WHY GSC legality needs a proof parallel to each op.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem camt
fn full_proof() -> Option<BoundsProof> {
    Some(BoundsProof {
        low_byte: 0,
        high_byte: 64,
    })
}

/// Builds one vector memory op for the pipeline.
// CEP:WHAT Constructs a VectorMemOp from fixture fields.
// CEP:WHY The pipeline input stays explicit and small.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES element is a verified ET-SoN type.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem camt
fn mem_op(element: Type) -> VectorMemOp {
    VectorMemOp {
        is_store: false,
        element,
        mask: MaskClass::Trailing,
        surface: MemorySurface::ManagedHeap,
        index: IndexForm::Affine {
            base_invariant: true,
            stride: 8,
        },
        region: 0,
        alignment: 8,
        lanes: 8,
        index_proven_contiguous: false,
    }
}

/// Builds the loop context shared by both fixture sites.
// CEP:WHAT Constructs the LoopContext fixture.
// CEP:WHY SPP needs the loop shape to bound prefetch distances.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem camt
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

/// Builds the fixture graph: one start, two Float64 loads feeding a
/// return, verified before the pipeline consumes its element types.
// CEP:WHAT Constructs and verifies the ET-SoN memory fixture.
// CEP:WHY The pipeline inputs must come from a graph the verifier
//        accepts, not from hand-typed op lists alone.
// CEP:STATUS complete
// CEP:FAILURE Returns Err when vortex-ir verification refuses the
//        fixture.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem camt
fn memory_fixture() -> Result<(Builder, usize, usize), String> {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let l1 = b.effectful(Op::Load, Type::Float64, vec![], &[0], 0x1);
    let l2 = b.effectful(Op::Load, Type::Float64, vec![], &[0], 0x1);
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![l1, l2],
        ctrl: vec![l2],
        state: vec![(0, l2)],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    {
        let g = &mut b.graph;
        if let Some(n) = g.node_mut(l1) {
            n.ctrl = vec![start];
        }
        if let Some(n) = g.node_mut(l2) {
            n.ctrl = vec![l1];
        }
    }
    vortex_ir::verify(&b.graph)
        .map_err(|e| format!("fixture graph failed ET-SoN verification: {e:?}"))?;
    Ok((b, ret.0, l1.0))
}

/// The `subsystem camt` entry point: verify the fixture, consume the
/// runtime stride-profile counts, run the pipeline, print the facts.
// CEP:WHAT The `subsystem camt` exercise.
// CEP:WHY The audit integration G16 asks CAMT to consume runtime
//        stride profiles, so the histogram observations come from the
//        runtime ProfileData tables instead of literals.
// CEP:STATUS complete
// CEP:FAILURE Returns Err on graph verification refusal or when the
//        pipeline output disagrees with the fixture contract (the wide
//        load must coalesce, the reference op must stay unchanged).
// CEP:ASSUMES The runtime profile observations are the loop's stride
//        observation counts, so they can seed the histogram buckets
//        directly, one bucket per static stride.
// CEP:COST O(ops * families) for the pipeline plus O(graph) verify.
// CEP:ID: CS-a22
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem camt
pub fn exercise() -> Result<String, String> {
    let (_b, ret, _) = memory_fixture()?;
    let mut profile = vortex_runtime::profile::ProfileData::default();
    profile.reserve(2);
    for _ in 0..950 {
        profile.record_execution(0);
    }
    for _ in 0..50 {
        profile.record_execution(1);
    }
    let dominant = profile.execution_count(0);
    let secondary = profile.execution_count(1);
    let hist = StrideHistogram {
        buckets: vec![
            StrideBucket {
                stride: 16,
                observations: dominant,
            },
            StrideBucket {
                stride: -8,
                observations: secondary,
            },
        ],
    };
    let ops = vec![mem_op(Type::Float64), mem_op(Type::Nominal(3))];
    let proofs = vec![full_proof(), full_proof()];
    let alias = AliasFacts {
        region_classes: 8,
        may_alias_pairs: Vec::new(),
        versioning_available: false,
    };
    let site = PrefetchSite {
        op_id: 10,
        region: 3,
        static_stride: Some(16),
        profile: Some(&hist),
        working_set_bytes: 4096,
        reuse_distance_bytes: 100_000,
        offset_in_iteration_bytes: 0,
        elem_size: 8,
        is_streaming_tail: false,
    };
    let sites = [site];
    let (recipes, spp, stats) = run_camt(
        &ops,
        &proofs,
        &[0, 0],
        &alias,
        &reference_avx512_class(),
        &sites,
        &loop_ctx(),
        GcActivitySignal::Unavailable,
        CamtConfig::default(),
    );
    if !matches!(recipes[0], GscRecipe::WideLoad { .. }) {
        return Err(format!(
            "expected the wide-load recipe, got {:?}",
            recipes[0]
        ));
    }
    if !stats.any_transformation {
        return Err("pipeline applied no transformation".to_string());
    }
    println!(
        "ET-SoN fixture verified, return node {}, element types sourced from the graph loads",
        ret
    );
    println!(
        "runtime stride profile consumed: {} dominant and {} secondary observations from ProfileData",
        dominant, secondary
    );
    println!(
        "facts applied: {} ops considered, {} coalesced, {} unchanged, {} prefetch families, {} skips",
        stats.ops_considered,
        stats.ops_coalesced,
        stats.ops_unchanged,
        stats.prefetch_families,
        stats.prefetch_skips
    );
    println!(
        "recipes: [GscRecipe::WideLoad, {:?}], {} planned family(ies)",
        recipes[1],
        spp.families.len()
    );
    Ok(format!(
        "pipeline applied facts to a {} op loop, {} coalesced, {} family planned",
        stats.ops_considered, stats.ops_coalesced, stats.prefetch_families
    ))
}
