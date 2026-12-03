// CEP:FILE crates/vortex-passes-scalar/src/local.rs
// CEP:WHAT Local value passes: constant folding (catalogue 1), constant
//        propagation (2-3), copy propagation (4-5 and the global variant
//        47), dead code elimination (6-7), and arena compaction that
//        turns blanked husks into real removal.
// CEP:WHY These passes run on every compile and feed every later family.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Passes never remove effectful nodes; blanked husks keep
//        their type so remaining references stay type-correct.
// CEP:ASSUMES Graphs passed verification before optimization.
// CEP:COST O(rounds * |N|^2) worst case from consumer scans.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Local passes (catalogue items 1-7, plus the global copy variant 47).

use crate::eval::const_of;
use crate::surgery::{blank, is_husk, resolve_copy, rewrite_inputs};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use vortex_ir::{Graph, Node, NodeClass, NodeId, Op};

/// Strategy switches for constant propagation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropMode {
    /// Resolve Identity chains and identical Phis to every consumer.
    Full,
    /// Direct constants into binary ops only (cost-driven subset).
    Partial,
}

/// Strategy switches for copy propagation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyMode {
    /// One sweep over Identity nodes.
    Local,
    /// Rewrite only copies whose source is a cheap leaf.
    Partial,
    /// Fixpoint sweep including identical-input Phis (catalogue 47).
    Global,
}

/// Strategy switches for dead code elimination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DceMode {
    /// Blank unconsumed pure nodes (catalogue 6).
    Local,
    /// Also blank unconsumed Phis (catalogue 7, the path-merge subset).
    Partial,
}

/// The immediate f64 of a ConstFloat node.
// CEP:WHAT Reads a float constant payload.
// CEP:WHY FP folding needs operand values.
// CEP:STATUS complete
// CEP:FAILURE None for non-constant nodes.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn const_f64(graph: &Graph, id: NodeId) -> Option<f64> {
    match graph.node(id).map(|n| n.op) {
        Some(Op::ConstFloat(v)) => Some(v),
        _ => None,
    }
}

/// Truncates a folded value to the width of the cast target.
// CEP:WHAT Implements IntCast folding semantics.
// CEP:WHY Casting constants must wrap like the runtime cast.
// CEP:STATUS complete
// CEP:FAILURE None for Bool (nonzero maps to 1) and unknown types.
// CEP:ASSUMES Two's-complement wrapping.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn trunc_to(ty: &vortex_ir::Type, v: i64) -> Option<i64> {
    use vortex_ir::Type as T;
    Some(match ty {
        T::Bool => (v != 0) as i64,
        T::Int8 => (v as i8) as i64,
        T::Int16 => (v as i16) as i64,
        T::Int32 => (v as i32) as i64,
        T::Int64 => v,
        T::UInt8 => (v as u8) as i64,
        T::UInt16 => (v as u16) as i64,
        T::UInt32 => (v as u32) as i64,
        T::UInt64 => v,
        _ => return None,
    })
}

