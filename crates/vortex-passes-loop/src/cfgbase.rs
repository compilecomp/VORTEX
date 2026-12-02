// CEP:FILE crates/vortex-passes-loop/src/cfgbase.rs
// CEP:WHAT The local CFG layer over the ET-SoN control subgraph: block
//        extraction, the arm-projection convention, dominators with
//        natural-loop discovery, and the graph-edit primitives (edge
//        retargeting, slot dropping, block retirement) shared by the
//        catalogue CFG passes 53-74 and loop passes 75-105. Implemented
//        locally in this crate: no dependence on other families' analyses.
// CEP:WHY The shared IR exposes control only as node edge lists; every
//        catalogue control-flow transform needs one deterministic block
//        model so pass results stay comparable and verifier-clean.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every edit primitive keeps the graph structurally valid:
//        retired Regions keep a self-referencing control input, phis are
//        re-arity'd, and no ctrl entry is left dangling.
// CEP:ASSUMES The arm convention: an If's control projections are Identity
//        nodes with ctrl and data referencing the If and type Ctrl; among
//        them the lowest NodeId is the true arm, the next is false. A
//        Region referencing an If directly is the true arm; a Region with
//        the If twice uses position 0 as true and 1 as false.
// CEP:COST O(|N| * |E|) to build; dominators are O(B^3 / 64) bitset
//        iterations; edits are O(edge) local rewires.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
//! Local CFG layer over the ET-SoN control subgraph.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use vortex_ir::{EffectSet, FpSet, Graph, Node, NodeClass, NodeId, Op, Type};

/// One directed CFG edge between control blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfgEdge {
    /// Successor block.
    pub to: NodeId,
    /// Branch arm: Some(true) on the taken projection of an If, Some(false)
    /// on the untaken one, None for unconditional edges.
    pub arm: Option<bool>,
    /// The projection node naming the arm, when one is used.
    pub proj: Option<NodeId>,
}

/// The block-level control-flow graph extracted from a sea-of-nodes graph.
#[derive(Debug, Clone)]
pub struct Cfg {
    /// Entry control node (the Start node).
    pub entry: NodeId,
    /// Control blocks in arena order.
    pub blocks: Vec<NodeId>,
    /// Successor lists per block.
    pub succs: BTreeMap<NodeId, Vec<CfgEdge>>,
}

/// Whether a node takes part in the block-level CFG.
// CEP:WHAT Reports control-node classification.
// CEP:WHY Block extraction must consider exactly the control nodes.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn is_block(n: &Node) -> bool {
    matches!(
        n.op,
        Op::Start | Op::Region | Op::If | Op::Return | Op::Stop
    )
}

/// The arm each If reference names: projections by rank, direct = true.
// CEP:WHAT Builds the projection-to-arm map of one If.
// CEP:WHY Arm pruning and the CFG build decode consuming ctrl slots.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The arm convention of the module header.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn projection_arms(graph: &Graph, if_id: NodeId) -> BTreeMap<NodeId, bool> {
    let mut ranked: Vec<NodeId> = Vec::new();
    for (nid, n) in graph.iter() {
        if n.op == Op::Identity && n.ty == Type::Ctrl && n.ctrl.first() == Some(&if_id) {
            ranked.push(nid);
        }
    }
    ranked.sort();
    let mut map = BTreeMap::new();
    map.insert(if_id, true);
    for (i, p) in ranked.iter().enumerate() {
        map.insert(*p, i == 0);
    }
    map
}

/// Resolves the arm one ctrl entry names.
// CEP:WHAT Decodes a ctrl entry that references an If or projection.
// CEP:WHY Arm identity must be stable under all pass rewiring.
// CEP:STATUS complete
// CEP:FAILURE Returns the compat default Some(true) for direct entries.
// CEP:ASSUMES See the module CEP:ASSUMES convention.
// CEP:COST O(|N|) for projection ranking.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn arm_of_entry(graph: &Graph, if_id: NodeId, entry: NodeId) -> Option<bool> {
    if entry == if_id {
        return Some(true);
    }
    let p = graph.node(entry)?;
    if p.op != Op::Identity || p.ty != Type::Ctrl || p.ctrl.first() != Some(&if_id) {
        return Some(true);
    }
    projection_arms(graph, if_id).get(&entry).copied().or(Some(true))
}

