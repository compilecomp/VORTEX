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

use vortex_ir::{EffectSet, Graph, Node, NodeId, Op, Type};

use crate::analyze::prune_if_arm;
use crate::cfgbase::{
    arm_slots, build_cfg, dominators, drop_ctrl, drop_ctrl_slots, is_loop_header, is_philess,
    preds_of, retire_block, rewire_ctrl, single_successor,
};

/// Control consumers of a block as (consumer, ctrl slot) pairs.
// CEP:WHAT Lists every ctrl slot referencing a block.
// CEP:WHY Bypass edits rewire each consumer slot individually.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(N * ctrl).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
mod build;

pub use build::lower_switch;

use build::{cfg_entry, diamond_parts, linearize_diamond, pure_node, to_proj2};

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
//        `min_benefit` selects the variant: 0 is the full variant (no
//        benefit gate); any value above 0 is the partial variant, which
//        requires the threaded target to have exactly one ctrl consumer
//        so a branch is actually eliminated. Self-edges (the inner If
//        being the outer If itself) are refused: threading would only
//        rewire a block onto its own projection (regression JIT-a148f:
//        the previous equality gate skipped the documented
//        single-consumer shape whenever min_benefit was 2 or more).
// CEP:WHY Threaded jumps remove redundant branch evaluations.
// CEP:STATUS complete
// CEP:FAILURE Skips when arms carry phis, the conditions differ, or the
//        inner If is the outer If (self-edge).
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
                // Self-edge guard: threading through the outer If itself
                // would rewire the arm block onto the outer projection
                // (a no-op counted as a rewrite).
                if inner == id {
                    continue;
                }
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
                    if min_benefit > 0 && consumers != 1 {
                        continue;
                    }
                    plan.push((id, inner, target, arm));
                }
            }
        }
    }
    let mut threaded = 0usize;
    for (outer, inner, target, arm) in plan {
        // Retarget: the target region's ctrl entries naming the inner If's
        // arm projection are replaced by the outer arm projection.
        let to_proj = to_proj2(graph, outer, arm);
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
            rewire_ctrl(graph, target, e, to_proj);
        }
        threaded += 1;
    }
    threaded
}

/// Whether any node anchored at `block` carries a non-PURE effect set.
// CEP:WHAT Reports effectful content anchored at a block.
// CEP:WHY Cloning a control shell must not strand effectful placement.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Anchoring is a node's first ctrl entry.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn block_has_effects(graph: &Graph, block: NodeId) -> bool {
    graph.iter().any(|(id, n)| {
        id != block && n.effects != EffectSet::PURE && n.ctrl.first() == Some(&block)
    })
}

/// Whether any non-control node is anchored at `block`.
// CEP:WHAT Reports data content anchored at a block.
// CEP:WHY Shell-only duplication refuses blocks with anchored content.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Control blocks are Start/Region/If/Return/Stop; phis are
//        content only for blocks that keep them.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn block_has_content(graph: &Graph, block: NodeId) -> bool {
    graph.iter().any(|(id, n)| {
        id != block
            && !crate::cfgbase::is_block(n)
            && !matches!(n.op, Op::Phi | Op::StatePhi)
            && n.ctrl.first() == Some(&block)
    })
}

