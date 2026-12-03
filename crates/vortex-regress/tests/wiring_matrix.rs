// CEP:FILE crates/vortex-regress/tests/wiring_matrix.rs
// CEP:WHAT Matrix B: the 50-test regression matrix for BUG-2 wiring gap —
//        the driver declared unused dependencies and the CLI never wired
//        the real pass families; this matrix proves the driver's PUBLIC
//        pipeline family-wiring contract (PassFamily, add_family, run,
//        SEEDED_STAGES, PipelineReport) is total and deterministic.
// CEP:WHY 61.3: the wiring class (counts-driven stage emission, fallback
//        names, append-only composition, overflow totals) is only
//        exterminated by 50 boundary, type/size, context, and negative
//        variations of the documented public API.
// CEP:CLASS CEP-2 (Test Harness)
// CEP:STATUS complete
// CEP:FAILURE Assertion abort in the dispatched case body.
// CEP:ASSUMES Only documented public contracts of vortex-passes-driver
//        and vortex-ir are asserted: counts.len() drives the stage count,
//        empty counts contribute zero stages, unknown ids fall back to
//        "family stage" without panicking, duplicate ids are all emitted,
//        2x u32::MAX totals do not overflow, SEEDED_STAGES matches the
//        fresh driver's stages, pass_stats is folded 1 / dead 2 on the
//        demo graph, and a same-graph rerun mutates state (first run 4
//        rewrites, second 1) so determinism cases build fresh graphs.
//        All 50 cases are green against the current public API.
// CEP:COST O(graph + stages) per case; stubs are effect-preserving.
// CEP:TEST-CLASS: Regression Matrix
// CEP:TEST-TARGET: pipeline family wiring (BUG-2 wiring gap, driver public API)
// CEP:TEST-QUOTA: 50 tests (1 trigger, 5 boundary, 10 type/size, 14 context, 20 negative).
// CEP:TEST-DISTRIBUTION: per 61.4.1 — 52% worst-case (trigger 1 + boundary 5 + negative 20), 48% middle (type/size 10 + context 14), happy path 2/50 = 4%.
// CEP:TEST-SCALING: fixed 50 per confirmed bug (61.3); no scaling.
// CEP:TEST-EVIDENCE: cargo test -p vortex-regress; all 50 green against the current driver public API.
// CEP:EVIDENCE cargo test -p vortex-regress

#![allow(clippy::expect_used, clippy::unwrap_used)]

//! BUG-2 wiring-gap regression matrix (Matrix B).

use std::collections::BTreeSet;

use vortex_passes_driver::{Driver, PipelineReport, ScalarFamily, SEEDED_STAGES};
use vortex_regress::harness::{self, EmptyFamily, FixedFamily, ShortCountsFamily};

/// Boxes a FixedFamily with leaked id/count slices so the 'static trait
/// contract holds for runtime-built id sets.
// CEP:WHAT Builds an appended family from plain slices.
// CEP:WHY Runtime-computed ids cannot const-promote to &'static; the
//        documented leak pattern boxes them once for the test process.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Leaks are bounded by the test process lifetime.
// CEP:COST O(ids + counts).
// CEP:EVIDENCE cargo test -p vortex-regress
fn fixed(name: &'static str, ids: &[u16], counts: &[usize]) -> Box<dyn vortex_passes_driver::PassFamily> {
    Box::new(FixedFamily {
        name,
        ids: Box::leak(ids.to_vec().into_boxed_slice()),
        counts: Box::leak(counts.to_vec().into_boxed_slice()),
    })
}

/// The (name, id, rewrites) triples of a report, ignoring wall-clock.
// CEP:WHAT Extracts the timing-free stage triples of a report.
// CEP:WHY Determinism comparisons must ignore micros (wall-clock).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(stages).
// CEP:EVIDENCE cargo test -p vortex-regress
fn stage_triples(report: &PipelineReport) -> Vec<(&'static str, u16, usize)> {
    report
        .stages
        .iter()
        .map(|s| (s.name, s.catalog_id, s.rewrites))
        .collect()
}

/// Builds a driver with `families` generated families of `stages` stages
/// each (ids 300+, runtime-computed and leaked) and runs it over a fresh
/// demo graph.
// CEP:WHAT The standard fresh-run harness for wiring cases.
// CEP:WHY Fresh graphs per run are mandatory: a same-graph rerun mutates
//        state (verified probe: 4 then 1 rewrites), so only fresh graphs
//        give comparable reports.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Generated ids 300+ never collide with the seeded ids.
// CEP:COST O(families * stages + graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn fresh_run(families: usize, stages: usize) -> PipelineReport {
    let mut driver = Driver::new();
    for i in 0..families {
        let ids: Vec<u16> = (0..stages).map(|k| 300 + (i * 10 + k) as u16).collect();
        let counts: Vec<usize> = vec![1; stages];
        driver.add_family(fixed("regress-generated", &ids, &counts));
    }
    let mut graph = harness::demo_graph();
    driver.run(&mut graph)
}

// ---------------------------------------------------------------------------
// Trigger (1)
// ---------------------------------------------------------------------------

// CEP:WHAT counts.len() drives the stage count: zero counts add zero
//        stages, one count adds one stage despite three declared ids,
//        and a two-stage family adds two.
// CEP:WHY The wiring trigger: stage emission is counts-driven, not
//        ids-driven, per the documented driver contract.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn counts_len_drives_stage_count() {
    let mut d0 = Driver::new();
    let mut g0 = harness::demo_graph();
    assert_eq!(d0.run(&mut g0).stages.len(), 5);
    let mut d1 = Driver::new();
    d1.add_family(fixed("regress-empty-like", &[400, 401, 402], &[]));
    let mut g1 = harness::demo_graph();
    assert_eq!(d1.run(&mut g1).stages.len(), 5, "empty counts contribute 0 stages");
    let mut d2 = Driver::new();
    d2.add_family(fixed("regress-short", &[403, 404, 405], &[1]));
    let mut g2 = harness::demo_graph();
    assert_eq!(d2.run(&mut g2).stages.len(), 6, "1 count contributes 1 stage");
    let mut d3 = Driver::new();
    d3.add_family(Box::new(FixedFamily::canonical()));
    let mut g3 = harness::demo_graph();
    assert_eq!(d3.run(&mut g3).stages.len(), 7, "2 counts contribute 2 stages");
}

// ---------------------------------------------------------------------------
// Boundary (5)
// ---------------------------------------------------------------------------

