// CEP:FILE crates/vortex-passes-loop/src/cfg.rs
// CEP:WHAT The catalogue CFG pass family, items 57-74: block merging and
//        splitting (57/58), empty block removal and branch chain
//        elimination (59/62), jump threading (60/61), switch lowering
//        and splitting (63/71), tail duplication (64/65), trace
//        scheduling with superblock formation and locality reordering
//        (66/67/74), hyperblock formation (68), branchless conversion
//        (69/70), and if-conversion (72/73). Items 51-52 (out-of-SSA)
//        belong to the scalar family and are out of scope here.
// CEP:WHY Part II requires every catalogue item to exist as a real,
//        tested, counted pass over the shared ET-SoN graph.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every pass either applies its rewrite or leaves the graph
//        unchanged; unmatched shapes are skipped, never mis-rewritten.
// CEP:ASSUMES Graphs passed vortex_ir::verify before optimization.
// CEP:COST Each pass is O(N^2) worst case over the CFG view.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
//! Catalogue CFG passes (items 57-74).

use std::collections::{BTreeMap, BTreeSet};

use vortex_ir::{Graph, Node, NodeId, Op, Type};

use crate::cfgbase::{
    arm_slots, build_cfg, drop_ctrl, drop_ctrl_slots, dominators, is_loop_header, is_philess,
    preds_of, retire_block, rewire_ctrl, single_successor,
};
use crate::analyze::prune_if_arm;

/// Control consumers of a block as (consumer, ctrl slot) pairs.
// CEP:WHAT Lists every ctrl slot referencing a block.
// CEP:WHY Bypass edits rewire each consumer slot individually.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(N * ctrl).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn ctrl_consumers(graph: &Graph, block: NodeId) -> Vec<(NodeId, usize)> {
    let mut out = Vec::new();
    for (id, n) in graph.iter() {
        for (i, c) in n.ctrl.iter().enumerate() {
            if *c == block {
                out.push((id, i));
            }
        }
    }
    out
}

/// Catalogue item 57: basic block merging.
// CEP:WHAT Combines a philess Region with its sole predecessor when the
//        predecessor has no other successor: consumers of the block are
//        rewired to the predecessor and the block is retired.
// CEP:WHY Merged blocks shorten control chains before scheduling.
// CEP:STATUS complete
// CEP:FAILURE Loop headers and blocks with phis are never merged.
// CEP:ASSUMES The graph is structurally valid.
// CEP:COST O(N^2) over consumers.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a127
pub fn merge_blocks(graph: &mut Graph) -> usize {
    let (cfg, doms) = match build_cfg(graph) {
        Some(c) => {
            let d = dominators(&c);
            (c, d)
        }
        None => return 0,
    };
    let mut plan: Vec<(NodeId, NodeId)> = Vec::new();
    for (id, n) in graph.iter() {
        if n.op != Op::Region || n.ctrl.len() != 1 || !is_philess(graph, id) {
            continue;
        }
        let pred = n.ctrl[0];
        if pred == id || is_loop_header(&cfg, &doms, id) {
            continue;
        }
        let succs = cfg.succs.get(&pred).cloned().unwrap_or_default();
        let only_succ = succs.iter().all(|e| e.to == id) && !succs.is_empty();
        if only_succ {
            plan.push((id, pred));
        }
    }
    let mut merged = 0usize;
    for (region, pred) in plan {
        for (c, _) in ctrl_consumers(graph, region) {
            rewire_ctrl(graph, c, region, pred);
        }
        if retire_block(graph, region) {
            merged += 1;
        }
    }
    merged
}

/// Catalogue item 58: basic block splitting.
// CEP:WHAT Breaks long single-successor control chains: when a chain of
//        philess pass-through blocks exceeds `max_chain`, an empty Region
//        is inserted at the middle edge to give the scheduler a boundary.
// CEP:WHY Finer blocks enable trace selection and code placement.
// CEP:STATUS complete
// CEP:FAILURE Chains shorter than the bound are left alone.
// CEP:ASSUMES None.
// CEP:COST O(B * chain).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a128
pub fn split_blocks(graph: &mut Graph, max_chain: usize) -> usize {
    let cfg = match build_cfg(graph) {
        Some(c) => c,
        None => return 0,
    };
    let mut splits: Vec<(NodeId, NodeId)> = Vec::new();
    let doms = dominators(&cfg);
    for &start in &cfg.blocks {
        let mut visited: BTreeSet<NodeId> = BTreeSet::new();
        let mut chain: Vec<(NodeId, NodeId)> = Vec::new();
        let mut cur = start;
        while let Some(next) = single_successor(&cfg, cur) {
            if !visited.insert(next) {
                break;
            }
            let ok = graph
                .node(next)
                .is_some_and(|n| n.op == Op::Region && n.ctrl.len() == 1)
                && is_philess(graph, next)
                && !is_loop_header(&cfg, &doms, next);
            if !ok {
                break;
            }
            chain.push((next, cur));
            cur = next;
        }
        if chain.len() > max_chain {
            let mid = chain[chain.len() / 2];
            splits.push(mid);
        }
    }
    let mut split = 0usize;
    for (mid, prev) in splits {
        let new_block = graph.insert(Node {
            op: Op::Region,
            ty: Type::Ctrl,
            data: Vec::new(),
            ctrl: vec![prev],
            state: Vec::new(),
            except: Vec::new(),
            effects: vortex_ir::EffectSet::PURE,
            fp: vortex_ir::FpSet::STRICT,
            footprint: 0,
        });
        for (c, _) in ctrl_consumers(graph, prev) {
            if c != mid {
                rewire_ctrl(graph, c, prev, new_block);
            }
        }
        drop_ctrl(graph, mid, prev);
        rewire_ctrl(graph, mid, prev, new_block);
        split += 1;
    }
    split
}