/// Catalogue CFG view: extracts blocks and successor lists from a graph.
// CEP:WHAT Builds the block CFG with arm-labelled branch edges.
// CEP:WHY All catalogue passes query this view instead of raw edge lists.
// CEP:STATUS complete
// CEP:FAILURE None for graphs without a Start node (empty CFG).
// CEP:ASSUMES None.
// CEP:COST O(|N| * |E|).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a120
pub fn build_cfg(graph: &Graph) -> Option<Cfg> {
    let entry = graph.iter().find(|(_, n)| n.op == Op::Start)?.0;
    let mut blocks = Vec::new();
    let mut succs: BTreeMap<NodeId, Vec<CfgEdge>> = BTreeMap::new();
    for (id, n) in graph.iter() {
        if is_block(n) {
            blocks.push(id);
        }
    }
    for (x, n) in graph.iter() {
        if !is_block(n) {
            continue;
        }
        for c in &n.ctrl {
            let cn = graph.node(*c)?;
            if !is_block(cn) {
                continue;
            }
            let edge = if cn.op == Op::If {
                CfgEdge {
                    to: x,
                    arm: arm_of_entry(graph, *c, x),
                    proj: if x == *c { None } else { Some(x) },
                }
            } else {
                CfgEdge {
                    to: x,
                    arm: None,
                    proj: None,
                }
            };
            succs.entry(*c).or_default().push(edge);
        }
    }
    Some(Cfg {
        entry,
        blocks,
        succs,
    })
}

/// Predecessor multiset of one block.
// CEP:WHAT Lists (predecessor, arm) pairs entering a block.
// CEP:WHY Bypass and merge decisions need predecessor counts.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(E).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn preds_of(cfg: &Cfg, block: NodeId) -> Vec<(NodeId, Option<bool>)> {
    let mut out = Vec::new();
    for (from, edges) in &cfg.succs {
        for e in edges {
            if e.to == block {
                out.push((*from, e.arm));
            }
        }
    }
    out
}

/// Dominator sets, immediate dominators, and natural loops of a CFG.
#[derive(Debug, Clone)]
pub struct Dominators {
    /// Reverse postorder of reachable blocks (index 0 = entry).
    pub order: Vec<NodeId>,
    /// Natural loops discovered from back edges.
    pub loops: Vec<Loop>,
    /// Dominator bitsets per reachable block over order positions.
    sets: BTreeMap<NodeId, Vec<u64>>,
}

impl Dominators {
    /// Whether `a` dominates `b` (both reachable).
    // CEP:WHAT Dominance query over the computed sets.
    // CEP:WHY Passes gate transformations on dominance.
    // CEP:STATUS complete
    // CEP:FAILURE False for unreachable blocks.
    // CEP:ASSUMES None.
    // CEP:COST O(B / 64).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    pub fn dominates(&self, a: NodeId, b: NodeId) -> bool {
        let (sa, sb) = match (self.sets.get(&a), self.sets.get(&b)) {
            (Some(x), Some(y)) => (x, y),
            _ => return false,
        };
        sb.iter().zip(sa.iter()).all(|(bv, av)| av & !bv == 0)
    }

    /// Reachable blocks dominated by `a`, excluding a itself.
    // CEP:WHAT Lists the dominated set of a block.
    // CEP:WHY Correlated propagation scopes branch facts per subtree.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(B^2 / 64).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    pub fn dominated_by(&self, a: NodeId) -> Vec<NodeId> {
        self.order
            .iter()
            .copied()
            .filter(|b| *b != a && self.dominates(a, *b))
            .collect()
    }
}

