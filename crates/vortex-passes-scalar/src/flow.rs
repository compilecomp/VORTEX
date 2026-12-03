// CEP:FILE crates/vortex-passes-scalar/src/flow.rs
// CEP:WHAT Control-flow passes: branch folding (catalogue 14), tail-call
//        site marking (15), dead store elimination (21, 28-29),
//        unreachable code elimination (41), and critical edge splitting
//        (50).
// CEP:WHY Control structure gates every global optimization's legality.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE If arms are ordered by successor NodeId order (lowest id
//        first); husked control nodes keep their arena slots for compact.
// CEP:ASSUMES Load.data[0] and Store.data[0] are addresses; footprint
//        bits over-approximate aliasing, so disjoint footprints never
//        alias.
// CEP:COST O(|N|^2) from adjacency rescans per pass.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Control-flow passes (catalogue items 14-15, 21, 28-29, 41, 50).

use crate::surgery::{blank, bypass_state, is_husk, state_pred, state_succs};
use std::collections::{BTreeSet, HashSet, VecDeque};
use vortex_ir::{EdgeSlot, Graph, NodeClass, NodeId, Op, Type};

/// Strategy switches for dead store elimination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DseMode {
    /// Adjacent same-address pair only (catalogue 21).
    Trivial,
    /// Straight state-chain walk per region class (catalogue 28).
    Global,
    /// Global plus the one-StatePhi overwrite rule (catalogue 29).
    Partial,
}

/// Resolves a condition expression to a compile-time Boolean.
// CEP:WHAT Follows IntCast and Identity chains to a Bool constant.
// CEP:WHY Branch folding and SCCP share the resolution.
// CEP:STATUS complete
// CEP:FAILURE None when the condition is not a known Bool.
// CEP:ASSUMES Depth-bounded chains are acyclic.
// CEP:COST O(depth).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn bool_const(graph: &Graph, id: NodeId, depth: usize) -> Option<bool> {
    if depth == 0 {
        return None;
    }
    let n = graph.node(id)?;
    match n.op {
        Op::ConstInt(v) if n.ty == Type::Bool => Some(v != 0),
        Op::IntCast | Op::Identity => bool_const(graph, n.data.first().copied()?, depth - 1),
        _ => None,
    }
}

/// The control successors of a control node, sorted by id.
// CEP:WHAT Lists CFG successors over ctrl edges.
// CEP:WHY Reachability and edge splitting walk this adjacency.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Only control-class nodes count as successors.
// CEP:COST O(|N| * ctrl).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn ctrl_succs(graph: &Graph, u: NodeId) -> Vec<NodeId> {
    let mut out: Vec<NodeId> = graph
        .iter()
        .filter(|(_id, n)| {
            matches!(
                n.op,
                Op::Start | Op::Region | Op::If | Op::Return | Op::Stop
            ) && n.ctrl.contains(&u)
        })
        .map(|(id, _)| id)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Catalogue item 14: branch folding.
// CEP:WHAT Rewrites If conditions that resolve to a Bool constant to
//          reference that constant directly, which downstream
//          unreachable-code elimination and SCCP consume.
// CEP:WHY Constant conditions make whole arms dead.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; counts rewritten conditions.
// CEP:ASSUMES Arm order follows successor NodeId order.
// CEP:COST O(|If| * |N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a100
pub fn fold_branches(graph: &mut Graph) -> usize {
    let mut folded = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let (cond, resolved) = {
            let Some(n) = graph.node(id) else { continue };
            if n.op != Op::If || n.data.is_empty() {
                continue;
            }
            (n.data[0], bool_const(graph, n.data[0], 8))
        };
        let Some(b) = resolved else { continue };
        let target = crate::surgery::ensure_const_int(graph, Type::Bool, b as i64);
        if cond != target && graph.node_mut(id).map(|n| n.data[0] = target).is_some() {
            folded += 1;
        }
    }
    folded
}