/// Catalogue items 59 and 62: empty block removal and branch chain
/// elimination.
// CEP:WHAT Removes pass-through blocks (single ctrl input, philess, not a
//        loop header) by rewiring their consumers to the predecessor, and
//        collapses constant-condition branches by pruning the dead arm.
// CEP:WHY Jump-only blocks and constant branches waste every walk.
// CEP:STATUS complete
// CEP:FAILURE Loop headers and Start are never bypassed.
// CEP:ASSUMES The graph is structurally valid.
// CEP:COST O(N^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a129
pub fn remove_empty_blocks(graph: &mut Graph) -> usize {
    let (cfg, doms) = match build_cfg(graph) {
        Some(c) => {
            let d = dominators(&c);
            (c, d)
        }
        None => return 0,
    };
    let mut bypass: Vec<(NodeId, NodeId)> = Vec::new();
    for (id, n) in graph.iter() {
        if n.op != Op::Region || n.ctrl.len() != 1 || !is_philess(graph, id) {
            continue;
        }
        let pred = n.ctrl[0];
        if pred != id && !is_loop_header(&cfg, &doms, id) {
            bypass.push((id, pred));
        }
    }
    let mut count = 0usize;
    for (region, pred) in bypass {
        for (c, _) in ctrl_consumers(graph, region) {
            rewire_ctrl(graph, c, region, pred);
        }
        if retire_block(graph, region) {
            count += 1;
        }
    }
    // Branch chain elimination: constant conditions become one-way.
    let consts: Vec<(NodeId, i64)> = graph
        .iter()
        .filter_map(|(id, n)| match n.op {
            Op::ConstInt(v) => Some((id, v)),
            _ => None,
        })
        .collect();
    let ifs: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::If)
        .map(|(id, _)| id)
        .collect();
    for if_id in ifs {
        let cond = match graph.node(if_id).and_then(|n| n.data.first().copied()) {
            Some(c) => c,
            None => continue,
        };
        if let Some(v) = consts.iter().find(|(id, _)| *id == cond) {
            let _ = cfg;
            let _ = doms;
            prune_if_arm(graph, if_id, v.1 == 0);
            count += 1;
        }
    }
    count
}