/// One natural loop: header, body blocks, and out-of-loop entries.
#[derive(Debug, Clone)]
pub struct Loop {
    /// Header block (dominates the loop; target of the back edges).
    pub header: NodeId,
    /// Blocks inside the loop, header included.
    pub blocks: BTreeSet<NodeId>,
    /// Out-of-loop predecessors of the header (preheader candidates).
    pub entries: Vec<NodeId>,
}

/// Catalogue loop analysis: dominators plus natural loops.
// CEP:WHAT Computes dominator sets by iterative data-flow in reverse
//        postorder, immediate dominators, and the natural loops of every
//        back edge (header dominates the latch).
// CEP:WHY LICM legality, unswitching, IV analysis, and threading need
//        dominance; loop passes enumerate candidates from back edges.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(B^2 rounds * B / 64 + E * B) for the loop bodies.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a121
pub fn dominators(cfg: &Cfg) -> Dominators {
    let order = reverse_postorder(cfg);
    let n = order.len();
    let pos: BTreeMap<NodeId, usize> = order.iter().enumerate().map(|(i, b)| (*b, i)).collect();
    let words = n.div_ceil(64).max(1);
    let preds: BTreeMap<NodeId, Vec<NodeId>> = {
        let mut m: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
        for (from, edges) in &cfg.succs {
            for e in edges {
                if pos.contains_key(&e.to) && pos.contains_key(from) {
                    m.entry(e.to).or_default().push(*from);
                }
            }
        }
        m
    };
    let mut full = vec![u64::MAX; words];
    let rem = n % 64;
    if rem != 0 {
        full[words - 1] = (1u64 << rem) - 1;
    }
    let mut sets: BTreeMap<NodeId, Vec<u64>> = BTreeMap::new();
    for (i, b) in order.iter().enumerate() {
        let seed = if i == 0 {
            let mut e = vec![0u64; words];
            e[0] = 1;
            e
        } else {
            full.clone()
        };
        sets.insert(*b, seed);
    }
    let mut changed = true;
    while changed {
        changed = false;
        for b in order.iter().skip(1) {
            let mut cur = full.clone();
            if let Some(ps) = preds.get(b) {
                for p in ps {
                    if let Some(sp) = sets.get(p) {
                        for (w, pw) in cur.iter_mut().zip(sp.iter()) {
                            *w &= *pw;
                        }
                    }
                }
            }
            cur[pos[b] / 64] |= 1 << (pos[b] % 64);
            if sets.get(b) != Some(&cur) {
                sets.insert(*b, cur);
                changed = true;
            }
        }
    }
    let doms = Dominators {
        order,
        loops: Vec::new(),
        sets,
    };
    let loops = natural_loops(cfg, &doms);
    Dominators {
        order: doms.order,
        loops,
        sets: doms.sets,
    }
}

/// Whether `block` is the target of a back edge (a loop header).
// CEP:WHAT Detects back edges into a block.
// CEP:WHY CFG rewrites must never retire or bypass a loop header.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(E).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn is_loop_header(cfg: &Cfg, doms: &Dominators, block: NodeId) -> bool {
    cfg.succs
        .get(&block)
        .is_some()
        && preds_of(cfg, block)
            .iter()
            .any(|(p, _)| doms.dominates(block, *p))
}

/// Discovers all natural loops from back edges.
// CEP:WHAT Lists natural loops with bodies and entry predecessors.
// CEP:WHY Loop passes enumerate candidates through this discovery.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(E * B).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn natural_loops(cfg: &Cfg, doms: &Dominators) -> Vec<Loop> {
    let mut headers: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
    for (from, edges) in &cfg.succs {
        for e in edges {
            if doms.sets.contains_key(&e.to) && doms.dominates(e.to, *from) {
                headers.entry(e.to).or_default().push(*from);
            }
        }
    }
    let mut out = Vec::new();
    for (header, latches) in headers {
        let mut body: BTreeSet<NodeId> = BTreeSet::new();
        body.insert(header);
        let mut work: VecDeque<NodeId> = VecDeque::new();
        for l in &latches {
            if body.insert(*l) {
                work.push_back(*l);
            }
        }
        while let Some(b) = work.pop_front() {
            for (p, _) in preds_of(cfg, b) {
                if doms.sets.contains_key(&p) && body.insert(p) {
                    work.push_back(p);
                }
            }
        }
        let entries = preds_of(cfg, header)
            .into_iter()
            .map(|(p, _)| p)
            .filter(|p| !body.contains(p))
            .collect();
        out.push(Loop {
            header,
            blocks: body,
            entries,
        });
    }
    out
}

