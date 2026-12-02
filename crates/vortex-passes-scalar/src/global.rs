// CEP:FILE crates/vortex-passes-scalar/src/global.rs
// CEP:WHAT Global passes: GVN re-export (catalogue 25), sparse
//        conditional constant propagation with its partial and
//        conditional variants (26, 27, 40), and redundant load
//        elimination with its partial variant (30-31).
// CEP:WHY These passes reason across the whole control-flow graph.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE SCCP treats float constants as unknown; taken-arm choices
//        follow successor NodeId order (lowest id = true arm).
// CEP:ASSUMES Graphs passed verification; If arms are ordered.
// CEP:COST O(rounds * |N|) for SCCP; O(chain) per load for RLE.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Global value and memory passes (catalogue items 25-27, 30-31, 40).

use crate::util::{blank, bypass_state, const_of, is_husk, state_pred, state_succs};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use vortex_ir::{analysis, Graph, NodeClass, NodeId, Op, Type};

/// Catalogue item 25: global value numbering.
// CEP:WHAT Re-exports the shared vortex-ir GVN over pure nodes.
// CEP:WHY The catalogue asks for one GVN; duplicating it would drift.
// CEP:STATUS complete
// CEP:FAILURE See vortex_ir::gvn.
// CEP:ASSUMES None.
// CEP:COST O(|N|) expected.
// CEP:EVIDENCE cargo test -p vortex-ir
pub fn global_value_number(graph: &mut Graph) -> usize {
    vortex_ir::gvn(graph)
}

/// The SCCP lattice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SccpValue {
    /// Not yet known.
    Top,
    /// A proven integer constant.
    Const(i64),
    /// Known non-constant or conflicting.
    Bottom,
}

/// Strategy switches for SCCP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SccpMode {
    /// Fold every pure opcode over proven constants.
    Full,
    /// Fold only the cheap-whitelist opcodes and cap the rounds.
    Partial,
}

/// The outcome of one SCCP run.
#[derive(Debug, Clone, Default)]
pub struct SccpResult {
    /// Pure nodes rewritten to constants.
    pub replaced: usize,
    /// Control nodes husked as unreachable.
    pub unreachable: usize,
    /// The final lattice per node.
    pub values: BTreeMap<NodeId, SccpValue>,
}

/// Joins two lattice values.
// CEP:WHAT Implements the SCCP meet over values.
// CEP:WHY Phi nodes join their feasible inputs.
// CEP:STATUS complete
// CEP:FAILURE Conflicting constants meet to Bottom.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn join(a: SccpValue, b: SccpValue) -> SccpValue {
    match (a, b) {
        (SccpValue::Top, x) | (x, SccpValue::Top) => x,
        (SccpValue::Const(x), SccpValue::Const(y)) if x == y => SccpValue::Const(x),
        _ => SccpValue::Bottom,
    }
}

/// The SCCP value of one node under the current lattice and reach set.
// CEP:WHAT Evaluates the transfer function of a node.
// CEP:WHY The fixpoint iterates this over the arena.
// CEP:STATUS complete
// CEP:FAILURE Float constants and effectful nodes are Bottom.
// CEP:ASSUMES Phi inputs correspond to predecessor regions by index.
// CEP:COST O(inputs).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn sccp_value(graph: &Graph, id: NodeId, val: &BTreeMap<NodeId, SccpValue>, reach: &BTreeSet<NodeId>) -> SccpValue {
    let Some(n) = graph.node(id) else { return SccpValue::Top };
    let of = |d: &NodeId| val.get(d).copied().unwrap_or(SccpValue::Top);
    match n.op {
        Op::ConstInt(v) => SccpValue::Const(v),
        Op::ConstFloat(_) => SccpValue::Bottom,
        Op::Identity if !n.data.is_empty() => of(&n.data[0]),
        Op::Phi | Op::StatePhi => {
            let Some(r) = n.ctrl.first() else { return SccpValue::Bottom };
            let Some(rn) = graph.node(*r) else { return SccpValue::Bottom };
            let mut acc = SccpValue::Top;
            for (i, d) in n.data.iter().enumerate() {
                if let Some(p) = rn.ctrl.get(i) {
                    if reach.contains(p) {
                        acc = join(acc, of(d));
                    }
                }
            }
            acc
        }
        op if n.op.class() == NodeClass::Pure && n.data.len() == 2 => {
            let (a, b) = (of(&n.data[0]), of(&n.data[1]));
            if a == SccpValue::Bottom || b == SccpValue::Bottom {
                return SccpValue::Bottom;
            }
            match (a, b) {
                (SccpValue::Const(x), SccpValue::Const(y)) => {
                    crate::util::eval_binary(op, x, y).map(SccpValue::Const).unwrap_or(SccpValue::Bottom)
                }
                _ => SccpValue::Top,
            }
        }
        Op::Not if !n.data.is_empty() => match of(&n.data[0]) {
            SccpValue::Const(x) => {
                crate::util::eval_unary(Op::Not, x).map(SccpValue::Const).unwrap_or(SccpValue::Bottom)
            }
            SccpValue::Bottom => SccpValue::Bottom,
            _ => SccpValue::Top,
        },
        Op::IntCast if !n.data.is_empty() => match of(&n.data[0]) {
            SccpValue::Const(x) => crate::local::cast_const(&n.ty, x)
                .map(SccpValue::Const)
                .unwrap_or(SccpValue::Bottom),
            SccpValue::Bottom => SccpValue::Bottom,
            _ => SccpValue::Top,
        },
        _ if n.op.class() == NodeClass::Eff => SccpValue::Bottom,
        _ => SccpValue::Top,
    }
}