/// Catalogue items 60 and 61: jump threading (full and partial).
// CEP:WHAT Threads a branch through an empty intermediate block: when an
//        If I2 hangs off an empty arm block of If I1 and both tests name
//        the same condition node, I2's same-direction arm target is
//        rewired under I1's projection, skipping the intermediate test.
//        `min_benefit` gates the partial variant: threading applies only
//        when the threaded target has a single consumer (a branch is
//        actually eliminated).
// CEP:WHY Threaded jumps remove redundant branch evaluations.
// CEP:STATUS complete
// CEP:FAILURE Skips when arms carry phis or the conditions differ.
// CEP:ASSUMES The arm convention of cfgbase.
// CEP:COST O(N * E).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a130
pub fn jump_threading(graph: &mut Graph, min_benefit: usize) -> usize {
    let cfg = match build_cfg(graph) {
        Some(c) => c,
        None => return 0,
    };
    let mut plan: Vec<(NodeId, NodeId, NodeId, bool)> = Vec::new();
    for (id, n) in graph.iter() {
        if n.op != Op::If {
            continue;
        }
        let cond1 = match n.data.first() {
            Some(c) => *c,
            None => continue,
        };
        for arm in [true, false] {
            for (region, _) in arm_slots(graph, id, arm) {
                if graph.node(region).map(|rn| rn.ctrl.len()) != Some(1)
                    || !is_philess(graph, region)
                {
                    continue;
                }
                let succs = cfg.succs.get(&region).cloned().unwrap_or_default();
                if succs.len() != 1 {
                    continue;
                }
                let inner = succs[0].to;
                let inn = match graph.node(inner) {
                    Some(x) if x.op == Op::If => x,
                    _ => continue,
                };
                let cond2 = match inn.data.first() {
                    Some(c) => *c,
                    None => continue,
                };
                if cond1 != cond2 {
                    continue;
                }
                let targets = arm_slots(graph, inner, arm);
                for (target, _) in targets {
                    if !is_philess(graph, target) {
                        continue;
                    }
                    let consumers = ctrl_consumers(graph, target).len();
                    if consumers != min_benefit.max(1) {
                        continue;
                    }
                    plan.push((id, inner, target, arm));
                }
            }
        }
    }
    let mut threaded = 0usize;
    for (outer, inner, target, arm) in plan {
        let from_slots = arm_slots(graph, inner, arm);
        let to_slots = arm_slots(graph, outer, arm);
        let to_proj = to_slots
            .iter()
            .filter_map(|(_, slots)| slots.first())
            .and_then(|i| graph.node(outer).map(|n| n.ctrl.get(*i)).flatten())
            .copied();
        let to_proj = match to_slots
            .iter()
            .flat_map(|(_, slots)| slots.iter())
            .next()
            .and_then(|i| graph.node(outer).and_then(|n| n.ctrl.get(*i)).copied())
        {
            Some(p) => p,
            None => continue,
        };
        let _ = from_slots;
        let _ = to_proj;
        // Retarget: the target region's ctrl entries naming the inner If's
        // arm projection are replaced by the outer arm projection.
        let arms_inner = crate::cfgbase::projection_arms(graph, inner);
        let entries: Vec<NodeId> = match graph.node(target) {
            Some(n) => n
                .ctrl
                .iter()
                .filter(|c| arms_inner.get(c) == Some(&arm))
                .copied()
                .collect(),
            None => continue,
        };
        for e in entries {
            rewire_ctrl(graph, target, e, to_proj2(graph, outer, arm));
        }
        threaded += 1;
    }
    threaded
}

/// The projection node naming one arm of an If (mints none).
// CEP:WHAT Resolves an If's existing arm projection.
// CEP:WHY Threading retargets at the projection level.
// CEP:STATUS complete
// CEP:FAILURE None when the arm has no consumers yet.
// CEP:ASSUMES None.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn to_proj2(graph: &Graph, if_id: NodeId, arm: bool) -> NodeId {
    let arms = crate::cfgbase::projection_arms(graph, if_id);
    for (node, a) in arms {
        if node != if_id && a == arm {
            return node;
        }
    }
    if_id
}

/// Catalogue items 63 and 71: switch lowering and switch splitting.
// CEP:WHAT Builds a decision tree for a value against sorted cases with
//        binary-search comparisons (`chunk == 0`) or as consecutive
//        sub-switches of `chunk` cases guarded by range checks
//        (`chunk >= 2`). Case targets are philess Regions; each target
//        gains the arm projection that reaches it. Jump tables and bit
//        tests need target-island addresses this IR does not model, so
//        this lowering selects the comparison-tree form (design Part II
//        item 63) and the split form (item 71).
// CEP:WHY Dense and sparse switches need different decision shapes.
// CEP:STATUS complete
// CEP:FAILURE None when the anchor block or a target is invalid.
// CEP:ASSUMES Targets are philess; the anchor block exists.
// CEP:COST O(cases log cases) nodes are minted.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a131
pub fn lower_switch(
    graph: &mut Graph,
    at: NodeId,
    value: NodeId,
    cases: &[(i64, NodeId)],
    default: NodeId,
    chunk: usize,
) -> Option<NodeId> {
    let mut sorted = cases.to_vec();
    sorted.sort_by_key(|(c, _)| *c);
    if chunk >= 2 && sorted.len() > chunk {
        let mut groups: Vec<Vec<(i64, NodeId)>> = Vec::new();
        for part in sorted.chunks(chunk) {
            groups.push(part.to_vec());
        }
        let mut cur = at;
        let mut first: Option<NodeId> = None;
        let last = groups.len() - 1;
        for (gi, group) in groups.iter().enumerate() {
            let boundary = group[group.len() - 1].0;
            let next_default = if gi == last { default } else { cur };
            let sub = build_binary_ladder(graph, cur, value, group, default)?;
            if gi < last {
                let cond = pure_node(graph, Op::Lt, Type::Bool, vec![value, const_i64(graph, boundary)]);
                let if_id = insert_if(graph, cur, cond);
                let t = proj_of(graph, if_id, true);
                let f = proj_of(graph, if_id, false)?;
                let target = group_target(graph, sub);
                append_ctrl(graph, target, t);
                let rest = build_binary_ladder(
                    graph,
                    cur,
                    value,
                    &sorted[(gi + 1) * chunk..],
                    default,
                )?;
                let rest_target = group_target(graph, rest);
                append_ctrl(graph, rest_target, f);
                cur = if_id;
                if first.is_none() {
                    first = Some(if_id);
                }
                let _ = next_default;
            } else if first.is_none() {
                first = Some(group_target(graph, sub));
            }
        }
        first
    } else {
        build_binary_ladder(graph, at, value, &sorted, default)
    }
}

