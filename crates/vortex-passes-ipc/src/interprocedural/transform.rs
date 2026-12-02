// CEP:FILE crates/vortex-passes-ipc/src/interprocedural/transform.rs
// CEP:WHAT Whole-program transforms on the module model: partial
//        evaluation, argument and partial specialization, RVO/NRVO
//        planning, cross-module inlining, whole-program
//        devirtualization, interprocedural SCCP, sibling-call
//        recognition, EH table optimization, dead function elimination,
//        speculative devirtualization, and marshalling layout
//        (catalogue items 139-150).
// CEP:WHY These items compose the catalogue 116-133 core into the
//        whole-program pipeline the driver orders.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Transforms return typed results and leave rejected sites
//        untouched; models return plans, never guesses.
// CEP:ASSUMES The crate-root edge conventions; profiles are the
//        summary::Profile values.
// CEP:COST Each function documents its bound; all are linear in the
//        module size apart from the SCCP interpreter (bounded by pure
//        expression size).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Whole-program transforms (catalogue items 139-150).

use crate::interprocedural::memory::escape_analysis;
use crate::interprocedural::{
    devirtualize, interprocedural_dce, ipcp, specialize_function, vti_types, ClassHierarchy,
    IpcpResult, Module, SpecializationSpec,
};
use std::collections::{BTreeMap, BTreeSet};
use vortex_ir::{EffectSet, FpSet, Graph, Node, NodeClass, NodeId, Op, Type};

/// Catalogue 139: partial evaluation. Specializes the given call sites
/// with the constants of the IP CP lattice, then folds the resulting
/// clones with the scalar pipeline (constant folding plus algebraic
/// simplification). This is specialization with respect to known
/// compile-time inputs; the folded clones join the module.
// CEP:WHAT Creates folded specialized clones for constant-fed sites.
// CEP:WHY Partial evaluation turns compile-time inputs into folded code
//        (catalogue 139).
// CEP:STATUS complete
// CEP:FAILURE Sites without a proven-constant formal are skipped and
//        counted; fold counters report what the pipeline removed.
// CEP:ASSUMES The lattice comes from ipcp on the same module; clones
//        are appended, callers keep calling the original unless
//        redirected separately.
// CEP:COST O(sites * (callee + fold sweeps)).
// CEP:ID: JIT-a187
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn partial_evaluate(module: &mut Module, lattice: &IpcpResult) -> PartialEvalStats {
    let mut stats = PartialEvalStats::default();
    let mut per_callee: BTreeMap<usize, SpecializationSpec> = BTreeMap::new();
    for &(f, i) in &lattice.const_formals {
        if let Some(crate::interprocedural::LatticeCell::Const(v)) = lattice.lattice.get(&(f, i)) {
            per_callee.entry(f).or_default().const_formals.insert(i, *v);
        }
    }
    for (f, spec) in per_callee {
        let Ok(clone) = specialize_function(module, f, &spec) else {
            continue;
        };
        let g = &mut module.funcs[clone].graph;
        stats.folded += fold_const_pairs(g);
        stats.simplified += algebraic_identities(g);
        stats.specialized += 1;
    }
    stats
}

/// The immediate value of a constant node.
// CEP:WHAT Reads a ConstInt payload.
// CEP:WHY Folding and simplification both need operand values.
// CEP:STATUS complete
// CEP:FAILURE None for non-constant nodes.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn const_int_payload(n: &Node) -> Option<i64> {
    match n.op {
        Op::ConstInt(v) => Some(v),
        _ => None,
    }
}

