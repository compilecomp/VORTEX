// CEP:FILE crates/vortex-ir/src/analysis.rs
// CEP:WHAT Classic graph and data-flow analyses over the ET-SoN graph:
//        dominators, post-dominators, control dependence, liveness, and
//        available expressions, shared by the pass families.
// CEP:WHY Catalogue items 35-44 need these analyses; a single shared
//        implementation keeps pass families consistent.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Analyses are total over any graph; control nodes that are
//        unreachable or reach no exit are excluded from CFG results.
// CEP:ASSUMES Control nodes are Start, Region, If, Return, Stop; Phi and
//        StatePhi carry ctrl edges but are not CFG vertices. Graphs were
//        verified before analysis. If arms are ordered by successor NodeId
//        order (lowest id first); taken-arm queries use this order.
// CEP:COST O(|N|^2) worst case for dominator sets; O(rounds * |E|) for
//        the data-flow analyses.
// CEP:EVIDENCE cargo test -p vortex-ir
//! Shared data-flow and graph analyses (catalogue items 35, 36, 42-44).

use crate::graph::{Graph, NodeClass, NodeId, Op};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

/// The control nodes of the graph (CFG vertices).
// CEP:WHAT Collects Start, Region, If, Return, and Stop ids.
// CEP:WHY CFG analyses range over control vertices only.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Phi and StatePhi are merges, not CFG vertices.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-ir
pub fn control_nodes(graph: &Graph) -> BTreeSet<NodeId> {
    graph
        .iter()
        .filter(|(_, n)| {
            matches!(
                n.op,
                Op::Start | Op::Region | Op::If | Op::Return | Op::Stop
            )
        })
        .map(|(id, _)| id)
        .collect()
}

/// Control-successor and control-predecessor adjacency.
// CEP:WHAT Builds CFG successor and predecessor maps.
// CEP:WHY Dominators, post-dominators, and data-flow walk this adjacency.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(|N| + |E_ctrl|).
// CEP:EVIDENCE cargo test -p vortex-ir
pub fn control_adjacency(
    graph: &Graph,
) -> (BTreeMap<NodeId, Vec<NodeId>>, BTreeMap<NodeId, Vec<NodeId>>) {
    let ctrl = control_nodes(graph);
    let mut succ: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
    let mut pred: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
    for (id, n) in graph.iter() {
        if !ctrl.contains(&id) {
            continue;
        }
        for c in &n.ctrl {
            if ctrl.contains(c) {
                succ.entry(*c).or_default().push(id);
                pred.entry(id).or_default().push(*c);
            }
        }
    }
    (succ, pred)
}

/// Reverse postorder of control nodes reachable from `entry`.
// CEP:WHAT Computes an RPO over the CFG with an iterative DFS.
// CEP:WHY Worklists iterate in RPO for fast convergence.
// CEP:STATUS complete
// CEP:FAILURE Nodes unreachable from the entry are omitted.
// CEP:ASSUMES `entry` exists and is a control node.
// CEP:COST O(|N| + |E_ctrl|).
// CEP:EVIDENCE cargo test -p vortex-ir
pub fn reverse_postorder(succ: &BTreeMap<NodeId, Vec<NodeId>>, entry: NodeId) -> Vec<NodeId> {
    let mut post = Vec::new();
    let mut seen = HashSet::from([entry]);
    let mut stack = vec![(entry, 0usize)];
    while let Some((node, idx)) = stack.pop() {
        let kids = succ.get(&node).cloned().unwrap_or_default();
        if idx < kids.len() {
            stack.push((node, idx + 1));
            let k = kids[idx];
            if seen.insert(k) {
                stack.push((k, 0));
            }
            continue;
        }
        post.push(node);
    }
    post.reverse();
    post
}

/// The id of the graph's Start node.
// CEP:WHAT Finds the Start node id.
// CEP:WHY Analyses and passes need the entry.
// CEP:STATUS complete
// CEP:FAILURE None when the graph has no Start.
// CEP:ASSUMES None.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-ir
pub fn start_of(graph: &Graph) -> Option<NodeId> {
    graph
        .iter()
        .find(|(_, n)| n.op == Op::Start)
        .map(|(id, _)| id)
}

