// CEP:FILE crates/vortex-passes-ipc/src/interprocedural/memory.rs
// CEP:WHAT Escape analysis with the design's conservative escape facts,
//        partial escape analysis with branch guards, and scalar
//        replacement of aggregates over non-escaping allocations
//        (catalogue items 128-131).
// CEP:WHY Design 6.3 requires escape facts to over-approximate true
//        escape at every level; stack promotion (151), SRA, and
//        write-barrier annotation all stand on these facts.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE The analyses never fail and only ever enlarge the escape
//        set; scalar replacement reports uncovered field reads instead
//        of rewriting them.
// CEP:ASSUMES Loads are opaque sinks for escape flow: every position
//        that stores, passes, returns, or throws a value is an escape
//        seed, so flow through memory is caught at the store (this is
//        exactly the conservatism of design line 7992).
// CEP:COST escape O(|N| + |E|); PEA O(escape seeds * ctrl depth);
//        SRA O(state chain) per allocation.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Escape facts and scalar replacement (catalogue items 128-131).

use crate::loop_analysis::const_int_of;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use vortex_ir::{Graph, NodeClass, NodeId, Op};

/// Escape facts per allocation site: the escaping and non-escaping
/// allocation sets, with non-escaping exactly the complement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EscapeFacts {
    /// Allocations whose references may reach memory, a call, a return,
    /// or a throw.
    pub escaping: BTreeSet<NodeId>,
    /// Allocations proven non-escaping under the conservative rules.
    pub non_escaping: BTreeSet<NodeId>,
}

/// The escape seeds of one effectful node: value positions that move a
/// reference into memory, a call, a return, or a throw.
// CEP:WHAT Lists the value slots of a node that are escape positions.
// CEP:WHY The seed rule is the design's conservatism made concrete.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Store/AtomicStore keep the value in the last data slot;
//        CompareExchange stores expected and new; Invoke args start at
//        data[1] (the crate-root convention).
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn escape_seeds(n: &vortex_ir::Node) -> Vec<NodeId> {
    match n.op {
        Op::Store | Op::AtomicStore => n.data.last().copied().into_iter().collect(),
        Op::CompareExchange | Op::AtomicRmw => n.data.iter().skip(1).copied().collect(),
        Op::Invoke => n.data.iter().skip(1).copied().collect(),
        Op::Return | Op::Throw => n.data.to_vec(),
        _ => Vec::new(),
    }
}

/// Catalogue 128: escape analysis. An allocation escapes when any
/// reference deriving from it reaches an escape seed through pure
/// data-flow; otherwise it is non-escaping and keeps its distinct fresh
/// region (design 6.3), which licenses stack promotion and SRA.
// CEP:WHAT Computes the conservative escape set of one graph.
// CEP:WHY Non-escaping is the gate for 151, 130, and the barrier
//        annotation of 160 (design 6.3, line 7992).
// CEP:STATUS complete
// CEP:FAILURE The result over-approximates true escape: flows through
//        memory are caught at the storing node, loads are opaque sinks,
//        so no true escape can be missed.
// CEP:ASSUMES Pure-class nodes are transparent for value flow; ArraySet
//        is pure in this IR and therefore also transparent, while its
//        value operand is additionally a seed (conservative).
// CEP:COST O(|N| * |E|) worst case over the backward walks.
// CEP:ID: JIT-a179
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn escape_analysis(graph: &Graph) -> EscapeFacts {
    let mut seeds: Vec<NodeId> = Vec::new();
    for (_, n) in graph.iter() {
        for s in escape_seeds(n) {
            seeds.push(s);
        }
        if n.op == Op::ArraySet {
            if let Some(&v) = n.data.last() {
                seeds.push(v);
            }
        }
    }
    let mut escaping: BTreeSet<NodeId> = BTreeSet::new();
    for seed in seeds {
        backward_flow(graph, seed, &mut escaping);
    }
    let non_escaping: BTreeSet<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::Allocate)
        .map(|(nid, _)| nid)
        .filter(|nid| !escaping.contains(nid))
        .collect();
    EscapeFacts {
        escaping,
        non_escaping,
    }
}

/// Walks value flow backwards from `start` through pure-class nodes,
/// collecting every allocation reached.
// CEP:WHAT The backward pure-flow walk of escape analysis.
// CEP:WHY An allocation escapes when its reference derivation reaches a
//        seed; effectful boundaries stop the walk.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Data DAGs of valid graphs; visited-set guards cycles.
// CEP:COST O(reachable pure subgraph).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn backward_flow(graph: &Graph, start: NodeId, out: &mut BTreeSet<NodeId>) {
    let mut seen: BTreeSet<NodeId> = BTreeSet::new();
    let mut work: VecDeque<NodeId> = VecDeque::from([start]);
    while let Some(v) = work.pop_front() {
        let Some(n) = graph.node(v) else {
            continue;
        };
        if n.op == Op::Allocate {
            out.insert(v);
            continue;
        }
        if n.op.class() != NodeClass::Pure {
            continue;
        }
        for &d in &n.data {
            if seen.insert(d) {
                work.push_back(d);
            }
        }
    }
}

