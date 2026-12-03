// CEP:FILE crates/vortex-cli/src/pipeline_cmd.rs
// CEP:WHAT The `pipeline` subcommand and its three PassFamily adapters:
//        scalar-crate (vortex-passes-scalar items 2, 4, 8, 13, 14, 19,
//        20, 30, 41), loop-cfg (vortex-passes-loop cfg items 57, 59, 60),
//        and memory-alias (vortex-passes-memory items 175, 179), each
//        appended to vortex-passes-driver's Driver through add_family.
// CEP:WHY The driver crate stays import-free of the family crates by
//        contract (its CEP:ASSUMES wires families through
//        Driver::add_family); the CLI is the integrator, so the adapters
//        live here and one command proves the families compose.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE The command exits 1 when the shared demo graph fails
//        verification; every stage is total over any graph, so the
//        driver run itself cannot fail.
// CEP:ASSUMES vortex-passes-ipc is NOT wired: its whole-program entry
//        points take a Module table (e.g. perform_inline(&mut Module,
//        &CallSite)) and its plans cannot cross the family contract's
//        run(&mut Graph) -> Vec<usize>. The loop items 75-105 return
//        typed Result<_, LoopError> and are not faked into the
//        infallible trait either; only the cfg items fit. The memory
//        alias assignment is computed once, before any mutation, and
//        shared by reference with the forwarding stage.
// CEP:COST O(sum of stage costs) over the demo graph.
// CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
//! The `pipeline` subcommand: integrator wiring of the pass families.

use vortex_ir::Graph;
use vortex_passes_driver::{Driver, PassFamily, StageStat};
use vortex_passes_loop::cfg::{jump_threading, merge_blocks, remove_empty_blocks};
use vortex_passes_memory::{
    assign_graph, escape_facts_for_graph, lower_zero_cost_abstraction,
    store_to_load_forwarding, Level,
};
use vortex_passes_scalar::{
    common_subexpr_elim, constant_propagate, copy_propagate, eliminate_unreachable,
    flag_eliminate, fold_branches, peephole, redundant_load_elim, reassociate, CseMode,
    CopyMode, PropMode, RleMode,
};

/// Report labels for every catalogue id the wired pipeline can emit;
/// parallel to the driver's SEEDED_STAGES for the seeded ids.
const STAGE_LABELS: [(&str, u16); 19] = [
    ("fold", 1),
    ("constant_prop", 2),
    ("copy_prop", 4),
    ("algebraic", 10),
    ("bitwise", 22),
    ("DCE", 6),
    ("GVN", 25),
    ("CSE", 8),
    ("peephole", 13),
    ("fold_branches", 14),
    ("reassociate", 19),
    ("flag_eliminate", 20),
    ("RLE", 30),
    ("elim_unreachable", 41),
    ("merge_blocks", 57),
    ("remove_empty_blocks", 59),
    ("jump_threading", 60),
    ("lower_zca", 175),
    ("stl_forward", 179),
];

/// The scalar-crate family: vortex-passes-scalar items 2, 4, 8, 13, 14,
/// 19, 20, 30, 41 in stage order.
#[derive(Debug, Default, Clone, Copy)]
struct ScalarCrateFamily;

impl PassFamily for ScalarCrateFamily {
    // CEP:WHAT Returns the scalar-crate family name.
    // CEP:WHY The report groups stages by family.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
    fn name(&self) -> &'static str {
        "scalar-crate"
    }

    // CEP:WHAT Returns the family's catalogue ids.
    // CEP:WHY The audit cross-checks stages against the ledger.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The ids are parallel to run()'s per-stage count order.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
    fn catalog_ids(&self) -> &'static [u16] {
        &[2, 4, 8, 13, 14, 19, 20, 30, 41]
    }

    // CEP:WHAT Runs constant propagation (Full), copy propagation
    //          (Global), CSE (Full), peephole, branch folding,
    //          reassociation, flag elimination, redundant load
    //          elimination (Local), and unreachable elimination, in
    //          catalogue order (cheap rewrites before structural ones).
    // CEP:WHY The catalogue orders value rewrites ahead of control and
    //          memory stages so each stage sees a normalized graph.
    // CEP:STATUS complete
    // CEP:FAILURE Every stage is effect-preserving and total; counts are
    //            the passes' own rewrite counters.
    // CEP:ASSUMES The graph passed verification before the run.
    // CEP:COST O(sum of stage costs).
    // CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
    fn run(&self, graph: &mut Graph) -> Vec<usize> {
        vec![
            constant_propagate(graph, PropMode::Full),   // item 2
            copy_propagate(graph, CopyMode::Global),     // item 4
            common_subexpr_elim(graph, CseMode::Full),   // item 8
            peephole(graph),                             // item 13
            fold_branches(graph),                        // item 14
            reassociate(graph),                          // item 19
            flag_eliminate(graph),                       // item 20
            redundant_load_elim(graph, RleMode::Local),  // item 30
            eliminate_unreachable(graph),                // item 41
        ]
    }
}

/// The loop-cfg family: vortex-passes-loop cfg items 57, 59, 60.
#[derive(Debug, Default, Clone, Copy)]
struct LoopCfgFamily;