/// Dominator tree and dominance frontiers over the CFG.
#[derive(Debug, Clone, Default)]
pub struct Dominators {
    /// Entry node (Start).
    pub entry: Option<NodeId>,
    /// Immediate dominator per reachable node.
    pub idom: BTreeMap<NodeId, NodeId>,
    /// Tree children per node.
    pub children: BTreeMap<NodeId, Vec<NodeId>>,
    /// Dominance frontier per node.
    pub frontier: BTreeMap<NodeId, BTreeSet<NodeId>>,
    /// Reachable control nodes in RPO.
    pub order: Vec<NodeId>,
}

impl Dominators {
    /// Computes dominators over the CFG from Start.
    // CEP:WHAT Runs the iterative dominator-set worklist from Start and
    //          derives the idom tree and dominance frontiers.
    // CEP:WHY Catalogue item 42 and phi placement need tree and frontiers.
    // CEP:STATUS complete
    // CEP:FAILURE Control nodes unreachable from Start are excluded.
    // CEP:ASSUMES The graph has a Start node.
    // CEP:COST O(|N|^2) worst case; fast on reducible shapes.
    // CEP:EVIDENCE cargo test -p vortex-ir
    // CEP:ID: JIT-a80
    pub fn compute(graph: &Graph) -> Dominators {
        let mut out = Dominators::default();
        let Some(entry) = start_of(graph) else {
            return out;
        };
        let (succ, pred) = control_adjacency(graph);
        let order = reverse_postorder(&succ, entry);
        let reachable: BTreeSet<NodeId> = order.iter().copied().collect();
        let mut dom: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
        for n in &order {
            let init: BTreeSet<NodeId> = if *n == entry {
                BTreeSet::from([entry])
            } else {
                reachable.clone()
            };
            dom.insert(*n, init);
        }
        let mut changed = true;
        while changed {
            changed = false;
            for n in &order {
                if *n == entry {
                    continue;
                }
                let mut new: Option<BTreeSet<NodeId>> = None;
                for p in pred.get(n).into_iter().flatten() {
                    if !reachable.contains(p) {
                        continue;
                    }
                    new = Some(match new {
                        None => dom[p].clone(),
                        Some(acc) => acc.intersection(&dom[p]).copied().collect(),
                    });
                }
                let mut set = new.unwrap_or_default();
                set.insert(*n);
                if set != dom[n] {
                    dom.insert(*n, set);
                    changed = true;
                }
            }
        }
        for n in &order {
            if *n == entry {
                continue;
            }
            let strict: BTreeSet<NodeId> = dom[n].iter().copied().filter(|d| *d != *n).collect();
            let pick = strict.iter().copied().find(|d| {
                strict
                    .iter()
                    .all(|o| o == d || dom.get(d).is_some_and(|s| s.contains(o)))
            });
            if let Some(d) = pick {
                out.idom.insert(*n, d);
                out.children.entry(d).or_default().push(*n);
            }
        }
        for n in &order {
            let preds = pred.get(n).cloned().unwrap_or_default();
            for p in preds {
                if !reachable.contains(&p) {
                    continue;
                }
                for d in &dom[&p] {
                    let strict_dom = dom[n].contains(d) && *d != *n;
                    if !strict_dom {
                        out.frontier.entry(*d).or_default().insert(*n);
                    }
                }
            }
        }
        out.entry = Some(entry);
        out.order = order;
        out
    }

    /// Whether `a` dominates `b` in the tree.
    // CEP:WHAT Answers the dominance predicate.
    // CEP:WHY Passes gate rewrites on dominance.
    // CEP:STATUS complete
    // CEP:FAILURE False when either node is unreachable.
    // CEP:ASSUMES None.
    // CEP:COST O(tree depth).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn dominates(&self, a: NodeId, b: NodeId) -> bool {
        if a == b {
            return self.order.contains(&b);
        }
        let mut cur = b;
        loop {
            match self.idom.get(&cur) {
                Some(d) if *d == a => return true,
                Some(d) => cur = *d,
                None => return false,
            }
        }
    }

    /// The dominance depth of a node (entry = 0).
    // CEP:WHAT Counts tree ancestors.
    // CEP:WHY Latest-placement heuristics compare depths.
    // CEP:STATUS complete
    // CEP:FAILURE 0 for the entry or unreachable nodes.
    // CEP:ASSUMES None.
    // CEP:COST O(tree depth).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn depth(&self, n: NodeId) -> usize {
        let mut d = 0;
        let mut cur = n;
        while let Some(p) = self.idom.get(&cur) {
            cur = *p;
            d += 1;
        }
        d
    }
}