// CEP:WHAT The seeded driver with no added families runs five stages in
//        seeded order with the seeded ids.
// CEP:WHY The zero-family boundary of the composition contract.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn seed_only_no_added_families() {
    let driver = Driver::new();
    assert_eq!(driver.family_names(), vec!["scalar-local", "global-ssa"]);
    let mut g = harness::empty_graph();
    let report = driver.run(&mut g);
    assert_eq!(report.stages.len(), 5);
    assert_eq!(report.total_rewrites(), 0);
    let names: Vec<&str> = report.stages.iter().map(|s| s.name).collect();
    assert_eq!(
        names,
        vec!["fold_constants", "algebraic_simplify", "bitwise_identity", "dead_code_elim", "gvn"]
    );
    let ids: Vec<u16> = report.stages.iter().map(|s| s.catalog_id).collect();
    assert_eq!(ids, vec![1, 10, 22, 6, 25]);
}

// CEP:WHAT N appended families add N blocks of stages after the seeded
//        five, in add order, for N = 1..=4.
// CEP:WHY The one-family-to-many-family boundary of composition.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(4 * graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn n_families_add_n_stages() {
    for n in 1..=4usize {
        let report = fresh_run(n, 2);
        assert_eq!(report.stages.len(), 5 + n * 2, "n={n}");
        let mut expected: Vec<u16> = vec![1, 10, 22, 6, 25];
        for i in 0..n {
            for k in 0..2 {
                expected.push(300 + (i * 10 + k) as u16);
            }
        }
        let ids: Vec<u16> = report.stages.iter().map(|s| s.catalog_id).collect();
        assert_eq!(ids, expected, "order stability at n={n}");
    }
}

// CEP:WHAT An empty-counts family contributes zero stages while the next
//        family still emits its own.
// CEP:WHY Empty counts must neither emit a stage nor break the pipeline.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn empty_counts_family_zero_stages() {
    let mut d = Driver::new();
    d.add_family(Box::new(EmptyFamily));
    d.add_family(fixed("regress-after-empty", &[410], &[2]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 6, "empty counts contribute 0 stages");
    let ids: Vec<u16> = report.stages.iter().map(|s| s.catalog_id).collect();
    assert_eq!(&ids[..5], &[1, 10, 22, 6, 25]);
    assert_eq!(ids[5], 410);
}

// CEP:WHAT Unknown ids 0 and 65535 emit fallback "family stage" stages
//        without panicking, with counts preserved.
// CEP:WHY Unknown ids must never abort the pipeline.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn unknown_ids_fallback_name() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-unknown", &[0, 65535], &[1, 2]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 7);
    assert_eq!(report.stages[5].name, "family stage");
    assert_eq!(report.stages[5].catalog_id, 0);
    assert_eq!(report.stages[5].rewrites, 1);
    assert_eq!(report.stages[6].name, "family stage");
    assert_eq!(report.stages[6].catalog_id, 65535);
    assert_eq!(report.stages[6].rewrites, 2);
}

// CEP:WHAT Duplicate ids inside one family are all emitted with their
//        own rewrites preserved.
// CEP:WHY The driver must not dedupe family stages silently.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn duplicate_ids_preserved() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-dup", &[400, 400], &[1, 2]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 7, "all stages emitted");
    assert_eq!(report.stages[5].catalog_id, 400);
    assert_eq!(report.stages[5].rewrites, 1);
    assert_eq!(report.stages[6].catalog_id, 400);
    assert_eq!(report.stages[6].rewrites, 2, "rewrites preserved");
    assert_eq!(report.stages[5].name, "family stage");
    assert_eq!(report.total_rewrites(), 4 + 1 + 2);
}

// ---------------------------------------------------------------------------
// Type/size (10)
// ---------------------------------------------------------------------------

// CEP:WHAT Two u32::MAX rewrites in one family sum without overflow.
// CEP:WHY The totals are usize sums; the maximum id-width payload must
//        not panic.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES usize is at least 64-bit in the target profile.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn double_u32_max_totals_no_overflow() {
    let max = u32::MAX as usize;
    let baseline = fresh_run(0, 0);
    let mut d = Driver::new();
    d.add_family(fixed("regress-max", &[500, 501], &[max, max]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages[5].rewrites, max);
    assert_eq!(report.stages[6].rewrites, max);
    assert_eq!(report.total_rewrites(), baseline.total_rewrites() + 2 * max);
}

// CEP:WHAT Every stage's (name, id) pair matches SEEDED_STAGES for the
//        seeded prefix and the fallback for generated stages, with the
//        stub's rewrites intact.
// CEP:WHY Name/id/rewrites consistency is the report's integrity.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(stages).
// CEP:EVIDENCE cargo test -p vortex-regress
fn stage_name_id_rewrites_consistency() {
    let report = fresh_run(2, 3);
    assert_eq!(report.stages.len(), 11);
    for (k, s) in report.stages.iter().enumerate() {
        if k < 5 {
            let (name, id) = SEEDED_STAGES[k];
            assert_eq!((s.name, s.catalog_id), (name, id), "seeded stage {k}");
        } else {
            assert_eq!(s.name, "family stage", "generated stage {k}");
            assert!(s.catalog_id >= 300, "generated stage {k}");
            assert_eq!(s.rewrites, 1, "generated stage {k}");
        }
    }
}

// CEP:WHAT SEEDED_STAGES equals the fresh driver's stage order, names,
//        and ids; the seeded table ids are distinct (BTreeSet) and every
//        seeded id appears in the run.
// CEP:WHY The seeded table is the report's name oracle; drift there
//        corrupts every consumer.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph + stages).
// CEP:EVIDENCE cargo test -p vortex-regress
fn seeded_stages_equal_fresh_driver() {
    let mut g = harness::demo_graph();
    let report = Driver::new().run(&mut g);
    assert_eq!(report.stages.len(), SEEDED_STAGES.len());
    for (s, (name, id)) in report.stages.iter().zip(SEEDED_STAGES.iter()) {
        assert_eq!(s.name, *name);
        assert_eq!(s.catalog_id, *id);
    }
    let seeded_ids: BTreeSet<u16> = SEEDED_STAGES.iter().map(|(_, id)| *id).collect();
    assert_eq!(seeded_ids.len(), SEEDED_STAGES.len(), "seeded ids must be distinct");
    for id in &seeded_ids {
        assert!(
            report.stages.iter().any(|s| s.catalog_id == *id),
            "seeded id {id} missing from the fresh driver run"
        );
    }
}

// CEP:WHAT report.total_rewrites and total_micros equal the sums over
//        the per-stage rows.
// CEP:WHY Budget checks consume the totals; they must match the stages.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(stages).
// CEP:EVIDENCE cargo test -p vortex-regress
fn report_totals_match_stage_sums() {
    let report = fresh_run(3, 2);
    let rewrites: usize = report.stages.iter().map(|s| s.rewrites).sum();
    let micros: u64 = report.stages.iter().map(|s| s.micros).sum();
    assert_eq!(report.total_rewrites(), rewrites);
    assert_eq!(report.total_micros(), micros);
    assert_eq!(report.total_rewrites(), 4 + 3 * 2);
}