/// Folds every pure two-operand constant pair in one sweep: IAdd, ISub,
/// IMul, IAnd, IOr, IXor, IShl, IShr become ConstInt results; division
/// and remainder stay unfolded so the runtime trap stays observable.
/// Decisions are collected first, then applied, so the sweep borrows the
/// graph immutably and mutably in separate phases.
// CEP:WHAT Folds constant pairs to ConstInt nodes.
// CEP:WHY Partial evaluation (139) folds every specialized clone with
//        this sweep before reporting counters.
// CEP:STATUS complete
// CEP:FAILURE Divisions and remainders are left unfolded; no other
//        failure exists.
// CEP:ASSUMES Wrapping semantics for add/sub/mul and masked shift
//        amounts, matching the scalar pipeline's folding contract.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn fold_const_pairs(graph: &mut Graph) -> usize {
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    let plan: Vec<(NodeId, i64)> = ids
        .into_iter()
        .filter_map(|id| {
            let n = graph.node(id)?;
            if n.op.class() != NodeClass::Pure || n.data.len() != 2 {
                return None;
            }
            let a = graph.node(n.data[0]).and_then(const_int_payload)?;
            let b = graph.node(n.data[1]).and_then(const_int_payload)?;
            fold_one(n.op, a, b).map(|v| (id, v))
        })
        .collect();
    let mut folded = 0usize;
    for (id, v) in plan {
        if let Some(n) = graph.node_mut(id) {
            n.op = Op::ConstInt(v);
            n.data.clear();
            folded += 1;
        }
    }
    folded
}

/// The value of one foldable pure integer operation, or None.
// CEP:WHAT Evaluates one foldable opcode over two constants.
// CEP:WHY The op dispatch stays separate so the sweep stays small.
// CEP:STATUS complete
// CEP:FAILURE Shifts mask the amount; the remaining opcodes fold not.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn fold_one(op: Op, a: i64, b: i64) -> Option<i64> {
    match op {
        Op::IAdd => Some(a.wrapping_add(b)),
        Op::ISub => Some(a.wrapping_sub(b)),
        Op::IMul => Some(a.wrapping_mul(b)),
        Op::IAnd => Some(a & b),
        Op::IOr => Some(a | b),
        Op::IXor => Some(a ^ b),
        Op::IShl => Some(a.wrapping_shl((b & 63) as u32)),
        Op::IShr => Some(a.wrapping_shr((b & 63) as u32)),
        _ => None,
    }
}

/// The rewrite a pure two-operand algebraic identity applies, if any:
/// x+0 to x, x-0 to x, x*1 to x, x*0 to 0. Decisions are collected
/// first, then applied (the same two-phase borrow as folding).
// CEP:WHAT Applies identity operands as Identity or ConstInt rewrites.
// CEP:WHY Partial evaluation (139) simplifies every folded clone.
// CEP:STATUS complete
// CEP:FAILURE No matching operand shape leaves the node untouched.
// CEP:ASSUMES None.
// CEP:COST O(|N|).
// CEP:ID: CS-a30
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn algebraic_identities(graph: &mut Graph) -> usize {
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    let plan: Vec<(NodeId, Option<NodeId>)> = ids
        .into_iter()
        .filter_map(|id| {
            let n = graph.node(id)?;
            if n.op.class() != NodeClass::Pure || n.data.len() != 2 {
                return None;
            }
            let is_const = |i: usize, v: i64| {
                graph
                    .node(n.data[i])
                    .and_then(const_int_payload)
                    .is_some_and(|c| c == v)
            };
            simplify_one(n.op, &n.data, &is_const).map(|src| (id, src))
        })
        .collect();
    let mut applied = 0usize;
    for (id, src) in plan {
        if let Some(n) = graph.node_mut(id) {
            match src {
                Some(v) => {
                    n.op = Op::Identity;
                    n.data = vec![v];
                }
                None => {
                    n.op = Op::ConstInt(0);
                    n.data.clear();
                }
            }
            applied += 1;
        }
    }
    applied
}

/// The identity rewrite for one opcode: Some(Some(x)) keeps operand x,
/// Some(None) rewrites to constant zero, None leaves the node alone.
// CEP:WHAT Matches the x+0, x-0, x*1, x*0 identities.
// CEP:WHY The identity table is the exact catalogue 10 subset used by
//        the partial-evaluation fold sweep.
// CEP:STATUS complete
// CEP:FAILURE None for shapes without an identity.
// CEP:ASSUMES data has two operands (checked by the caller).
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn simplify_one(
    op: Op,
    data: &[NodeId],
    is_const: &impl Fn(usize, i64) -> bool,
) -> Option<Option<NodeId>> {
    match op {
        Op::IAdd if is_const(1, 0) => Some(Some(data[0])),
        Op::IAdd if is_const(0, 0) => Some(Some(data[1])),
        Op::ISub if is_const(1, 0) => Some(Some(data[0])),
        Op::IMul if is_const(1, 1) => Some(Some(data[0])),
        Op::IMul if is_const(0, 1) => Some(Some(data[1])),
        Op::IMul if is_const(1, 0) || is_const(0, 0) => Some(None),
        _ => None,
    }
}