/// Catalogue item 1: folds pure operations over constant operands.
// CEP:WHAT Folds binary integer and float ops, Not, IntCast, IntToFloat,
//          and FloatToInt over constants.
// CEP:WHY Folding at compile time removes work from every execution.
// CEP:STATUS complete
// CEP:FAILURE Division and remainder by zero stay unfolded so the
//        runtime trap stays observable.
// CEP:ASSUMES Wrapping arithmetic matches the IR semantics.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a86
pub fn fold_constants(graph: &mut Graph) -> usize {
    let mut folded = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let outcome = {
            let Some(n) = graph.node(id) else { continue };
            if n.op.class() != NodeClass::Pure || is_husk(graph, id) {
                continue;
            }
            let ty = n.ty.clone();
            let ca = n.data.first().copied();
            let cb = n.data.get(1).copied();
            match (n.op, ca, cb) {
                (op, Some(a), Some(b)) if n.data.len() == 2 => {
                    let (va, vb) = (const_of(graph, a), const_of(graph, b));
                    let (fa, fb) = (const_f64(graph, a), const_f64(graph, b));
                    if let (Some(x), Some(y)) = (va, vb) {
                        crate::eval::eval_binary(op, x, y).map(Fold::Int)
                    } else if let (Some(x), Some(y)) = (fa, fb) {
                        float_fold(op, x, y).map(Fold::Float)
                    } else {
                        None
                    }
                }
                (Op::Not, Some(a), _) => const_of(graph, a)
                    .and_then(|x| crate::eval::eval_unary(Op::Not, x))
                    .map(Fold::Int),
                (Op::IntCast, Some(a), _) => const_of(graph, a)
                    .and_then(|x| trunc_to(&ty, x))
                    .map(Fold::Int),
                (Op::IntToFloat, Some(a), _) => const_of(graph, a).map(|x| Fold::Float(x as f64)),
                (Op::FloatToInt, Some(a), _) => const_f64(graph, a).map(|x| Fold::Int(x as i64)),
                _ => None,
            }
        };
        if let Some(f) = outcome {
            let Some(n) = graph.node_mut(id) else {
                continue;
            };
            match f {
                Fold::Int(v) => n.op = Op::ConstInt(v),
                Fold::Float(v) => n.op = Op::ConstFloat(v),
            }
            n.data.clear();
            folded += 1;
        }
    }
    folded
}

/// The value kind produced by a fold.
enum Fold {
    /// An integer result.
    Int(i64),
    /// A float result.
    Float(f64),
}

/// Folds float operations; division by zero stays unfolded.
// CEP:WHAT Evaluates FP binary ops over constants.
// CEP:WHY The fold pass covers float arithmetic too.
// CEP:STATUS complete
// CEP:FAILURE None for division by zero and non-FP opcodes.
// CEP:ASSUMES IEEE semantics; identity simplification never touches FP
//        because signed zero and NaN make it unsound.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn float_fold(op: Op, a: f64, b: f64) -> Option<f64> {
    match op {
        Op::FAdd => Some(a + b),
        Op::FSub => Some(a - b),
        Op::FMul => Some(a * b),
        Op::FDiv if b != 0.0 => Some(a / b),
        _ => None,
    }
}

/// The constant node a data input resolves to, if any.
// CEP:WHAT Resolves copies and identical Phis down to a constant node.
// CEP:WHY Propagation replaces inputs with the constant itself.
// CEP:STATUS complete
// CEP:FAILURE None when the chain does not end at a constant.
// CEP:ASSUMES Identity chains are acyclic.
// CEP:COST O(depth).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn resolve_const(graph: &Graph, d: NodeId) -> Option<NodeId> {
    let r = resolve_copy(graph, d, 8)?;
    match graph.node(r).map(|n| n.op) {
        Some(Op::ConstInt(_)) | Some(Op::ConstFloat(_)) => Some(r),
        _ => None,
    }
}

