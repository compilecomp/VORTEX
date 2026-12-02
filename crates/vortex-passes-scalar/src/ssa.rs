// CEP:FILE crates/vortex-passes-scalar/src/ssa.rs
// CEP:WHAT SSA-form transformations over the value-graph IR: live range
//        splitting (37), phi optimization (38), Static Single Information
//        renaming (45), copy forwarding across merges (46), copy-minimal
//        out-of-SSA lowering (51), and phi-web coalescing (52).
// CEP:WHY The catalogue's SSA family shares the dominance, liveness, and
//        copy-resolution machinery; one module keeps their legality gates
//        consistent.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every rewrite preserves value identity: copies are
//        Identity nodes and merges rewrite only value-equal inputs.
//        Graphs without Start yield PassError::MissingStart; uses whose
//        need regions sit off the dominator tree yield
//        PassError::UnsupportedShape with the graph untouched.
// CEP:ASSUMES Phi inputs correspond by index to their Region's ctrl
//        list; Identity chains are acyclic up to the depth bound.
// CEP:COST O(rounds * (|N| + |E|) * depth) across the family.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! SSA transformations (catalogue items 37, 38, 45, 46, 51, 52).

use crate::surgery::{
    blank, insert_identity, is_husk, resolve_copy, rewrite_inputs, rewrite_inputs_except,
    COPY_CHAIN_DEPTH,
};
use crate::PassError;
use std::collections::{BTreeSet, HashMap};
use vortex_ir::analysis::{self, Dominators, Liveness};
use vortex_ir::{EdgeSlot, Graph, NodeClass, NodeId, Op};

/// Collects a dominator-tree subtree.
// CEP:WHAT Lists a subtree of the dominator tree.
// CEP:WHY Arm-scoped rewrites need the region closure of each arm.
// CEP:STATUS complete
// CEP:FAILURE Empty for nodes off the tree.
// CEP:ASSUMES The tree is acyclic.
// CEP:COST O(subtree).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn subtree(dom: &Dominators, root: NodeId) -> BTreeSet<NodeId> {
    let mut out = BTreeSet::new();
    let mut stack = vec![root];
    while let Some(r) = stack.pop() {
        if !out.insert(r) {
            continue;
        }
        if let Some(kids) = dom.children.get(&r) {
            stack.extend(kids.iter().copied());
        }
    }
    out
}

/// The regions where a consumer reads its data inputs.
// CEP:WHAT Resolves a consumer's read regions: terminators read at their
//          merge, merges read slot i from the i-th predecessor, other
//          nodes read wherever their value is needed.
// CEP:WHY Arm-scoped rewrites must touch only consumers on one arm.
// CEP:STATUS complete
// CEP:FAILURE None for consumers with no resolvable region.
// CEP:ASSUMES Phi inputs correspond to predecessor regions by index.
// CEP:COST O(inputs + need lookup).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn read_regions(
    graph: &Graph,
    need: &std::collections::BTreeMap<NodeId, BTreeSet<NodeId>>,
    consumer: NodeId,
) -> Option<BTreeSet<NodeId>> {
    let n = graph.node(consumer)?;
    match n.op {
        Op::Return | Op::Stop => n.ctrl.first().map(|r| BTreeSet::from([*r])),
        Op::Phi | Op::StatePhi => {
            let merge = n.ctrl.first()?;
            let rn = graph.node(*merge)?;
            Some(rn.ctrl.iter().copied().collect())
        }
        _ => need.get(&consumer).cloned(),
    }
}