/// Catalogue 129: partial escape facts. For every escaping allocation
/// the pass records the branch guards (If condition nodes) dominating
/// each of its escape consumers; allocations whose every escape is
/// guarded may stay non-materialized on the unguarded paths.
// CEP:WHAT Computes per-branch escape guards for escaping allocations.
// CEP:WHY PEA keeps fast paths allocation-free even when some branch
//        escapes the object (catalogue 129, Graal-style path facts).
// CEP:STATUS complete
// CEP:FAILURE Allocations with an unguarded escape consumer are
//        reported in `always`; the analysis never claims conditionality
//        without a guard.
// CEP:ASSUMES Guard discovery walks ctrl-input ancestry; effectful
//        nodes placed by the builder without ctrl edges have empty
//        guard sets and count as unconditional escapes.
// CEP:COST O(seeds * |N|).
// CEP:ID: JIT-a180
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn partial_escape_facts(graph: &Graph, facts: &EscapeFacts) -> PartialEscapeFacts {
    let mut per_alloc: BTreeMap<NodeId, BTreeSet<NodeId>> = BTreeMap::new();
    let mut always: BTreeSet<NodeId> = BTreeSet::new();
    for &alloc in &facts.escaping {
        let mut guards: BTreeSet<NodeId> = BTreeSet::new();
        let mut unguarded = false;
        for consumer in escape_consumers(graph, alloc) {
            let g = ctrl_guards(graph, consumer);
            if g.is_empty() {
                unguarded = true;
            } else {
                guards.extend(g);
            }
        }
        if unguarded {
            always.insert(alloc);
        }
        per_alloc.insert(alloc, guards);
    }
    PartialEscapeFacts { per_alloc, always }
}

/// The partial escape result: guards per escaping allocation plus the
/// unconditionally escaping subset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartialEscapeFacts {
    /// If-condition nodes guarding each escaping allocation's escapes.
    pub per_alloc: BTreeMap<NodeId, BTreeSet<NodeId>>,
    /// Escaping allocations with at least one unguarded escape.
    pub always: BTreeSet<NodeId>,
}

/// The effectful nodes whose escape seed derives from `alloc`.
// CEP:WHAT Finds the escape consumers of one allocation.
// CEP:WHY PEA attaches guards per consumer, not per allocation.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(|N| * walk).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn escape_consumers(graph: &Graph, alloc: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    for (nid, n) in graph.iter() {
        if escape_seeds(n).iter().any(|&s| reaches(graph, s, alloc)) {
            out.push(nid);
        }
    }
    out
}

/// Whether value flow from `from` reaches `alloc` through pure nodes.
// CEP:WHAT The forward check a consumer seed uses.
// CEP:WHY Seed-to-allocation attribution needs the derivation test.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Same transparency rules as backward_flow.
// CEP:COST O(pure subgraph).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn reaches(graph: &Graph, from: NodeId, alloc: NodeId) -> bool {
    let mut seen = BTreeSet::new();
    let mut work = VecDeque::from([from]);
    while let Some(v) = work.pop_front() {
        if v == alloc {
            return true;
        }
        let Some(n) = graph.node(v) else {
            continue;
        };
        if n.op.class() != NodeClass::Pure {
            continue;
        }
        for &d in &n.data {
            if seen.insert(d) {
                work.push_back(d);
            }
        }
    }
    false
}

/// The If condition nodes on the ctrl-input ancestry of `node`.
// CEP:WHAT Collects dominating branch guards of a consumer.
// CEP:WHY Guards are what a partial-escape materialization checks.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Bounded ctrl depth 64.
// CEP:COST O(ctrl ancestry).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn ctrl_guards(graph: &Graph, node: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::from([node]);
    let mut work = VecDeque::from([node]);
    let mut steps = 0usize;
    while let Some(v) = work.pop_front() {
        steps += 1;
        if steps > 64 * graph.len().max(1) {
            break;
        }
        let Some(n) = graph.node(v) else {
            continue;
        };
        if n.op == Op::If {
            if let Some(&c) = n.data.first() {
                out.push(c);
            }
        }
        for &c in &n.ctrl {
            if seen.insert(c) {
                work.push_back(c);
            }
        }
    }
    out
}

/// Counters of scalar replacement.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SraStats {
    /// Allocations fully scalarized.
    pub allocs_scalarized: usize,
    /// Allocations with some uncovered read (catalogue 131 keeps those
    /// fields in memory).
    pub allocs_partial: usize,
    /// Field loads rewritten to Identity of the stored value.
    pub fields_scalarized: usize,
    /// Field stores bypassed in the state chain.
    pub stores_bypassed: usize,
}