/// Post-dominator tree over the CFG with a virtual exit.
#[derive(Debug, Clone, Default)]
pub struct PostDominators {
    /// Closest post-dominator per node (parent in the pdom tree).
    pub pidom: BTreeMap<NodeId, NodeId>,
    /// Tree children per node.
    pub children: BTreeMap<NodeId, Vec<NodeId>>,
    /// Nodes that reach an exit, in an RPO of the reversed CFG.
    pub order: Vec<NodeId>,
    /// CFG exit nodes (Return, Stop).
    pub exits: Vec<NodeId>,
}

impl PostDominators {
    /// Computes post-dominators from all CFG exits.
    // CEP:WHAT Runs the iterative post-dominator-set worklist over the
    //          reversed CFG, seeding exits with a virtual exit sentinel.
    // CEP:WHY Catalogue items 43, 44, and 48 use post-dominator motion.
    // CEP:STATUS complete
    // CEP:FAILURE Nodes that reach no exit are excluded.
    // CEP:ASSUMES Exits are Return and Stop control nodes.
    // CEP:COST O(|N|^2) worst case.
    // CEP:EVIDENCE cargo test -p vortex-ir
    // CEP:ID: JIT-a81
    pub fn compute(graph: &Graph) -> PostDominators {
        let (succ, pred) = control_adjacency(graph);
        let exits: Vec<NodeId> = control_nodes(graph)
            .into_iter()
            .filter(|id| {
                graph
                    .node(*id)
                    .is_some_and(|n| matches!(n.op, Op::Return | Op::Stop))
            })
            .collect();
        let mut out = PostDominators {
            exits: exits.clone(),
            ..PostDominators::default()
        };
        if exits.is_empty() {
            return out;
        }
        let virtual_exit = NodeId(usize::MAX);
        let mut rseen: BTreeSet<NodeId> = exits.iter().copied().collect();
        let mut queue: VecDeque<NodeId> = exits.iter().copied().collect();
        while let Some(n) = queue.pop_front() {
            for p in pred.get(&n).into_iter().flatten() {
                if rseen.insert(*p) {
                    queue.push_back(*p);
                }
            }
        }
        let universe: BTreeSet<NodeId> = rseen.iter().copied().collect();
        let full: BTreeSet<NodeId> = universe.iter().copied().chain([virtual_exit]).collect();
        let mut pdom: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
        for n in &universe {
            pdom.insert(*n, full.clone());
        }
        for e in &exits {
            let mut s = BTreeSet::new();
            s.insert(*e);
            s.insert(virtual_exit);
            pdom.insert(*e, s);
        }
        // RPO over the reversed CFG: grow from exits through predecessors.
        let mut order: Vec<NodeId> = Vec::new();
        let mut done: BTreeSet<NodeId> = exits.iter().copied().collect();
        let mut stack: Vec<NodeId> = exits.clone();
        while let Some(n) = stack.pop() {
            order.push(n);
            for p in pred.get(&n).into_iter().flatten() {
                if done.insert(*p) {
                    stack.push(*p);
                }
            }
        }
        let mut changed = true;
        while changed {
            changed = false;
            for n in &order {
                if exits.contains(n) {
                    continue;
                }
                let mut new: Option<BTreeSet<NodeId>> = None;
                for s in succ.get(n).into_iter().flatten() {
                    if !rseen.contains(s) {
                        continue;
                    }
                    new = Some(match new {
                        None => pdom[s].clone(),
                        Some(acc) => acc.intersection(&pdom[s]).copied().collect(),
                    });
                }
                let Some(new) = new else { continue };
                let mut set = new;
                set.insert(*n);
                if set != pdom[n] {
                    pdom.insert(*n, set);
                    changed = true;
                }
            }
        }
        for n in &order {
            if exits.contains(n) {
                continue;
            }
            let strict: BTreeSet<NodeId> = pdom[n]
                .iter()
                .copied()
                .filter(|d| *d != *n && *d != virtual_exit)
                .collect();
            let pick = strict.iter().copied().find(|d| {
                strict
                    .iter()
                    .all(|o| o == d || pdom.get(d).is_some_and(|s| s.contains(o)))
            });
            if let Some(d) = pick {
                out.pidom.insert(*n, d);
                out.children.entry(d).or_default().push(*n);
            }
        }
        out.order = order;
        out
    }

