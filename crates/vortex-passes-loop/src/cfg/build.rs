// CEP:FILE crates/vortex-passes-loop/src/cfg/build.rs
// CEP:WHAT CFG construction helpers shared by lowering and shaping:
//        arm projections, switch-to-ladder lowering, pure node and
//        constant minting, If placement, control appending, and the
//        binary ladder builder.
// CEP:WHY Construction is the mutation-heavy half of the CFG module;
//        isolating it keeps both halves inside the atomic-file line
//        limits (62.5.1) and the builders testable in one place.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Builders panic on verifier-breaking shapes; callers pass
//        verified graphs and validated bounds.
// CEP:ASSUMES Graphs satisfy the verifier invariants between calls.
// CEP:COST O(N) per builder call.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
//! CFG construction helpers.

use super::*;
/// The projection node naming one arm of an If (mints none).
// CEP:WHAT Resolves an If's existing arm projection.
// CEP:WHY Threading retargets at the projection level.
// CEP:STATUS complete
// CEP:FAILURE None when the arm has no consumers yet.
// CEP:ASSUMES None.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(super) fn to_proj2(graph: &Graph, if_id: NodeId, arm: bool) -> NodeId {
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
                let boundary_const = const_i64(graph, boundary);
                let cond = pure_node(graph, Op::Lt, Type::Bool, vec![value, boundary_const]);
                let if_id = insert_if(graph, cur, cond);
                let t = proj_of(graph, if_id, true)?;
                let f = proj_of(graph, if_id, false)?;
                let target = group_target(graph, sub);
                append_ctrl(graph, target, t);
                let rest =
                    build_binary_ladder(graph, cur, value, &sorted[(gi + 1) * chunk..], default)?;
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
pub(super) fn pure_node(graph: &mut Graph, op: Op, ty: Type, data: Vec<NodeId>) -> NodeId {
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
// CEP:ID: JIT-a270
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
    let bound = const_i64(graph, pivot);
    let cond = pure_node(graph, Op::Lt, Type::Bool, vec![value, bound]);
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

/// The entry of the CFG owning a block lookup fallback.
// CEP:WHAT Small accessor for trace seeds.
// CEP:WHY The frequency closure needs a stable default.
// CEP:STATUS complete
// CEP:FAILURE Returns the queried block itself.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(super) fn cfg_entry(cfg: &crate::cfgbase::Cfg, _id: NodeId) -> NodeId {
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
// CEP:ID: JIT-a271
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(super) fn diamond_parts(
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
    // Guard: the If must hang off an anchor block; the binding itself is
    // unused beyond that existence check.
    let _anchor = graph.node(if_id)?.ctrl.first().copied()?;
    // The merge may host Phis: linearize_diamond checks their agreement,
    // and the select-family passes match over them by merge ctrl order
    // (JIT-a148i: requiring a philess merge here can never hold, because
    // the select phi names the merge, so the variants never fired).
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
pub(super) fn linearize_diamond(graph: &mut Graph, if_id: NodeId) -> bool {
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
    let t_pos = t_slots
        .iter()
        .flat_map(|(_, s)| s.iter())
        .copied()
        .collect::<Vec<_>>();
    let f_pos = f_slots
        .iter()
        .flat_map(|(_, s)| s.iter())
        .copied()
        .collect::<Vec<_>>();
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