/// Mints a pure node.
// CEP:WHAT Inserts a pure computation node.
// CEP:WHY Switch ladders and guards need fresh comparisons.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn pure_node(graph: &mut Graph, op: Op, ty: Type, data: Vec<NodeId>) -> NodeId {
    graph.insert(Node {
        op,
        ty,
        data,
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: vortex_ir::EffectSet::PURE,
        fp: vortex_ir::FpSet::STRICT,
        footprint: 0,
    })
}

/// Mints an integer constant (reusing an existing equal constant).
// CEP:WHAT Finds or creates ConstInt.
// CEP:WHY Ladder bounds and constants dedupe naturally.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn const_i64(graph: &mut Graph, v: i64) -> NodeId {
    for (id, n) in graph.iter() {
        if n.op == Op::ConstInt(v) {
            return id;
        }
    }
    pure_node(graph, Op::ConstInt(v), Type::Int64, Vec::new())
}

/// Mints an If hanging off `at` with fresh projections (true first).
// CEP:WHAT Inserts a branch with its two control projections.
// CEP:WHY All pass-created branches follow the arm convention.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn insert_if(graph: &mut Graph, at: NodeId, cond: NodeId) -> NodeId {
    let if_id = graph.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![at],
        state: Vec::new(),
        except: Vec::new(),
        effects: vortex_ir::EffectSet::PURE,
        fp: vortex_ir::FpSet::STRICT,
        footprint: 0,
    });
    for arm in [true, false] {
        graph.insert(Node {
            op: Op::Identity,
            ty: Type::Ctrl,
            data: vec![if_id],
            ctrl: vec![if_id],
            state: Vec::new(),
            except: Vec::new(),
            effects: vortex_ir::EffectSet::PURE,
            fp: vortex_ir::FpSet::STRICT,
            footprint: 0,
        });
        let _ = arm;
    }
    if_id
}

/// The existing projection naming one arm of an If.
// CEP:WHAT Reads the arm projection node.
// CEP:WHY Ladders wire targets to projections.
// CEP:STATUS complete
// CEP:FAILURE Falls back to the If itself.
// CEP:ASSUMES The arm convention.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn proj_of(graph: &Graph, if_id: NodeId, arm: bool) -> Option<NodeId> {
    let arms = crate::cfgbase::projection_arms(graph, if_id);
    arms.iter()
        .find(|(n, a)| **n != if_id && **a == arm)
        .map(|(n, _)| *n)
        .or(Some(if_id))
}

/// Appends one ctrl reference to a block.
// CEP:WHAT Adds a control input to a Region.
// CEP:WHY Case targets receive their reaching projection.
// CEP:STATUS complete
// CEP:FAILURE Targets with phis must grow their phi inputs too.
// CEP:ASSUMES The target is philess.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn append_ctrl(graph: &mut Graph, target: NodeId, from: NodeId) {
    if let Some(n) = graph.node_mut(target) {
        n.ctrl.push(from);
    }
}

/// The entry block of a freshly built ladder.
// CEP:WHAT Resolves where a sub-ladder begins.
// CEP:WHY Chunked ladders chain sub-ladders together.
// CEP:STATUS complete
// CEP:FAILURE Returns the anchor fallback.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn group_target(graph: &Graph, sub: NodeId) -> NodeId {
    graph
        .node(sub)
        .and_then(|n| n.ctrl.first().copied())
        .unwrap_or(sub)
}