    /// The nearest common ancestor in the post-dominator tree.
    // CEP:WHAT Computes the post-dominator NCA of two nodes.
    // CEP:WHY The FOW control-dependence construction uses the NCA.
    // CEP:STATUS complete
    // CEP:FAILURE None when either node is off the tree.
    // CEP:ASSUMES None.
    // CEP:COST O(tree depth).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn nca(&self, a: NodeId, b: NodeId) -> Option<NodeId> {
        let mut anc: BTreeSet<NodeId> = BTreeSet::new();
        let mut cur = a;
        loop {
            anc.insert(cur);
            match self.pidom.get(&cur) {
                Some(p) if *p != cur => cur = *p,
                _ => break,
            }
        }
        let mut cur = b;
        loop {
            if anc.contains(&cur) {
                return Some(cur);
            }
            match self.pidom.get(&cur) {
                Some(p) if *p != cur => cur = *p,
                _ => return None,
            }
        }
    }
}

/// Control-dependence sets (Ferrante-Ottenstein-Warren).
#[derive(Debug, Clone, Default)]
pub struct ControlDependence {
    /// For each control node, the branches it is control-dependent on.
    pub deps: BTreeMap<NodeId, BTreeSet<NodeId>>,
    /// Reverse edges: for each branch, the nodes depending on it.
    pub dependents: BTreeMap<NodeId, BTreeSet<NodeId>>,
}

impl ControlDependence {
    /// Computes control dependence over the CFG.
    // CEP:WHAT Runs the FOW construction: for each CFG edge A to B, every
    //          node on the post-dominator path from B up to (excluding)
    //          NCA(A, B) depends on A.
    // CEP:WHY Catalogue items 44 and 45 gate rewrites on control outcomes.
    // CEP:STATUS complete
    // CEP:FAILURE Edges whose endpoints are off the pdom tree contribute
    //          nothing.
    // CEP:ASSUMES Exit seeding matches PostDominators::compute.
    // CEP:COST O(|E_ctrl| * tree depth).
    // CEP:EVIDENCE cargo test -p vortex-ir
    // CEP:ID: JIT-a82
    pub fn compute(graph: &Graph) -> ControlDependence {
        let (succ, _) = control_adjacency(graph);
        let pd = PostDominators::compute(graph);
        let mut out = ControlDependence::default();
        for (a, kids) in &succ {
            for b in kids {
                let Some(l) = pd.nca(*a, *b) else { continue };
                let mut w = *b;
                while w != l {
                    out.deps.entry(w).or_default().insert(*a);
                    out.dependents.entry(*a).or_default().insert(w);
                    match pd.pidom.get(&w) {
                        Some(p) if *p != w => w = *p,
                        _ => break,
                    }
                }
            }
        }
        out
    }

    /// Whether `node` is control-dependent on some branch.
    // CEP:WHAT Answers the dependence predicate.
    // CEP:WHY SSI and conditional rewrites query this.
    // CEP:STATUS complete
    // CEP:FAILURE False for unconditional nodes.
    // CEP:ASSUMES None.
    // CEP:COST O(deps).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn is_dependent(&self, node: NodeId) -> bool {
        self.deps.get(&node).is_some_and(|d| !d.is_empty())
    }
}

/// Liveness of value nodes over control regions.
#[derive(Debug, Clone, Default)]
pub struct Liveness {
    /// Regions where each value is needed (live-in anchors).
    pub need: BTreeMap<NodeId, BTreeSet<NodeId>>,
    /// Values needed at entry of each control node.
    pub live_in: BTreeMap<NodeId, BTreeSet<NodeId>>,
    /// Values live on exit of each control node.
    pub live_out: BTreeMap<NodeId, BTreeSet<NodeId>>,
}

/// The region that defines a value, if any.
// CEP:WHAT Resolves the defining region of a value node.
// CEP:WHY live-in excludes values defined at the region itself.
// CEP:STATUS complete
// CEP:FAILURE None for floating pure and effectful values.
// CEP:ASSUMES Phi and StatePhi merge at their first ctrl input.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-ir
fn def_region(graph: &Graph, v: NodeId) -> Option<NodeId> {
    let n = graph.node(v)?;
    match n.op {
        Op::Phi | Op::StatePhi => n.ctrl.first().copied(),
        Op::Start => Some(v),
        _ => None,
    }
}