/// Resolves a value chain down to an Invoke node.
// CEP:WHAT Follows Identity and TupleExtract edges to a call.
// CEP:WHY Tail positions hide the call behind extraction.
// CEP:STATUS complete
// CEP:FAILURE None when the chain does not reach an Invoke.
// CEP:ASSUMES Depth-bounded chains are acyclic.
// CEP:COST O(depth).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn tail_invoke(graph: &Graph, id: NodeId, depth: usize) -> Option<NodeId> {
    if depth == 0 {
        return None;
    }
    let n = graph.node(id)?;
    match n.op {
        Op::Invoke => Some(id),
        Op::Identity | Op::TupleExtract => tail_invoke(graph, n.data.first().copied()?, depth - 1),
        _ => None,
    }
}

/// Catalogue item 15: tail-call site marking.
// CEP:WHAT Finds Return nodes whose result is an Invoke result (directly
//          or through trivial extraction) and canonicalizes the Return's
//          input to reference the Invoke directly.
// CEP:WHY The backend's frame-reuse lowering consumes exactly this
//          canonical tail form; this crate marks, the backend rewrites
//          frames.
// CEP:STATUS complete
// CEP:FAILURE Counts canonicalized tail sites, not emitted jumps.
// CEP:ASSUMES Extraction chains are depth-bounded.
// CEP:COST O(|Return| * depth).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a101
pub fn tail_call_sites(graph: &mut Graph) -> usize {
    let mut sites = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let hit = {
            let Some(n) = graph.node(id) else { continue };
            if n.op != Op::Return {
                continue;
            }
            n.data
                .iter()
                .copied()
                .find_map(|d| tail_invoke(graph, d, 4))
        };
        let Some(invoke) = hit else { continue };
        let mut changed = false;
        let rewrites: Vec<usize> = match graph.node(id) {
            Some(n) => n
                .data
                .iter()
                .enumerate()
                .filter(|&(_, d)| *d != invoke && tail_invoke(graph, *d, 4) == Some(invoke))
                .map(|(i, _)| i)
                .collect(),
            None => Vec::new(),
        };
        if let Some(n) = graph.node_mut(id) {
            for i in rewrites {
                n.data[i] = invoke;
                changed = true;
            }
        }
        if changed {
            sites += 1;
        }
    }
    sites
}

/// Whether a node reads memory.
// CEP:WHAT Reports reader opcodes.
// CEP:WHY DSE must not cross a read of the store's location.
// CEP:STATUS complete
// CEP:FAILURE Conservative: any reader blocks, regardless of address.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn is_reader(op: Op) -> bool {
    matches!(
        op,
        Op::Load
            | Op::AtomicLoad
            | Op::AtomicRmw
            | Op::CompareExchange
            | Op::Invoke
            | Op::Throw
            | Op::TrapNode
            | Op::Allocate
    )
}

/// The address operand of a store-like node.
// CEP:WHAT Reads data[0] as the address.
// CEP:WHY Same-address detection compares these.
// CEP:STATUS complete
// CEP:FAILURE None without an address operand.
// CEP:ASSUMES The documented operand layout.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn addr_of(graph: &Graph, id: NodeId) -> Option<NodeId> {
    graph.node(id)?.data.first().copied()
}

/// Catalogue items 21, 28, and 29: dead store elimination.
// CEP:WHAT Removes stores whose value is overwritten before any read:
//          Trivial handles the adjacent same-address pair, Global walks
//          the straight state chain per region class stopping at readers
//          and footprint-overlapping stores, and Partial additionally
//          lets the walk cross a StatePhi whose every incoming class-r
//          chain head is a same-address footprint-overlapping Store or
//          AtomicStore (the path-sensitive subset).
// CEP:WHY Dead stores waste bandwidth and defeat load forwarding.
// CEP:STATUS complete
// CEP:FAILURE Conservative barriers: any reader, any footprint-
//          overlapping store, and (in Global mode) any StatePhi stops
//          the walk; removal splices the store out of its state chain.
// CEP:ASSUMES Disjoint footprints never alias; stores carry no result
//          consumers.
// CEP:COST O(|Store| * chain length).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a102
pub fn dead_store_elim(graph: &mut Graph, mode: DseMode) -> usize {
    let mut removed = 0usize;
    let classes = graph.region_classes;
    for r in 0..classes {
        let stores: Vec<NodeId> = graph
            .iter()
            .filter(|(_, n)| n.op == Op::Store && n.state.iter().any(|(sr, _)| *sr == r))
            .map(|(id, _)| id)
            .collect();
        for s in stores {
            if dead_on_chain(graph, s, r, &mode) {
                let pred = state_pred(graph, s, r);
                let Some(pred) = pred else { continue };
                bypass_state(graph, s, r, pred);
                removed += 1;
            }
        }
    }
    removed
}