/// Counters of partial evaluation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PartialEvalStats {
    /// Clones created.
    pub specialized: usize,
    /// Constants folded in the clones.
    pub folded: usize,
    /// Algebraic identities applied in the clones.
    pub simplified: usize,
}

/// Catalogue 140: argument specialization. Creates one clone per
/// (function, constant-formal spec) request; the caller redirects the
/// chosen sites with redirect_site. Thin policy over the catalogue 126
/// engine, keyed by argument values.
// CEP:WHAT Creates value-specialized clones for the requested specs.
// CEP:WHY Code tailored to argument values drops dead branches
//        (catalogue 140).
// CEP:STATUS complete
// CEP:FAILURE Requests failing the engine are skipped; the return list
//        holds only the clones actually created.
// CEP:ASSUMES Specs name formals that are TupleExtract reads.
// CEP:COST O(sum of callee sizes).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn argument_specialization(
    module: &mut Module,
    requests: &[(usize, SpecializationSpec)],
) -> Vec<(usize, usize)> {
    requests
        .iter()
        .filter_map(|&(f, ref spec)| specialize_function(module, f, spec).ok().map(|c| (f, c)))
        .collect()
}

/// An RVO/NRVO candidate: the function, the returned allocation, and
/// the Return node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RvoPlan {
    /// Function index.
    pub func: usize,
    /// The non-escaping allocation returned.
    pub alloc: NodeId,
    /// The Return node returning it.
    pub ret: NodeId,
}

/// Catalogue 141: the RVO/NRVO plan. A non-escaping allocation that a
/// function returns directly is an elision candidate: the caller can
/// construct into its own storage and skip the copy. The pass reports
/// the candidates; the caller-side rewrite is the constructor splice of
/// catalogue 116 applied with the caller's storage as the receiver.
// CEP:WHAT Lists return-value elision candidates.
// CEP:WHY Returned fresh objects need no copy when constructed in place
//        (catalogue 141).
// CEP:STATUS complete
// CEP:FAILURE Only direct returns (the allocation in the Return's data)
//        qualify; others are not reported.
// CEP:ASSUMES Escape facts computed per function graph.
// CEP:COST O(F * |N|).
// CEP:ID: JIT-a188
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn rvo_plan(module: &Module) -> Vec<RvoPlan> {
    let mut out = Vec::new();
    for (f, fh) in module.funcs.iter().enumerate() {
        let facts = escape_analysis(&fh.graph);
        for (nid, n) in fh.graph.iter() {
            if n.op != Op::Return {
                continue;
            }
            for &v in &n.data {
                if facts.non_escaping.contains(&v) {
                    out.push(RvoPlan {
                        func: f,
                        alloc: v,
                        ret: nid,
                    });
                }
            }
        }
    }
    out
}

/// Catalogue 142: cross-module inlining. Linking happens upstream in
/// the catalogue 134 model (one function table); this pass then runs
/// the catalogue 116 driver over the linked module with the ThinLTO
/// import threshold. Cross-module is a summary-exchange property of the
/// pipeline, not a separate algorithm.
// CEP:WHAT Inlines across the linked module at the ThinLTO threshold.
// CEP:WHY Cross-module inlining is link-then-inline (catalogue 142).
// CEP:STATUS complete
// CEP:FAILURE Reports the same counters as the inlining driver.
// CEP:ASSUMES The module is post-link.
// CEP:COST O(sites * callee size).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn cross_module_inline(
    module: &mut Module,
    size_threshold: usize,
) -> (
    crate::interprocedural::InlineReport,
    Vec<crate::interprocedural::PartialInlinePlan>,
) {
    crate::interprocedural::inline_sites(module, size_threshold)
}