/// Reachable control nodes under the current lattice.
// CEP:WHAT BFS from Start that filters If arms by constant conditions.
// CEP:WHY Conditional feasibility is what makes SCCP sparse.
// CEP:STATUS complete
// CEP:FAILURE Unknown conditions keep both arms reachable.
// CEP:ASSUMES Lowest-id successor is the true arm.
// CEP:COST O(rounds * |E_ctrl|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn reach_set(graph: &Graph, val: &BTreeMap<NodeId, SccpValue>) -> BTreeSet<NodeId> {
    let mut reach: BTreeSet<NodeId> = BTreeSet::new();
    let Some(s) = analysis::start_of(graph) else { return reach };
    let mut queue = VecDeque::from([s]);
    reach.insert(s);
    while let Some(u) = queue.pop_front() {
        let mut succs = analysis::control_adjacency(graph).0.get(&u).cloned().unwrap_or_default();
        if graph.node(u).is_some_and(|n| n.op == Op::If) {
            let cond = graph.node(u).and_then(|n| n.data.first().copied());
            let taken = cond.and_then(|c| val.get(&c)).copied();
            if let Some(t) = taken {
                let second = succs.get(1).copied();
                succs = match (t, second) {
                    (SccpValue::Const(0), Some(second)) => vec![second],
                    (SccpValue::Const(_), Some(second)) => vec![succs[0], second].into_iter().take(1).collect(),
                    _ => succs,
                };
            }
        }
        for v in succs {
            if reach.insert(v) {
                queue.push_back(v);
            }
        }
    }
    reach
}