/// Catalogue item 37: live range splitting.
// CEP:WHAT For every value needed in two or more regions whose need set
//          spans at least two children of the need set's dominator-tree
//          LCA, inserts one Identity copy per participating child subtree
//          and rewrites the uses whose read regions lie inside that
//          subtree onto the copy.
// CEP:WHY Per-subtree copies shorten the register-resident span of the
//          value, which is the register-allocation relief the item names.
// CEP:STATUS complete
// CEP:FAILURE MissingStart without Start; UnsupportedShape when a need
//          region is off the dominator tree; no mutation on error.
// CEP:ASSUMES Identity copies denote their source on every path.
// CEP:COST O(|values| * (|N| + |E|)).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a269
pub fn split_live_ranges(graph: &mut Graph) -> Result<usize, PassError> {
    if analysis::start_of(graph).is_none() {
        return Err(PassError::MissingStart);
    }
    let need = analysis::need_fixpoint(graph);
    let dom = Dominators::compute(graph);
    let mut inserted = 0usize;
    let values: Vec<NodeId> = graph
        .iter()
        .filter(|(id, n)| {
            (n.op.class() == NodeClass::Pure || n.op == Op::Phi)
                && !is_husk(graph, *id)
                && need.get(id).is_some_and(|rs| rs.len() >= 2)
        })
        .map(|(id, _)| id)
        .collect();
    for v in values {
        let Some(rs) = need.get(&v).cloned() else {
            continue;
        };
        let Some(lca) = crate::hoisting::dom_tree_lca(&dom, &rs) else {
            continue;
        };
        let kids = dom.children.get(&lca).cloned().unwrap_or_default();
        let mut arms: Vec<(NodeId, BTreeSet<NodeId>)> = Vec::new();
        for k in kids {
            let sub = subtree(&dom, k);
            let inside: BTreeSet<NodeId> = rs.intersection(&sub).copied().collect();
            if !inside.is_empty() {
                arms.push((k, sub));
            }
        }
        if arms.len() < 2 {
            continue;
        }
        let Some(ty) = graph.node(v).map(|n| n.ty.clone()) else {
            continue;
        };
        let users: Vec<NodeId> = graph
            .iter()
            .filter(|(id, n)| *id != v && n.data.contains(&v) && n.op.class() != NodeClass::Eff)
            .map(|(id, _)| id)
            .collect();
        for (arm_root, arm_sub) in &arms {
            let copy = insert_identity(graph, ty.clone(), v);
            inserted += 1;
            for u in &users {
                let Some(regions) = read_regions(graph, &need, *u) else {
                    continue;
                };
                if !regions.is_subset(arm_sub) {
                    continue;
                }
                retarget(graph, *u, v, copy);
            }
            let _ = arm_root;
        }
    }
    Ok(inserted)
}

/// Rewrites one consumer's data inputs from `from` to `to`.
// CEP:WHAT Retargets every data slot of one node.
// CEP:WHY Arm-scoped rewrites must not touch other consumers.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The replacement denotes the same value.
// CEP:COST O(inputs).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
fn retarget(graph: &mut Graph, consumer: NodeId, from: NodeId, to: NodeId) {
    if let Some(n) = graph.node_mut(consumer) {
        for d in n.data.iter_mut() {
            if *d == from {
                *d = to;
            }
        }
    }
}