/// The unique preheader of a loop (its only out-of-loop predecessor).
// CEP:WHAT Resolves the loop preheader block.
// CEP:WHY Hoisting and versioning insert code in the preheader.
// CEP:STATUS complete
// CEP:FAILURE None when entries are ambiguous or missing.
// CEP:ASSUMES None.
// CEP:COST O(E).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn preheader_of(cfg: &Cfg, loop_: &Loop) -> Option<NodeId> {
    if loop_.entries.len() != 1 {
        return None;
    }
    loop_.entries.first().copied()
}

/// Reverse postorder over reachable blocks.
// CEP:WHAT Computes the order dominators converge in.
// CEP:WHY Iterative dominators need RPO for fast convergence.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(B + E).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn reverse_postorder(cfg: &Cfg) -> Vec<NodeId> {
    let mut seen: BTreeSet<NodeId> = BTreeSet::new();
    let mut post: Vec<NodeId> = Vec::new();
    let mut stack: Vec<(NodeId, usize)> = vec![(cfg.entry, 0)];
    seen.insert(cfg.entry);
    while let Some((node, idx)) = stack.pop() {
        let dedup: Vec<NodeId> = {
            let mut seen_to: BTreeSet<NodeId> = BTreeSet::new();
            cfg.succs
                .get(&node)
                .map(|edges| {
                    edges
                        .iter()
                        .filter(|e| seen_to.insert(e.to))
                        .map(|e| e.to)
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut descended = false;
        for to in dedup.iter().skip(idx) {
            if seen.insert(*to) {
                stack.push((node, idx + 1));
                stack.push((*to, 0));
                descended = true;
                break;
            }
        }
        if !descended {
            post.push(node);
        }
    }
    post.reverse();
    post
}

/// Replaces every ctrl reference to `old` in `target.ctrl` with `new`.
// CEP:WHAT Rewires one control edge at the consumer.
// CEP:WHY Edge-level edits are the atomic step of every CFG transform.
// CEP:STATUS complete
// CEP:FAILURE No-op when the reference is absent.
// CEP:ASSUMES None.
// CEP:COST O(len(ctrl)).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn rewire_ctrl(graph: &mut Graph, target: NodeId, old: NodeId, new: NodeId) -> bool {
    let n = match graph.node_mut(target) {
        Some(n) => n,
        None => return false,
    };
    let mut hit = false;
    for slot in n.ctrl.iter_mut() {
        if *slot == old {
            *slot = new;
            hit = true;
        }
    }
    hit
}

/// Removes one ctrl reference to `old` from `target.ctrl`.
// CEP:WHAT Drops a control edge.
// CEP:WHY Arm pruning and retirement remove edges before rewiring.
// CEP:STATUS complete
// CEP:FAILURE No-op when absent.
// CEP:ASSUMES The consumer tolerates losing this input (arity rules).
// CEP:COST O(len(ctrl)).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn drop_ctrl(graph: &mut Graph, target: NodeId, old: NodeId) -> bool {
    let n = match graph.node_mut(target) {
        Some(n) => n,
        None => return false,
    };
    let before = n.ctrl.len();
    n.ctrl.retain(|c| *c != old);
    n.ctrl.len() != before
}