/// Catalogue items 2 and 3: constant propagation.
// CEP:WHAT Rewrites data inputs that denote a known constant so they
//          reference the constant node directly; Full iterates to a
//          bound and resolves Identity and identical-Phi chains, Partial
//          pushes direct constants and constants sitting behind exactly
//          one Identity hop into binary operands.
// CEP:WHY Item 3 is the cost-driven subset: it propagates exactly where
//          the rewrite enables further folding.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; counts rewritten inputs.
// CEP:ASSUMES Phi-of-identical-values denotes that value on every path.
// CEP:COST O(rounds * |N| * inputs), rounds <= 4.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a87
pub fn constant_propagate(graph: &mut Graph, mode: PropMode) -> usize {
    let mut total = 0usize;
    let rounds = if mode == PropMode::Full { 4 } else { 1 };
    for _ in 0..rounds {
        let mut rewritten = 0usize;
        let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
        for id in ids {
            let (is_bin, inputs) = {
                let Some(n) = graph.node(id) else { continue };
                if is_husk(graph, id) || matches!(n.op, Op::ConstInt(_) | Op::ConstFloat(_)) {
                    continue;
                }
                (n.data.len() == 2, n.data.clone())
            };
            let mut new_inputs = inputs.clone();
            let mut hit = false;
            for (i, d) in inputs.iter().enumerate() {
                let target = if mode == PropMode::Partial {
                    if is_bin {
                        match graph.node(*d).map(|n| n.op) {
                            Some(Op::ConstInt(_)) | Some(Op::ConstFloat(_)) => Some(*d),
                            // The cost-driven subset also resolves a
                            // constant sitting behind exactly one
                            // Identity hop: the rewrite exposes the
                            // operand for folding without paying a full
                            // chain walk.
                            Some(Op::Identity) => graph
                                .node(*d)
                                .and_then(|n| n.data.first().copied())
                                .filter(|src| {
                                    graph.node(*src).is_some_and(|sn| {
                                        matches!(sn.op, Op::ConstInt(_) | Op::ConstFloat(_))
                                    })
                                }),
                            _ => None,
                        }
                    } else {
                        None
                    }
                } else {
                    resolve_const(graph, *d)
                };
                if let Some(c) = target {
                    if c != *d {
                        new_inputs[i] = c;
                        hit = true;
                    }
                }
            }
            if hit {
                let changed = inputs
                    .iter()
                    .zip(new_inputs.iter())
                    .filter(|(a, b)| a != b)
                    .count();
                if let Some(n) = graph.node_mut(id) {
                    n.data = new_inputs;
                }
                rewritten += changed;
            }
        }
        total += rewritten;
        if rewritten == 0 {
            break;
        }
    }
    total
}

/// Catalogue items 4, 5, and 47: copy propagation.
// CEP:WHAT Rewrites uses of Identity copies to their sources; Partial
//          restricts to cheap leaf sources, Global iterates to a fixpoint
//          and also routes identical-input Phis.
// CEP:WHY Item 5's heuristic keeps single-use copies where removal would
//          not reduce pressure or expose sharing.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; copies become husks reclaimed by compact.
// CEP:ASSUMES Identity sources dominate the copy's consumers.
// CEP:COST O(rounds * |N|^2), rounds bounded (4 for Global).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a88
pub fn copy_propagate(graph: &mut Graph, mode: CopyMode) -> usize {
    let mut total = 0usize;
    for _ in 0..4 {
        let copies: Vec<(NodeId, NodeId)> = graph
            .iter()
            .filter_map(|(id, n)| match n.op {
                Op::Identity => n.data.first().map(|s| (id, *s)),
                Op::Phi
                    if mode == CopyMode::Global
                        && n.data.len() >= 2
                        && n.data.iter().all(|d| *d == n.data[0])
                        && n.data[0] != id =>
                {
                    Some((id, n.data[0]))
                }
                _ => None,
            })
            .collect();
        let mut rewritten = 0usize;
        for (cid, src) in copies {
            if mode == CopyMode::Partial {
                let cheap = graph
                    .node(src)
                    .is_some_and(|n| n.data.is_empty() && n.op.class() == NodeClass::Pure);
                if !cheap {
                    continue;
                }
            }
            rewritten += rewrite_inputs(graph, cid, src);
            blank(graph, cid);
        }
        total += rewritten;
        if rewritten == 0 {
            break;
        }
    }
    total
}

/// Catalogue items 6 and 7: dead code elimination.
// CEP:WHAT Blanks pure nodes with no consumers to a fixed point; the
//          Partial mode additionally blanks unconsumed Phis, which is
//          the path-merge subset of Kildall-style partial DCE over this
//          value-graph IR.
// CEP:WHY Item 7's path-based death materializes here as dead merges:
//          a Phi nobody consumes is dead on every path.
// CEP:STATUS complete
// CEP:FAILURE Effectful nodes are never removed.
// CEP:ASSUMES None.
// CEP:COST O(rounds * |N|^2) from consumer scans.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a89
pub fn dead_code_elim(graph: &mut Graph, mode: DceMode) -> usize {
    let mut removed = 0usize;
    loop {
        let mut changed = false;
        let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
        for id in ids {
            let Some(n) = graph.node(id) else { continue };
            // Candidates: pure nodes in both modes; the Partial mode
            // additionally blanks unconsumed Phis (item 7's path-merge
            // subset). Phi carries the Ctrl class, so the pure-class
            // check alone would make the Partial mode dead code;
            // StatePhis stay untouched (their chains are state surgery).
            let eligible =
                n.op.class() == NodeClass::Pure || (mode == DceMode::Partial && n.op == Op::Phi);
            if !eligible || is_husk(graph, id) {
                continue;
            }
            if !graph.consumers(id).is_empty() {
                continue;
            }
            blank(graph, id);
            removed += 1;
            changed = true;
        }
        if !changed {
            break;
        }
    }
    removed
}