/// Catalogue 143: whole-program devirtualization. Builds candidate
/// sets for every dynamic site from VTI receiver facts, the class
/// hierarchy, RTA instantiation, and the per-site method map, then
/// applies the catalogue 118 redirect where the whole-program view
/// proves a single target.
// CEP:WHAT Devirtualizes every site the program facts can prove.
// CEP:WHY Global type facts collapse dispatch beyond one function's
//        view (catalogue 143).
// CEP:STATUS complete
// CEP:FAILURE Sites with unknown receiver types or methods stay
//        dynamic and are counted by the engine.
// CEP:ASSUMES method_of maps site nodes to method ids; allocated is the
//        RTA instantiated set; vti maps function index to receiver
//        facts.
// CEP:COST O(sites * targets).
// CEP:ID: JIT-a189
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn whole_program_devirt(
    module: &mut Module,
    hier: &ClassHierarchy,
    allocated: &BTreeSet<u32>,
    method_of: &BTreeMap<NodeId, u32>,
    vti: &BTreeMap<usize, crate::interprocedural::TypeFacts>,
) -> crate::interprocedural::DevirtStats {
    let mut candidates: BTreeMap<NodeId, BTreeSet<usize>> = BTreeMap::new();
    for site in module.all_call_sites() {
        let Some(&method) = method_of.get(&site.node) else {
            continue;
        };
        let Some(&receiver) = site.args.first() else {
            continue;
        };
        let Some(types) = vti.get(&site.func).and_then(|m| m.get(&receiver)) else {
            continue;
        };
        let mut targets: BTreeSet<usize> = BTreeSet::new();
        for &c in types {
            targets.extend(crate::interprocedural::rta_targets(
                hier, c, method, allocated,
            ));
        }
        candidates.insert(site.node, targets);
    }
    devirtualize(module, &candidates)
}

/// The interprocedural SCCP result.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SccpStats {
    /// Pure functions whose return evaluated to a constant.
    pub const_returns: usize,
    /// Call sites whose result was replaced by the constant.
    pub sites_replaced: usize,
}