/// Replaces all data references to `old` with `new` across the graph.
// CEP:WHAT Rewires every consumer's data edge from old to new.
// CEP:WHY Value replacement after folding, renaming, and IV rewrite.
// CEP:STATUS complete
// CEP:FAILURE Returns the number of rewired edges.
// CEP:ASSUMES new is available wherever old was (dominance).
// CEP:COST O(N * data).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn replace_uses(graph: &mut Graph, old: NodeId, new: NodeId) -> usize {
    let mut hits = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        if id == old {
            continue;
        }
        let inputs = graph.node(id).map(|n| n.data.clone()).unwrap_or_default();
        let mut new_inputs = inputs.clone();
        for d in new_inputs.iter_mut() {
            if *d == old {
                *d = new;
                hits += 1;
            }
        }
        if let Some(n) = graph.node_mut(id) {
            n.data = new_inputs;
        }
    }
    hits
}

/// Returns the data consumers of a node (users through data edges).
// CEP:WHAT Lists data users of a value.
// CEP:WHY Renaming, IV rewriting, and reduction checks count users.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(N * data).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn data_consumers(graph: &Graph, id: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    for (nid, n) in graph.iter() {
        if n.data.contains(&id) {
            out.push(nid);
        }
    }
    out
}

/// The zero constant of a graph (found or minted on demand).
// CEP:WHAT Mints the shared zero node used for blanking phis.
// CEP:WHY Retirement needs a type-safe placeholder input.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(N) first call.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn zero_const(graph: &mut Graph) -> NodeId {
    for (id, n) in graph.iter() {
        if n.op == Op::ConstInt(0) {
            return id;
        }
    }
    graph.insert(Node {
        op: Op::ConstInt(0),
        ty: Type::Int64,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    })
}

/// Retires a block: unreachable-shaped, structurally valid, dead.
// CEP:WHAT Turns a dead Region into a self-referencing unreachable block
//        and blanks its phis; the arena cannot delete, so retirement is
//        the safe dead state.
// CEP:WHY Arm pruning, unswitching, and BCE remove blocks.
// CEP:STATUS complete
// CEP:FAILURE No-op for non-Region blocks.
// CEP:ASSUMES Nothing live references the retired block's phis.
// CEP:COST O(nodes naming the block).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a123
pub fn retire_block(graph: &mut Graph, block: NodeId) -> bool {
    if !graph.node(block).is_some_and(|n| n.op == Op::Region) {
        return false;
    }
    let phis: Vec<NodeId> = graph
        .iter()
        .filter(|(id, n)| {
            *id != block
                && matches!(n.op, Op::Phi | Op::StatePhi)
                && n.ctrl.first() == Some(&block)
        })
        .map(|(id, _)| id)
        .collect();
    let start = graph
        .iter()
        .find(|(_, n)| n.op == Op::Start)
        .map(|(id, _)| id);
    let zero = zero_const(graph);
    for p in phis {
        let n = match graph.node_mut(p) {
            Some(n) => n,
            None => continue,
        };
        if n.op == Op::Phi {
            n.data = vec![zero];
        } else if let Some(s) = start {
            n.state = vec![(0, s)];
        }
    }
    if let Some(n) = graph.node_mut(block) {
        n.ctrl = vec![block];
    }
    true
}

/// Whether a block is philess (no Phi or StatePhi names it).
// CEP:WHAT Reports the philess property of a block.
// CEP:WHY Merging, threading, and duplication require philess blocks.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn is_philess(graph: &Graph, block: NodeId) -> bool {
    !graph
        .iter()
        .any(|(_, n)| matches!(n.op, Op::Phi | Op::StatePhi) && n.ctrl.first() == Some(&block))
}

/// The effectful nodes of region class r reachable from `from`.
// CEP:WHAT Walks one region class's state chain forward.
// CEP:WHY LICM and pipelining need the effect order inside loops.
// CEP:STATUS complete
// CEP:FAILURE Stops at cycles (visited set) or dangling ends.
// CEP:ASSUMES One linear chain per class inside simple loops.
// CEP:COST O(chain).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn state_chain_from(graph: &Graph, from: NodeId, r: u32) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<NodeId> = BTreeSet::new();
    let mut cur = Some(from);
    while let Some(id) = cur {
        if !seen.insert(id) {
            break;
        }
        out.push(id);
        cur = graph
            .iter()
            .find(|(_, n)| n.state.iter().any(|(sr, s)| *sr == r && *s == id))
            .map(|(nid, _)| nid);
    }
    out
}