// CEP:WHAT A single stage with a zero count is emitted once with zero
//        rewrites.
// CEP:WHY Zero-count stages exist (a pass that fired nothing) and must
//        stay visible in the report.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn single_zero_count_stage() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-zero", &[520], &[0]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 6);
    assert_eq!(report.stages[5].rewrites, 0);
    assert_eq!(report.stages[5].catalog_id, 520);
    assert_eq!(report.stages[5].name, "family stage");
}

// CEP:WHAT Mixed-width counts (0, 1, u32::MAX) flow through one family
//        with per-stage values intact.
// CEP:WHY Counter widths vary by orders of magnitude in real runs.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn mixed_width_counts() {
    let max = u32::MAX as usize;
    let mut d = Driver::new();
    d.add_family(fixed("regress-mixed", &[530, 531, 532], &[0, 1, max]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages[5].rewrites, 0);
    assert_eq!(report.stages[6].rewrites, 1);
    assert_eq!(report.stages[7].rewrites, max);
    assert_eq!(report.total_rewrites(), 4 + 1 + max);
}

// CEP:WHAT The scalar aggregate maps catalog ids 1/10/22/6 to
//        folded/algebraic/bitwise/dead additively.
// CEP:WHY Existing consumers read the PassStats shape; the mapping is
//        the documented aggregation contract.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES Empty graph keeps the seeded contribution at zero so the
//        aggregate is purely the stub's.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn scalar_aggregate_mapping() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-aggregate", &[1, 10, 22, 6], &[3, 5, 7, 9]));
    let mut g = harness::empty_graph();
    let report = d.run(&mut g);
    assert_eq!(
        format!("{:?}", report.pass_stats()),
        "PassStats { folded: 3, algebraic: 5, bitwise: 7, dead: 9 }"
    );
}

// CEP:WHAT Five unknown-id stages are all emitted as fallback stages
//        with ids preserved in order.
// CEP:WHY Whole families may land outside the seeded table.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn five_unknown_id_stages() {
    let report = fresh_run(1, 5);
    assert_eq!(report.stages.len(), 10);
    for (k, s) in report.stages[5..].iter().enumerate() {
        assert_eq!(s.name, "family stage", "stage {k}");
        assert_eq!(s.catalog_id, 300 + k as u16, "stage {k}");
    }
}

// CEP:WHAT Stages outside the scalar aggregate contribute nothing to
//        pass_stats; the counters stay all-zero on an empty graph.
// CEP:WHY Unknown-id families must not poison the scalar counters.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn pass_stats_ignores_non_scalar() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-non-scalar", &[600, 601, 602], &[4, 4, 4]));
    let mut g = harness::empty_graph();
    let report = d.run(&mut g);
    assert_eq!(
        format!("{:?}", report.pass_stats()),
        "PassStats { folded: 0, algebraic: 0, bitwise: 0, dead: 0 }"
    );
}

// CEP:WHAT Empty counts and a zero-count stage contrast: 0 stages vs 1
//        stage with 0 rewrites.
// CEP:WHY The counts-length contract distinguishes absence from a
//        no-op stage.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(2 * graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn empty_vs_zero_counts_contrast() {
    let mut d_empty = Driver::new();
    d_empty.add_family(Box::new(EmptyFamily));
    let mut ge = harness::demo_graph();
    let r_empty = d_empty.run(&mut ge);
    assert_eq!(r_empty.stages.len(), 5, "empty counts: 0 stages");
    let mut d_zero = Driver::new();
    d_zero.add_family(fixed("regress-zero-stage", &[610], &[0]));
    let mut gz = harness::demo_graph();
    let r_zero = d_zero.run(&mut gz);
    assert_eq!(r_zero.stages.len(), 6, "zero-count stage: 1 stage");
    assert_eq!(r_zero.stages[5].rewrites, 0);
}

// ---------------------------------------------------------------------------
// Context (14)
// ---------------------------------------------------------------------------

// CEP:WHAT Two drivers differing only in add order produce stage id
//        sequences that follow their own add order.
// CEP:WHY Family order is an integrator policy decision.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(2 * graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn add_order_determines_stage_order() {
    let mut d_ab = Driver::new();
    d_ab.add_family(fixed("regress-a", &[620, 621], &[1, 1]));
    d_ab.add_family(fixed("regress-b", &[630], &[1]));
    let mut g_ab = harness::demo_graph();
    let r_ab = d_ab.run(&mut g_ab);
    let mut d_ba = Driver::new();
    d_ba.add_family(fixed("regress-b", &[630], &[1]));
    d_ba.add_family(fixed("regress-a", &[620, 621], &[1, 1]));
    let mut g_ba = harness::demo_graph();
    let r_ba = d_ba.run(&mut g_ba);
    let ids_ab: Vec<u16> = r_ab.stages.iter().map(|s| s.catalog_id).collect();
    let ids_ba: Vec<u16> = r_ba.stages.iter().map(|s| s.catalog_id).collect();
    assert_eq!(ids_ab, vec![1, 10, 22, 6, 25, 620, 621, 630]);
    assert_eq!(ids_ba, vec![1, 10, 22, 6, 25, 630, 620, 621]);
    assert_ne!(ids_ab, ids_ba, "add order must decide stage order");
}

// CEP:WHAT Two runs over fresh demo graphs report identical stage
//        triples and totals.
// CEP:WHY Determinism needs fresh graphs: a same-graph rerun mutates
//        state (documented DCE idempotence).
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(2 * graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn fresh_graph_rerun_determinism() {
    let driver = Driver::new();
    let mut g1 = harness::demo_graph();
    let mut g2 = harness::demo_graph();
    let r1 = driver.run(&mut g1);
    let r2 = driver.run(&mut g2);
    assert_eq!(stage_triples(&r1), stage_triples(&r2));
    assert_eq!(r1.total_rewrites(), r2.total_rewrites());
}

// CEP:WHAT A same-graph rerun mutates state: the first run applies 4
//        rewrites, the second 1 (DCE idempotence).
// CEP:WHY The documented mutation semantics; every determinism test in
//        this matrix must build fresh graphs because of it.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES Verified probe contract (4 then 1 rewrites).
// CEP:COST O(2 * graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn same_graph_rerun_mutates() {
    let driver = Driver::new();
    let mut g = harness::demo_graph();
    let r1 = driver.run(&mut g);
    let r2 = driver.run(&mut g);
    assert_eq!(r1.total_rewrites(), 4, "first run rewrites");
    assert_eq!(r2.total_rewrites(), 1, "second run rewrites (DCE idempotence)");
    assert_ne!(r1.total_rewrites(), r2.total_rewrites());
}

