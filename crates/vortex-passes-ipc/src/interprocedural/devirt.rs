// CEP:FILE crates/vortex-passes-ipc/src/interprocedural/devirt.rs
// CEP:WHAT Devirtualization and type analysis: the singleton-target
//        redirect engine, the class hierarchy, CHA and RTA target sets,
//        flow-insensitive variable type inference, and the whole-program
//        candidate plumbing (catalogue items 118-122).
// CEP:WHY A direct call enables inlining and constant propagation
//        (catalogues 118, 119); type facts bound dispatch sets.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Polymorphic sites stay dynamic and are counted; analyses
//        return typed facts and never fail.
// CEP:ASSUMES `candidates` maps site Invoke nodes to provable target
//        sets owned by the module; allocation types name one class each.
// CEP:COST O(sites + candidates) for the redirect; O(subtree) per CHA
//        query; O(rounds * |E|) for VTI.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Devirtualization and type analysis (catalogue items 118-122).

use crate::interprocedural::callgraph::Module;
use crate::loop_analysis::const_int_of;
use std::collections::{BTreeMap, BTreeSet};
use vortex_ir::{EffectSet, FpSet, Graph, Node, NodeId, Op, Type};

/// Counters of devirtualization.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DevirtStats {
    /// Sites rewritten to direct calls.
    pub devirtualized: usize,
    /// Polymorphic sites left dynamic.
    pub polymorphic_kept: usize,
}

/// Catalogue 118 and 119: devirtualization. Each dynamic site whose
/// candidate target set (from CHA/RTA/type facts) is a singleton gets
/// its callee slot redirected to a ConstInt of that target; biased but
/// polymorphic sites are counted and left dynamic (catalogue 119 keeps
/// them for speculative treatment, item 149).
// CEP:WHAT Rewrites singleton-target dynamic sites to direct calls.
// CEP:WHY A direct call enables inlining and constant propagation
//        (catalogues 118, 119).
// CEP:STATUS complete
// CEP:FAILURE Polymorphic sites stay dynamic and are counted; the
//        rewrite is a pure data-edge redirect, so validity is kept.
// CEP:ASSUMES `candidates` maps site Invoke nodes to provable target
//        sets; the module owns every site node in the map.
// CEP:COST O(sites + candidates).
// CEP:ID: JIT-a173
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn devirtualize(
    module: &mut Module,
    candidates: &BTreeMap<NodeId, BTreeSet<usize>>,
) -> DevirtStats {
    let mut stats = DevirtStats::default();
    let mut per_func: BTreeMap<usize, Vec<(NodeId, BTreeSet<usize>)>> = BTreeMap::new();
    for site in module.all_call_sites() {
        if let Some(set) = candidates.get(&site.node) {
            per_func
                .entry(site.func)
                .or_default()
                .push((site.node, set.clone()));
        }
    }
    for (f, entries) in per_func {
        for (node, set) in entries {
            let mut targets = set.iter().copied();
            let single = match (targets.next(), targets.next()) {
                (Some(t), None) => Some(t),
                _ => None,
            };
            match single {
                Some(target) => {
                    redirect_site(module, f, node, target);
                    stats.devirtualized += 1;
                }
                None => stats.polymorphic_kept += 1,
            }
        }
    }
    stats
}

/// Redirects one call site to `target`, minting the ConstInt callee.
// CEP:WHAT Rewrites a site's callee slot to a direct callee id.
// CEP:WHY Devirtualization and specialization share this rewrite.
// CEP:STATUS complete
// CEP:FAILURE Missing graphs or nodes leave the site untouched.
// CEP:ASSUMES The site node belongs to the given function.
// CEP:COST O(1) insert plus O(inputs) rewrite.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn redirect_site(module: &mut Module, f: usize, site: NodeId, target: usize) {
    let fresh = module.funcs[f].graph.insert(Node {
        op: Op::ConstInt(i64::try_from(target).unwrap_or(0)),
        ty: Type::Int64,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    if let Some(n) = module.funcs[f].graph.node_mut(site) {
        if !n.data.is_empty() {
            n.data[0] = fresh;
        }
    }
}

/// The class hierarchy: parent map plus the owner class of every
/// (class, method) declaration.
#[derive(Debug, Clone, Default)]
pub struct ClassHierarchy {
    /// Parent class of each class (absent = root).
    pub parent: BTreeMap<u32, u32>,
    /// Owner function index of each (class, method) declaration.
    pub method_owner: BTreeMap<(u32, u32), usize>,
}

/// Catalogue 120: the CHA target set: the owner functions of `method`
/// across the receiver class and every transitive subclass.
// CEP:WHAT Computes the CHA candidate set for one receiver and method.
// CEP:WHY CHA bounds dispatch by the declared hierarchy (catalogue 120).
// CEP:STATUS complete
// CEP:FAILURE An unowned method yields an empty set; cannot fail.
// CEP:ASSUMES The hierarchy is acyclic.
// CEP:COST O(subtree) per query.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn cha_targets(hier: &ClassHierarchy, receiver: u32, method: u32) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    let mut work = vec![receiver];
    let mut seen = BTreeSet::from([receiver]);
    while let Some(c) = work.pop() {
        if let Some(&owner) = hier.method_owner.get(&(c, method)) {
            out.insert(owner);
        }
        for (child, &parent) in &hier.parent {
            if parent == c && seen.insert(*child) {
                work.push(*child);
            }
        }
    }
    out
}

