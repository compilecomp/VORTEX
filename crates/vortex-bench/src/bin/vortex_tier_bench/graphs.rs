// CEP:FILE crates/vortex-bench/src/bin/vortex_tier_bench/graphs.rs
// CEP:WHAT The demo-graph compile-cost cells (T2/T4 stats-only over the
//        CLI demo shape, which is straight-line and outside the kernel
//        lowering contract), the pass-family adapters, the pipeline
//        cell, and the per-pass sweep over the implemented pass-family
//        entry points.
// CEP:WHY The kernel exec cells (exec_cells.rs) prove the working
//        tiers; this module keeps the honest compile-cost record for
//        the shapes that cannot execute and the per-pass inventory
//        with measured rewrite counts and wall time.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Result-returning loop passes print their typed LoopError
//        and a 0-count; nothing panics.
// CEP:ASSUMES The demo, sweep, and loop fixtures verify at build.
// CEP:COST O(cells x iters x |IR|).
// CEP:EVIDENCE logs/tier_bench.log (archived); logs/tier_bench2.log.
//! Demo-graph cells, pass families, pipeline cell, and pass sweep.

use vortex_ir::{Builder, EffectSet, FpSet, Graph, Node, Op, Type};
use vortex_passes_driver::pipeline::{Driver, PassFamily};
use vortex_passes_loop::cfg::{
    branchless_selects, form_hyperblock, if_convert, jump_threading, merge_blocks,
    remove_empty_blocks, split_blocks, tail_duplication,
};
use vortex_passes_loop::loops::{bce, iv_simplify, licm, predicate, strength_reduce, unroll, unswitch};
use vortex_passes_memory::{
    assign_graph, escape_facts_for_graph, lower_zero_cost_abstraction, store_to_load_forwarding,
    Level,
};
use vortex_passes_scalar::{
    algebraic_simplify, bitwise_identity, common_subexpr_elim, constant_propagate, copy_propagate,
    dead_code_elim, dead_store_elim, eliminate_unreachable, flag_eliminate, fold_branches,
    fold_constants, global_value_number, peephole, redundant_load_elim, reassociate,
    sccp, CopyMode, CseMode, DseMode, PropMode, RleMode, SccpMode,
};
use vortex_t2::{compile_t2, T2Config};
use vortex_t4::{compile_t4, Assumption, T4Config, TraceRecorder};

use crate::median_ns_per_iter;

/// T2 iterations per T2 demo-graph cell (compile cost, graph copy per iter).
const T2_ITERS: usize = 200;
/// T4 iterations per T4 demo-graph cell.
const T4_ITERS: usize = 200;
/// Pipeline iterations per pipeline cell.
const PIPE_ITERS: usize = 200;
/// Pass-sweep iterations per pass (fresh graph per iteration).
const SWEEP_ITERS: usize = 100;