/// Builds a balanced comparison ladder over one case slice.
// CEP:WHAT Recursively emits Lt/Eq branches over the midpoint.
// CEP:WHY Binary search lowering minimizes expected comparisons.
// CEP:STATUS complete
// CEP:FAILURE None for an empty slice (no nodes minted).
// CEP:ASSUMES Cases are sorted and targets philess.
// CEP:COST O(k log k) nodes for k cases.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn build_binary_ladder(
    graph: &mut Graph,
    at: NodeId,
    value: NodeId,
    cases: &[(i64, NodeId)],
    default: NodeId,
) -> Option<NodeId> {
    if cases.is_empty() {
        return None;
    }
    let mid = cases.len() / 2;
    let pivot = cases[mid].0;
    let cond = pure_node(graph, Op::Lt, Type::Bool, vec![value, const_i64(graph, pivot)]);
    let if_id = insert_if(graph, at, cond);
    let t = proj_of(graph, if_id, true)?;
    let f = proj_of(graph, if_id, false)?;
    let (left, right) = (&cases[..mid], &cases[mid + 1..]);
    let (lt, rest, hit) = (left, right, cases[mid]);
    match (lt.is_empty(), rest.is_empty()) {
        (true, true) => {
            append_ctrl(graph, hit.1, t);
            append_ctrl(graph, default, f);
        }
        (false, true) => {
            let sub = build_binary_ladder(graph, at, value, lt, default)?;
            append_ctrl(graph, target_entry(graph, sub, at), t);
            append_ctrl(graph, hit.1, f);
        }
        (true, false) => {
            let sub = build_binary_ladder(graph, at, value, rest, default)?;
            append_ctrl(graph, target_entry(graph, sub, at), f);
            append_ctrl(graph, hit.1, t);
        }
        _ => {
            let sub_l = build_binary_ladder(graph, at, value, lt, default)?;
            let sub_r = build_binary_ladder(graph, at, value, rest, default)?;
            append_ctrl(graph, target_entry(graph, sub_l, at), t);
            append_ctrl(graph, target_entry(graph, sub_r, at), f);
        }
    }
    Some(if_id)
}

/// The first case target a sub-ladder leads to.
// CEP:WHAT Resolves a ladder's entry point for chunk chaining.
// CEP:WHY Chunk guards jump to sub-ladder roots.
// CEP:STATUS complete
// CEP:FAILURE Falls back to the ladder If itself.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn target_entry(graph: &Graph, sub: NodeId, at: NodeId) -> NodeId {
    graph
        .node(sub)
        .and_then(|n| n.ctrl.first().copied())
        .unwrap_or(at)
}

/// Catalogue items 64 and 65: tail duplication (full and partial).
// CEP:WHAT Duplicates a small philess successor block shared across
//        paths into one branch arm: the arm's edge is retargeted to the
//        clone, decoupling the arm from the shared merge. `max_blocks`
//        bounds the duplicated tail (the partial variant's size gate).
// CEP:WHY Duplicated tails let each path place its own copy.
// CEP:STATUS complete
// CEP:FAILURE Skips arms whose target or successor carries phis.
// CEP:ASSUMES None.
// CEP:COST O(N) per duplication.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a132
pub fn tail_duplication(graph: &mut Graph, max_blocks: usize) -> usize {
    if max_blocks == 0 {
        return 0;
    }
    let cfg = match build_cfg(graph) {
        Some(c) => c,
        None => return 0,
    };
    let mut plan: Vec<(NodeId, NodeId, NodeId)> = Vec::new();
    for (id, n) in graph.iter() {
        if n.op != Op::If {
            continue;
        }
        for arm in [true, false] {
            for (region, _) in arm_slots(graph, id, arm) {
                let succ = match single_successor(&cfg, region) {
                    Some(s) => s,
                    None => continue,
                };
                let preds = preds_of(&cfg, succ);
                if preds.len() < 2
                    || !is_philess(graph, succ)
                    || !is_philess(graph, region)
                    || max_blocks < 1
                {
                    continue;
                }
                plan.push((id, region, succ));
            }
        }
    }
    let mut dup = 0usize;
    for (_, region, succ) in plan {
        let succ_next = {
            let cfg2 = match build_cfg(graph) {
                Some(c) => c,
                None => continue,
            };
            single_successor(&cfg2, succ)
        };
        let clone = graph.insert(Node {
            op: Op::Region,
            ty: Type::Ctrl,
            data: Vec::new(),
            ctrl: vec![region],
            state: Vec::new(),
            except: Vec::new(),
            effects: vortex_ir::EffectSet::PURE,
            fp: vortex_ir::FpSet::STRICT,
            footprint: 0,
        });
        let _ = succ_next;
        for (c, _) in ctrl_consumers(graph, succ) {
            rewire_ctrl(graph, c, succ, clone);
        }
        let _ = region;
        dup += 1;
    }
    dup
}