/// The need-region fixpoint over value nodes.
// CEP:WHAT Computes, per value, the control regions where the value is
//          needed: anchored uses (terminators, Phi inputs at predecessor
//          regions) seed the sets and needs flow through pure consumers.
// CEP:WHY Liveness, ADCE, coalescing, and forwarding share this fixpoint.
// CEP:STATUS complete
// CEP:FAILURE Values with no anchored uses get empty sets.
// CEP:ASSUMES Phi inputs correspond by index to their Region's ctrl list.
// CEP:COST O(rounds * |E_data|); rounds are small in practice.
// CEP:EVIDENCE cargo test -p vortex-ir
pub fn need_fixpoint(graph: &Graph) -> BTreeMap<NodeId, BTreeSet<NodeId>> {
    let mut consumers: BTreeMap<NodeId, Vec<(NodeId, usize, bool)>> = BTreeMap::new();
    for (id, n) in graph.iter() {
        let is_merge = matches!(n.op, Op::Phi | Op::StatePhi);
        for (i, d) in n.data.iter().enumerate() {
            consumers.entry(*d).or_default().push((id, i, is_merge));
        }
    }
    let mut need: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
    for (_id, n) in graph.iter() {
        if matches!(n.op, Op::Return | Op::Stop) {
            for d in &n.data {
                if let Some(r) = n.ctrl.first() {
                    need.entry(*d).or_default().insert(*r);
                }
            }
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for (v, uses) in &consumers {
            let mut set = need.get(v).cloned().unwrap_or_default();
            for (c, idx, is_merge) in uses {
                let Some(cn) = graph.node(*c) else { continue };
                if *is_merge {
                    if let Some(rn) = graph.node(cn.ctrl[0]) {
                        if let Some(&p) = rn.ctrl.get(*idx) {
                            set.insert(p);
                        }
                    }
                } else if matches!(cn.op, Op::Return | Op::Stop) {
                    if let Some(r) = cn.ctrl.first() {
                        set.insert(*r);
                    }
                } else if let Some(child) = need.get(c) {
                    set.extend(child.iter().copied());
                }
            }
            if set != need.get(v).cloned().unwrap_or_default() {
                need.insert(*v, set);
                changed = true;
            }
        }
    }
    need
}

impl Liveness {
    /// Computes liveness over the CFG regions.
    // CEP:WHAT Derives per-region live-in and live-out from the value
    //          need-set fixpoint.
    // CEP:WHY Catalogue items 36, 37, 39, 47, and 52 consume liveness.
    // CEP:STATUS complete
    // CEP:FAILURE Values defined at a region are excluded from its live-in.
    // CEP:ASSUMES Phi inputs correspond to predecessor regions by index.
    // CEP:COST O(rounds * (|E_data| + |E_ctrl|)).
    // CEP:EVIDENCE cargo test -p vortex-ir
    // CEP:ID: JIT-a83
    pub fn compute(graph: &Graph) -> Liveness {
        let need = need_fixpoint(graph);
        let (_, _pred) = control_adjacency(graph);
        let mut live_in: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
        for (v, regions) in &need {
            for r in regions {
                if def_region(graph, *v) == Some(*r) {
                    continue;
                }
                live_in.entry(*r).or_default().insert(*v);
            }
        }
        let mut live_out: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
        for (id, n) in graph.iter() {
            if !matches!(n.op, Op::Region | Op::If | Op::Start) {
                continue;
            }
            let mut out: BTreeSet<NodeId> = BTreeSet::new();
            for (sid, sn) in graph.iter() {
                if !sn.ctrl.contains(&id) {
                    continue;
                }
                if let Some(live) = live_in.get(&sid) {
                    for v in live {
                        if def_region(graph, *v) != Some(sid) {
                            out.insert(*v);
                        }
                    }
                }
            }
            live_out.insert(id, out);
        }
        Liveness {
            need,
            live_in,
            live_out,
        }
    }

    /// Whether two values interfere (needed together at some region).
    // CEP:WHAT Answers the interference predicate.
    // CEP:WHY Phi-web coalescing must not merge interfering values.
    // CEP:STATUS complete
    // CEP:FAILURE Values with no need never interfere.
    // CEP:ASSUMES None.
    // CEP:COST O(regions).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn interferes(&self, a: NodeId, b: NodeId) -> bool {
        match (self.need.get(&a), self.need.get(&b)) {
            (Some(sa), Some(sb)) => !sa.is_disjoint(sb),
            _ => false,
        }
    }
}