// CEP:WHAT The public API is append-only: two add_family calls grow the
//        composition 5 -> 7 -> 8 stages and 2 -> 3 -> 4 names, with
//        earlier stages retained.
// CEP:WHY The integrator wires families incrementally; nothing is ever
//        dropped.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(3 * graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn removal_unsupported_append_only() {
    let mut d = Driver::new();
    let mut g1 = harness::demo_graph();
    assert_eq!(d.run(&mut g1).stages.len(), 5);
    d.add_family(fixed("regress-appended", &[640, 641], &[1, 1]));
    let mut g2 = harness::demo_graph();
    assert_eq!(d.run(&mut g2).stages.len(), 7, "append-only: earlier stages retained");
    d.add_family(fixed("regress-appended-2", &[650], &[1]));
    let mut g3 = harness::demo_graph();
    assert_eq!(d.run(&mut g3).stages.len(), 8);
    assert_eq!(d.family_names().len(), 4, "families only accumulate");
}

// CEP:WHAT Interleaved family types (two-stage, empty, short-counts,
//        two-stage) compose in exactly that stage order.
// CEP:WHY Mixed family shapes are the real integrator layout.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn interleaved_family_types() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-fixed-1", &[660, 661], &[1, 1]));
    d.add_family(Box::new(EmptyFamily));
    d.add_family(Box::new(ShortCountsFamily));
    d.add_family(fixed("regress-fixed-2", &[670, 671], &[1, 1]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 5 + 2 + 0 + 1 + 2);
    let ids: Vec<u16> = report.stages.iter().map(|s| s.catalog_id).collect();
    assert_eq!(ids, vec![1, 10, 22, 6, 25, 660, 661, 303, 670, 671]);
}

// CEP:WHAT The empty graph runs all five seeded stages with zero
//        rewrites and zero counters.
// CEP:WHY Worst-case graph shape; the pipeline must stay total.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn empty_graph_zero_rewrites() {
    let mut g = harness::empty_graph();
    let report = Driver::new().run(&mut g);
    assert_eq!(report.stages.len(), 5);
    assert_eq!(report.total_rewrites(), 0);
    assert_eq!(
        format!("{:?}", report.pass_stats()),
        "PassStats { folded: 0, algebraic: 0, bitwise: 0, dead: 0 }"
    );
}

// CEP:WHAT The start-only graph runs five stages with zero rewrites.
// CEP:WHY Boundary graph shape between empty and minimal.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn start_only_graph_zero_rewrites() {
    let mut g = harness::start_only_graph();
    let report = Driver::new().run(&mut g);
    assert_eq!(report.stages.len(), 5);
    assert_eq!(report.total_rewrites(), 0);
}

// CEP:WHAT The minimal graph (Start + valueless Return) runs five
//        stages with zero rewrites.
// CEP:WHY Smallest valid control shape must stay a no-op.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn minimal_graph_zero_rewrites() {
    let mut g = harness::minimal_graph();
    let report = Driver::new().run(&mut g);
    assert_eq!(report.stages.len(), 5);
    assert_eq!(report.total_rewrites(), 0);
}

// CEP:WHAT The demo graph reports pass_stats folded 1, dead 2, and 4
//        total rewrites on the first run.
// CEP:WHY The verified probe contract of the seeded demo pipeline.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn demo_pass_stats_folded_dead() {
    let mut g = harness::demo_graph();
    let report = Driver::new().run(&mut g);
    let text = format!("{:?}", report.pass_stats());
    assert!(text.contains("folded: 1,"), "demo fold count: {text}");
    assert!(text.contains("dead: 2 }"), "demo DCE count: {text}");
    assert_eq!(report.total_rewrites(), 4, "demo first-run total");
}

// CEP:WHAT A repeated scalar family leaves the seeded prefix unchanged,
//        appends its four stages with seeded names, and reproduces the
//        identical report on a fresh graph.
// CEP:WHY Appending a landed family must not disturb the landed stages.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(2 * graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn repeated_scalar_family_idempotent() {
    let seeded = Driver::new();
    let mut g1 = harness::demo_graph();
    let r_seeded = seeded.run(&mut g1);
    let mut doubled = Driver::new();
    doubled.add_family(Box::new(ScalarFamily));
    let mut g2 = harness::demo_graph();
    let r_double = doubled.run(&mut g2);
    assert_eq!(r_double.stages.len(), r_seeded.stages.len() + 4);
    let td = stage_triples(&r_double);
    let ts = stage_triples(&r_seeded);
    for k in 0..5 {
        assert_eq!(td[k], ts[k], "append-only: seeded prefix unchanged");
    }
    let appended_ids: Vec<u16> = r_double.stages[5..].iter().map(|s| s.catalog_id).collect();
    assert_eq!(appended_ids, vec![1, 10, 22, 6]);
    let appended_names: Vec<&str> = r_double.stages[5..].iter().map(|s| s.name).collect();
    assert_eq!(
        appended_names,
        vec!["fold_constants", "algebraic_simplify", "bitwise_identity", "dead_code_elim"]
    );
    let mut g3 = harness::demo_graph();
    let r_double2 = doubled.run(&mut g3);
    assert_eq!(stage_triples(&r_double), stage_triples(&r_double2));
}

// CEP:WHAT One driver reused across three fresh graphs produces
//        identical stage triples every run.
// CEP:WHY Driver reuse is the normal compile-server pattern.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES Fresh graphs per run.
// CEP:COST O(3 * graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn driver_reuse_deterministic() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-reused", &[680], &[2]));
    let mut runs = Vec::new();
    for _ in 0..3 {
        let mut g = harness::demo_graph();
        runs.push(stage_triples(&d.run(&mut g)));
    }
    assert_eq!(runs[0], runs[1]);
    assert_eq!(runs[1], runs[2]);
}

// CEP:WHAT family_names lists the seeded names plus the added names in
//        add order.
// CEP:WHY The CLI reports the pipeline composition from this list.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-regress
fn family_names_reflect_add_order() {
    let mut d = Driver::new();
    assert_eq!(d.family_names(), vec!["scalar-local", "global-ssa"]);
    d.add_family(fixed("regress-first", &[690], &[1]));
    d.add_family(fixed("regress-second", &[691], &[1]));
    assert_eq!(
        d.family_names(),
        vec!["scalar-local", "global-ssa", "regress-first", "regress-second"]
    );
}

// CEP:WHAT Every stage of one family carries the family's shared
//        per-stage duration, and total_micros stays the stage sum.
// CEP:WHY The timing split is elapsed / counts.len() per family.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph + stages).
// CEP:EVIDENCE cargo test -p vortex-regress
fn stage_micros_within_family_equal() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-timed", &[700, 701, 702], &[1, 1, 1]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    let blocks = [(0usize, 4usize), (4, 5), (5, 8)];
    for (start, end) in blocks {
        let micros = report.stages[start].micros;
        for s in &report.stages[start..end] {
            assert_eq!(s.micros, micros, "one family shares its duration");
        }
    }
    assert_eq!(
        report.total_micros(),
        report.stages.iter().map(|s| s.micros).sum::<u64>()
    );
}