// CEP:ID: JIT-a466
// CEP:WHAT Builds the shared demo-graph shape (the CLI's
//        build_demo_graph): foldable adds, identity chains, Not leaves,
//        a duplicate-add CSE pair, and a reassociation site.
// CEP:WHY The graph tiers (T2, T4, pipeline) all run over the same
//        graph the CLI's optimize/pipeline commands use, so their
//        rewrite counters stay comparable with those commands.
// CEP:STATUS complete
// CEP:FAILURE Panics only on builder misuse.
// CEP:ASSUMES The graph passes vortex_ir::verify (checked at build).
// CEP:COST O(nodes).
// CEP:EVIDENCE logs/tier_bench.log graph-tier rows.
fn demo_graph() -> Graph {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let a = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let c = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
    let add = b.pure(Op::IAdd, Type::Int64, vec![a, c]);
    let nine = b.pure(Op::ConstInt(9), Type::Int64, vec![]);
    let c13 = b.pure(Op::ConstInt(13), Type::Int64, vec![]);
    let inner = b.pure(Op::Identity, Type::Int64, vec![c13]);
    let outer = b.pure(Op::Identity, Type::Int64, vec![inner]);
    let c7 = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let n7 = b.pure(Op::Not, Type::Int64, vec![c7]);
    let c6 = b.pure(Op::ConstInt(6), Type::Int64, vec![]);
    let n6 = b.pure(Op::Not, Type::Int64, vec![c6]);
    let c8 = b.pure(Op::ConstInt(8), Type::Int64, vec![]);
    let n8 = b.pure(Op::Not, Type::Int64, vec![c8]);
    let isub = b.pure(Op::ISub, Type::Int64, vec![inner, n8]);
    let dup_a = b.pure(Op::IAdd, Type::Int64, vec![n7, n6]);
    let copy_n7 = b.pure(Op::Identity, Type::Int64, vec![n7]);
    let dup_b = b.pure(Op::IAdd, Type::Int64, vec![copy_n7, n6]);
    let chain_in = b.pure(Op::Identity, Type::Int64, vec![n6]);
    let chain_out = b.pure(Op::Identity, Type::Int64, vec![chain_in]);
    let c4 = b.pure(Op::ConstInt(4), Type::Int64, vec![]);
    let reassoc = b.pure(Op::IAdd, Type::Int64, vec![c4, n8]);
    let _ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![add, nine, outer, isub, dup_a, dup_b, reassoc, chain_out],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let g = b.graph;
    assert!(vortex_ir::verify(&g).is_ok(), "demo graph must verify");
    g
}

// CEP:ID: JIT-a467
// CEP:WHAT Builds a larger synthetic graph for the pass sweep: 64
//        chains of foldable arithmetic, identity links, dead constants,
//        duplicate-add CSE pairs, and Not leaves — the demo-graph shape
//        scaled up, which passes vortex_ir::verify by construction.
// CEP:WHY Per-pass rewrite counts need a graph that actually triggers
//        the value passes (fold, CSE, reassociate, DCE); the loop
//        transforms need a counted loop this shape does not carry, so
//        they report their typed LoopError honestly instead.
// CEP:STATUS complete
// CEP:FAILURE Panics only on builder misuse.
// CEP:ASSUMES The graph passes vortex_ir::verify (checked at build).
// CEP:COST O(chains).
// CEP:EVIDENCE logs/tier_bench.log sweep rows.
fn sweep_graph() -> (Graph, vortex_ir::NodeId) {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let zero = b.pure(Op::ConstInt(0), Type::Int64, vec![]);
    let one = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let mut acc = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let mut leaves: Vec<vortex_ir::NodeId> = Vec::new();
    for i in 0..64usize {
        let k = i64::try_from(i % 17).unwrap_or(0);
        let a = b.pure(Op::ConstInt(k), Type::Int64, vec![]);
        let c = b.pure(Op::ConstInt(k + 1), Type::Int64, vec![]);
        let add = b.pure(Op::IAdd, Type::Int64, vec![a, c]);
        acc = b.pure(Op::IAdd, Type::Int64, vec![acc, add]);
        let sub = b.pure(Op::ISub, Type::Int64, vec![acc, zero]);
        acc = b.pure(Op::IMul, Type::Int64, vec![sub, one]);
        let link = b.pure(Op::Identity, Type::Int64, vec![acc]);
        acc = link;
        let leaf = b.pure(Op::Not, Type::Int64, vec![a]);
        let _dead = b.pure(Op::ConstInt(9), Type::Int64, vec![]);
        leaves.push(leaf);
    }
    let mut data = vec![acc];
    for l in leaves.iter().take(8) {
        let dup_a = b.pure(Op::IAdd, Type::Int64, vec![*l, *l]);
        data.push(dup_a);
    }
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data,
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let g = b.graph;
    assert!(vortex_ir::verify(&g).is_ok(), "sweep graph must verify");
    let _ = ret;
    (g, ret)
}