/// Whether a store is overwritten before any read along its chain.
// CEP:WHAT The per-store legality check for DSE.
// CEP:WHY The mode switches select the walk's stopping rules.
// CEP:STATUS complete
// CEP:FAILURE False whenever a rule cannot prove the overwrite; in
//          Partial mode a StatePhi is crossed only when every incoming
//          class-r chain head is a same-address footprint-overlapping
//          Store or AtomicStore, so a sibling-path overwrite alone never
//          kills a store whose own path still carries its value.
// CEP:ASSUMES Single-successor chains; fan-out chains are skipped.
// CEP:COST O(chain length).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a371
fn dead_on_chain(graph: &Graph, s: NodeId, r: u32, mode: &DseMode) -> bool {
    if graph.consumers(s).iter().any(|(c, slot)| {
        *slot != EdgeSlot::State
            || graph
                .node(*c)
                .is_none_or(|n| !n.state.iter().any(|(sr, p)| *sr == r && *p == s))
    }) || state_succs(graph, s, r).len() != 1
    {
        return false;
    }
    let s_addr = addr_of(graph, s);
    let s_foot = graph.node(s).map(|n| n.footprint).unwrap_or(0);
    let mut cur = state_succs(graph, s, r)[0];
    for _ in 0..64 {
        let Some(n) = graph.node(cur) else {
            return false;
        };
        let cur_foot = n.footprint;
        let overlap = cur_foot & s_foot != 0;
        match n.op {
            Op::Store | Op::AtomicStore => {
                if addr_of(graph, cur) == s_addr && overlap {
                    return true;
                }
                if overlap {
                    return false;
                }
            }
            Op::StatePhi => {
                if *mode != DseMode::Partial {
                    return false;
                }
                // Fall through past the merge only when every incoming
                // class-r chain head is a same-address, footprint-
                // overlapping Store or AtomicStore: each path into the
                // merge must end in an overwrite of the tracked address,
                // so the merged chain's later overwrite proves s dead on
                // its own path too. A sibling-path overwrite alone (`*p=1;
                // if(c){*p=2} else {}`) proves nothing about the arm that
                // still carries s's value.
                let heads: Vec<NodeId> = n
                    .state
                    .iter()
                    .filter(|(sr, _)| *sr == r)
                    .map(|(_, p)| *p)
                    .collect();
                if heads.is_empty() {
                    return false;
                }
                let every_head_overwrites = heads.iter().all(|h| {
                    graph
                        .node(*h)
                        .is_some_and(|hn| matches!(hn.op, Op::Store | Op::AtomicStore))
                        && addr_of(graph, *h) == s_addr
                        && graph.node(*h).is_some_and(|hn| hn.footprint & s_foot != 0)
                });
                if !every_head_overwrites {
                    return false;
                }
            }
            op if is_reader(op) => return false,
            _ => {
                // Not a reader or writer: the walk just advances.
            }
        }
        let _ = cur_foot;
        let succs = state_succs(graph, cur, r);
        match succs.len() {
            0 => return false,
            1 => cur = succs[0],
            _ => return false,
        }
    }
    false
}