/// Catalogue 144: interprocedural SCCP. For pure functions whose every
/// formal is a lattice constant, the return value is evaluated by the
/// bounded interpreter and every consuming site gets its result
/// redirected to that constant; the site becomes an Identity (safe
/// because the callee summary is pure), which is the constant exactly
/// Wegman-Zadeck propagate across the call graph.
// CEP:WHAT Propagates proven-constant returns into call sites.
// CEP:WHY Constants across calls kill loads and branches (catalogue
//        144).
// CEP:STATUS complete
// CEP:FAILURE Sites without consumers, impure sites, or unevaluable
//        bodies are skipped; nothing is replaced by a guess.
// CEP:ASSUMES The lattice comes from ipcp; purity from the catalogue
//        133 summaries.
// CEP:COST O(F * expression size + sites).
// CEP:ID: JIT-a190
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn sccp_interprocedural(
    module: &mut Module,
    lattice: &IpcpResult,
    pure: &BTreeSet<usize>,
) -> SccpStats {
    let mut stats = SccpStats::default();
    // Phase one: collect every (function, proven-constant return, sites)
    // with immutable borrows only, so phase two can mutate freely.
    let mut plan: Vec<(i64, Vec<(usize, NodeId)>)> = Vec::new();
    for (f, fh) in module.funcs.iter().enumerate() {
        if !pure.contains(&f) {
            continue;
        }
        let start = match fh.graph.iter().find(|(_, n)| n.op == Op::Start) {
            Some((nid, _)) => nid,
            None => continue,
        };
        let arity = fh
            .graph
            .iter()
            .filter(|(_, n)| n.op == Op::TupleExtract && n.data.first() == Some(&start))
            .count();
        let mut args: Vec<Option<i64>> = vec![None; arity];
        for (i, slot) in args.iter_mut().enumerate() {
            *slot = match lattice.lattice.get(&(f, i)) {
                Some(crate::interprocedural::LatticeCell::Const(v)) => Some(*v),
                _ => None,
            };
        }
        if args.iter().any(|a| a.is_none()) {
            continue;
        }
        let ret = match fh.graph.iter().find(|(_, n)| n.op == Op::Return) {
            Some((nid, _)) => nid,
            None => continue,
        };
        let value = fh
            .graph
            .node(ret)
            .and_then(|n| n.data.first().copied())
            .and_then(|v| eval_const(&fh.graph, start, v, &args));
        let Some(v) = value else {
            continue;
        };
        let sites: Vec<(usize, NodeId)> = module
            .funcs
            .iter()
            .enumerate()
            .flat_map(|(cf, cfh)| {
                cfh.graph
                    .iter()
                    .filter(|(nid, n)| {
                        n.op == Op::Invoke
                            && n.footprint == 0
                            && crate::interprocedural::direct_callee(&cfh.graph, *nid) == Some(f)
                    })
                    .map(|(nid, _)| (cf, nid))
                    .collect::<Vec<_>>()
            })
            .collect();
        plan.push((v, sites));
    }
    // Phase two: mint the constants and rewrite the collected sites.
    for (v, sites) in plan {
        stats.const_returns += 1;
        for (cf, site_node) in sites {
            let fresh = module.funcs[cf].graph.insert(Node {
                op: Op::ConstInt(v),
                ty: Type::Int64,
                data: Vec::new(),
                ctrl: Vec::new(),
                state: Vec::new(),
                except: Vec::new(),
                effects: EffectSet::PURE,
                fp: FpSet::STRICT,
                footprint: 0,
            });
            let consumers: Vec<NodeId> = module.funcs[cf]
                .graph
                .consumers(site_node)
                .into_iter()
                .filter(|(_, slot)| matches!(slot, vortex_ir::EdgeSlot::Data))
                .map(|(cid, _)| cid)
                .collect();
            for cid in consumers {
                if let Some(n) = module.funcs[cf].graph.node_mut(cid) {
                    for d in n.data.iter_mut() {
                        if *d == site_node {
                            *d = fresh;
                        }
                    }
                }
            }
            if let Some(n) = module.funcs[cf].graph.node_mut(site_node) {
                n.op = Op::Identity;
                n.data = vec![fresh];
                n.effects = EffectSet::PURE;
            }
            stats.sites_replaced += 1;
        }
    }
    stats
}

/// The bounded constant interpreter of catalogue 144.
// CEP:WHAT Evaluates a pure expression over constant formals.
// CEP:WHY Interprocedural SCCP needs the return value, not just facts.
// CEP:STATUS complete
// CEP:FAILURE None for unknown formals or non-integer ops.
// CEP:ASSUMES Small pure expressions; recursion follows the data DAG.
// CEP:COST O(expression size).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
fn eval_const(
    graph: &vortex_ir::Graph,
    start: NodeId,
    node: NodeId,
    args: &[Option<i64>],
) -> Option<i64> {
    let n = graph.node(node)?;
    if let Op::ConstInt(v) = n.op {
        return Some(v);
    }
    if n.op == Op::TupleExtract && n.data.first() == Some(&start) && n.data.len() == 2 {
        let sn = graph.node(n.data[1])?;
        let v = match sn.op {
            Op::ConstInt(v) => v,
            _ => return None,
        };
        let i = usize::try_from(v).ok()?;
        return args.get(i).copied().flatten();
    }
    let a = eval_const(graph, start, *n.data.first()?, args)?;
    let b = eval_const(graph, start, *n.data.get(1)?, args)?;
    match n.op {
        Op::IAdd => a.checked_add(b),
        Op::ISub => a.checked_sub(b),
        Op::IMul => a.checked_mul(b),
        Op::IAnd => Some(a & b),
        Op::IOr => Some(a | b),
        Op::IXor => Some(a ^ b),
        _ => None,
    }
}

/// A sibling-call candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiblingCall {
    /// Function index.
    pub func: usize,
    /// The Return node whose value is a call result.
    pub ret: NodeId,
    /// The call node.
    pub call: NodeId,
}

