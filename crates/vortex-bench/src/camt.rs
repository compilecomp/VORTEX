// CEP:FILE crates/vortex-bench/src/camt.rs
// CEP:WHAT CAMT bench: the memory pass pipeline (GSC coalescing plus
//        SPP prefetch planning) over a synthetic vector memory op stream.
// CEP:WHY The pipeline aggregates cache-coalescing recipes and prefetch
//        families in one scan; its per-op cost is the memory tier's
//        headline number.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Zero coalesced ops and zero prefetch families in the
//        checksum expose a pipeline that stopped doing work.
// CEP:ASSUMES Proofs and footprints run parallel to the op stream.
// CEP:COST O(ops x families) per pipeline run.
// CEP:EVIDENCE cargo run -q -p vortex-bench

//! CAMT bench module.

use crate::{measure, Row};
use vortex_camt::gsc::BoundsProof;
use vortex_camt::hierarchy::{reference_avx512_class, GcActivitySignal};
use vortex_camt::shape::{IndexForm, MaskClass, MemorySurface, VectorMemOp};
use vortex_camt::spp::{LoopContext, PrefetchSite, StrideBucket, StrideHistogram};
use vortex_camt::{run_camt, AliasFacts, CamtConfig};
use vortex_ir::Type;

/// Ops in the synthetic memory stream.
const OP_COUNT: usize = 256;
/// Prefetch sites planned per run.
const SITE_COUNT: usize = 16;
/// The full bounds proof every op carries.
const FULL_PROOF: BoundsProof = BoundsProof {
    low_byte: 0,
    high_byte: 64,
};

/// Builds one synthetic vector memory op.
// CEP:WHAT Wraps VectorMemOp construction.
// CEP:WHY The stream mixes loads and stores across regions so the GSC
//        and SPP passes see varied input.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn mem_op(is_store: bool, element: Type, region: u32, lanes: u32) -> VectorMemOp {
    VectorMemOp {
        is_store,
        element,
        mask: MaskClass::Trailing,
        surface: MemorySurface::ManagedHeap,
        index: IndexForm::Affine {
            base_invariant: true,
            stride: 8,
        },
        region,
        alignment: 8,
        lanes,
        index_proven_contiguous: false,
    }
}

/// Builds the alias facts and loop context fixtures.
// CEP:WHAT Constructs the pipeline's fixed context fixtures.
// CEP:WHY Non-aliasing regions with a fixed loop shape mirror the
//        pipeline test fixtures.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn build_facts() -> (AliasFacts, LoopContext) {
    let alias = AliasFacts {
        region_classes: 8,
        may_alias_pairs: Vec::new(),
        versioning_available: false,
    };
    let loop_ctx = LoopContext {
        modulo_scheduled: false,
        prologue_length_lanes: 0,
        nominal_ii_cycles: 16,
        predicated: false,
        trip_count_min: 100,
        trip_count_max: 200,
        versioning_available: false,
        store_regions: Vec::new(),
        nt_store_regions: Vec::new(),
    };
    (alias, loop_ctx)
}

/// Builds stride histograms and the prefetch sites that borrow them.
// CEP:WHAT Constructs SITE_COUNT stable histograms with their sites.
// CEP:WHY The sites borrow the histograms, so both live in one scope;
//        the caller keeps that scope alive across the timed runs.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(SITE_COUNT).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn build_sites<'a>(hists: &'a [StrideHistogram]) -> Vec<PrefetchSite<'a>> {
    let mut sites = Vec::with_capacity(SITE_COUNT);
    for (s, h) in hists.iter().enumerate() {
        sites.push(PrefetchSite {
            op_id: u32::try_from(s).unwrap_or(0),
            region: u32::try_from(s % 8).unwrap_or(0),
            static_stride: Some(8),
            profile: Some(h),
            working_set_bytes: 4096,
            reuse_distance_bytes: 100_000,
            offset_in_iteration_bytes: 0,
            elem_size: 8,
            is_streaming_tail: false,
        });
    }
    sites
}

/// Builds SITE_COUNT two-bucket stride histograms.
// CEP:WHAT Wraps the histogram table construction.
// CEP:WHY A dominant stride with a small secondary bucket mirrors the
//        stable-profile fixture of the pipeline tests.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(SITE_COUNT).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn build_hists() -> Vec<StrideHistogram> {
    let mut hists = Vec::with_capacity(SITE_COUNT);
    for s in 0..SITE_COUNT {
        hists.push(StrideHistogram {
            buckets: vec![
                StrideBucket {
                    stride: 8 * i64::try_from(s + 1).unwrap_or(1),
                    observations: 95,
                },
                StrideBucket {
                    stride: 8 * i64::try_from(s + 1).unwrap_or(1) - 24,
                    observations: 5,
                },
            ],
        });
    }
    hists
}

/// Runs the CAMT bench and appends its row.
// CEP:WHAT Measures one full run_camt aggregation per workload run.
// CEP:WHY The checksum accumulates coalesced and unchanged op counters
//        plus prefetch families, pinning real pipeline output.
// CEP:STATUS complete
// CEP:FAILURE A pipeline panic degrades to a skip row via the harness.
// CEP:ASSUMES The op stream and its proofs stay parallel.
// CEP:COST O(samples x iters x ops).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a14
pub fn run(rows: &mut Vec<Row>) {
    let mut ops = Vec::with_capacity(OP_COUNT);
    for i in 0..OP_COUNT {
        let element = if i % 3 == 0 {
            Type::Nominal(3)
        } else {
            Type::Float64
        };
        ops.push(mem_op(
            i % 4 == 3,
            element,
            u32::try_from(i % 8).unwrap_or(0),
            8,
        ));
    }
    let proofs = vec![Some(FULL_PROOF); OP_COUNT];
    let footprints = vec![0u64; OP_COUNT];
    let (alias, loop_ctx) = build_facts();
    let hists = build_hists();
    let sites = build_sites(&hists);
    let hierarchy = reference_avx512_class();
    let probe = run_camt(
        &ops,
        &proofs,
        &footprints,
        &alias,
        &hierarchy,
        &sites,
        &loop_ctx,
        GcActivitySignal::Unavailable,
        CamtConfig::default(),
    );
    let note = format!(
        "ops: {}, coalesced: {}, prefetch families: {}, skips: {}",
        probe.2.ops_considered,
        probe.2.ops_coalesced,
        probe.2.prefetch_families,
        probe.2.prefetch_skips
    );
    let row = measure("camt/memory_pipeline", &note, 3, 15, 4, move || {
        let (_recipes, spp, stats) = run_camt(
            &ops,
            &proofs,
            &footprints,
            &alias,
            &hierarchy,
            &sites,
            &loop_ctx,
            GcActivitySignal::Unavailable,
            CamtConfig::default(),
        );
        crate::widen(stats.ops_coalesced)
            .wrapping_add(crate::widen(stats.ops_unchanged))
            .wrapping_add(crate::widen(spp.families.len()))
    });
    rows.push(row);
}