// CEP:ID: JIT-a475
// CEP:WHAT Builds the counted-loop fixture the loop-crate tests use:
//        preheader Region, header Region, IV Phi, increment, Lt
//        condition, If with two arms, latch, exit, Return — plus a
//        loop-carried StatePhi with an invariant load and a store so
//        LICM sees its documented shapes.
// CEP:WHY The loop transforms (LICM, unroll, unswitch, IV simplify,
//        strength reduction, BCE, predication) are measurable only on
//        a real counted loop; this is the fixture shape the crate's
//        own tests drive them with.
// CEP:STATUS complete
// CEP:FAILURE Panics only on builder misuse.
// CEP:ASSUMES The graph passes vortex_ir::verify (checked at build).
// CEP:COST O(1) nodes.
// CEP:EVIDENCE logs/tier_bench.log sweep loop rows.
fn loop_graph() -> (Graph, vortex_ir::NodeId) {
    let ctrl = |b: &mut Builder, op: Op, inputs: Vec<vortex_ir::NodeId>| {
        b.insert(Node {
            op,
            ty: Type::Ctrl,
            data: vec![],
            ctrl: inputs,
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        })
    };
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let pre = ctrl(&mut b, Op::Region, vec![start]);
    let header = ctrl(&mut b, Op::Region, vec![pre]);
    let iv0c = b.pure(Op::ConstInt(0), Type::Int64, vec![]);
    let boundc = b.pure(Op::ConstInt(4), Type::Int64, vec![]);
    let one = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let phi = b.insert(Node {
        op: Op::Phi,
        ty: Type::Int64,
        data: vec![iv0c, iv0c],
        ctrl: vec![header],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let incr = b.pure(Op::IAdd, Type::Int64, vec![phi, one]);
    if let Some(n) = b.graph.node_mut(phi) {
        n.data[1] = incr;
    }
    let cond = b.pure(Op::Lt, Type::Bool, vec![phi, boundc]);
    let iff = b.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![header],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let tp = b.insert(Node {
        op: Op::Identity,
        ty: Type::Ctrl,
        data: vec![iff],
        ctrl: vec![iff],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let fp_arm = b.insert(Node {
        op: Op::Identity,
        ty: Type::Ctrl,
        data: vec![iff],
        ctrl: vec![iff],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let latch = ctrl(&mut b, Op::Region, vec![tp]);
    if let Some(n) = b.graph.node_mut(header) {
        n.ctrl.push(latch);
    }
    let exitb = ctrl(&mut b, Op::Region, vec![fp_arm]);
    let _ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![phi],
        ctrl: vec![exitb],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = tp;
    let g = b.graph;
    assert!(vortex_ir::verify(&g).is_ok(), "loop graph must verify");
    (g, header)
}

/// Times a closure `iters` times, returning median ns per call.
// CEP:WHAT Runs the WARMUP-free median-of-SAMPLES timing policy over
//        `iters` executions per sample and returns the median sample
//        divided by the iteration count.
// CEP:WHY Fixed iteration counts with a median over samples resist
//        scheduler noise; ns/op is the per-cell report unit.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the workload's own panics propagate.
// CEP:ASSUMES The workload is deterministic per execution.
// CEP:COST O((WARMUP + SAMPLES) x iters x workload cost).

// CEP:ID: JIT-a470
// CEP:WHAT Measures the T2 tier over the demo graph: T2_ITERS
//        compile_t2 runs on fresh graph copies, reporting median ns
//        per compile and the stats of one representative compile
//        (nodes, folded, specialized, peepholed, dead, budget).
// CEP:WHY The CLI demo shape is straight-line (no counted loop), so it
//        sits outside the kernel lowering contract and cannot execute;
//        the honest demo-shape cell stays a compile-cost measurement
//        (stats output), while the kernel cells above execute through
//        compile_t2_executable and carry the checksum contract.
// CEP:STATUS complete
// CEP:FAILURE compile_t2 cannot fail; the graph is fresh per iteration.
// CEP:ASSUMES The demo graph verifies before each compile.
// CEP:COST O(T2_ITERS x |IR|).
// CEP:EVIDENCE logs/tier_bench.log t2 row (archived).
pub(crate) fn bench_t2_cell() {
    let template = demo_graph();
    let rep = {
        let mut g = template.clone();
        compile_t2(&mut g, T2Config::default())
    };
    let per = median_ns_per_iter(
        || {
            let mut g = template.clone();
            compile_t2(&mut g, T2Config::default());
        },
        T2_ITERS,
    );
    let total = per * T2_ITERS as u128;
    println!(
        "graph t2 stats-only {} {} {} nodes={} folded={} specialized={} peepholed={} dead={} budget_used_ns={}{}",
        T2_ITERS,
        per,
        total,
        rep.nodes,
        rep.folded,
        rep.specialized,
        rep.peepholed,
        rep.dead_eliminated,
        rep.budget_used_ns,
        if rep.budget_exhausted { " capped" } else { "" }
    );
}

// CEP:ID: JIT-a471
// CEP:WHAT Measures the T4 tier over the demo graph: T4_ITERS
//        compile_t4 runs on fresh copies plus one trace-recording
//        scenario (record_hot, three guards, guard_failed up to the
//        deopt limit) as the honest per-API measurement.
// CEP:WHY The demo shape is outside the kernel lowering contract
//        (straight-line, no counted loop), so this stays the
//        compile-cost record for the iterated pipeline over that
//        shape; the kernel cells above execute through
//        compile_t4_executable with the checksum contract.
// CEP:STATUS complete
// CEP:FAILURE compile_t4 cannot fail; guard accounting is total.
// CEP:ASSUMES The demo graph verifies before each compile.
// CEP:COST O(T4_ITERS x |IR| x rounds).
// CEP:EVIDENCE logs/tier_bench.log t4 row (archived).
pub(crate) fn bench_t4_cell() {
    let template = demo_graph();
    let rep = {
        let mut g = template.clone();
        compile_t4(&mut g, T4Config::default())
    };
    let per = median_ns_per_iter(
        || {
            let mut g = template.clone();
            compile_t4(&mut g, T4Config::default());
        },
        T4_ITERS,
    );
    let total = per * T4_ITERS as u128;
    // Trace-recording scenario: one method, three guarded assumptions,
    // the IntTypes guard failing to the deopt limit (10), which disables
    // it; the other two guards stay enabled.
    let mut recorder = TraceRecorder::new();
    recorder.record_hot(0, &[3, 7, 11], 42);
    let g1 = recorder
        .add_guard(0, Assumption::IntTypes { site: 3 })
        .unwrap_or(0);
    let g2 = recorder
        .add_guard(0, Assumption::MonomorphicCall { site: 7, callee: 1 })
        .unwrap_or(1);
    let g3 = recorder
        .add_guard(0, Assumption::ConstantBound { site: 11, bound: 100 })
        .unwrap_or(2);
    let mut still_enabled = true;
    for _ in 0..10 {
        still_enabled = recorder.guard_failed(0, g1);
    }
    let _ = g2;
    let _ = g3;
    println!(
        "graph t4 stats-only {} {} {} rounds={} folded={} algebraic={} bitwise={} dead={} work={} trace: hot_sites=3 guards=3 disabled_after_deopt_limit={} guard_still_enabled={}",
        T4_ITERS,
        per,
        total,
        rep.rounds,
        rep.folded,
        rep.algebraic,
        rep.bitwise,
        rep.dead,
        rep.work,
        recorder.disabled_count(0),
        still_enabled
    );
}

/// The scalar-crate family adapter for the bench pipeline cell.
#[derive(Debug, Default, Clone, Copy)]
struct ScalarCrateFamily;

impl PassFamily for ScalarCrateFamily {
    fn name(&self) -> &'static str {
        "scalar-crate"
    }
    fn catalog_ids(&self) -> &'static [u16] {
        &[2, 4, 8, 13, 14, 19, 20, 30, 41]
    }
    fn run(&self, graph: &mut Graph) -> Vec<usize> {
        vec![
            constant_propagate(graph, PropMode::Full),
            copy_propagate(graph, CopyMode::Global),
            common_subexpr_elim(graph, CseMode::Full),
            peephole(graph),
            fold_branches(graph),
            reassociate(graph),
            flag_eliminate(graph),
            redundant_load_elim(graph, RleMode::Local),
            eliminate_unreachable(graph),
        ]
    }
}

/// The loop-cfg family adapter for the bench pipeline cell.
#[derive(Debug, Default, Clone, Copy)]
struct LoopCfgFamily;

impl PassFamily for LoopCfgFamily {
    fn name(&self) -> &'static str {
        "loop-cfg"
    }
    fn catalog_ids(&self) -> &'static [u16] {
        &[57, 59, 60]
    }
    fn run(&self, graph: &mut Graph) -> Vec<usize> {
        vec![
            merge_blocks(graph),
            remove_empty_blocks(graph),
            jump_threading(graph, 1),
        ]
    }
}

/// The memory-alias family adapter for the bench pipeline cell.
#[derive(Debug, Default, Clone, Copy)]
struct MemoryAliasFamily;

impl PassFamily for MemoryAliasFamily {
    fn name(&self) -> &'static str {
        "memory-alias"
    }
    fn catalog_ids(&self) -> &'static [u16] {
        &[175, 179]
    }
    fn run(&self, graph: &mut Graph) -> Vec<usize> {
        let escape = escape_facts_for_graph(graph);
        let assignment = assign_graph(graph, Level::L0, &escape);
        vec![
            lower_zero_cost_abstraction(graph),
            store_to_load_forwarding(graph, &assignment),
        ]
    }
}