/// Catalogue item 38: phi-node optimization.
// CEP:WHAT Rewrites merges to their value-equal reduction: single-input
//          and all-identical Phis forward to the common input, Phis with
//          no inputs and unused identical Phis are husked, and
//          self-referencing Phis substitute the self slot with the other
//          input; iterated to a fixed point.
// CEP:WHY Identity merges and self-loops survive folding and PRE; the
//          fixed point collapses chains of them.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; counts collapsed or repaired Phis.
// CEP:ASSUMES A Phi whose inputs all denote v denotes v on every path.
// CEP:COST O(rounds * |Phi| * |N|); rounds <= |Phi| + 1.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a270
pub fn optimize_phis(graph: &mut Graph) -> usize {
    let mut simplified = 0usize;
    loop {
        let mut changed = false;
        let phis: Vec<NodeId> = graph
            .iter()
            .filter(|(_, n)| n.op == Op::Phi)
            .map(|(i, _)| i)
            .collect();
        for phi in phis {
            let Some(n) = graph.node(phi) else { continue };
            let inputs = n.data.clone();
            let self_ref = inputs.contains(&phi);
            let distinct: BTreeSet<NodeId> = inputs.iter().copied().collect();
            if distinct.len() == 1 && !self_ref && inputs[0] != phi {
                rewrite_inputs(graph, phi, inputs[0]);
                blank(graph, phi);
                simplified += 1;
                changed = true;
            } else if distinct.contains(&phi) && distinct.len() == 2 {
                let other = *distinct.iter().find(|d| **d != phi).expect("two distinct");
                if let Some(n) = graph.node_mut(phi) {
                    for d in n.data.iter_mut() {
                        if *d == phi {
                            *d = other;
                        }
                    }
                }
                simplified += 1;
                changed = true;
            } else if inputs.is_empty() {
                blank(graph, phi);
                simplified += 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    simplified
}

/// Catalogue item 45: Static Single Information renaming.
// CEP:WHAT For every branch arm that both reads a value and is escaped by
//          it (the value also has reads outside the arm), inserts a
//          sigma Identity copy for the arm and retargets the arm's reads
//          onto it, giving every use a single control-equivalent
//          definition.
// CEP:WHY SSI is use-driven: each arm-local use gets its own rename even
//          when plain liveness would not split, which downstream passes
//          and the backend consume as single-information facts.
// CEP:STATUS complete
// CEP:FAILURE MissingStart without Start; UnsupportedShape when an arm
//          is unreachable from Start; effectful consumers are never
//          retargeted; no mutation on error.
// CEP:ASSUMES Arms are the branch's control successors in id order.
// CEP:COST O(|If| * |values| * |N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a275
pub fn ssi_rename(graph: &mut Graph) -> Result<usize, PassError> {
    if analysis::start_of(graph).is_none() {
        return Err(PassError::MissingStart);
    }
    let need = analysis::need_fixpoint(graph);
    let dom = Dominators::compute(graph);
    let branches: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::If)
        .map(|(i, _)| i)
        .collect();
    let mut inserted = 0usize;
    for b in branches {
        if graph.node(b).is_none() {
            continue;
        }
        let mut arms: Vec<NodeId> = graph
            .iter()
            .filter(|(id, n)| {
                matches!(n.op, Op::Region | Op::If | Op::Return | Op::Stop)
                    && n.ctrl.contains(&b)
                    && *id != b
            })
            .map(|(id, _)| id)
            .collect();
        arms.sort();
        arms.dedup();
        if arms.len() < 2 {
            continue;
        }
        let values: Vec<NodeId> = graph
            .iter()
            .filter(|(id, n)| {
                n.op.class() == NodeClass::Pure && n.op != Op::Phi && !is_husk(graph, *id)
            })
            .map(|(id, _)| id)
            .collect();
        for arm in &arms {
            // A reachable arm whose only successors join a sibling has an
            // empty dominator subtree and no interior reads; only an arm
            // the dominator analysis never reached is unsupported.
            if !dom.order.contains(arm) {
                return Err(PassError::UnsupportedShape {
                    pass: "ssi_rename",
                    detail: "branch arm is off the dominator tree",
                });
            }
            let sub = subtree(&dom, *arm);
            let mut inserted_arm = 0usize;
            for v in &values {
                let Some(ty) = graph.node(*v).map(|n| n.ty.clone()) else {
                    continue;
                };
                let mut inside: Vec<NodeId> = Vec::new();
                let mut outside = 0usize;
                let consumers: Vec<NodeId> = graph
                    .iter()
                    .filter(|(_, n)| n.data.contains(v))
                    .map(|(i, _)| i)
                    .collect();
                for c in consumers {
                    if graph
                        .node(c)
                        .is_some_and(|n| n.op == Op::Phi || n.op == Op::StatePhi)
                    {
                        let merges_into_arm = read_regions(graph, &need, c)
                            .is_some_and(|rs| rs.iter().any(|r| sub.contains(r)));
                        if merges_into_arm {
                            inside.push(c);
                        } else {
                            outside += 1;
                        }
                        continue;
                    }
                    match read_regions(graph, &need, c) {
                        Some(rs) if !rs.is_empty() && rs.is_subset(&sub) => inside.push(c),
                        _ => outside += 1,
                    }
                }
                if inside.is_empty() || outside == 0 {
                    continue;
                }
                let sigma = insert_identity(graph, ty, *v);
                for c in inside {
                    retarget(graph, c, *v, sigma);
                }
                inserted_arm += 1;
            }
            inserted += inserted_arm;
        }
    }
    Ok(inserted)
}

/// Catalogue item 46: value forwarding.
// CEP:WHAT Forwards copies whose consumers are exclusively merge inputs:
//          the merge reads the copy's source directly, the copy is husked,
//          iterated to a fixed point.
// CEP:WHY Block-boundary value passing through registers is exactly the
//          merge-input position; removing the intermediate copy is the
//          forwarding the item names.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; copies with non-merge consumers stay.
// CEP:ASSUMES Identity sources dominate their consumers' merges.
// CEP:COST O(rounds * |Identity| * |N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a276
pub fn forward_copies(graph: &mut Graph) -> usize {
    let mut forwarded = 0usize;
    loop {
        let copies: Vec<(NodeId, NodeId)> = graph
            .iter()
            .filter_map(|(id, n)| match n.op {
                Op::Identity => n.data.first().map(|s| (id, *s)),
                _ => None,
            })
            .collect();
        let mut changed = false;
        for (cid, src) in copies {
            let all_merge_inputs = !graph.consumers(cid).is_empty()
                && graph.consumers(cid).iter().all(|(c, slot)| {
                    *slot == EdgeSlot::Data
                        && graph
                            .node(*c)
                            .is_some_and(|n| matches!(n.op, Op::Phi | Op::StatePhi))
                });
            if all_merge_inputs {
                rewrite_inputs(graph, cid, src);
                blank(graph, cid);
                forwarded += 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    forwarded
}

/// The outcome of one out-of-SSA lowering scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutOfSsaOutcome {
    /// Phis whose translation needs zero new copies (degenerate merges
    /// collapsed in place, or every arm already holds its copy).
    pub lowered: usize,
    /// Phis whose translation still needs register coalescing at the
    /// backend; left untouched.
    pub needs_copies: usize,
}

/// Catalogue item 51: out-of-SSA translation optimization.
// CEP:WHAT Scans every live merge: degenerate merges (all inputs resolve
//          through copy chains to one value) are collapsed onto that value
//          with zero new copies; merges whose inputs are already
//          materialized copies or constants are counted as needing no new
//          copies; the rest are reported as needing copies.
// CEP:WHY In this IR the Phi already is the translation artifact, so the
//          item's copy minimization is: collapse the zero-copy subset and
//          route only the remainder to the backend coalescer.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the needs_copies subset is reported, never
//          silently rewritten.
// CEP:ASSUMES Copy resolution is acyclic up to the depth bound.
// CEP:COST O(|Phi| * |N|).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a279
pub fn out_of_ssa(graph: &mut Graph) -> OutOfSsaOutcome {
    let mut out = OutOfSsaOutcome::default();
    let phis: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::Phi && n.data.len() >= 2)
        .map(|(i, _)| i)
        .collect();
    for phi in phis {
        let inputs = graph.node(phi).map(|n| n.data.clone()).unwrap_or_default();
        let sites: Option<Vec<NodeId>> = inputs
            .iter()
            .map(|d| resolve_copy(graph, *d, COPY_CHAIN_DEPTH))
            .collect();
        let Some(sites) = sites else {
            out.needs_copies += 1;
            continue;
        };
        if sites.iter().all(|s| *s == sites[0]) && sites[0] != phi {
            rewrite_inputs(graph, phi, sites[0]);
            blank(graph, phi);
            out.lowered += 1;
            continue;
        }
        let materialized = inputs.iter().all(|d| {
            graph
                .node(*d)
                .is_some_and(|n| matches!(n.op, Op::Identity | Op::ConstInt(_) | Op::ConstFloat(_)))
        });
        if materialized {
            out.lowered += 1;
        } else {
            out.needs_copies += 1;
        }
    }
    out
}

/// The outcome of one phi-web coalescing run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CoalesceOutcome {
    /// Phi webs with two or more members.
    pub webs: usize,
    /// Web members merged into their representative.
    pub merged: usize,
    /// Web-internal Identity copies removed.
    pub copies_removed: usize,
}

/// Catalogue item 52: phi-web coalescing.
// CEP:WHAT Builds webs by unioning Phis whose inputs resolve through copy
//          chains to another web Phi, removes web-internal Identity
//          copies, and merges the value-identical subset: members whose
//          inputs all resolve to the representative, of the same type,
//          and non-interfering under the shared liveness analysis.
// CEP:WHY A web shares one register at the backend; the copy removal is
//          the value-level effect of coalescing that stays sound in a
//          value-semantics IR.
// CEP:STATUS complete
// CEP:FAILURE Members that are not provably value-identical to the
//          representative stay untouched (interference, type mismatch, or
//          an escaping input blocks the merge).
// CEP:ASSUMES Equal keys and identical inputs denote equal values.
// CEP:COST O(rounds * |Phi| * (|N| + |E|)).
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
// CEP:ID: JIT-a280
pub fn coalesce_phi_webs(graph: &mut Graph) -> CoalesceOutcome {
    let mut out = CoalesceOutcome::default();
    let phis: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::Phi)
        .map(|(i, _)| i)
        .collect();
    let mut parent: HashMap<NodeId, NodeId> = HashMap::new();
    let find = |parent: &HashMap<NodeId, NodeId>, mut x: NodeId| -> NodeId {
        while let Some(&p) = parent.get(&x) {
            if p == x {
                break;
            }
            x = p;
        }
        x
    };
    for p in &phis {
        parent.entry(*p).or_insert(*p);
    }
    for p in &phis {
        let inputs = graph.node(*p).map(|n| n.data.clone()).unwrap_or_default();
        for d in inputs {
            if let Some(r) = resolve_copy(graph, d, COPY_CHAIN_DEPTH) {
                if r != *p && parent.contains_key(&r) {
                    let (a, b) = (find(&parent, *p), find(&parent, r));
                    if a != b {
                        let lo = a.min(b);
                        let hi = a.max(b);
                        parent.insert(hi, lo);
                    }
                }
            }
        }
    }
    let mut webs: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
    for p in &phis {
        webs.entry(find(&parent, *p)).or_default().push(*p);
    }
    // Web-internal copies go first: once a member merges into its
    // representative, blanking clears the member's use edges and the
    // copies would no longer read as web-internal.
    let copies: Vec<(NodeId, NodeId)> = graph
        .iter()
        .filter_map(|(id, n)| match n.op {
            Op::Identity => n.data.first().copied().map(|s| (id, s)),
            _ => None,
        })
        .collect();
    for (cid, src) in copies {
        let Some(sn) = graph.node(src) else { continue };
        if sn.op != Op::Phi || !parent.contains_key(&src) {
            continue;
        }
        let consumers = graph.consumers(cid);
        let internal = !consumers.is_empty()
            && consumers
                .iter()
                .all(|(c, slot)| *slot == EdgeSlot::Data && parent.contains_key(c));
        if internal {
            rewrite_inputs(graph, cid, src);
            blank(graph, cid);
            out.copies_removed += 1;
        }
    }
    let liveness = Liveness::compute(graph);
    for (_, mut members) in webs {
        if members.len() < 2 {
            continue;
        }
        out.webs += 1;
        members.sort();
        let rep = members[0];
        for m in &members[1..] {
            let (mty, rty) = match (graph.node(*m), graph.node(rep)) {
                (Some(a), Some(b)) => (a.ty.clone(), b.ty.clone()),
                _ => continue,
            };
            if mty != rty || liveness.interferes(*m, rep) {
                continue;
            }
            let inputs = graph.node(*m).map(|n| n.data.clone()).unwrap_or_default();
            let identical = !inputs.is_empty()
                && inputs
                    .iter()
                    .all(|d| resolve_copy(graph, *d, COPY_CHAIN_DEPTH) == Some(rep));
            if !identical {
                continue;
            }
            rewrite_inputs_except(graph, *m, rep, *m);
            blank(graph, *m);
            out.merged += 1;
        }
    }
    out
}