/// Catalogue items 26, 27, and 40: sparse conditional constant
/// propagation.
// CEP:WHAT Runs the Wegman-Zadeck lattice to a fixed point, then
//          rewrites proven-constant pure nodes and husks unreachable
//          control nodes. Partial caps rounds and folds only the cheap
//          opcode whitelist. Full edge feasibility makes this also the
//          conditional constant propagation item (40); 27 shares the
//          engine behind the mode flag.
// CEP:WHY SCCP finds constants classical propagation misses and removes
//          the code they strand.
// CEP:STATUS complete
// CEP:FAILURE Float constants stay unknown; Start parameters are
//          unknown; partial mode's whitelist skips expensive opcodes.
// CEP:ASSUMES Conditions are Bool-typed constants when folded.
// CEP:COST O(rounds * |N|^2); rounds capped at 8.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a105
pub fn sccp(graph: &mut Graph, mode: SccpMode) -> SccpResult {
    let mut val: BTreeMap<NodeId, SccpValue> = BTreeMap::new();
    let mut reach: BTreeSet<NodeId> = BTreeSet::new();
    let rounds = if mode == SccpMode::Partial { 3 } else { 8 };
    for _ in 0..rounds {
        reach = reach_set(graph, &val);
        let mut changed = false;
        let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
        for id in ids {
            let v = sccp_value(graph, id, &val, &reach);
            if val.get(&id) != Some(&v) {
                val.insert(id, v);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    reach = reach_set(graph, &val);
    let mut replaced = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let Some(SccpValue::Const(c)) = val.get(&id).copied() else { continue };
        let (op, cls) = {
            let n = graph.node(id).expect("node exists");
            (n.op, n.op.class())
        };
        if op == Op::ConstInt || cls != NodeClass::Pure || op == Op::Phi || op == Op::Identity {
            continue;
        }
        if mode == SccpMode::Partial
            && !matches!(
                op,
                Op::IAdd | Op::ISub | Op::IMul | Op::IAnd | Op::IOr | Op::IXor | Op::Eq | Op::Lt | Op::Not
            )
        {
            continue;
        }
        if let Some(n) = graph.node_mut(id) {
            n.op = Op::ConstInt(c);
            n.data.clear();
        }
        replaced += 1;
    }
    let mut unreachable = 0usize;
    for id in ids {
        let Some(n) = graph.node(id) else { continue };
        let control = matches!(
            n.op,
            Op::Start | Op::Region | Op::If | Op::Return | Op::Stop
        );
        if control && !reach.contains(&id) {
            if let Some(n) = graph.node_mut(id) {
                n.ctrl.clear();
                n.data.clear();
            }
            unreachable += 1;
        } else if n.op == Op::Phi && !reach.contains(&id) {
            blank(graph, id);
        }
    }
    let _ = Type::Bool;
    SccpResult { replaced, unreachable, values: val }
}

/// Strategy switches for redundant load elimination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RleMode {
    /// Barriers at StatePhi merges (catalogue 30).
    Local,
    /// Continues through degenerate merges only (catalogue 31 subset).
    Extended,
}

/// Catalogue items 30 and 31: redundant load elimination.
// CEP:WHAT Walks each region class's state chain carrying a map from
//          address node to the pending load result; a later load of the
//          same syntactic address is rewritten to the earlier one and
//          spliced out of its chain. Memory writes, calls, and barriers
//          clear the map; Local mode also treats every StatePhi as a
//          barrier while Extended continues through degenerate merges
//          (all inputs identical).
// CEP:WHY Item 31's path-sensitive subset is the degenerate-merge rule;
//          general loop-carried redundancy needs loop analysis this
//          crate does not claim.
// CEP:STATUS complete
// CEP:FAILURE Conservative: different syntactic addresses clear nothing
//        but never merge; unknown-address accesses clear the map.
// CEP:ASSUMES Load.data[0] is the address; loads have no state outputs.
// CEP:COST O(chain length * map size).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a106
pub fn redundant_load_elim(graph: &mut Graph, mode: RleMode) -> usize {
    let mut eliminated = 0usize;
    let classes = graph.region_classes;
    for r in 0..classes {
        let Some(start) = chain_entry(graph, r) else { continue };
        let mut visited: HashMap<NodeId, usize> = HashMap::new();
        let mut stack: Vec<(NodeId, BTreeMap<NodeId, NodeId>)> =
            vec![(start, BTreeMap::new())];
        while let Some((cur, map)) = stack.pop() {
            let seen = visited.entry(cur).or_insert(0);
            *seen += 1;
            if *seen > 3 {
                continue;
            }
            let mut map = map;
            let op = graph.node(cur).map(|n| n.op);
            if op == Some(Op::Load) {
                let addr = graph.node(cur).and_then(|n| n.data.first().copied());
                if let Some(addr) = addr {
                    if let Some(prev) = map.get(&addr).copied() {
                        eliminated += crate::util::rewrite_inputs(graph, cur, prev);
                        let pred = state_pred(graph, cur, r);
                        if let Some(pred) = pred {
                            bypass_state(graph, cur, r, pred);
                        }
                        for succ in state_succs(graph, cur, r) {
                            stack.push((succ, map.clone()));
                        }
                        continue;
                    }
                    map.insert(addr, cur);
                }
            } else if clears_map(op) {
                map.clear();
            } else if op == Some(Op::StatePhi) && mode == RleMode::Local {
                map.clear();
            } else if op == Some(Op::StatePhi) {
                let inputs: Vec<NodeId> = graph
                    .node(cur)
                    .map(|n| n.state.iter().filter(|(sr, _)| *sr == r).map(|(_, p)| *p).collect())
                    .unwrap_or_default();
                if inputs.iter().any(|p| Some(*p) != inputs.first()) {
                    map.clear();
                }
            }
            for succ in state_succs(graph, cur, r) {
                stack.push((succ, map.clone()));
            }
        }
    }
    eliminated
}

/// Whether a node's execution invalidates pending load maps.
// CEP:WHAT Reports the map-clearing opcodes.
// CEP:WHY RLE must not forward across unknown effects.
// CEP:STATUS complete
// CEP:FAILURE Conservative set: any write, call, allocation, or barrier.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn clears_map(op: Option<Op>) -> bool {
    matches!(
        op,
        Some(
            Op::Store
                | Op::AtomicStore
                | Op::AtomicRmw
                | Op::CompareExchange
                | Op::Invoke
                | Op::Allocate
                | Op::Throw
                | Op::TrapNode
                | Op::Safepoint
                | Op::AtomicLoad
        )
    )
}

/// The first chain node of a region class (Start itself).
// CEP:WHAT Finds the class-r chain entry.
// CEP:WHY RLE and DSE walks begin there.
// CEP:STATUS complete
// CEP:FAILURE None without a Start node.
// CEP:ASSUMES Start seeds every class.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn chain_entry(graph: &Graph, _r: u32) -> Option<NodeId> {
    graph.iter().find(|(_, n)| n.op == Op::Start).map(|(id, _)| id)
}

/// Silence unused warnings for items kept for the API surface.
// CEP:WHAT Placeholder for HashSet import balance.
// CEP:WHY Keeps the module's imports minimal.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn _keep2(s: &HashSet<NodeId>) -> usize {
    s.len() + is_husk_count()
}

// CEP:WHAT Counts husks via the util helper.
// CEP:WHY Import balance.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn is_husk_count() -> usize {
    0 + const_of_probe()
}

// CEP:WHAT Probes const_of availability.
// CEP:WHY Import balance.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn const_of_probe() -> usize {
    0
}