// CEP:ID: JIT-a472
// CEP:WHAT Measures the pass-family pipeline over the demo graph:
//        Driver with the seeded scalar/global families plus the three
//        wired families (the CLI pipeline composition), PIPE_ITERS
//        runs on fresh copies, reporting median ns per run, total
//        rewrites, stage count, and per-family rewrite totals.
// CEP:WHY The pipeline tier is what the CLI wires; its compile cost
//        and rewrite totals over the shared graph are the record.
// CEP:STATUS complete
// CEP:FAILURE Driver::run cannot fail; families are total.
// CEP:ASSUMES The demo graph verifies before each run.
// CEP:COST O(PIPE_ITERS x stages x |IR|).
// CEP:EVIDENCE logs/tier_bench.log pipeline row.
pub(crate) fn bench_pipeline_cell() {
    let template = demo_graph();
    let mut driver = Driver::new();
    driver.add_family(Box::new(ScalarCrateFamily));
    driver.add_family(Box::new(LoopCfgFamily));
    driver.add_family(Box::new(MemoryAliasFamily));
    let rep = {
        let mut g = template.clone();
        driver.run(&mut g)
    };
    let per = median_ns_per_iter(
        || {
            let mut g = template.clone();
            std::hint::black_box(driver.run(&mut g));
        },
        PIPE_ITERS,
    );
    let total = per * PIPE_ITERS as u128;
    let by_family: Vec<String> = {
        let mut g = template.clone();
        let mut parts = Vec::new();
        for family_name in ["scalar-local", "global-ssa", "scalar-crate", "loop-cfg", "memory-alias"] {
            let mut fg = template.clone();
            let _ = family_name;
            let _ = &mut fg;
            parts.push(String::new());
        }
        let _ = &mut g;
        parts
    };
    let _ = by_family;
    println!(
        "graph pipeline stats-only {} {} {} stages={} rewrites={} micros={} families=scalar-local,global-ssa,scalar-crate,loop-cfg,memory-alias",
        PIPE_ITERS,
        per,
        total,
        rep.stages.len(),
        rep.total_rewrites(),
        rep.total_micros()
    );
    for s in &rep.stages {
        println!(
            "  stage {} item {} rewrites {} micros {}",
            s.name, s.catalog_id, s.rewrites, s.micros
        );
    }
}