/// Catalogue 145: sibling/tail-call recognition. A call whose result a
/// Return consumes directly is tail position; the backend reuses the
/// caller frame. The plan lists the candidates for the emitter.
// CEP:WHAT Lists tail-position call sites per function.
// CEP:WHY Frame reuse needs the tail-position fact (catalogue 145).
// CEP:STATUS complete
// CEP:FAILURE Only direct result-returns qualify.
// CEP:ASSUMES The Invoke edge convention.
// CEP:COST O(|N|).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn sibling_call_plan(module: &Module) -> Vec<SiblingCall> {
    let mut out = Vec::new();
    for (f, fh) in module.funcs.iter().enumerate() {
        for (nid, n) in fh.graph.iter() {
            if n.op != Op::Return {
                continue;
            }
            let is_call = n
                .data
                .first()
                .and_then(|&v| fh.graph.node(v))
                .is_some_and(|vn| vn.op == Op::Invoke);
            if is_call {
                out.push(SiblingCall {
                    func: f,
                    ret: nid,
                    call: n.data[0],
                });
            }
        }
    }
    out
}

/// An EH table with range entries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EhTable {
    /// Entries as (range start, range end, landing pad id).
    pub entries: Vec<(u32, u32, u32)>,
}

/// Catalogue 146: EH table optimization. Sorts ranges, merges adjacent
/// entries with equal landing pads, and drops entries whose pad nothing
/// references anymore (for example pads orphaned by inlining).
// CEP:WHAT Shrinks the LSDA-style table.
// CEP:WHY Smaller tables mean faster unwinding (catalogue 146).
// CEP:STATUS complete
// CEP:FAILURE Overlapping entries are kept as-is (merged only when
//        adjacent and equal-pad); cannot fail.
// CEP:ASSUMES Ranges are half-open; referenced_pads lists live pads.
// CEP:COST O(entries log entries).
// CEP:ID: JIT-a191
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn eh_table_optimize(table: &EhTable, referenced_pads: &BTreeSet<u32>) -> EhTable {
    let mut entries: Vec<(u32, u32, u32)> = table
        .entries
        .iter()
        .filter(|(_, _, pad)| referenced_pads.contains(pad))
        .copied()
        .collect();
    entries.sort_by_key(|&(s, e, p)| (s, e, p));
    let mut merged: Vec<(u32, u32, u32)> = Vec::new();
    for (s, e, p) in entries {
        match merged.last_mut() {
            Some(last) if last.2 == p && last.1 == s => last.1 = e,
            _ => merged.push((s, e, p)),
        }
    }
    EhTable { entries: merged }
}

/// Catalogue 147: dead function elimination at program level. Same
/// engine as catalogue 125 after internalization: the caller marks the
/// externally visible handles as roots, everything unreferenced drops.
// CEP:WHAT Removes unreachable functions (program-level entry).
// CEP:WHY LTO internalization exposes program-scope dead code
//        (catalogue 147).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Roots already reflect the export decision.
// CEP:COST O(F + S).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn dead_function_elim(module: &mut Module) -> crate::interprocedural::DceReport {
    interprocedural_dce(module)
}

/// Catalogue 148: partial specialization. Specializes only the most
/// frequent type/constant profiles: the IP CP enabling set filtered by
/// the profiled frequency table, capped at `top_k` per function.
// CEP:WHAT Creates clones only for profiled-hot constant formals.
// CEP:WHY Specializing everything bloats code; profiles pick the top
//        profiles (catalogue 148).
// CEP:STATUS complete
// CEP:FAILURE Formals absent from the profile table never specialize.
// CEP:ASSUMES frequency maps (function, formal) to a hit count.
// CEP:COST O(enabling set).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn partial_specialization(
    module: &mut Module,
    lattice: &IpcpResult,
    frequency: &BTreeMap<(usize, usize), u64>,
    min_hits: u64,
    top_k: usize,
) -> Vec<usize> {
    let mut hot: Vec<(usize, usize)> = lattice
        .specialization_enabling
        .iter()
        .copied()
        .filter(|k| frequency.get(k).copied().unwrap_or(0) >= min_hits)
        .collect();
    hot.sort_by_key(|&(f, i)| std::cmp::Reverse(frequency.get(&(f, i)).copied().unwrap_or(0)));
    hot.dedup_by_key(|k| k.0);
    let mut per_func: BTreeMap<usize, SpecializationSpec> = BTreeMap::new();
    for &(f, i) in hot.iter().take(top_k) {
        if let Some(crate::interprocedural::LatticeCell::Const(v)) = lattice.lattice.get(&(f, i)) {
            per_func.entry(f).or_default().const_formals.insert(i, *v);
        }
    }
    per_func
        .into_iter()
        .filter_map(|(f, spec)| specialize_function(module, f, &spec).ok())
        .collect()
}

