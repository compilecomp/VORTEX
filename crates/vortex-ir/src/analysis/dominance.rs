// CEP:FILE crates/vortex-ir/src/analysis/dominance.rs
// CEP:WHAT Dominator and post-dominator trees over the CFG, with
//        dominance-depth and nearest-common-ancestor queries.
// CEP:WHY Dominance drives CFG cleanup and post-dominance drives
//        guard placement; isolating the two trees keeps the analysis
//        module inside the atomic-file line limits (62.5.1).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE compute returns the trivial single-node trees for empty
//        graphs; queries on unreachable nodes return defaults.
// CEP:ASSUMES The graph's control flow follows successor order.
// CEP:COST compute O(N^2) worst case; queries O(1) or O(depth).
// CEP:EVIDENCE cargo test -p vortex-ir
//! Dominance analyses.

use super::*;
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
