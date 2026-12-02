// CEP:FILE crates/vortex-bench/src/opt.rs
// CEP:WHAT Backend bench: the vortex-opt scalar pass pipeline over a
//        synthetic sea-of-nodes function graph with foldable constants,
//        algebraic identities, and dead nodes.
// CEP:WHY The pipeline is the optimizing tier's front door; its cost on
//        a mid-size function graph is the backend's headline number.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Pass counters of zero in the row checksum expose a
//        pipeline that stopped doing work.
// CEP:ASSUMES The synthetic graph is valid IR accepted by the builder.
// CEP:COST O(|IR|) per pipeline run.
// CEP:EVIDENCE cargo run -q -p vortex-bench

//! OPT bench module.

use crate::{measure, Row};
use vortex_ir::{Builder, EffectSet, FpSet, Node, Op, Type};
use vortex_opt::passes::run_pipeline;

/// Chains of foldable arithmetic in the synthetic function graph.
const CHAINS: usize = 128;

/// Builds the synthetic function graph.
// CEP:WHAT Constructs a foldable arithmetic graph of about 650 nodes.
// CEP:WHY Constants feeding adds fold, subtraction of zero and multiply
//        by one simplify, and per-chain dead constants feed the DCE.
// CEP:STATUS complete
// CEP:FAILURE Panics on builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(CHAINS).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a04
fn synth_graph() -> Builder {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let zero = b.pure(Op::ConstInt(0), Type::Int64, vec![]);
    let one = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let mut acc = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
    for i in 0..CHAINS {
        let a = b.pure(
            Op::ConstInt(i64::from(i32::try_from(i).unwrap_or(0)) % 17),
            Type::Int64,
            vec![],
        );
        let c = b.pure(
            Op::ConstInt(i64::from(i32::try_from(i).unwrap_or(0)) % 5 + 1),
            Type::Int64,
            vec![],
        );
        let add = b.pure(Op::IAdd, Type::Int64, vec![a, c]);
        acc = b.pure(Op::IAdd, Type::Int64, vec![acc, add]);
        let sub = b.pure(Op::ISub, Type::Int64, vec![acc, zero]);
        acc = b.pure(Op::IMul, Type::Int64, vec![sub, one]);
        let dead = b.pure(Op::ConstInt(9), Type::Int64, vec![]);
        let _ = dead;
    }
    let ret = b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![acc],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    b
}

/// Runs the OPT bench and appends its row.
// CEP:WHAT Measures the scalar pass pipeline on a fresh graph clone.
// CEP:WHY The pipeline mutates the graph, so every sample clones the
//        template untimed and times only run_pipeline.
// CEP:STATUS complete
// CEP:FAILURE All-zero pass counters collapse the row checksum.
// CEP:ASSUMES The pipeline is deterministic on the fixed graph.
// CEP:COST O(samples x iters x |IR|).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a13
pub fn run(rows: &mut Vec<Row>) {
    let template = synth_graph();
    let probe = {
        let mut g = template.graph.clone();
        run_pipeline(&mut g)
    };
    let note = format!(
        "nodes: {}, folded: {}, algebraic: {}, dead: {}",
        template.graph.len(),
        probe.folded,
        probe.algebraic,
        probe.dead
    );
    let row = measure("opt/scalar_pipeline", &note, 2, 11, 2, move || {
        let mut g = template.graph.clone();
        let stats = run_pipeline(&mut g);
        crate::widen(stats.folded)
            .wrapping_mul(4)
            .wrapping_add(crate::widen(stats.algebraic).wrapping_mul(2))
            .wrapping_add(crate::widen(stats.dead))
    });
    rows.push(row);
}