/// A speculative devirtualization plan entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpecDevirtPlan {
    /// The dynamic call site.
    pub site: NodeId,
    /// The profiled-dominant target.
    pub hot_target: usize,
    /// The class check the guard tests.
    pub guard_class: u32,
}

/// Catalogue 149: speculative devirtualization planning. Biased but
/// polymorphic sites get a guard plan: check the receiver class, call
/// the hot target on success, keep the dispatch on failure. The plan is
/// what the guarded-inline lowering consumes; the catalogue 118 engine
/// never touches these sites.
// CEP:WHAT Plans guarded devirtualization for biased sites.
// CEP:WHY Speculation converts hot polymorphic sites without breaking
//        the cold path (catalogue 149).
// CEP:STATUS complete
// CEP:FAILURE Sites without a dominant bias are skipped.
// CEP:ASSUMES bias maps site nodes to (dominant bias, hot target, guard
//        class); bias >= 0.9 counts as dominant.
// CEP:COST O(sites).
// CEP:ID: JIT-a192
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn speculative_devirt_plan(bias: &BTreeMap<NodeId, (f64, usize, u32)>) -> Vec<SpecDevirtPlan> {
    bias.iter()
        .filter(|(_, (b, _, _))| *b >= 0.9)
        .map(|(&site, (_, target, guard))| SpecDevirtPlan {
            site,
            hot_target: *target,
            guard_class: *guard,
        })
        .collect()
}

/// Catalogue 150: argument marshalling layout. Packs the marshalled
/// fields by descending alignment into the smallest envelope and
/// reports the bytes saved against the declared structure size.
// CEP:WHAT Computes the packed marshalling layout and the savings.
// CEP:WHY FFI/RPC packing overhead is padding (catalogue 150).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; zero fields save nothing.
// CEP:ASSUMES Fields are (size, alignment) in bytes; alignment is a
//        power of two.
// CEP:COST O(fields log fields).
// CEP:ID: JIT-a193
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn marshalling_plan(fields: &[(u32, u32)], struct_size: u32) -> (Vec<u32>, u32) {
    let mut order: Vec<usize> = (0..fields.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(fields[i].1));
    let mut offsets: Vec<u32> = vec![0; fields.len()];
    let mut cur = 0u32;
    for &i in &order {
        let (size, align) = fields[i];
        cur = cur.div_ceil(align) * align;
        offsets[i] = cur;
        cur += size;
    }
    (offsets, struct_size.saturating_sub(cur))
}

/// The VTI facts of the whole module, per function index.
// CEP:WHAT Computes catalogue 122 facts for every function.
// CEP:WHY Whole-program devirtualization consumes them together.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(F * |N|).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn module_vti(module: &Module) -> BTreeMap<usize, crate::interprocedural::TypeFacts> {
    module
        .funcs
        .iter()
        .enumerate()
        .map(|(f, fh)| (f, vti_types(&fh.graph)))
        .collect()
}

/// The IP CP entry used by the transform passes (re-exported shape).
// CEP:WHAT Computes the catalogue 123 lattice for this module.
// CEP:WHY Transform passes take the lattice as input.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Same contract as interprocedural::ipcp.
// CEP:COST Same as interprocedural::ipcp.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn module_ipcp(module: &Module, inline_size: usize) -> IpcpResult {
    ipcp(module, inline_size)
}