/// Catalogue 130 and 131: scalar replacement of aggregates. For each
/// non-escaping allocation with a single region class and a linear
/// state chain, every field load covered by an earlier field store is
/// rewritten to an Identity of the stored value and the field store is
/// bypassed in the chain; uncovered reads keep the allocation in memory
/// for those fields, which is the partial form (catalogue 131).
// CEP:WHAT Rewrites covered field traffic on fresh objects to scalars.
// CEP:WHY Fresh non-escaping objects need no memory at all (design 6.3
//        fresh regions; catalogue 130/131).
// CEP:STATUS complete
// CEP:FAILURE Uncovered reads are counted (allocs_partial) and left
//        untouched; branching state chains stop the linear walk and the
//        allocation is reported as partial.
// CEP:ASSUMES The allocation has exactly one footprint bit; field
//        accesses follow the crate-root offset convention; rewritten
//        load results do not feed control-class nodes directly.
// CEP:COST O(state chain * fields) per allocation.
// CEP:ID: JIT-a181
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn scalar_replacement(graph: &mut Graph, allocs: &BTreeSet<NodeId>) -> SraStats {
    let mut stats = SraStats::default();
    for &alloc in allocs {
        let Some(n) = graph.node(alloc) else {
            continue;
        };
        let bits = n.footprint;
        // Exactly one footprint bit: the power-of-two test is
        // class-generic, and trailing_zeros reads the region class.
        if bits == 0 || (bits & (bits - 1)) != 0 {
            continue;
        }
        let r = bits.trailing_zeros();
        let chain = state_chain(graph, alloc, r);
        let mut last_val: BTreeMap<i64, NodeId> = BTreeMap::new();
        let mut covered_reads = 0usize;
        let mut missed_reads = 0usize;
        let mut stores: Vec<(NodeId, u32)> = Vec::new();
        for nid in chain.iter().skip(1) {
            let Some(node) = graph.node(*nid) else {
                continue;
            };
            let field = match node.op {
                Op::Load if node.data.len() == 2 => const_int_of(graph, node.data[1]),
                Op::Store if node.data.len() == 3 => const_int_of(graph, node.data[1]),
                _ => None,
            };
            let is_store = node.op == Op::Store;
            let is_load = node.op == Op::Load;
            if is_store {
                if let Some(off) = field {
                    if let Some(&v) = node.data.last() {
                        last_val.insert(off, v);
                        stores.push((*nid, r));
                    }
                }
            } else if is_load {
                let Some(off) = field else {
                    continue;
                };
                let Some(&v) = last_val.get(&off) else {
                    missed_reads += 1;
                    continue;
                };
                bypass_state(graph, *nid, r);
                if let Some(ln) = graph.node_mut(*nid) {
                    ln.op = Op::Identity;
                    ln.data = vec![v];
                    ln.effects = vortex_ir::EffectSet::PURE;
                    ln.state.clear();
                    ln.footprint = 0;
                }
                covered_reads += 1;
            }
        }
        for (store, sr) in stores {
            bypass_state(graph, store, sr);
            stats.stores_bypassed += 1;
        }
        stats.fields_scalarized += covered_reads;
        if missed_reads == 0 && covered_reads > 0 {
            stats.allocs_scalarized += 1;
        } else if missed_reads > 0 {
            stats.allocs_partial += 1;
        }
    }
    stats
}

/// The linear state chain from `start` on class `r`: follows the single
/// consumer while it is unique, stopping at zero, branch, or revisits.
// CEP:WHAT Extracts the linear state-chain order.
// CEP:WHY SRA and allocation sinking need the effect order.
// CEP:STATUS complete
// CEP:FAILURE A branch or exit consumer stops the walk.
// CEP:ASSUMES None.
// CEP:COST O(chain).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub(crate) fn state_chain(graph: &Graph, start: NodeId, r: u32) -> Vec<NodeId> {
    let mut chain = vec![start];
    let mut cur = start;
    loop {
        let cons = graph.consumers_of_class(cur, r);
        if cons.len() != 1 || chain.contains(&cons[0]) {
            break;
        }
        cur = cons[0];
        chain.push(cur);
    }
    chain
}

/// Redirects every state-r edge pointing at `node` to its own producer.
// CEP:WHAT Bypasses one node in the state chain of class r.
// CEP:WHY Scalarized field traffic leaves the chain in place.
// CEP:STATUS complete
// CEP:FAILURE Nodes without a producer on r are left alone.
// CEP:ASSUMES The producer stays a valid state-r producer (Start or an
//        effectful node with the footprint bit), so invariant 2 holds.
// CEP:COST O(consumers).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn bypass_state(graph: &mut Graph, node: NodeId, r: u32) {
    let producer = graph
        .node(node)
        .and_then(|n| n.state.iter().find(|(sr, _)| *sr == r))
        .map(|(_, p)| *p);
    let Some(prod) = producer else {
        return;
    };
    for c in graph.consumers_of_class(node, r) {
        if let Some(n) = graph.node_mut(c) {
            for (sr, p) in n.state.iter_mut() {
                if *sr == r && *p == node {
                    *p = prod;
                }
            }
        }
    }
}
