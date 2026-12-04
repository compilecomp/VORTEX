// CEP:FILE crates/vortex-regress/tests/wiring_ctx/mod.rs
// CEP:WHAT Matrix B (BUG-2 wiring) context-bucket bodies: the 14 context
//        case functions dispatched by the audited table() in
//        tests/wiring_matrix.rs (included there via `mod wiring_ctx;`).
//        Bodies are moved verbatim with their full CEP blocks to keep
//        tests/wiring_matrix.rs inside the CEP-2 atomic-file limit
//        (62.5.1); no assertion is changed.
// CEP:WHY 62.5.3 file topology: a 50-case matrix with full per-case CEP
//        comment discipline exceeds one CEP-2 file; the case table and
//        the wrapper tail stay with the matrix so the quota audit remains
//        machine-checkable, and the body home is one mod hop away.
// CEP:CLASS CEP-2 (Test Harness)
// CEP:STATUS complete
// CEP:FAILURE Assertion abort in a dispatched case body, exactly as
//        before the move (only the file boundary changed).
// CEP:ASSUMES Case function names match the registered names in the
//        matrix table; the root-local helpers fixed() and stage_triples()
//        stay in tests/wiring_matrix.rs and are reached via `crate::`.
// CEP:COST O(graph + stages) per case; identical to the pre-split cost.
// CEP:EVIDENCE cargo test -p vortex-regress
//! Context-bucket case bodies for the BUG-2 wiring matrix.

use vortex_passes_driver::{Driver, ScalarFamily};

use vortex_regress::harness::{self, EmptyFamily, ShortCountsFamily};

use crate::{fixed, stage_triples};

// Context (14)

// CEP:WHAT Two drivers differing only in add order produce stage id
//        sequences that follow their own add order.
// CEP:WHY Family order is an integrator policy decision.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(2 * graph).
// CEP:EVIDENCE cargo test -p vortex-regress
// CEP:ID: JIT-a454
pub(crate) fn add_order_determines_stage_order() {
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
pub(crate) fn fresh_graph_rerun_determinism() {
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
pub(crate) fn same_graph_rerun_mutates() {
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
pub(crate) fn removal_unsupported_append_only() {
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
pub(crate) fn interleaved_family_types() {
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
pub(crate) fn empty_graph_zero_rewrites() {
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
pub(crate) fn start_only_graph_zero_rewrites() {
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
pub(crate) fn minimal_graph_zero_rewrites() {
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
pub(crate) fn demo_pass_stats_folded_dead() {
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
// CEP:ID: JIT-a455
pub(crate) fn repeated_scalar_family_idempotent() {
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
pub(crate) fn driver_reuse_deterministic() {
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
pub(crate) fn family_names_reflect_add_order() {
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
pub(crate) fn stage_micros_within_family_equal() {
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
// CEP:ID: JIT-a456
pub(crate) fn pipeline_intact_after_noop_family() {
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