/// The canonical expression key of a pure node.
// CEP:WHAT Builds the normalized expression key.
// CEP:WHY CSE, LVN, and available expressions share the key format.
// CEP:STATUS complete
// CEP:FAILURE None for Phis, control, and effectful nodes.
// CEP:ASSUMES Commutative ops are listed explicitly.
// CEP:COST O(inputs).
// CEP:EVIDENCE cargo test -p vortex-ir
pub fn expr_key(graph: &Graph, id: NodeId) -> Option<String> {
    let n = graph.node(id)?;
    if n.op.class() != NodeClass::Pure || n.op == Op::Phi {
        return None;
    }
    let mut ops: Vec<usize> = n.data.iter().map(|d| d.0).collect();
    if matches!(
        n.op,
        Op::IAdd | Op::IMul | Op::IAnd | Op::IOr | Op::IXor | Op::Eq
    ) {
        ops.sort();
    }
    Some(format!("{:?}:{:?}", n.op, ops))
}

/// Whether a node's transitive operand closure holds no Phi.
// CEP:WHAT Answers the path-invariance predicate.
// CEP:WHY Expressions over Phis vary by path and cannot be hoisted.
// CEP:STATUS complete
// CEP:FAILURE False when a Phi or an effectful node occurs in the closure.
// CEP:ASSUMES None.
// CEP:COST O(closure); memoize through `seen` across calls.
// CEP:EVIDENCE cargo test -p vortex-ir
pub fn phi_free(graph: &Graph, id: NodeId, seen: &mut HashMap<NodeId, bool>) -> bool {
    if let Some(hit) = seen.get(&id) {
        return *hit;
    }
    let Some(n) = graph.node(id) else {
        seen.insert(id, false);
        return false;
    };
    let ok = n.op != Op::Phi
        && n.op.class() == NodeClass::Pure
        && n.data.iter().all(|d| phi_free(graph, *d, seen));
    seen.insert(id, ok);
    ok
}

/// Available expressions over control regions.
#[derive(Debug, Clone, Default)]
pub struct AvailableExpressions {
    /// Canonical computing node per expression key, over expressions
    /// whose operand closure holds no Phi.
    pub canonical: BTreeMap<String, NodeId>,
    /// Regions where each canonical expression is evaluated (needed).
    pub evaluated: BTreeMap<NodeId, BTreeSet<NodeId>>,
    /// Expressions available on entry to each control node (computed on
    /// every path from Start).
    pub avail_in: BTreeMap<NodeId, BTreeSet<String>>,
    /// Expressions available on exit of each control node.
    pub avail_out: BTreeMap<NodeId, BTreeSet<String>>,
    /// Expressions needed at the region but not available on entry (the
    /// partially redundant set).
    pub partial: BTreeMap<NodeId, BTreeSet<String>>,
}