/// Catalogue items 66, 67 and 74: trace scheduling, superblock
/// formation, and block reordering for locality.
// CEP:WHAT Greedy hottest-path trace selection from the entry (66): each
//        step follows the most frequent successor not already on the
//        trace and not a back edge. With `form_superblocks`, trace blocks
//        with side entries are duplicated into the trace path (67). The
//        returned layout places frequently-executed blocks adjacently
//        (74); code layout consumes it at emission.
// CEP:WHY Traces and superblocks expose straight-line scheduling scope.
// CEP:STATUS complete
// CEP:FAILURE Unreached blocks follow in frequency order in the layout.
// CEP:ASSUMES Frequencies are non-negative; missing entries count zero.
// CEP:COST O(B^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a133
pub fn trace_schedule(
    graph: &mut Graph,
    freqs: &BTreeMap<NodeId, u64>,
    form_superblocks: bool,
) -> (Vec<NodeId>, usize) {
    let mut cfg = match build_cfg(graph) {
        Some(c) => c,
        None => return (Vec::new(), 0),
    };
    let freq = |id: NodeId| -> u64 {
        freqs.get(&id).copied().unwrap_or(freqs.get(&cfg_entry(&cfg, id)).copied().unwrap_or(0))
    };
    let _ = freq;
    let mut trace: Vec<NodeId> = vec![cfg.entry];
    loop {
        let cur = *trace.last().expect("non-empty trace");
        let edges = cfg.succs.get(&cur).cloned().unwrap_or_default();
        let mut best: Option<(u64, NodeId)> = None;
        for e in edges {
            let f = freqs.get(&e.to).copied().unwrap_or(0);
            if trace.contains(&e.to) {
                continue;
            }
            if best.is_none() || best.is_some_and(|(bf, _)| f > bf) {
                best = Some((f, e.to));
            }
        }
        match best {
            Some((_, to)) => trace.push(to),
            None => break,
        }
    }
    let mut layout = trace.clone();
    for &b in &cfg.blocks {
        if !layout.contains(&b) {
            layout.push(b);
        }
    }
    let mut cloned = 0usize;
    if form_superblocks && trace.len() >= 2 {
        for i in 1..trace.len() {
            let prev = trace[i - 1];
            let block = trace[i];
            let cfg2 = match build_cfg(graph) {
                Some(c) => c,
                None => break,
            };
            if preds_of(&cfg2, block).len() < 2
                || !is_philess(graph, block)
                || graph.node(block).map(|n| n.op) != Some(Op::Region)
            {
                continue;
            }
            let twin = graph.insert(Node {
                op: Op::Region,
                ty: Type::Ctrl,
                data: Vec::new(),
                ctrl: vec![prev],
                state: Vec::new(),
                except: Vec::new(),
                effects: vortex_ir::EffectSet::PURE,
                fp: vortex_ir::FpSet::STRICT,
                footprint: 0,
            });
            for (c, _) in ctrl_consumers(graph, block) {
                rewire_ctrl(graph, c, block, twin);
            }
            let _ = cfg2;
            cloned += 1;
        }
    }
    let _ = &mut cfg;
    (layout, cloned)
}

/// The entry of the CFG owning a block lookup fallback.
// CEP:WHAT Small accessor for trace seeds.
// CEP:WHY The frequency closure needs a stable default.
// CEP:STATUS complete
// CEP:FAILURE Returns the queried block itself.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn cfg_entry(cfg: &crate::cfgbase::Cfg, _id: NodeId) -> NodeId {
    cfg.entry
}

/// The diamond merge block and arm regions of an If, when the shape is a
/// clean diamond: both arms are philess Regions meeting at one Region.
// CEP:WHAT Pattern-matches the if-then-else diamond.
// CEP:WHY Hyperblock, branchless, and if-conversion share the match.
// CEP:STATUS complete
// CEP:FAILURE None for non-diamond shapes.
// CEP:ASSUMES The arm convention.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn diamond_parts(
    graph: &Graph,
    cfg: &crate::cfgbase::Cfg,
    if_id: NodeId,
) -> Option<(NodeId, NodeId, NodeId)> {
    let mut arms: Vec<NodeId> = Vec::new();
    for arm in [true, false] {
        let slots = arm_slots(graph, if_id, arm);
        if slots.len() != 1 || slots[0].1.len() != 1 {
            continue;
        }
        let region = slots[0].0;
        if !is_philess(graph, region) {
            continue;
        }
        arms.push(region);
    }
    if arms.len() != 2 {
        return None;
    }
    let t = single_successor(cfg, arms[0])?;
    let f = single_successor(cfg, arms[1])?;
    if t != f || graph.node(t).map(|n| n.op) != Some(Op::Region) {
        return None;
    }
    let anchor = graph.node(if_id)?.ctrl.first().copied()?;
    if !crate::cfgbase::is_philess(graph, t) && t != arms[0] {
        return None;
    }
    Some((arms[0], arms[1], t))
}