impl PassFamily for LoopCfgFamily {
    // CEP:WHAT Returns the loop-cfg family name.
    // CEP:WHY The report groups stages by family.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
    fn name(&self) -> &'static str {
        "loop-cfg"
    }

    // CEP:WHAT Returns the family's catalogue ids.
    // CEP:WHY The audit cross-checks stages against the ledger.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The ids are parallel to run()'s per-stage count order.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
    fn catalog_ids(&self) -> &'static [u16] {
        &[57, 59, 60]
    }

    // CEP:WHAT Runs block merging, empty block removal, and jump
    //          threading with min_benefit 1 (a branch must actually be
    //          eliminated), in catalogue order.
    // CEP:WHY CFG cleanup runs after value rewrites created the final
    //          control shape.
    // CEP:STATUS complete
    // CEP:FAILURE Each pass returns 0 on graphs whose CFG it cannot
    //            build; counts are the passes' own rewrite counters.
    // CEP:ASSUMES The graph passed verification before the run.
    // CEP:COST O(sum of stage costs).
    // CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
    fn run(&self, graph: &mut Graph) -> Vec<usize> {
        vec![
            merge_blocks(graph),          // item 57
            remove_empty_blocks(graph),   // item 59
            jump_threading(graph, 1),     // item 60
        ]
    }
}

/// The memory-alias family: vortex-passes-memory items 175 and 179.
#[derive(Debug, Default, Clone, Copy)]
struct MemoryAliasFamily;

impl PassFamily for MemoryAliasFamily {
    // CEP:WHAT Returns the memory-alias family name.
    // CEP:WHY The report groups stages by family.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
    fn name(&self) -> &'static str {
        "memory-alias"
    }

    // CEP:WHAT Returns the family's catalogue ids.
    // CEP:WHY The audit cross-checks stages against the ledger.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The ids are parallel to run()'s per-stage count order.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
    fn catalog_ids(&self) -> &'static [u16] {
        &[175, 179]
    }

    // CEP:WHAT Computes the escape facts and the L0 alias assignment once
    //          before any mutation, then lowers zero-cost abstraction
    //          shims and promotes forwarded loads, sharing the
    //          pre-mutation assignment with the forwarding stage.
    // CEP:WHY The alias assignment must describe the graph the facts
    //          were computed on; mutating first would invalidate it.
    // CEP:STATUS complete
    // CEP:FAILURE Both stages are total and report their own counters.
    // CEP:ASSUMES The graph passed verification before the run; the
    //            assignment stays valid for the forwarding stage's
    //            conservative contract.
    // CEP:COST O(sum of stage costs).
    // CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
    fn run(&self, graph: &mut Graph) -> Vec<usize> {
        let escape = escape_facts_for_graph(graph);
        let assignment = assign_graph(graph, Level::L0, &escape);
        vec![
            lower_zero_cost_abstraction(graph),           // item 175
            store_to_load_forwarding(graph, &assignment), // item 179
        ]
    }
}

// CEP:WHAT Maps a stage's catalogue id to its report label.
// CEP:WHY The driver names only the seeded stages; family stages get
//        their labels from this table so the report stays readable.
// CEP:STATUS complete
// CEP:FAILURE Unknown ids fall back to the driver's stage name.
// CEP:ASSUMES STAGE_LABELS covers every id the wired families emit.
// CEP:COST O(table).
// CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
fn stage_label(stat: &StageStat) -> &'static str {
    STAGE_LABELS
        .iter()
        .find(|(_, id)| *id == stat.catalog_id)
        .map(|(label, _)| *label)
        .unwrap_or(stat.name)
}

// CEP:WHAT Runs the pipeline driver over the shared demo graph with the
//        three wired families and prints the family list, the per-stage
//        report, and the totals.
// CEP:WHY CI and the audit need one command proving the families
//        compose through Driver::add_family without the driver crate
//        importing them.
// CEP:STATUS complete
// CEP:FAILURE Exits 1 when the demo graph fails verification; the
//        driver run itself cannot fail.
// CEP:ASSUMES The demo graph passes vortex_ir::verify before the run.
// CEP:ID: CS-a31
// CEP:COST O(sum of stage costs).
// CEP:EVIDENCE cargo run -p vortex-cli -- pipeline
pub fn cmd_pipeline(_args: &[String]) -> i32 {
    let (mut graph, _) = crate::build_demo_graph();
    if vortex_ir::verify(&graph).is_err() {
        eprintln!("graph invalid");
        return 1;
    }
    let mut driver = Driver::new();
    driver.add_family(Box::new(ScalarCrateFamily));
    driver.add_family(Box::new(LoopCfgFamily));
    driver.add_family(Box::new(MemoryAliasFamily));
    println!("families: {}", driver.family_names().join(", "));
    let report = driver.run(&mut graph);
    for s in &report.stages {
        println!(
            "  {:<20} item {:>3}  rewrites {}",
            stage_label(s),
            s.catalog_id,
            s.rewrites
        );
    }
    println!(
        "{} stages, {} rewrites, {} us",
        report.stages.len(),
        report.total_rewrites(),
        report.total_micros()
    );
    0
}