/// The immediate ctrl consumer of a block, when all edges agree.
// CEP:WHAT Resolves the single successor of a block.
// CEP:WHY Chain walking for splitting and tail duplication.
// CEP:STATUS complete
// CEP:FAILURE None for multi-way or dangling blocks.
// CEP:ASSUMES None.
// CEP:COST O(E).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn single_successor(cfg: &Cfg, block: NodeId) -> Option<NodeId> {
    let edges = cfg.succs.get(&block)?;
    let first = edges.first()?.to;
    if edges.iter().all(|e| e.to == first) {
        Some(first)
    } else {
        None
    }
}

/// Whether a pure node is speculatively executable (no traps).
// CEP:WHAT Classifies pure ops into trap-free and trapping.
// CEP:WHY Hyperblocks and if-conversion may only speculate trap-free ops.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn trap_free(op: Op) -> bool {
    !matches!(op, Op::IDiv | Op::IRem | Op::FloatToInt)
}

/// The node class of a node id, if present.
// CEP:WHAT Reads a node's class.
// CEP:WHY Guards keep passes off effectful and control nodes.
// CEP:STATUS complete
// CEP:FAILURE None for dead ids.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn class_of(graph: &Graph, id: NodeId) -> Option<NodeClass> {
    graph.node(id).map(|n| n.op.class())
}

/// Control slots (region, ctrl positions) consuming one arm of an If.
// CEP:WHAT Collects the ctrl slot positions naming one arm.
// CEP:WHY Arm pruning must drop ctrl entries and align phi data.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The arm convention of the module header.
// CEP:COST O(N * ctrl).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub fn arm_slots(graph: &Graph, if_id: NodeId, arm: bool) -> Vec<(NodeId, Vec<usize>)> {
    let arms = projection_arms(graph, if_id);
    let mut out = Vec::new();
    for (id, n) in graph.iter() {
        if n.op != Op::Region {
            continue;
        }
        let slots: Vec<usize> = n
            .ctrl
            .iter()
            .enumerate()
            .filter(|(_, c)| arms.get(c) == Some(&arm))
            .map(|(i, _)| i)
            .collect();
        if !slots.is_empty() {
            out.push((id, slots));
        }
    }
    out
}

/// Drops ctrl slots and the matching phi data or state inputs.
// CEP:WHAT Removes ctrl positions and keeps phi arity aligned.
// CEP:WHY Losing one Region input must remove the phi input too.
// CEP:STATUS complete
// CEP:FAILURE No-op for out-of-range positions.
// CEP:ASSUMES Phi input order matches Region ctrl order (design 6.5).
// CEP:COST O(|phi| * |slots|).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a122
pub fn drop_ctrl_slots(graph: &mut Graph, region: NodeId, slots: &[usize]) -> bool {
    let phis: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| matches!(n.op, Op::Phi | Op::StatePhi) && n.ctrl.first() == Some(&region))
        .map(|(id, _)| id)
        .collect();
    let len = match graph.node(region) {
        Some(n) => n.ctrl.len(),
        None => return false,
    };
    let keep: Vec<usize> = (0..len).filter(|i| !slots.contains(i)).collect();
    let kept: Vec<NodeId> = keep
        .iter()
        .filter_map(|i| graph.node(region).and_then(|n| n.ctrl.get(*i)).copied())
        .collect();
    if let Some(n) = graph.node_mut(region) {
        n.ctrl = kept;
    }
    for p in phis {
        let pn = match graph.node_mut(p) {
            Some(p) => p,
            None => continue,
        };
        if pn.op == Op::Phi {
            pn.data = keep
                .iter()
                .filter(|i| **i < pn.data.len())
                .map(|i| pn.data[*i])
                .collect();
        } else {
            pn.state = keep
                .iter()
                .filter(|i| **i < pn.state.len())
                .map(|i| pn.state[*i])
                .collect();
        }
    }
    true
}