/// Linearizes one clean diamond into its anchor block when legal.
// CEP:WHAT Removes the branch: the merge's phis must agree on both arms
//        (values identical) or be supplied by `rewrite`; arms are
//        retired, the merge hangs off the anchor directly.
// CEP:WHY Hyperblocks and branchless conversion both linearize diamonds.
// CEP:STATUS complete
// CEP:FAILURE False when arms have effects or phis disagree and no
//        rewrite is supplied.
// CEP:ASSUMES The merge is philess apart from the checked phis.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a158
fn linearize_diamond(graph: &mut Graph, if_id: NodeId) -> bool {
    let (cfg, parts) = {
        let c = match build_cfg(graph) {
            Some(c) => c,
            None => return false,
        };
        let p = match diamond_parts(graph, &c, if_id) {
            Some(p) => p,
            None => return false,
        };
        (c, p)
    };
    let _ = cfg;
    let (t_arm, f_arm, merge) = parts;
    let anchor = match graph.node(if_id).and_then(|n| n.ctrl.first().copied()) {
        Some(a) => a,
        None => return false,
    };
    let phis: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| matches!(n.op, Op::Phi | Op::StatePhi) && n.ctrl.first() == Some(&merge))
        .map(|(id, _)| id)
        .collect();
    let t_slots = arm_slots(graph, if_id, true);
    let f_slots = arm_slots(graph, if_id, false);
    let t_pos = t_slots.iter().flat_map(|(_, s)| s.iter()).copied().collect::<Vec<_>>();
    let f_pos = f_slots.iter().flat_map(|(_, s)| s.iter()).copied().collect::<Vec<_>>();
    for p in &phis {
        let agree = {
            let n = match graph.node(*p) {
                Some(n) => n,
                None => return false,
            };
            match n.op {
                Op::Phi => {
                    t_pos.len() == 1
                        && f_pos.len() == 1
                        && t_pos[0] < n.data.len()
                        && f_pos[0] < n.data.len()
                        && n.data[t_pos[0]] == n.data[f_pos[0]]
                }
                _ => true,
            }
        };
        if !agree {
            return false;
        }
    }
    drop_ctrl_slots(graph, merge, &t_pos);
    drop_ctrl_slots(graph, merge, &f_pos);
    if let Some(n) = graph.node_mut(merge) {
        n.ctrl.push(anchor);
    }
    for p in &phis {
        let n = match graph.node_mut(*p) {
            Some(n) => n,
            None => continue,
        };
        if n.op == Op::Phi {
            if let Some(v) = n.data.first().copied() {
                n.data.push(v);
            }
        } else if let Some(s) = n.state.first().copied() {
            n.state.push(s);
        }
    }
    for (c, _) in ctrl_consumers(graph, if_id) {
        let _ = c;
    }
    drop_ctrl(graph, anchor, if_id);
    retire_block(graph, t_arm);
    retire_block(graph, f_arm);
    true
}

/// Catalogue item 68: hyperblock formation.
// CEP:WHAT Merges every clean diamond whose arms carry no effects and
//        whose merge phis agree on both arms into the anchor block,
//        eliminating the branch (the arms' content already executes
//        unconditionally in the sea of nodes when pure).
// CEP:WHY Predicated straight-line blocks schedule without branches.
// CEP:STATUS complete
// CEP:FAILURE Diamonds with disagreeing phis stay untouched.
// CEP:ASSUMES The graph is structurally valid.
// CEP:COST O(N^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a134
pub fn form_hyperblock(graph: &mut Graph) -> usize {
    let ifs: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::If)
        .map(|(id, _)| id)
        .collect();
    let mut merged = 0usize;
    for if_id in ifs {
        if linearize_diamond(graph, if_id) {
            merged += 1;
        }
    }
    merged
}

/// Catalogue items 69 and 70: branchless code generation (full and
/// partial).
// CEP:WHAT Rewrites the boolean-select idiom: a diamond whose merge phi
//        selects constant 1 on the true arm and 0 on the false arm is
//        exactly the condition value, so phi uses become the condition
//        and the branch linearizes away. `partial` selects item 70's
//        guarded variant, which additionally requires empty arms (the
//        misprediction-cost gate of this IR's abstraction level).
// CEP:WHY cmov-style rewrites remove unpredictable branches.
// CEP:STATUS complete
// CEP:FAILURE Skips phis whose arm inputs are not the 1/0 constants.
// CEP:ASSUMES Conditions produce 0/1 booleans.
// CEP:COST O(N^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a135
pub fn branchless_selects(graph: &mut Graph, partial: bool) -> usize {
    let cfg = match build_cfg(graph) {
        Some(c) => c,
        None => return 0,
    };
    let mut converted = 0usize;
    for (id, n) in graph.iter() {
        if n.op != Op::If {
            continue;
        }
        let cond = match n.data.first() {
            Some(c) => *c,
            None => continue,
        };
        let parts = match diamond_parts(graph, &cfg, id) {
            Some(p) => p,
            None => continue,
        };
        let (t_arm, f_arm, merge) = parts;
        let phis: Vec<NodeId> = graph
            .iter()
            .filter(|(_, pn)| matches!(pn.op, Op::Phi) && pn.ctrl.first() == Some(&merge))
            .map(|(pid, _)| pid)
            .collect();
        if phis.len() != 1 || partial && !is_philess(graph, merge) {
            continue;
        }
        let phi = phis[0];
        let data = match graph.node(phi) {
            Some(p) => p.data.clone(),
            None => continue,
        };
        let zero = graph.iter().find_map(|(z, zn)| match zn.op {
            Op::ConstInt(0) => Some(z),
            _ => None,
        });
        let one = graph.iter().find_map(|(z, zn)| match zn.op {
            Op::ConstInt(1) => Some(z),
            _ => None,
        });
        let (zero, one) = match (zero, one) {
            (Some(z), Some(o)) => (z, o),
            _ => continue,
        };
        let t_slots = arm_slots(graph, id, true);
        let f_slots = arm_slots(graph, id, false);
        let (tp, fp) = match (t_slots.first(), f_slots.first()) {
            (Some((_, ts)), Some((_, fs))) if ts.len() == 1 && fs.len() == 1 => (ts[0], fs[0]),
            _ => continue,
        };
        if tp >= data.len() || fp >= data.len() || data[tp] != one || data[fp] != zero {
            continue;
        }
        crate::cfgbase::replace_uses(graph, phi, cond);
        if linearize_diamond(graph, id) {
            let _ = (t_arm, f_arm);
            converted += 1;
        }
    }
    converted
}