impl AvailableExpressions {
    /// Computes available expressions over the CFG regions.
    // CEP:WHAT Runs the classic forward intersection data-flow:
    //          available-in is the intersection over predecessors'
    //          available-out; evaluation sites come from the shared need
    //          fixpoint.
    // CEP:WHY Catalogue items 32-35 consume availability and partial sets.
    // CEP:STATUS complete
    // CEP:FAILURE Expressions with a Phi in their closure are excluded.
    // CEP:ASSUMES In this pure-value IR an expression never changes
    //          value, so the kill set is empty and availability means
    //          "computed on every path".
    // CEP:COST O(rounds * |E_ctrl| * |exprs|).
    // CEP:EVIDENCE cargo test -p vortex-ir
    // CEP:ID: JIT-a84
    pub fn compute(graph: &Graph) -> AvailableExpressions {
        let need = need_fixpoint(graph);
        let (succ, pred) = control_adjacency(graph);
        let mut out = AvailableExpressions::default();
        let mut seen = HashMap::new();
        let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
        for id in ids {
            if !phi_free(graph, id, &mut seen) {
                continue;
            }
            let Some(key) = expr_key(graph, id) else {
                continue;
            };
            out.canonical.entry(key).or_insert(id);
        }
        let mut eval_at: BTreeMap<NodeId, BTreeSet<String>> = BTreeMap::new();
        for (key, node) in &out.canonical {
            if let Some(rs) = need.get(node) {
                out.evaluated.insert(*node, rs.clone());
                for r in rs {
                    eval_at.entry(*r).or_default().insert(key.clone());
                }
            }
        }
        let regions: Vec<NodeId> = match start_of(graph) {
            Some(s) => reverse_postorder(&succ, s)
                .into_iter()
                .filter(|r| {
                    eval_at.contains_key(r) || graph.node(*r).is_some_and(|n| n.op == Op::Start)
                })
                .collect(),
            None => eval_at.keys().copied().collect(),
        };
        let mut avail_out: BTreeMap<NodeId, BTreeSet<String>> = BTreeMap::new();
        let mut changed = true;
        while changed {
            changed = false;
            for r in &regions {
                let mut preds: Vec<NodeId> = pred
                    .get(r)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|p| {
                        avail_out.contains_key(p)
                            || graph.node(*p).is_some_and(|n| n.op == Op::Start)
                    })
                    .collect();
                preds.sort();
                preds.dedup();
                let mut in_set: Option<BTreeSet<String>> = None;
                for p in &preds {
                    let po = avail_out.get(p).cloned().unwrap_or_default();
                    in_set = Some(match in_set {
                        None => po,
                        Some(acc) => acc.intersection(&po).cloned().collect(),
                    });
                }
                let mut out_set = eval_at.get(r).cloned().unwrap_or_default();
                if let Some(ins) = &in_set {
                    out_set.extend(ins.iter().cloned());
                }
                if avail_out.get(r) != Some(&out_set) {
                    avail_out.insert(*r, out_set);
                    changed = true;
                }
            }
        }
        for r in &regions {
            let mut preds: Vec<NodeId> = pred
                .get(r)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|p| {
                    avail_out.contains_key(p) || graph.node(*p).is_some_and(|n| n.op == Op::Start)
                })
                .collect();
            preds.sort();
            preds.dedup();
            let mut in_set: Option<BTreeSet<String>> = None;
            for p in &preds {
                let po = avail_out.get(p).cloned().unwrap_or_default();
                in_set = Some(match in_set {
                    None => po,
                    Some(acc) => acc.intersection(&po).cloned().collect(),
                });
            }
            let ins = in_set.unwrap_or_default();
            let needed = eval_at.get(r).cloned().unwrap_or_default();
            let partial: BTreeSet<String> = needed.difference(&ins).cloned().collect();
            out.avail_in.insert(*r, ins);
            out.avail_out
                .insert(*r, avail_out.get(r).cloned().unwrap_or_default());
            out.partial.insert(*r, partial);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Builder;
    use crate::types::{EffectSet, FpSet, Type};