// CEP:WHAT A no-op family leaves the seeded pipeline intact and the
//        pipeline still accepts a later family.
// CEP:WHY The wiring gap must not break the landed pipeline.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(2 * graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn pipeline_intact_after_noop_family() {
    let mut d = Driver::new();
    d.add_family(Box::new(EmptyFamily));
    let mut g1 = harness::demo_graph();
    let r1 = d.run(&mut g1);
    assert_eq!(r1.stages.len(), 5, "noop family adds no stages");
    assert_eq!(r1.total_rewrites(), 4, "seeded pipeline unchanged");
    d.add_family(fixed("regress-after-noop", &[710, 711], &[1, 1]));
    let mut g2 = harness::demo_graph();
    let r2 = d.run(&mut g2);
    assert_eq!(r2.stages.len(), 7, "pipeline still accepts families");
    let t2 = stage_triples(&r2);
    let t1 = stage_triples(&r1);
    for k in 0..5 {
        assert_eq!(t2[k], t1[k], "seeded prefix intact");
    }
}

// ---------------------------------------------------------------------------
// Negative (20)
// ---------------------------------------------------------------------------

// CEP:WHAT Adding the same family twice appends both copies (no dedup),
//        doubling its stages.
// CEP:WHY The documented add_family behavior is a plain push; the
//        negative case pins the actual behavior.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn double_add_same_family() {
    let mut d = Driver::new();
    d.add_family(Box::new(FixedFamily::canonical()));
    d.add_family(Box::new(FixedFamily::canonical()));
    assert_eq!(
        d.family_names(),
        vec!["scalar-local", "global-ssa", "regress-fixed", "regress-fixed"],
        "add_family pushes without dedup"
    );
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 5 + 2 + 2);
    assert_eq!(report.stages[5].catalog_id, 300);
    assert_eq!(report.stages[7].catalog_id, 300, "second copy emits its stages again");
}

// CEP:WHAT A family whose whole catalog is id 0 emits zero-named
//        fallback stages without panicking.
// CEP:WHY The zero id must behave like any other unknown id.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn zero_id_catalog() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-zero-ids", &[0, 0], &[1, 1]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 7);
    for s in &report.stages[5..] {
        assert_eq!(s.catalog_id, 0);
        assert_eq!(s.name, "family stage");
    }
}

// CEP:WHAT Id 65535 with a u32::MAX count runs without panic and keeps
//        the fallback name.
// CEP:WHY Maximum id and maximum count together stress the reporter.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn oversized_id_65535_max_rewrites() {
    let max = u32::MAX as usize;
    let mut d = Driver::new();
    d.add_family(fixed("regress-oversized", &[65535], &[max]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages[5].catalog_id, 65535);
    assert_eq!(report.stages[5].name, "family stage");
    assert_eq!(report.stages[5].rewrites, max);
    assert_eq!(report.total_rewrites(), 4 + max, "no overflow panic");
}

// CEP:WHAT Catalog id 242 (a real ledger id outside the seeded table)
//        falls back to "family stage".
// CEP:WHY Seeded-name lookup is by pipeline table, not by ledger.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn id_242_unseeded_fallback() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-242", &[242], &[1]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages[5].catalog_id, 242);
    assert_eq!(report.stages[5].name, "family stage");
}

// CEP:WHAT An empty family name round-trips through family_names and
//        leaves the stages untouched.
// CEP:WHY Degenerate names must not break composition.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn empty_family_name() {
    let mut d = Driver::new();
    d.add_family(fixed("", &[720], &[1]));
    assert_eq!(d.family_names(), vec!["scalar-local", "global-ssa", ""]);
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 6);
    assert_eq!(report.stages[5].catalog_id, 720);
}

// CEP:WHAT A run over the empty graph reports all-zero scalar counters.
// CEP:WHY A no-op run must report a no-op, not stale counters.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn stats_after_noop_run() {
    let mut g = harness::empty_graph();
    let report = Driver::new().run(&mut g);
    assert_eq!(
        format!("{:?}", report.pass_stats()),
        "PassStats { folded: 0, algebraic: 0, bitwise: 0, dead: 0 }"
    );
}

// CEP:WHAT Known-id stages with zero counts keep their seeded names and
//        contribute nothing to the aggregate.
// CEP:WHY A fired-nothing pass still appears, with its name.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn all_zero_counts_known_ids() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-zero-known", &[1, 6], &[0, 0]));
    let mut g = harness::empty_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 7);
    assert_eq!(report.stages[5].name, "fold_constants");
    assert_eq!(report.stages[6].name, "dead_code_elim");
    assert_eq!(report.stages[5].rewrites, 0);
    assert_eq!(report.stages[6].rewrites, 0);
    assert_eq!(
        format!("{:?}", report.pass_stats()),
        "PassStats { folded: 0, algebraic: 0, bitwise: 0, dead: 0 }"
    );
}

// CEP:WHAT Counts one shorter than ids emit counts.len() stages for the
//        first ids, dropping the tail id.
// CEP:WHY The documented counts-driven contract at length-1 mismatch.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn counts_shorter_by_one() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-short-by-one", &[730, 731, 732], &[4, 5]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 7, "counts.len() stages");
    assert_eq!(report.stages[5].catalog_id, 730);
    assert_eq!(report.stages[5].rewrites, 4);
    assert_eq!(report.stages[6].catalog_id, 731);
    assert_eq!(report.stages[6].rewrites, 5);
}

// CEP:WHAT Five declared ids with one wired count emit exactly one
//        stage for the first id.
// CEP:WHY The declared-but-unwired tail must vanish, not panic.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn five_declared_one_wired() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-five-one", &[740, 741, 742, 743, 744], &[9]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 6);
    assert_eq!(report.stages[5].catalog_id, 740);
    assert_eq!(report.stages[5].rewrites, 9);
}

// CEP:WHAT Duplicate u16::MAX ids are all emitted with preserved counts.
// CEP:WHY Duplicates at the id ceiling must not alias or drop stages.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES Runtime id vectors are leaked to satisfy the 'static
//        trait contract (documented leak pattern).
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn duplicate_u16_max_ids() {
    let ids: Vec<u16> = vec![65535, 65535];
    let counts: Vec<usize> = vec![1, 1];
    let mut d = Driver::new();
    d.add_family(Box::new(FixedFamily {
        name: "regress-dup-max",
        ids: Box::leak(ids.into_boxed_slice()),
        counts: Box::leak(counts.into_boxed_slice()),
    }));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 7);
    assert_eq!(report.stages[5].catalog_id, 65535);
    assert_eq!(report.stages[5].rewrites, 1);
    assert_eq!(report.stages[6].catalog_id, 65535);
    assert_eq!(report.stages[6].rewrites, 1);
    assert_eq!(report.stages[6].name, "family stage");
}