/// Rebuilds the arena without dead nodes.
// CEP:WHAT Computes the nodes reachable from Start, terminators, If
//          conditions, effectful nodes, and StatePhis over data, control,
//          state, and except edges, then rebuilds a fresh arena in the old
//          id order with all edges remapped.
// CEP:WHY Blanking leaves husks; compaction is the real removal step the
//          DCE family hands to the next phase.
// CEP:STATUS complete
// CEP:FAILURE Unreachable husks are dropped; the map covers kept nodes.
// CEP:ASSUMES Edges reference earlier ids or form cycles through the
//          kept set.
// CEP:COST O(|N| + |E|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a90
pub fn compact(graph: &Graph) -> (Graph, BTreeMap<NodeId, NodeId>) {
    let mut keep: HashSet<NodeId> = HashSet::new();
    let mut queue: VecDeque<NodeId> = VecDeque::new();
    for (id, n) in graph.iter() {
        let root = matches!(
            n.op,
            Op::Start | Op::Return | Op::Stop | Op::If | Op::StatePhi
        ) || n.op.class() == NodeClass::Eff;
        if root {
            keep.insert(id);
            queue.push_back(id);
        }
    }
    while let Some(id) = queue.pop_front() {
        let Some(n) = graph.node(id) else { continue };
        let mut next: Vec<NodeId> = n.data.clone();
        next.extend(n.ctrl.iter().copied());
        next.extend(n.except.iter().copied());
        next.extend(n.state.iter().map(|(_, p)| *p));
        for d in next {
            if keep.insert(d) {
                queue.push_back(d);
            }
        }
    }
    let mut ng = Graph::new(graph.region_classes);
    let mut map: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    let kept: Vec<(NodeId, Node)> = graph
        .iter()
        .filter(|(id, _)| keep.contains(id))
        .map(|(id, n)| (id, n.clone()))
        .collect();
    for (old, n) in &kept {
        let fresh = Node {
            op: n.op,
            ty: n.ty.clone(),
            data: Vec::new(),
            ctrl: Vec::new(),
            state: Vec::new(),
            except: Vec::new(),
            effects: n.effects,
            fp: n.fp,
            footprint: n.footprint,
        };
        map.insert(*old, ng.insert(fresh));
    }
    for (old, n) in &kept {
        let Some(fresh) = map.get(old).copied() else {
            continue;
        };
        let Some(nn) = ng.node_mut(fresh) else {
            continue;
        };
        nn.data = n.data.iter().filter_map(|d| map.get(d).copied()).collect();
        nn.ctrl = n.ctrl.iter().filter_map(|d| map.get(d).copied()).collect();
        nn.except = n
            .except
            .iter()
            .filter_map(|d| map.get(d).copied())
            .collect();
        nn.state = n
            .state
            .iter()
            .filter_map(|(r, p)| map.get(p).map(|q| (*r, *q)))
            .collect();
    }
    (ng, map)
}

/// The kept-node set of a graph (test and tooling helper).
// CEP:WHAT Lists reachable node ids.
// CEP:WHY Tests assert which nodes survive compaction.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Same roots as compact.
// CEP:COST O(|N| + |E|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
pub fn kept_ids(graph: &Graph) -> BTreeSet<NodeId> {
    let (ng, map) = compact(graph);
    let _ = ng;
    map.keys().copied().collect()
}