    /// Adds a bare control node through the builder.
    // CEP:WHAT Inserts a control node with the given ctrl inputs.
    // CEP:WHY Test builders stay terse.
    // CEP:STATUS complete
    // CEP:FAILURE Panics on builder misuse.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    fn ctrl(b: &mut Builder, op: Op, ctrl: Vec<NodeId>) -> NodeId {
        b.insert(crate::graph::Node {
            op,
            ty: Type::Ctrl,
            data: vec![],
            ctrl,
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        })
    }

    /// Builds the canonical diamond: Start, If, two arms, join, Phi, Return.
    // CEP:WHAT Builds the diamond test graph.
    // CEP:WHY Analyses need a reducible two-branch shape.
    // CEP:STATUS complete
    // CEP:FAILURE Panics on builder misuse.
    // CEP:ASSUMES Arm order follows NodeId order.
    // CEP:COST O(nodes).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub(crate) fn diamond() -> (Graph, NodeId, NodeId, NodeId, NodeId) {
        let mut b = Builder::new(1);
        let start = b.start(vec![Type::Int64]);
        let cond = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
        let cond = b.pure(Op::IntCast, Type::Bool, vec![cond]);
        let iff = b.insert(crate::graph::Node {
            op: Op::If,
            ty: Type::Ctrl,
            data: vec![cond],
            ctrl: vec![start],
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
        let left = ctrl(&mut b, Op::Region, vec![iff]);
        let right = ctrl(&mut b, Op::Region, vec![iff]);
        let merge = ctrl(&mut b, Op::Region, vec![left, right]);
        let v1 = b.pure(Op::ConstInt(1), Type::Int64, vec![]);
        let v2 = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
        let phi = b.insert(crate::graph::Node {
            op: Op::Phi,
            ty: Type::Int64,
            data: vec![v1, v2],
            ctrl: vec![merge],
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
        let add = b.pure(Op::IAdd, Type::Int64, vec![v1, v2]);
        let ret = b.insert(crate::graph::Node {
            op: Op::Return,
            ty: Type::Ctrl,
            data: vec![phi, add],
            ctrl: vec![merge],
            state: vec![],
            except: vec![],
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
        (b.graph, merge, phi, add, ret)
    }

    // CEP:WHAT Checks dominators and frontiers on the diamond.
    // CEP:WHY Item 42 relies on the tree and the frontier.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(nodes).
    // CEP:EVIDENCE cargo test -p vortex-ir
    #[test]
    fn dominators_diamond() {
        let (g, merge, _phi, _add, _ret) = diamond();
        let d = Dominators::compute(&g);
        let entry = d.entry.expect("entry");
        assert_eq!(d.order[0], entry);
        let left = g.node(merge).map(|n| n.ctrl[0]).expect("left");
        assert!(d.dominates(entry, merge));
        assert!(!d.dominates(left, merge), "arms do not dominate the join");
        assert!(!d.dominates(left, entry));
        assert!(d.frontier.get(&left).is_some_and(|s| s.contains(&merge)));
        let iff = g
            .iter()
            .find(|(_, n)| n.op == Op::If)
            .map(|(i, _)| i)
            .expect("if");
        assert_eq!(d.idom.get(&merge), Some(&iff));
        assert_eq!(d.idom.get(&left), Some(&iff));
    }

    // CEP:WHAT Checks post-dominators on the diamond.
    // CEP:WHY Items 43 and 44 rely on the post-dominator tree.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(nodes).
    // CEP:EVIDENCE cargo test -p vortex-ir
    #[test]
    fn post_dominators_diamond() {
        let (g, merge, _phi, _add, ret) = diamond();
        let pd = PostDominators::compute(&g);
        assert_eq!(pd.exits, vec![ret]);
        let left = g.node(merge).map(|n| n.ctrl[0]).expect("left");
        assert_eq!(pd.pidom.get(&merge), Some(&ret));
        assert_eq!(pd.pidom.get(&left), Some(&merge));
        assert_eq!(pd.nca(left, ret), Some(ret));
        assert_eq!(pd.nca(merge, left), Some(merge));
    }

    // CEP:WHAT Checks control dependence on the diamond.
    // CEP:WHY Item 44 is this analysis.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(nodes).
    // CEP:EVIDENCE cargo test -p vortex-ir
    #[test]
    fn control_dependence_diamond() {
        let (g, merge, _phi, _add, _ret) = diamond();
        let cd = ControlDependence::compute(&g);
        let iff = g
            .iter()
            .find(|(_, n)| n.op == Op::If)
            .map(|(i, _)| i)
            .expect("if");
        let left = g.node(merge).map(|n| n.ctrl[0]).expect("left");
        let right = g.node(merge).map(|n| n.ctrl[1]).expect("right");
        assert!(cd.deps.get(&left).is_some_and(|s| s.contains(&iff)));
        assert!(cd.deps.get(&right).is_some_and(|s| s.contains(&iff)));
        assert!(cd.dependents.get(&iff).is_some_and(|s| s.contains(&left)));
        assert!(!cd.is_dependent(merge), "the join always executes");
    }

    // CEP:WHAT Checks liveness on the diamond.
    // CEP:WHY Item 36 is this analysis.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(nodes).
    // CEP:EVIDENCE cargo test -p vortex-ir
    #[test]
    fn liveness_diamond() {
        let (g, merge, phi, add, _ret) = diamond();
        let lv = Liveness::compute(&g);
        assert!(lv.live_in.get(&merge).is_some_and(|s| s.contains(&add)));
        let left = g.node(merge).map(|n| n.ctrl[0]).expect("left");
        assert!(!lv.live_in.get(&left).is_some_and(|s| s.contains(&add)));
        assert!(lv.need.get(&phi).is_some_and(|s| s.contains(&merge)));
        assert!(lv.need.get(&add).is_some_and(|s| s.contains(&merge)));
    }

    // CEP:WHAT Checks available expressions on the diamond.
    // CEP:WHY Item 35 is this analysis.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(nodes).
    // CEP:EVIDENCE cargo test -p vortex-ir
    #[test]
    fn available_expressions_diamond() {
        let (g, merge, _phi, add, _ret) = diamond();
        let ae = AvailableExpressions::compute(&g);
        let key = expr_key(&g, add).expect("key");
        assert_eq!(ae.canonical.get(&key), Some(&add));
        assert!(ae.evaluated.get(&add).is_some_and(|s| s.contains(&merge)));
        assert!(ae.partial.get(&merge).is_some_and(|s| s.contains(&key)));
        let mut seen = HashMap::new();
        assert!(phi_free(&g, add, &mut seen));
    }
}