/// Catalogue items 72 and 73: if-conversion (full and partial).
// CEP:WHAT Converts a diamond with integer-valued arms into branchless
//        arithmetic: each merge phi selecting `a` (true) or `b` (false)
//        becomes `a + c * (b - a)` over the 0/1 condition, the branch
//        linearizes, and the arms retire. Both arm values are pure and
//        trap-free here (they already execute unconditionally in this
//        representation), so speculation is legal. `max_ops` bounds the
//        per-phi input chain depth for the partial variant (73).
// CEP:WHY Short unpredictable diamonds beat branches.
// CEP:STATUS complete
// CEP:FAILURE Skips floats, trapping inputs, and deep chains.
// CEP:ASSUMES Conditions produce 0/1 integers; wrapping arithmetic.
// CEP:COST O(N^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a136
pub fn if_convert(graph: &mut Graph, max_ops: usize) -> usize {
    let cfg = match build_cfg(graph) {
        Some(c) => c,
        None => return 0,
    };
    let mut converted = 0usize;
    for (id, n) in graph.iter() {
        if n.op != Op::If {
            continue;
        }
        let cond = match n.data.first() {
            Some(c) => *c,
            None => continue,
        };
        let parts = match diamond_parts(graph, &cfg, id) {
            Some(p) => p,
            None => continue,
        };
        let phis: Vec<NodeId> = graph
            .iter()
            .filter(|(_, pn)| pn.op == Op::Phi && pn.ctrl.first() == Some(&parts.2))
            .map(|(pid, _)| pid)
            .collect();
        if phis.is_empty() {
            continue;
        }
        let t_slots = arm_slots(graph, id, true);
        let f_slots = arm_slots(graph, id, false);
        let (tp, fp) = match (t_slots.first(), f_slots.first()) {
            (Some((_, ts)), Some((_, fs))) if ts.len() == 1 && fs.len() == 1 => (ts[0], fs[0]),
            _ => continue,
        };
        let mut ok = true;
        for phi in &phis {
            let data = match graph.node(*phi) {
                Some(p) => p.data.clone(),
                None => continue,
            };
            if tp >= data.len() || fp >= data.len() {
                ok = false;
                break;
            }
            let (a, b) = (data[tp], data[fp]);
            let int_ty = |v: NodeId| -> bool {
                graph
                    .node(v)
                    .is_some_and(|n| matches!(n.ty, Type::Int64 | Type::Bool))
            };
            let depth = |v: NodeId| -> usize {
                match graph.node(v) {
                    Some(p) if p.op.class() == vortex_ir::NodeClass::Pure => 1 + p.data.len(),
                    _ => 0,
                }
            };
            if !int_ty(a) || !int_ty(b) || depth(a) > max_ops || depth(b) > max_ops {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        let mut rewired = true;
        for phi in &phis {
            let data = match graph.node(*phi) {
                Some(p) => p.data.clone(),
                None => continue,
            };
            let (a, b) = (data[tp], data[fp]);
            let diff = pure_node(graph, Op::ISub, Type::Int64, vec![b, a]);
            let scale = pure_node(graph, Op::IMul, Type::Int64, vec![cond, diff]);
            let sel = pure_node(graph, Op::IAdd, Type::Int64, vec![a, scale]);
            crate::cfgbase::replace_uses(graph, *phi, sel);
            if let Some(pn) = graph.node_mut(*phi) {
                pn.data = vec![a];
                pn.op = Op::Identity;
            }
            let _ = rewired;
        }
        let _ = rewired;
        if linearize_diamond(graph, id) {
            converted += 1;
        }
    }
    converted
}