/// Catalogue 121: the RTA target set: CHA targets restricted to classes
/// actually instantiated anywhere in the reachable program.
// CEP:WHAT Filters CHA targets by the instantiated-class set.
// CEP:WHY RTA refines CHA with instantiation facts (catalogue 121).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES `allocated` is a sound over-approximation of instantiated
//        classes; ownership maps to a class by the hierarchy parent
//        chain (the owner id indexes the method function, so the class
//        filter applies through the declaring class recorded here).
// CEP:COST O(targets).
// CEP:ID: JIT-a174
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn rta_targets(
    hier: &ClassHierarchy,
    receiver: u32,
    method: u32,
    allocated: &BTreeSet<u32>,
) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    let mut work = vec![receiver];
    let mut seen = BTreeSet::from([receiver]);
    while let Some(c) = work.pop() {
        if allocated.contains(&c) {
            if let Some(&owner) = hier.method_owner.get(&(c, method)) {
                out.insert(owner);
            }
        }
        for (child, &parent) in &hier.parent {
            if parent == c && seen.insert(*child) {
                work.push(*child);
            }
        }
    }
    out
}

/// Flow-insensitive variable type inference facts: nominal class ids
/// per node.
pub type TypeFacts = BTreeMap<NodeId, BTreeSet<u32>>;

/// Catalogue 122: infers the nominal class sets of values. Allocate
/// nodes of nominal type seed their class; the sets flow through
/// Identity copies and merge at Phis, where any untracked or
/// already-collapsed input collapses the merge to the empty
/// known-unknown set (absorbing); everything else is opaque.
// CEP:WHAT Propagates receiver class sets over data edges.
// CEP:WHY VTI facts feed RTA-filtered devirtualization (catalogue 122).
// CEP:STATUS complete
// CEP:FAILURE Non-nominal values carry no facts; a phi over an unknown
//        input carries the empty known-unknown set, never a fabricated
//        union; cannot fail.
// CEP:ASSUMES Allocation types name one class each; phi merges collapse
//        to the empty set on any untracked or empty input.
// CEP:COST O(rounds * |E|), rounds bounded by chain depth.
// CEP:ID: JIT-a175
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn vti_types(graph: &Graph) -> TypeFacts {
    let mut facts: TypeFacts = BTreeMap::new();
    for (nid, n) in graph.iter() {
        if n.op == Op::Allocate {
            if let Type::Nominal(c) = &n.ty {
                facts.insert(nid, BTreeSet::from([*c]));
            }
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for (nid, n) in graph.iter() {
            if !matches!(n.op, Op::Identity | Op::Phi) {
                continue;
            }
            if let Some(merged) = merge_receiver_sets(n.data.iter().map(|d| facts.get(d))) {
                if facts.get(&nid) != Some(&merged) {
                    facts.insert(nid, merged);
                    changed = true;
                }
            }
        }
    }
    facts
}

/// Merges the receiver class sets of one Phi/Identity's inputs. An
/// untracked input (`None`) or an input already collapsed to the empty
/// set makes the merge unknown: the result is the empty set, which then
/// absorbs every further merge at consumers. Unioning only the tracked
/// inputs would fabricate a fact the untracked input can contradict.
// CEP:WHAT Merges VTI receiver sets over tracked and unknown inputs.
// CEP:WHY A phi over one tracked and one unknown receiver is unknown;
//        unioning the tracked side alone fabricates a type fact.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(inputs * set size).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn merge_receiver_sets<'a>(
    inputs: impl Iterator<Item = Option<&'a BTreeSet<u32>>>,
) -> Option<BTreeSet<u32>> {
    let mut acc = BTreeSet::new();
    for got in inputs {
        match got {
            Some(set) if !set.is_empty() => acc.extend(set.iter().copied()),
            // Untracked or already-collapsed input: absorbing unknown.
            _ => return Some(BTreeSet::new()),
        }
    }
    // No inputs at all: no merge happened, so no fact is produced.
    (!acc.is_empty()).then_some(acc)
}

/// Reads a constant through the shared loop-analysis helper.
// CEP:WHAT Re-exports the crate's constant reader for devirt callers.
// CEP:WHY Candidate plumbing reads callee ids.
// CEP:STATUS complete
// CEP:FAILURE None for non-constant nodes.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn devirt_const(graph: &Graph, id: NodeId) -> Option<i64> {
    const_int_of(graph, id)
}