// CEP:WHAT Mixed known/unknown ids name their stages independently:
//        seeded name for id 1, fallback for 999.
// CEP:WHY Per-stage lookup must not leak across the family.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn mixed_known_unknown_ids() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-mixed-ids", &[1, 999], &[1, 1]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages[5].name, "fold_constants");
    assert_eq!(report.stages[5].catalog_id, 1);
    assert_eq!(report.stages[6].name, "family stage");
    assert_eq!(report.stages[6].catalog_id, 999);
}

// CEP:WHAT An empty-named family with empty counts contributes no
//        stages but stays listed in family_names.
// CEP:WHY Name and counts degeneracy must not interact.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn empty_name_empty_counts() {
    let mut d = Driver::new();
    d.add_family(fixed("", &[750], &[]));
    assert_eq!(d.family_names().len(), 3);
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 5, "empty counts: no stages");
}

// CEP:WHAT A family added between runs appears in the next run over a
//        fresh graph.
// CEP:WHY Mid-lifecycle wiring is the integrator's documented path.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(2 * graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn add_family_mid_lifecycle() {
    let mut d = Driver::new();
    let mut g1 = harness::demo_graph();
    let r1 = d.run(&mut g1);
    assert_eq!(r1.stages.len(), 5);
    d.add_family(fixed("regress-mid", &[760], &[1]));
    let mut g2 = harness::demo_graph();
    let r2 = d.run(&mut g2);
    assert_eq!(r2.stages.len(), 6, "mid-lifecycle family joins the next run");
    assert_eq!(r2.stages[5].catalog_id, 760);
}

// CEP:WHAT Unknown-id-only families keep the scalar counters at zero.
// CEP:WHY Non-scalar stages must not pollute the PassStats shape.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn pass_stats_unknown_ids_only() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-unknown-only", &[770], &[3]));
    let mut g = harness::empty_graph();
    let report = d.run(&mut g);
    assert_eq!(
        format!("{:?}", report.pass_stats()),
        "PassStats { folded: 0, algebraic: 0, bitwise: 0, dead: 0 }"
    );
}

// CEP:WHAT Unknown ids are preserved in stage order with their own
//        rewrite counts.
// CEP:WHY The audit cross-checks stage ids against the ledger; ids must
//        survive reporting verbatim.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn unknown_ids_preserved() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-preserve", &[780, 781], &[2, 3]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages[5].catalog_id, 780);
    assert_eq!(report.stages[5].rewrites, 2);
    assert_eq!(report.stages[6].catalog_id, 781);
    assert_eq!(report.stages[6].rewrites, 3);
}

// CEP:WHAT A 200-stage unknown-id family emits 200 fallback stages
//        without panic.
// CEP:WHY Scale: a large landed family must not trip the reporter.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph + stages).
// CEP:EVIDENCE cargo test -p vortex-regress
fn two_hundred_fallback_stages() {
    let ids: Vec<u16> = (300..500).collect();
    let counts: Vec<usize> = vec![1; 200];
    let mut d = Driver::new();
    d.add_family(Box::new(FixedFamily {
        name: "regress-wide",
        ids: Box::leak(ids.into_boxed_slice()),
        counts: Box::leak(counts.into_boxed_slice()),
    }));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 5 + 200);
    for s in &report.stages[5..] {
        assert_eq!(s.name, "family stage");
    }
    assert_eq!(report.stages[204].catalog_id, 499);
}

// CEP:WHAT Mixed ids with all-zero counts keep their names and add no
//        rewrites.
// CEP:WHY Zero activity must still report the full composition.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn zero_rewrites_mixed_ids() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-zero-mixed", &[1, 25, 790], &[0, 0, 0]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 8);
    let names: Vec<&str> = report.stages[5..].iter().map(|s| s.name).collect();
    assert_eq!(names, vec!["fold_constants", "gvn", "family stage"]);
    assert!(report.stages[5..].iter().all(|s| s.rewrites == 0));
}

// CEP:WHAT A family name with special characters round-trips through
//        family_names verbatim.
// CEP:WHY Names are opaque labels; the driver must not reinterpret
//        them.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn special_chars_family_name() {
    let name = "family-&-<v2>!();";
    let mut d = Driver::new();
    d.add_family(fixed(name, &[795], &[1]));
    assert_eq!(d.family_names()[2], name);
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 6);
    assert_eq!(report.stages[5].catalog_id, 795);
}

// CEP:WHAT The same max-rewrites family added twice doubles the u32::MAX
//        totals without overflow.
// CEP:WHY Double-add at the counter ceiling is the overflow edge.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn double_add_max_rewrites_family() {
    let max = u32::MAX as usize;
    let mut d = Driver::new();
    d.add_family(fixed("regress-max-dup", &[800, 801], &[max, max]));
    d.add_family(fixed("regress-max-dup", &[800, 801], &[max, max]));
    assert_eq!(d.family_names().len(), 4);
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 9);
    assert_eq!(report.total_rewrites(), 4 + 4 * max, "no overflow panic");
}

// CEP:WHAT Interleaved corrupt and known ids keep exact stage order and
//        per-stage names.
// CEP:WHY Real integrators mix landed and unknown ids; the reporter
//        must not reorder or drop either.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-regress
fn interleaved_corrupt_known_ids() {
    let mut d = Driver::new();
    d.add_family(fixed("regress-interleaved", &[999, 1, 65535, 10], &[1, 1, 1, 1]));
    let mut g = harness::demo_graph();
    let report = d.run(&mut g);
    assert_eq!(report.stages.len(), 9);
    let triples = stage_triples(&report);
    assert_eq!(triples[5], ("family stage", 999, 1));
    assert_eq!(triples[6], ("fold_constants", 1, 1));
    assert_eq!(triples[7], ("family stage", 65535, 1));
    assert_eq!(triples[8], ("algebraic_simplify", 10, 1));
}