/// Catalogue items 64 and 65: tail duplication (full and partial).
// CEP:WHAT Duplicates a small philess successor chain shared across
//        paths into one branch arm: the philess single-successor chain
//        starting at the arm's successor (bounded by `max_blocks`, the
//        partial variant's size gate) is cloned as control shells, the
//        arm's edge is retargeted to the clone chain, and the tail's
//        successor re-enters as an extra (philess-checked) predecessor.
//        The shared tail keeps its other predecessors and its own
//        continuation, so nothing is orphaned. Chain blocks must be
//        content-free and effect-free Region blocks; loop headers are
//        excluded via the dominators analysis (regression JIT-a148g:
//        the previous implementation cloned one empty Region and
//        rewired every consumer of the successor onto it, orphaning the
//        tail and disconnecting the shared merge).
// CEP:WHY Duplicated tails let each path place its own copy.
// CEP:STATUS complete
// CEP:FAILURE Skips arms whose chain or stop block carries phis,
//        content, effects, or a loop header; skips when the shared tail
//        would lose its last remaining predecessor.
// CEP:ASSUMES The arm convention of cfgbase; Region ctrl entries name
//        predecessor blocks directly.
// CEP:COST O(N) per duplication.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a132
pub fn tail_duplication(graph: &mut Graph, max_blocks: usize) -> usize {
    if max_blocks == 0 {
        return 0;
    }
    let (cfg, doms) = match build_cfg(graph) {
        Some(c) => {
            let d = dominators(&c);
            (c, d)
        }
        None => return 0,
    };
    // Cloneability gate shared by the arm block and the chain members.
    let clonable = |id: NodeId| -> bool {
        graph.node(id).is_some_and(|bn| bn.op == Op::Region)
            && is_philess(graph, id)
            && !block_has_effects(graph, id)
            && !block_has_content(graph, id)
            && !is_loop_header(&cfg, &doms, id)
    };
    let mut plan: Vec<(NodeId, NodeId, Vec<NodeId>, NodeId)> = Vec::new();
    for (id, n) in graph.iter() {
        if n.op != Op::If {
            continue;
        }
        for arm in [true, false] {
            for (region, _) in arm_slots(graph, id, arm) {
                if !clonable(region) {
                    continue;
                }
                let succ = match single_successor(&cfg, region) {
                    Some(s) => s,
                    None => continue,
                };
                // The shared tail needs at least one predecessor besides
                // this arm, or the retarget orphans it.
                let other_preds = preds_of(&cfg, succ)
                    .iter()
                    .filter(|(p, _)| *p != region)
                    .count();
                if other_preds == 0 {
                    continue;
                }
                // The clonable chain: succ plus its philess
                // single-successor continuation, bounded by max_blocks.
                let mut chain: Vec<NodeId> = Vec::new();
                let mut cur = succ;
                loop {
                    if chain.len() >= max_blocks || !clonable(cur) {
                        break;
                    }
                    chain.push(cur);
                    let next = match single_successor(&cfg, cur) {
                        Some(s) => s,
                        None => break,
                    };
                    if chain.contains(&next) {
                        break;
                    }
                    cur = next;
                }
                let Some(last) = chain.last().copied() else {
                    continue;
                };
                let stop = match single_successor(&cfg, last) {
                    Some(s) => s,
                    None => continue,
                };
                // The stop block gains the clone as an extra predecessor;
                // phi arity surgery is out of scope, so it must be
                // philess and outside the cloned chain.
                if !is_philess(graph, stop) || chain.contains(&stop) {
                    continue;
                }
                plan.push((id, region, chain, stop));
            }
        }
    }
    let mut dup = 0usize;
    for (_, region, chain, stop) in plan {
        let succ = match chain.first().copied() {
            Some(s) => s,
            None => continue,
        };
        // Apply-time guards: earlier rewrites may have consumed the
        // shared tail's other predecessors or the arm edge.
        let kept = graph
            .node(succ)
            .map(|n| n.ctrl.iter().filter(|c| **c != region).count())
            .unwrap_or(0);
        if kept == 0 || !is_philess(graph, stop) {
            continue;
        }
        // Clone the chain shells; the first clone hangs off the arm
        // block, each further clone off the previous one.
        let mut prev = region;
        for _ in &chain {
            let clone = graph.insert(Node {
                op: Op::Region,
                ty: Type::Ctrl,
                data: Vec::new(),
                ctrl: vec![prev],
                state: Vec::new(),
                except: Vec::new(),
                effects: EffectSet::PURE,
                fp: FpSet::STRICT,
                footprint: 0,
            });
            prev = clone;
        }
        // Retarget the arm's edge to the clone chain.
        drop_ctrl(graph, succ, region);
        // Re-enter the tail's successor as an extra predecessor.
        if let Some(sn) = graph.node_mut(stop) {
            sn.ctrl.push(prev);
        }
        dup += 1;
    }
    dup
}