/// Catalogue item 41: unreachable code elimination.
// CEP:WHAT Computes control reachability from Start with constant-
//          condition filtering at If nodes, blanks pure nodes not
//          data-reachable from kept anchors, and husks unreachable
//          control nodes by clearing their edges.
// CEP:WHY Folded branches leave dead arms that waste every analysis.
// CEP:STATUS complete
// CEP:FAILURE Husked control nodes keep their arena slots; compact
//          removes them. State chains are treated as always reachable
//          (effectful nodes anchor data reachability).
// CEP:ASSUMES Arm order follows successor NodeId order.
// CEP:COST O(rounds * (|N| + |E|)).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a104
pub fn eliminate_unreachable(graph: &mut Graph) -> usize {
    let start = vortex_ir::analysis::start_of(graph);
    let mut reach: BTreeSet<NodeId> = BTreeSet::new();
    if let Some(s) = start {
        let mut queue = VecDeque::from([s]);
        reach.insert(s);
        while let Some(u) = queue.pop_front() {
            let mut succs = ctrl_succs(graph, u);
            if graph.node(u).is_some_and(|n| n.op == Op::If) {
                let cond = graph.node(u).and_then(|n| n.data.first().copied());
                let taken = cond.and_then(|c| bool_const(graph, c, 8));
                if let Some(t) = taken {
                    let keep = if t { 1 } else { succs.len().min(2) };
                    let second = succs.get(1).copied();
                    succs = match (t, second) {
                        (true, Some(second)) => {
                            let first = succs[0];
                            vec![if keep == 1 { first } else { second }]
                        }
                        (false, Some(second)) => vec![second],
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
    }
    let mut data_keep: HashSet<NodeId> = HashSet::new();
    let mut queue: VecDeque<NodeId> = VecDeque::new();
    for (id, n) in graph.iter() {
        let anchor = reach.contains(&id) || n.op.class() == NodeClass::Eff;
        if anchor {
            for d in &n.data {
                if data_keep.insert(*d) {
                    queue.push_back(*d);
                }
            }
        }
    }
    while let Some(id) = queue.pop_front() {
        let Some(n) = graph.node(id) else { continue };
        for d in &n.data {
            if data_keep.insert(*d) {
                queue.push_back(*d);
            }
        }
    }
    let mut removed = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let Some(n) = graph.node(id) else { continue };
        if n.op.class() == NodeClass::Pure && !data_keep.contains(&id) && !is_husk(graph, id) {
            blank(graph, id);
            removed += 1;
            continue;
        }
        let control = matches!(
            n.op,
            Op::Start | Op::Region | Op::If | Op::Return | Op::Stop
        );
        if control && !reach.contains(&id) {
            if let Some(n) = graph.node_mut(id) {
                n.ctrl.clear();
                n.data.clear();
            }
            removed += 1;
        }
    }
    removed
}

/// Catalogue item 50: critical edge splitting.
// CEP:WHAT Inserts a pass-through Region on every edge from a branch
//          with two successors into a Region with two or more
//          predecessors, and rewires the branch's slot in the target.
// CEP:WHY Code motion needs a place to put code that runs on exactly
//          one edge.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; Phi arities are unchanged.
// CEP:ASSUMES None.
// CEP:COST O(|If| * |N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a103
pub fn split_critical_edges(graph: &mut Graph) -> usize {
    let mut pairs: Vec<(NodeId, NodeId)> = Vec::new();
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for i in ids {
        if graph.node(i).is_none_or(|n| n.op != Op::If) {
            continue;
        }
        let succs = ctrl_succs(graph, i);
        if succs.len() < 2 {
            continue;
        }
        for s in succs {
            if graph
                .node(s)
                .is_some_and(|n| n.op == Op::Region && n.ctrl.len() >= 2)
            {
                pairs.push((i, s));
            }
        }
    }
    let mut split = 0usize;
    for (i, region) in pairs {
        let passthrough = vortex_ir::Node {
            op: Op::Region,
            ty: Type::Ctrl,
            data: Vec::new(),
            ctrl: vec![i],
            state: Vec::new(),
            except: Vec::new(),
            effects: vortex_ir::EffectSet::PURE,
            fp: vortex_ir::FpSet::STRICT,
            footprint: 0,
        };
        let nid = graph.insert(passthrough);
        let mut done = false;
        if let Some(n) = graph.node_mut(region) {
            for c in n.ctrl.iter_mut() {
                if *c == i && !done {
                    *c = nid;
                    done = true;
                }
            }
        }
        if done {
            split += 1;
        }
    }
    split
}