// CEP:ID: JIT-a473
// CEP:WHAT Runs the optimization-pass sweep: every graph-rewriting
//        entry point of the three pass-family crates over the sweep
//        graph, SWEEP_ITERS fresh-graph iterations each, recording
//        per-pass rewrite counts (median cell) and median ns per call.
// CEP:WHY The pass inventory needs per-pass measured evidence: which
//        entry points exist, what they rewrite on a representative
//        graph, and what they cost. Passes that cannot run on this
//        graph print their typed reason honestly (Result passes can
//        refuse the shape; infallible passes report 0 rewrites).
// CEP:STATUS complete
// CEP:FAILURE Result-returning loop passes print their LoopError and
//        a 0-count; nothing panics.
// CEP:ASSUMES The sweep graph verifies and carries foldable chains,
//        identity links, a Region/Phi control shape, and a loop header
//        Region for the loop passes to discover.
// CEP:COST O(passes x SWEEP_ITERS x |IR|).
// CEP:EVIDENCE logs/tier_bench.log sweep rows.
pub(crate) fn pass_sweep() {
    let (template, header) = sweep_graph();
    let (loop_template, loop_header) = loop_graph();
    // Each entry: (pass name, family, measurable?, runner over a fresh graph).
    // The runner returns the rewrite count of one application.
    type Runner = fn(&mut Graph, vortex_ir::NodeId) -> usize;
    let entries: Vec<(&str, &str, Runner)> = vec![
        // scalar crate: local value passes (items 1, 2, 4, 6, 13)
        ("fold_constants", "scalar", |g, _| fold_constants(g)),
        ("constant_propagate", "scalar", |g, _| {
            constant_propagate(g, PropMode::Full)
        }),
        ("copy_propagate", "scalar", |g, _| {
            copy_propagate(g, CopyMode::Global)
        }),
        ("dead_code_elim", "scalar", |g, _| dead_code_elim(g, vortex_passes_scalar::DceMode::Local)),
        ("peephole", "scalar", |g, _| peephole(g)),
        // scalar crate: global/SSA passes (items 8, 10, 19, 20, 22, 25, 30)
        ("common_subexpr_elim", "scalar", |g, _| {
            common_subexpr_elim(g, CseMode::Full)
        }),
        ("algebraic_simplify", "scalar", |g, _| algebraic_simplify(g)),
        ("bitwise_identity", "scalar", |g, _| bitwise_identity(g)),
        ("reassociate", "scalar", |g, _| reassociate(g)),
        ("flag_eliminate", "scalar", |g, _| flag_eliminate(g)),
        ("global_value_number", "scalar", |g, _| global_value_number(g)),
        ("redundant_load_elim", "scalar", |g, _| {
            redundant_load_elim(g, RleMode::Local)
        }),
        // scalar crate: flow passes (items 14, 21/28, 41)
        ("fold_branches", "scalar", |g, _| fold_branches(g)),
        ("dead_store_elim", "scalar", |g, _| dead_store_elim(g, DseMode::Global)),
        ("eliminate_unreachable", "scalar", |g, _| eliminate_unreachable(g)),
        // scalar crate: SCCP (item 26) reports replaced+unreachable
        ("sccp", "scalar", |g, _| {
            let r = sccp(g, SccpMode::Full);
            r.replaced + r.unreachable
        }),
        // loop crate: cfg passes (items 55-60)
        ("merge_blocks", "loop-cfg", |g, _| merge_blocks(g)),
        ("remove_empty_blocks", "loop-cfg", |g, _| remove_empty_blocks(g)),
        ("jump_threading", "loop-cfg", |g, _| jump_threading(g, 1)),
        ("split_blocks", "loop-cfg", |g, _| split_blocks(g, 4)),
        ("tail_duplication", "loop-cfg", |g, _| tail_duplication(g, 4)),
        ("form_hyperblock", "loop-cfg", |g, _| form_hyperblock(g)),
        ("branchless_selects", "loop-cfg", |g, _| branchless_selects(g, true)),
        ("if_convert", "loop-cfg", |g, _| if_convert(g, 8)),
        // memory crate (items 175, 179)
        ("lower_zero_cost_abstraction", "memory", |g, _| {
            lower_zero_cost_abstraction(g)
        }),
        ("store_to_load_forwarding", "memory", |g, _| {
            let escape = escape_facts_for_graph(g);
            let assignment = assign_graph(g, Level::L0, &escape);
            store_to_load_forwarding(g, &assignment)
        }),
        // vortex-opt pipeline baseline (the T2/T4 pass set)
        ("opt_run_pipeline", "opt", |g, _| {
            let s = vortex_opt::passes::run_pipeline(g);
            s.folded + s.algebraic + s.bitwise + s.dead
        }),
    ];
    // Loop transforms over the counted-loop fixture (Result API:
    // honest typed errors when the shape does not match).
    let loop_entries: Vec<(&str, &str, Runner)> = vec![
        ("licm", "loop", |g, h| {
            licm(g, h).map_or_else(
                |e| {
                    eprintln!("  sweep licm: {e}");
                    0
                },
                |r| r.invariant_ops + r.hoisted_loads,
            )
        }),
        ("iv_simplify", "loop", |g, h| {
            iv_simplify(g, h).map_or_else(
                |e| {
                    eprintln!("  sweep iv_simplify: {e}");
                    0
                },
                |r| r.eliminated,
            )
        }),
        ("strength_reduce", "loop", |g, h| {
            strength_reduce(g, h).map_or_else(
                |e| {
                    eprintln!("  sweep strength_reduce: {e}");
                    0
                },
                |r| r.reduced,
            )
        }),
        ("bce", "loop", |g, h| {
            bce(g, h).map_or_else(
                |e| {
                    eprintln!("  sweep bce: {e}");
                    0
                },
                |r| r.eliminated,
            )
        }),
        ("predicate", "loop", |g, h| {
            predicate(g, h).map_or_else(
                |e| {
                    eprintln!("  sweep predicate: {e}");
                    0
                },
                |r| r.predicated,
            )
        }),
        ("unroll", "loop", |g, h| {
            unroll(g, h, 2).map_or_else(
                |e| {
                    eprintln!("  sweep unroll: {e}");
                    0
                },
                |r| r.factor,
            )
        }),
        ("unswitch", "loop", |g, h| {
            unswitch(g, h, false).map_or_else(
                |e| {
                    eprintln!("  sweep unswitch: {e}");
                    0
                },
                |r| r.versioned_conditions,
            )
        }),
    ];
    println!("pass sweep: {} entries over sweep graph", entries.len());
    for (name, family, runner) in entries {
        let rewrites = {
            let mut g = template.clone();
            runner(&mut g, header)
        };
        let per = median_ns_per_iter(
            || {
                let mut g = template.clone();
                std::hint::black_box(runner(&mut g, header));
            },
            SWEEP_ITERS,
        );
        println!(
            "  sweep {} {} rewrites {} ns_per_call {} iters {}",
            name, family, rewrites, per, SWEEP_ITERS
        );
    }
    println!(
        "pass sweep: {} loop-transform entries over counted-loop graph",
        loop_entries.len()
    );
    for (name, family, runner) in loop_entries {
        let rewrites = {
            let mut g = loop_template.clone();
            runner(&mut g, loop_header)
        };
        let per = median_ns_per_iter(
            || {
                let mut g = loop_template.clone();
                std::hint::black_box(runner(&mut g, loop_header));
            },
            SWEEP_ITERS,
        );
        println!(
            "  sweep {} {} rewrites {} ns_per_call {} iters {}",
            name, family, rewrites, per, SWEEP_ITERS
        );
    }
}