/// The full Matrix B table: 50 cases in 61.3 bucket order.
// CEP:WHAT Registers the 50 wiring cases with bucket, happy flag, body.
// CEP:WHY One auditable table keeps the quota machine-checkable and the
//        wrappers one-liners.
// CEP:STATUS complete
// CEP:FAILURE audit_quota aborts on any quota violation.
// CEP:ASSUMES Case names match the generated wrapper test names.
// CEP:COST O(cases) to build.
// CEP:EVIDENCE cargo test -p vortex-regress
fn table() -> Vec<harness::Case> {
    use harness::{Case, CaseKind};
    vec![
        Case { name: "regress_wiringgap_trigger_01_counts_len_drives_stage_count", kind: CaseKind::Trigger, happy: false, body: counts_len_drives_stage_count },
        Case { name: "regress_wiringgap_boundary_01_seed_only_no_added_families", kind: CaseKind::Boundary, happy: true, body: seed_only_no_added_families },
        Case { name: "regress_wiringgap_boundary_02_n_families_add_n_stages", kind: CaseKind::Boundary, happy: false, body: n_families_add_n_stages },
        Case { name: "regress_wiringgap_boundary_03_empty_counts_family_zero_stages", kind: CaseKind::Boundary, happy: false, body: empty_counts_family_zero_stages },
        Case { name: "regress_wiringgap_boundary_04_unknown_ids_fallback_name", kind: CaseKind::Boundary, happy: false, body: unknown_ids_fallback_name },
        Case { name: "regress_wiringgap_boundary_05_duplicate_ids_preserved", kind: CaseKind::Boundary, happy: false, body: duplicate_ids_preserved },
        Case { name: "regress_wiringgap_typesize_01_double_u32_max_totals_no_overflow", kind: CaseKind::TypeSize, happy: false, body: double_u32_max_totals_no_overflow },
        Case { name: "regress_wiringgap_typesize_02_stage_name_id_rewrites_consistency", kind: CaseKind::TypeSize, happy: false, body: stage_name_id_rewrites_consistency },
        Case { name: "regress_wiringgap_typesize_03_seeded_stages_equal_fresh_driver", kind: CaseKind::TypeSize, happy: false, body: seeded_stages_equal_fresh_driver },
        Case { name: "regress_wiringgap_typesize_04_report_totals_match_stage_sums", kind: CaseKind::TypeSize, happy: false, body: report_totals_match_stage_sums },
        Case { name: "regress_wiringgap_typesize_05_single_zero_count_stage", kind: CaseKind::TypeSize, happy: false, body: single_zero_count_stage },
        Case { name: "regress_wiringgap_typesize_06_mixed_width_counts", kind: CaseKind::TypeSize, happy: false, body: mixed_width_counts },
        Case { name: "regress_wiringgap_typesize_07_scalar_aggregate_mapping", kind: CaseKind::TypeSize, happy: false, body: scalar_aggregate_mapping },
        Case { name: "regress_wiringgap_typesize_08_five_unknown_id_stages", kind: CaseKind::TypeSize, happy: false, body: five_unknown_id_stages },
        Case { name: "regress_wiringgap_typesize_09_pass_stats_ignores_non_scalar", kind: CaseKind::TypeSize, happy: false, body: pass_stats_ignores_non_scalar },
        Case { name: "regress_wiringgap_typesize_10_empty_vs_zero_counts_contrast", kind: CaseKind::TypeSize, happy: false, body: empty_vs_zero_counts_contrast },
        Case { name: "regress_wiringgap_context_01_add_order_determines_stage_order", kind: CaseKind::Context, happy: false, body: add_order_determines_stage_order },
        Case { name: "regress_wiringgap_context_02_fresh_graph_rerun_determinism", kind: CaseKind::Context, happy: false, body: fresh_graph_rerun_determinism },
        Case { name: "regress_wiringgap_context_03_same_graph_rerun_mutates", kind: CaseKind::Context, happy: false, body: same_graph_rerun_mutates },
        Case { name: "regress_wiringgap_context_04_removal_unsupported_append_only", kind: CaseKind::Context, happy: false, body: removal_unsupported_append_only },
        Case { name: "regress_wiringgap_context_05_interleaved_family_types", kind: CaseKind::Context, happy: false, body: interleaved_family_types },
        Case { name: "regress_wiringgap_context_06_empty_graph_zero_rewrites", kind: CaseKind::Context, happy: true, body: empty_graph_zero_rewrites },
        Case { name: "regress_wiringgap_context_07_start_only_graph_zero_rewrites", kind: CaseKind::Context, happy: false, body: start_only_graph_zero_rewrites },
        Case { name: "regress_wiringgap_context_08_minimal_graph_zero_rewrites", kind: CaseKind::Context, happy: false, body: minimal_graph_zero_rewrites },
        Case { name: "regress_wiringgap_context_09_demo_pass_stats_folded_dead", kind: CaseKind::Context, happy: false, body: demo_pass_stats_folded_dead },
        Case { name: "regress_wiringgap_context_10_repeated_scalar_family_idempotent", kind: CaseKind::Context, happy: false, body: repeated_scalar_family_idempotent },
        Case { name: "regress_wiringgap_context_11_driver_reuse_deterministic", kind: CaseKind::Context, happy: false, body: driver_reuse_deterministic },
        Case { name: "regress_wiringgap_context_12_family_names_reflect_add_order", kind: CaseKind::Context, happy: false, body: family_names_reflect_add_order },
        Case { name: "regress_wiringgap_context_13_stage_micros_within_family_equal", kind: CaseKind::Context, happy: false, body: stage_micros_within_family_equal },
        Case { name: "regress_wiringgap_context_14_pipeline_intact_after_noop_family", kind: CaseKind::Context, happy: false, body: pipeline_intact_after_noop_family },
        Case { name: "regress_wiringgap_negative_01_double_add_same_family", kind: CaseKind::Negative, happy: false, body: double_add_same_family },
        Case { name: "regress_wiringgap_negative_02_zero_id_catalog", kind: CaseKind::Negative, happy: false, body: zero_id_catalog },
        Case { name: "regress_wiringgap_negative_03_oversized_id_65535_max_rewrites", kind: CaseKind::Negative, happy: false, body: oversized_id_65535_max_rewrites },
        Case { name: "regress_wiringgap_negative_04_id_242_unseeded_fallback", kind: CaseKind::Negative, happy: false, body: id_242_unseeded_fallback },
        Case { name: "regress_wiringgap_negative_05_empty_family_name", kind: CaseKind::Negative, happy: false, body: empty_family_name },
        Case { name: "regress_wiringgap_negative_06_stats_after_noop_run", kind: CaseKind::Negative, happy: false, body: stats_after_noop_run },
        Case { name: "regress_wiringgap_negative_07_all_zero_counts_known_ids", kind: CaseKind::Negative, happy: false, body: all_zero_counts_known_ids },
        Case { name: "regress_wiringgap_negative_08_counts_shorter_by_one", kind: CaseKind::Negative, happy: false, body: counts_shorter_by_one },
        Case { name: "regress_wiringgap_negative_09_five_declared_one_wired", kind: CaseKind::Negative, happy: false, body: five_declared_one_wired },
        Case { name: "regress_wiringgap_negative_10_duplicate_u16_max_ids", kind: CaseKind::Negative, happy: false, body: duplicate_u16_max_ids },
        Case { name: "regress_wiringgap_negative_11_mixed_known_unknown_ids", kind: CaseKind::Negative, happy: false, body: mixed_known_unknown_ids },
        Case { name: "regress_wiringgap_negative_12_empty_name_empty_counts", kind: CaseKind::Negative, happy: false, body: empty_name_empty_counts },
        Case { name: "regress_wiringgap_negative_13_add_family_mid_lifecycle", kind: CaseKind::Negative, happy: false, body: add_family_mid_lifecycle },
        Case { name: "regress_wiringgap_negative_14_pass_stats_unknown_ids_only", kind: CaseKind::Negative, happy: false, body: pass_stats_unknown_ids_only },
        Case { name: "regress_wiringgap_negative_15_unknown_ids_preserved", kind: CaseKind::Negative, happy: false, body: unknown_ids_preserved },
        Case { name: "regress_wiringgap_negative_16_two_hundred_fallback_stages", kind: CaseKind::Negative, happy: false, body: two_hundred_fallback_stages },
        Case { name: "regress_wiringgap_negative_17_zero_rewrites_mixed_ids", kind: CaseKind::Negative, happy: false, body: zero_rewrites_mixed_ids },
        Case { name: "regress_wiringgap_negative_18_special_chars_family_name", kind: CaseKind::Negative, happy: false, body: special_chars_family_name },
        Case { name: "regress_wiringgap_negative_19_double_add_max_rewrites_family", kind: CaseKind::Negative, happy: false, body: double_add_max_rewrites_family },
        Case { name: "regress_wiringgap_negative_20_interleaved_corrupt_known_ids", kind: CaseKind::Negative, happy: false, body: interleaved_corrupt_known_ids },
    ]
}