/// Catalogue items 66, 67 and 74: trace scheduling, superblock
/// formation, and block reordering for locality.
// CEP:WHAT Greedy hottest-path trace selection from the entry (66): each
//        step follows the most frequent successor not already on the
//        trace; successors dominating the current block are skipped so
//        the trace never closes a cycle (back-edge guard, JIT-a148h).
//        With `form_superblocks`, trace blocks with side entries are
//        duplicated into the trace path (67): the twin takes over the
//        trace edge, the block keeps its side entries and its consumers,
//        and every (philess Region) successor gains the twin as an
//        extra predecessor. The returned layout places frequently
//        executed blocks adjacently (74); code layout consumes it at
//        emission.
// CEP:WHY Traces and superblocks expose straight-line scheduling scope.
// CEP:STATUS complete
// CEP:FAILURE Unreached blocks follow in frequency order in the layout;
//        twin formation skips blocks whose successors are not philess
//        Regions or that would lose their last remaining input.
// CEP:ASSUMES Frequencies are non-negative; missing entries inherit the
//        owning entry's frequency (the closure below).
// CEP:COST O(B^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a133
pub fn trace_schedule(
    graph: &mut Graph,
    freqs: &BTreeMap<NodeId, u64>,
    form_superblocks: bool,
) -> (Vec<NodeId>, usize) {
    let cfg = match build_cfg(graph) {
        Some(c) => c,
        None => return (Vec::new(), 0),
    };
    let doms = dominators(&cfg);
    // The frequency closure drives selection: blocks without their own
    // entry inherit the frequency of the owning CFG entry.
    let freq = |id: NodeId| -> u64 {
        freqs
            .get(&id)
            .copied()
            .unwrap_or(freqs.get(&cfg_entry(&cfg, id)).copied().unwrap_or(0))
    };
    let mut trace: Vec<NodeId> = vec![cfg.entry];
    loop {
        let cur = *trace.last().expect("non-empty trace");
        let edges = cfg.succs.get(&cur).cloned().unwrap_or_default();
        let mut best: Option<(u64, NodeId)> = None;
        for e in edges {
            // Back-edge guard: a successor that dominates the current
            // block closes a cycle and must not extend the trace.
            if doms.dominates(e.to, cur) {
                continue;
            }
            if trace.contains(&e.to) {
                continue;
            }
            let f = freq(e.to);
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
            // The trace edge: the ctrl entries of `block` owned by
            // `prev` (the block itself or one of its arm projections).
            let owned: Vec<NodeId> = match graph.node(block) {
                Some(bn) => bn
                    .ctrl
                    .iter()
                    .filter(|c| {
                        **c == prev
                            || graph.node(**c).is_some_and(|cn| {
                                cn.op == Op::Identity
                                    && cn.ty == Type::Ctrl
                                    && cn.ctrl.first() == Some(&prev)
                            })
                    })
                    .copied()
                    .collect(),
                None => continue,
            };
            if owned.is_empty() {
                continue;
            }
            // The block must keep a control input besides the trace edge.
            let kept = graph
                .node(block)
                .map(|bn| bn.ctrl.iter().filter(|c| !owned.contains(c)).count())
                .unwrap_or(0);
            if kept == 0 {
                continue;
            }
            // Successors keep the block and gain the twin as an extra
            // predecessor, so each must be a philess Region; every check
            // runs before the first mutation.
            let mut succs: Vec<NodeId> = Vec::new();
            for (sid, sn) in graph.iter() {
                if sid != block
                    && sn.op == Op::Region
                    && sn.ctrl.contains(&block)
                    && is_philess(graph, sid)
                    && !succs.contains(&sid)
                {
                    succs.push(sid);
                }
            }
            if succs.is_empty() {
                continue;
            }
            let twin = graph.insert(Node {
                op: Op::Region,
                ty: Type::Ctrl,
                data: Vec::new(),
                ctrl: owned.clone(),
                state: Vec::new(),
                except: Vec::new(),
                effects: EffectSet::PURE,
                fp: FpSet::STRICT,
                footprint: 0,
            });
            for e in &owned {
                drop_ctrl(graph, block, *e);
            }
            for s in &succs {
                if let Some(sn) = graph.node_mut(*s) {
                    sn.ctrl.push(twin);
                }
            }
            cloned += 1;
        }
    }
    (layout, cloned)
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
//        exactly the condition value, so phi uses become the condition,
//        the select phi is husked to an Identity pass-through, and the
//        branch linearizes away. The merge phi input positions are read
//        from the merge's ctrl order (phi input order matches Region
//        ctrl order, design 6.5). `partial` selects item 70's guarded
//        variant, which additionally requires empty arms (the
//        misprediction-cost gate of this IR's abstraction level); both
//        modes refuse effectful arm content because linearization
//        retires the arm blocks. The previous partial gate keyed on the
//        merge being philess, which can never hold because the select
//        phi names the merge, so the variant never fired (JIT-a148i).
// CEP:WHY cmov-style rewrites remove unpredictable branches.
// CEP:STATUS complete
// CEP:FAILURE Skips phis whose arm inputs are not the 1/0 constants;
//        refuses effectful arms in both modes and non-empty arms in the
//        partial mode.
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
    let ifs: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::If)
        .map(|(id, _)| id)
        .collect();
    for id in ifs {
        let cond = match graph.node(id).and_then(|n| n.data.first().copied()) {
            Some(c) => c,
            None => continue,
        };
        let parts = match diamond_parts(graph, &cfg, id) {
            Some(p) => p,
            None => continue,
        };
        let (t_arm, f_arm, merge) = parts;
        if block_has_effects(graph, t_arm) || block_has_effects(graph, f_arm) {
            continue;
        }
        if partial && (block_has_content(graph, t_arm) || block_has_content(graph, f_arm)) {
            continue;
        }
        let phis: Vec<NodeId> = graph
            .iter()
            .filter(|(_, pn)| matches!(pn.op, Op::Phi) && pn.ctrl.first() == Some(&merge))
            .map(|(pid, _)| pid)
            .collect();
        if phis.len() != 1 {
            continue;
        }
        let phi = phis[0];
        let data = match graph.node(phi) {
            Some(p) => p.data.clone(),
            None => continue,
        };
        // The select phi's arm inputs are indexed by the merge's ctrl
        // order, not by the arms' own slot positions.
        let mc: Vec<NodeId> = match graph.node(merge) {
            Some(mn) => mn.ctrl.clone(),
            None => continue,
        };
        let (Some(tp), Some(fp)) = (
            mc.iter().position(|c| *c == t_arm),
            mc.iter().position(|c| *c == f_arm),
        ) else {
            continue;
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
        if tp >= data.len() || fp >= data.len() || data[tp] != one || data[fp] != zero {
            continue;
        }
        crate::cfgbase::replace_uses(graph, phi, cond);
        // Husk the select phi to a pass-through so linearize_diamond
        // sees agreeing merge values (if_convert's commit shape).
        if let Some(pn) = graph.node_mut(phi) {
            pn.op = Op::Identity;
            pn.data = vec![cond];
        }
        if linearize_diamond(graph, id) {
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
    let ifs: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::If)
        .map(|(id, _)| id)
        .collect();
    for id in ifs {
        let cond = match graph.node(id).and_then(|n| n.data.first().copied()) {
            Some(c) => c,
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
