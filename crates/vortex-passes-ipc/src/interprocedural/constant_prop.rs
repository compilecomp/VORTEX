// CEP:FILE crates/vortex-passes-ipc/src/interprocedural/constant_prop.rs
// CEP:WHAT Interprocedural constant propagation: the per-formal
//        parameter lattice, the bounded fixpoint over call-site
//        actuals, and the specialization-enabling subset (catalogue
//        items 123 and 124).
// CEP:WHY Constants across calls feed cloning, evaluation, and dead
//        code removal (catalogues 123, 124); the lattice is the
//        contract every consumer shares.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Conflicting constants collapse to Top, which absorbs
//        further observations and never rises back to a constant; an
//        unobserved cell is the Unknown bottom, not a conflict. The
//        sweep is bounded and deterministic.
// CEP:ASSUMES Actual evaluation walks ConstInt, the pure integer ops,
//        and TupleExtract formal reads only.
// CEP:COST O(rounds * sites * args), rounds = 2 * functions + 2.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Interprocedural constant propagation (catalogue items 123-124).

use crate::interprocedural::callgraph::Module;
use crate::loop_analysis::const_int_of;
use std::collections::{BTreeMap, BTreeSet};
use vortex_ir::Op;

/// Extra fixpoint sweeps beyond one pass over the functions.
const IPCP_ROUND_SLACK: usize = 2;

/// The per-(function, formal) constant lattice cell. The cell order is
/// Unknown (bottom) < Const(v) < Top (top): cells only descend, so a
/// collapsed Top can never rise back to a constant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatticeCell {
    /// Bottom: no observation has reached this cell yet.
    Unknown,
    /// Every site observed so far agrees on this constant.
    Const(i64),
    /// Top: conflicting observations collapsed here; absorbing.
    Top,
}

/// Parameter lattice alias used by downstream passes.
pub type ParamLattice = LatticeCell;

/// The interprocedural CP result: lattice, constant formals, and the
/// subset whose knowledge enables specialization or inlining.
#[derive(Debug, Clone, Default)]
pub struct IpcpResult {
    /// The lattice per (function, formal).
    pub lattice: BTreeMap<(usize, usize), LatticeCell>,
    /// Formals proven constant.
    pub const_formals: BTreeSet<(usize, usize)>,
    /// Constant formals inside inlining range (catalogue 124).
    pub specialization_enabling: BTreeSet<(usize, usize)>,
}

/// Catalogue 123 and 124: interprocedural constant propagation. The
/// lattice of each formal meets the constants of every site's actual
/// (constant actuals, or pure integer expressions over already-constant
/// formals, evaluated by `actual_const`). Catalogue 124 counts the
/// subset of constant formals whose callee is small enough for the
/// constant to enable inlining or cloning.
// CEP:WHAT Computes the interprocedural constant lattice and the
//        specialization-enabling subset.
// CEP:WHY Constants across calls feed cloning, evaluation, and dead
//        code removal (catalogues 123, 124).
// CEP:STATUS complete
// CEP:FAILURE Conflicting constants collapse to Top, which absorbs
//        further observations and never rises back; the sweep is
//        bounded and deterministic (rounds = 2 * functions + 2).
// CEP:ASSUMES Actual evaluation walks ConstInt, the pure integer ops,
//        and TupleExtract formal reads only.
// CEP:COST O(rounds * sites * args).
// CEP:ID: JIT-a176
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn ipcp(module: &Module, inline_size: usize) -> IpcpResult {
    let n = module.funcs.len();
    let mut lattice: BTreeMap<(usize, usize), LatticeCell> = BTreeMap::new();
    for _ in 0..2 * n + IPCP_ROUND_SLACK {
        let mut changed = false;
        for site in module.all_call_sites() {
            let Some(callee) = site.callee else {
                continue;
            };
            for (i, &arg) in site.args.iter().enumerate() {
                let Some(v) = actual_const(module, site.func, arg, &lattice) else {
                    continue;
                };
                let key = (callee, i);
                // An absent cell is the Unknown bottom: the first
                // observation seeds a constant, agreeing observations
                // keep it, and any conflict (or an already-collapsed
                // Top) absorbs, never rising back.
                let cell = lattice
                    .get(&key)
                    .copied()
                    .unwrap_or(LatticeCell::Unknown);
                let merged = match cell {
                    LatticeCell::Unknown => LatticeCell::Const(v),
                    LatticeCell::Const(old) if old == v => cell,
                    LatticeCell::Const(_) | LatticeCell::Top => LatticeCell::Top,
                };
                if merged != cell {
                    lattice.insert(key, merged);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let const_formals: BTreeSet<(usize, usize)> = lattice
        .iter()
        .filter(|(_, c)| matches!(c, LatticeCell::Const(_)))
        .map(|(k, _)| *k)
        .collect();
    let specialization_enabling: BTreeSet<(usize, usize)> = const_formals
        .iter()
        .copied()
        .filter(|&(f, _)| {
            module
                .funcs
                .get(f)
                .is_some_and(|fh| fh.graph.len() <= inline_size)
        })
        .collect();
    IpcpResult {
        lattice,
        const_formals,
        specialization_enabling,
    }
}

/// The constant value of a site actual: a ConstInt, or a pure integer
/// expression over formals whose lattice cell is a constant.
// CEP:WHAT Evaluates one actual under the current lattice.
// CEP:WHY Chains of constant formals propagate across call levels.
// CEP:STATUS complete
// CEP:FAILURE None when any leaf is unknown or the op is not one of the
//        pure integer operations.
// CEP:ASSUMES Small expressions; recursion depth follows the data DAG.
// CEP:COST O(expression size).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn actual_const(
    module: &Module,
    f: usize,
    node: vortex_ir::NodeId,
    lattice: &BTreeMap<(usize, usize), LatticeCell>,
) -> Option<i64> {
    let graph = &module.funcs.get(f)?.graph;
    if let Some(v) = const_int_of(graph, node) {
        return Some(v);
    }
    let n = graph.node(node)?;
    if n.op == Op::TupleExtract && n.data.len() == 2 {
        let i = usize::try_from(const_int_of(graph, n.data[1])?).ok()?;
        return match lattice.get(&(f, i)).copied() {
            Some(LatticeCell::Const(v)) => Some(v),
            _ => None,
        };
    }
    let a = actual_const(module, f, *n.data.first()?, lattice)?;
    let b = actual_const(module, f, *n.data.get(1)?, lattice)?;
    match n.op {
        Op::IAdd => a.checked_add(b),
        Op::ISub => a.checked_sub(b),
        Op::IMul => a.checked_mul(b),
        Op::IAnd => Some(a & b),
        Op::IOr => Some(a | b),
        Op::IXor => Some(a ^ b),
        _ => None,
    }
}