/// One wrapper #[test] per registered case; the case body lives in the
/// auditable `table()` above.
// CEP:WHAT Dispatches one matrix case to its table body by name.
// CEP:WHY The 61.3 quota is audited once, per case bodies stay in the table.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort in the dispatched case body.
// CEP:ASSUMES Wrapper test names equal registered case names.
// CEP:COST O(cases) lookup + O(case) body.
// CEP:EVIDENCE cargo test -p vortex-regress
macro_rules! matrix_case {
    ($fn_name:ident) => {
        #[test]
        fn $fn_name() {
            harness::run_case(&table(), stringify!($fn_name));
        }
    };
}

// CEP:WHAT Audits the declared matrix table against the 61.3 quota and
//        the 61.4.1 happy-path ceiling.
// CEP:WHY The file itself proves its quota; review does not have to.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort on any quota violation.
// CEP:ASSUMES The table above is complete.
// CEP:COST O(cases).
// CEP:EVIDENCE cargo test -p vortex-regress
#[test]
fn matrix_quota_audited() {
    let report = harness::audit_quota(&table());
    assert_eq!(report.total, harness::TEST_COUNT);
    assert!(report.happy <= harness::MAX_HAPPY);
}

// CEP:WHAT The 50 wrapper tests: one per registered case, machine-auditable.
// CEP:WHY 61.3 requires the class proof to be executable per case.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort in the dispatched case body.
// CEP:ASSUMES Wrapper names match table names.
// CEP:COST O(cases) lookup + case bodies.
// CEP:EVIDENCE cargo test -p vortex-regress
matrix_case!(regress_wiringgap_trigger_01_counts_len_drives_stage_count);
matrix_case!(regress_wiringgap_boundary_01_seed_only_no_added_families);
matrix_case!(regress_wiringgap_boundary_02_n_families_add_n_stages);
matrix_case!(regress_wiringgap_boundary_03_empty_counts_family_zero_stages);
matrix_case!(regress_wiringgap_boundary_04_unknown_ids_fallback_name);
matrix_case!(regress_wiringgap_boundary_05_duplicate_ids_preserved);
matrix_case!(regress_wiringgap_typesize_01_double_u32_max_totals_no_overflow);
matrix_case!(regress_wiringgap_typesize_02_stage_name_id_rewrites_consistency);
matrix_case!(regress_wiringgap_typesize_03_seeded_stages_equal_fresh_driver);
matrix_case!(regress_wiringgap_typesize_04_report_totals_match_stage_sums);
matrix_case!(regress_wiringgap_typesize_05_single_zero_count_stage);
matrix_case!(regress_wiringgap_typesize_06_mixed_width_counts);
matrix_case!(regress_wiringgap_typesize_07_scalar_aggregate_mapping);
matrix_case!(regress_wiringgap_typesize_08_five_unknown_id_stages);
matrix_case!(regress_wiringgap_typesize_09_pass_stats_ignores_non_scalar);
matrix_case!(regress_wiringgap_typesize_10_empty_vs_zero_counts_contrast);
matrix_case!(regress_wiringgap_context_01_add_order_determines_stage_order);
matrix_case!(regress_wiringgap_context_02_fresh_graph_rerun_determinism);
matrix_case!(regress_wiringgap_context_03_same_graph_rerun_mutates);
matrix_case!(regress_wiringgap_context_04_removal_unsupported_append_only);
matrix_case!(regress_wiringgap_context_05_interleaved_family_types);
matrix_case!(regress_wiringgap_context_06_empty_graph_zero_rewrites);
matrix_case!(regress_wiringgap_context_07_start_only_graph_zero_rewrites);
matrix_case!(regress_wiringgap_context_08_minimal_graph_zero_rewrites);
matrix_case!(regress_wiringgap_context_09_demo_pass_stats_folded_dead);
matrix_case!(regress_wiringgap_context_10_repeated_scalar_family_idempotent);
matrix_case!(regress_wiringgap_context_11_driver_reuse_deterministic);
matrix_case!(regress_wiringgap_context_12_family_names_reflect_add_order);
matrix_case!(regress_wiringgap_context_13_stage_micros_within_family_equal);
matrix_case!(regress_wiringgap_context_14_pipeline_intact_after_noop_family);
matrix_case!(regress_wiringgap_negative_01_double_add_same_family);
matrix_case!(regress_wiringgap_negative_02_zero_id_catalog);
matrix_case!(regress_wiringgap_negative_03_oversized_id_65535_max_rewrites);
matrix_case!(regress_wiringgap_negative_04_id_242_unseeded_fallback);
matrix_case!(regress_wiringgap_negative_05_empty_family_name);
matrix_case!(regress_wiringgap_negative_06_stats_after_noop_run);
matrix_case!(regress_wiringgap_negative_07_all_zero_counts_known_ids);
matrix_case!(regress_wiringgap_negative_08_counts_shorter_by_one);
matrix_case!(regress_wiringgap_negative_09_five_declared_one_wired);
matrix_case!(regress_wiringgap_negative_10_duplicate_u16_max_ids);
matrix_case!(regress_wiringgap_negative_11_mixed_known_unknown_ids);
matrix_case!(regress_wiringgap_negative_12_empty_name_empty_counts);
matrix_case!(regress_wiringgap_negative_13_add_family_mid_lifecycle);
matrix_case!(regress_wiringgap_negative_14_pass_stats_unknown_ids_only);
matrix_case!(regress_wiringgap_negative_15_unknown_ids_preserved);
matrix_case!(regress_wiringgap_negative_16_two_hundred_fallback_stages);
matrix_case!(regress_wiringgap_negative_17_zero_rewrites_mixed_ids);
matrix_case!(regress_wiringgap_negative_18_special_chars_family_name);
matrix_case!(regress_wiringgap_negative_19_double_add_max_rewrites_family);
matrix_case!(regress_wiringgap_negative_20_interleaved_corrupt_known_ids);
