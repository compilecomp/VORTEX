//! End-to-end tests for the interprocedural and affine pass family
//! (catalogue items 106-160).
//!
//! CEP:FILE crates/vortex-passes-ipc/tests/ipc.rs
//! CEP:WHAT End-to-end pass-family tests over the ET-SoN graph model.
//! CEP:WHY Part II requires every catalogue family to be exercised on
//!        real graphs: call graph, summaries, inlining, escape facts,
//!        SRA, IPCP, LTO/PGO models, stack promotion, and barriers.
//! CEP:CLASS CEP-1
//! CEP:STATUS complete
//! CEP:FAILURE An assertion failure marks the failing family; tests
//!        never unwrap, expect, or panic outside assertions.
//! CEP:ASSUMES Fixtures satisfy the crate-root edge conventions.
//! CEP:COST Test-only; runtime cost irrelevant.
//! CEP:EVIDENCE cargo test -p vortex-passes-ipc

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use vortex_ir::{Builder, EffectSet, FpSet, Graph, Node, NodeId, Op, Type};
use vortex_passes_ipc::interprocedural::callgraph::modref_summaries;
use vortex_passes_ipc::interprocedural::memory::{
    escape_analysis, partial_escape_facts, scalar_replacement,
};
use vortex_passes_ipc::interprocedural::summary::{
    autofdo_aggregate, context_sensitive_summaries, lto_link, pgo_classify, summarize_module,
    thinlto_plan, FuncSummaryLite, Profile, UnitSummary,
};
use vortex_passes_ipc::interprocedural::transform::{
    dead_function_elim, eh_table_optimize, marshalling_plan, partial_evaluate, sibling_call_plan,
    speculative_devirt_plan, sccp_interprocedural, whole_program_devirt, EhTable,
};
use vortex_passes_ipc::interprocedural::{
    call_graph, devirtualize, inline_sites, interprocedural_dce, ipcp, rta_targets,
    specialize_function, ClassHierarchy, IpcpResult, LatticeCell, Module, SpecializationSpec,
};
use vortex_passes_ipc::loop_analysis::{dependence_distances, find_loops, AffineAccess, LoopInfo};
use vortex_passes_ipc::loop_higher::{
    affine_schedule, alignment_plan, distribute_loop, interchange_decision, loop_prefetch_plan,
    partial_vector_plan, PrefetchGeometry,
};
use vortex_passes_ipc::memory_low::{
    allocation_sinking, barrier_annotation, cache_aware_layout, coalesce_memory, field_reorder,
    prefetch_insertion, stack_promotion,
};

fn int() -> Type {
    Type::Int64
}

/// A return node consuming `value` under control of `start`.
fn ret_node(b: &mut Builder, start: NodeId, value: NodeId) -> NodeId {
    b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![value],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    })
}

/// An Invoke node: data[0] is the callee reference, data[1..] the args.
fn invoke(b: &mut Builder, callee: i64, args: &[NodeId]) -> NodeId {
    let mut data = vec![b.pure(Op::ConstInt(callee), int(), vec![])];
    data.extend_from_slice(args);
    b.effectful(Op::Invoke, int(), data, &[], 0)
}

/// The straight-line pure callee `fn add(a, b) = a + b`.
fn adder_graph() -> Graph {
    let mut b = Builder::new(0);
    let start = b.start(vec![int(), int()]);
    let zero = b.pure(Op::ConstInt(0), int(), vec![]);
    let one = b.pure(Op::ConstInt(1), int(), vec![]);
    let f0 = b.pure(Op::TupleExtract, int(), vec![start, zero]);
    let f1 = b.pure(Op::TupleExtract, int(), vec![start, one]);
    let add = b.pure(Op::IAdd, int(), vec![f0, f1]);
    ret_node(&mut b, start, add);
    b.graph
}

/// The caller graph `fn main() = add(7, 5)`; returns the graph and site.
fn caller_graph() -> (Graph, NodeId) {
    let mut b = Builder::new(0);
    let start = b.start(vec![]);
    let a = b.pure(Op::ConstInt(7), int(), vec![]);
    let bv = b.pure(Op::ConstInt(5), int(), vec![]);
    let call = invoke(&mut b, 1, &[a, bv]);
    ret_node(&mut b, start, call);
    (b.graph, call)
}

/// The two-function module: main (root) calling adder.
fn module_main_adder() -> (Module, NodeId) {
    let (caller, call) = caller_graph();
    let mut m = Module::new();
    m.push("main", caller, true);
    m.push("adder", adder_graph(), false);
    (m, call)
}

#[test]
fn call_graph_and_summaries_end_to_end() {
    let (m, _call) = module_main_adder();
    let sites = m.call_sites(0);
    assert_eq!(sites.len(), 1);
    let callee = sites.first().and_then(|s| s.callee);
    assert_eq!(callee, Some(1));
    let cg = call_graph(&m);
    assert!(cg.succ[0].contains(&1));
    assert!(cg.succ[1].is_empty());
    assert_eq!(cg.scc_count, 2);
    assert_eq!(cg.bottom_up.last().copied(), Some(0));
    let sm = modref_summaries(&m, &cg);
    assert!(sm.funcs[1].pure);
    assert_eq!(sm.funcs[1].mod_bits, 0);
    assert!(sm.pure_set.contains(&0) && sm.pure_set.contains(&1));
    let unit = summarize_module(&m, "u0");
    assert_eq!(unit.funcs.len(), 2);
    assert_eq!(unit.exports.get("main").copied(), Some(0));
    assert_eq!(unit.funcs[1].node_count, 7);
}

#[test]
fn inline_splice_and_partial_plan() {
    let (mut m, _call) = module_main_adder();
    let (rep, plans) = inline_sites(&mut m, 16);
    assert_eq!(rep.inlined, 1);
    assert!(plans.is_empty());
    assert!(rep.nodes_spliced >= 1);
    let ident = m.funcs[0].graph.iter().find(|(_, n)| n.op == Op::Invoke);
    assert!(ident.is_none(), "the site must be an Identity after the splice");
    // A join callee produces a partial-inlining plan instead of a splice.
    let mut jb = Builder::new(0);
    let jstart = jb.start(vec![int()]);
    let jf1 = jb.pure(Op::ConstInt(3), int(), vec![]);
    let jf2 = jb.pure(Op::IAdd, int(), vec![jf1, jf1]);
    let _if_node = jb.pure(Op::If, Type::Ctrl, vec![jf2]);
    let jret = jb.pure(Op::ConstInt(9), int(), vec![]);
    let _ = ret_node(&mut jb, jstart, jret);
    let mut m2 = Module::new();
    m2.push("caller", caller_graph().0, true);
    m2.push("joiny", jb.graph, false);
    let (rep2, plans2) = inline_sites(&mut m2, 64);
    assert_eq!(rep2.inlined, 0);
    assert_eq!(plans2.len(), 1);
    assert_eq!(rep2.partial_plans, 1);
}

#[test]
fn escape_analysis_non_escaping_and_returning() {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let kept = b.effectful(Op::Allocate, Type::Ptr(Box::new(int())), vec![], &[0], 1);
    let five = b.pure(Op::ConstInt(5), int(), vec![]);
    let _s = b.effectful(Op::Store, Type::Tuple(vec![]), vec![kept, five], &[0], 1);
    let _l = b.effectful(Op::Load, int(), vec![kept], &[0], 1);
    let esc = b.effectful(Op::Allocate, Type::Ptr(Box::new(int())), vec![], &[0], 1);
    ret_node(&mut b, start, esc);
    let facts = escape_analysis(&b.graph);
    assert!(facts.non_escaping.contains(&kept));
    assert!(facts.escaping.contains(&esc));
    let pea = partial_escape_facts(&b.graph, &facts);
    assert!(pea.always.contains(&esc));
}

#[test]
fn scalar_replacement_covers_field_traffic() {
    let mut b = Builder::new(1);
    let _start = b.start(vec![]);
    let alloc = b.effectful(Op::Allocate, Type::Ptr(Box::new(int())), vec![], &[0], 1);
    let zero = b.pure(Op::ConstInt(0), int(), vec![]);
    let one = b.pure(Op::ConstInt(1), int(), vec![]);
    let v5 = b.pure(Op::ConstInt(5), int(), vec![]);
    let v7 = b.pure(Op::ConstInt(7), int(), vec![]);
    let _s0 = b.effectful(Op::Store, Type::Tuple(vec![]), vec![alloc, zero, v5], &[0], 1);
    let _s1 = b.effectful(Op::Store, Type::Tuple(vec![]), vec![alloc, one, v7], &[0], 1);
    let l0 = b.effectful(Op::Load, int(), vec![alloc, zero], &[0], 1);
    let l1 = b.effectful(Op::Load, int(), vec![alloc, one], &[0], 1);
    let _sum = b.pure(Op::IAdd, int(), vec![l0, l1]);
    let mut allocs = BTreeSet::new();
    allocs.insert(alloc);
    let stats = scalar_replacement(&mut b.graph, &allocs);
    assert_eq!(stats.fields_scalarized, 2);
    assert_eq!(stats.allocs_partial, 0);
    assert_eq!(stats.allocs_scalarized, 1);
    assert_eq!(stats.stores_bypassed, 2);
}

#[test]
fn ipcp_lattice_and_specialization_enabling() {
    let (m, _call) = module_main_adder();
    let res = ipcp(&m, 16);
    assert_eq!(res.lattice.get(&(1, 0)), Some(&LatticeCell::Const(7)));
    assert_eq!(res.lattice.get(&(1, 1)), Some(&LatticeCell::Const(5)));
    assert!(res.const_formals.contains(&(1, 0)));
    assert!(res.specialization_enabling.contains(&(1, 1)));
    let mut m2 = Module::new();
    let mut cb = Builder::new(0);
    let cstart = cb.start(vec![]);
    let call_a = invoke(&mut cb, 1, &[cb.pure(Op::ConstInt(1), int(), vec![])]);
    let call_b = invoke(&mut cb, 1, &[cb.pure(Op::ConstInt(2), int(), vec![])]);
    let pick = cb.pure(Op::IAdd, int(), vec![call_a, call_b]);
    ret_node(&mut cb, cstart, pick);
    m2.push("conflict", cb.graph, true);
    m2.push("id", adder_graph(), false);
    let res2 = ipcp(&m2, 16);
    assert_eq!(res2.lattice.get(&(1, 0)), Some(&LatticeCell::Top));
}

#[test]
fn specialize_clone_and_partial_evaluate_counters() {
    let (mut m, _call) = module_main_adder();
    let mut spec = SpecializationSpec::default();
    spec.const_formals.insert(0, 7);
    spec.const_formals.insert(1, 5);
    let clone = specialize_function(&mut m, 1, &spec);
    assert!(clone.is_ok());
    assert_eq!(clone.ok(), Some(2));
    assert_eq!(m.funcs[2].name, "adder.f0=7.f1=5");
    assert!(!m.funcs[2].is_root);
    let lattice = IpcpResult::default();
    let stats = partial_evaluate(&mut m, &lattice);
    assert_eq!(stats.specialized, 0);
    assert_eq!(stats.folded, 0);
}

#[test]
fn devirt_redirect_and_rta_filter() {
    let mut b = Builder::new(0);
    let start = b.start(vec![]);
    let recv = b.pure(Op::ConstInt(0), int(), vec![]);
    let call = b.effectful(Op::Invoke, int(), vec![recv], &[], 0);
    ret_node(&mut b, start, call);
    let site = b.graph.iter().find(|(_, n)| n.op == Op::Invoke).map(|(id, _)| id);
    let mut m = Module::new();
    m.push("dispatch", b.graph, true);
    m.push("impl_a", adder_graph(), false);
    let Some(sn) = site else {
        assert!(false, "fixture lacks a call site");
        return;
    };
    let mut cands = BTreeMap::new();
    let mut set = BTreeSet::new();
    set.insert(1usize);
    cands.insert(sn, set);
    let stats = devirtualize(&mut m, &cands);
    assert_eq!(stats.devirtualized, 1);
    let cg = call_graph(&m);
    assert!(cg.succ[0].contains(&1));
    let mut hier = ClassHierarchy::default();
    hier.method_owner.insert((10, 1), 1);
    hier.parent.insert(11, 10);
    let mut alloc = BTreeSet::new();
    alloc.insert(10u32);
    alloc.insert(11u32);
    let t = rta_targets(&hier, 10, 1, &alloc);
    assert_eq!(t.len(), 1);
}

#[test]
fn lto_and_thinlto_summary_models() {
    let mut u0 = UnitSummary::default();
    u0.name = "u0".into();
    u0.exports.insert("f".into(), 0);
    u0.funcs.push(FuncSummaryLite::default());
    let mut u1 = UnitSummary::default();
    u1.name = "u1".into();
    u1.exports.insert("f".into(), 0);
    u1.exports.insert("g".into(), 1);
    u1.funcs.push(FuncSummaryLite::default());
    u1.funcs.push(FuncSummaryLite::default());
    let linked = lto_link(&[u0, u1]);
    assert_eq!(linked.duplicates.len(), 1);
    assert_eq!(linked.resolved.get("f").copied(), Some(0));
    assert_eq!(linked.resolved.get("g").copied(), Some(1));
    let (m, _call) = module_main_adder();
    let plan = thinlto_plan(&m, 16);
    assert_eq!(plan.imports.get("main").map(|s| s.len()), Some(1));
    assert!(plan.exports.contains("adder"));
}

#[test]
fn pgo_autofdo_and_context_models() {
    let mut prof = Profile::default();
    prof.function_weights.insert("hot_fn".into(), 900);
    prof.function_weights.insert("cold_fn".into(), 5);
    prof.branch_bias.insert(("hot_fn".into(), 3usize), true);
    let facts = pgo_classify(&prof, 100, 10);
    assert!(facts.hot.contains("hot_fn"));
    assert!(facts.cold.contains("cold_fn"));
    assert_eq!(facts.likely.get(&("hot_fn".into(), 3usize)), Some(&true));
    let symbols = BTreeMap::from([(100u64, ("f_one".to_string(), 200u64))]);
    let samples = vec![(150u64, 7u64), (150u64, 3u64), (900u64, 1u64)];
    let hot = autofdo_aggregate(&samples, &symbols);
    assert_eq!(hot.weights.get("f_one").copied(), Some(10));
    assert_eq!(hot.unmatched, 1);
    let (m, _call) = module_main_adder();
    let cg = call_graph(&m);
    let sm = modref_summaries(&m, &cg);
    let cache = context_sensitive_summaries(&m, &sm.funcs);
    assert!(cache.entries.contains_key(&(1usize, vec![Some(7), Some(5)])));
}

#[test]
fn stack_promotion_sinking_and_barriers() {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let kept = b.effectful(Op::Allocate, Type::Ptr(Box::new(int())), vec![], &[0], 1);
    let five = b.pure(Op::ConstInt(5), int(), vec![]);
    let _s = b.effectful(Op::Store, Type::Tuple(vec![]), vec![kept, five], &[0], 1);
    let _l = b.effectful(Op::Load, int(), vec![kept], &[0], 1);
    ret_node(&mut b, start, five);
    let facts = escape_analysis(&b.graph);
    let loops = find_loops(&b.graph);
    assert!(loops.is_empty());
    let plan = stack_promotion(&facts, &loops);
    assert!(plan.promoted.contains(&kept));
    assert!(plan.loop_resident_excluded.is_empty());
    let sinks = allocation_sinking(&b.graph, &facts);
    assert_eq!(sinks.len(), 1);
    assert!(!sinks.first().copied().map(|p| p.crosses_call).unwrap_or(true));
    let bars = barrier_annotation(&b.graph, &facts);
    assert_eq!(bars.unneeded.len(), 1);
}

#[test]
fn loop_facts_and_dependence_distances() {
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let alloc = b.effectful(Op::Allocate, Type::Ptr(Box::new(int())), vec![], &[0], 1);
    let phi = b.insert(Node {
        op: Op::StatePhi,
        ty: Type::Ctrl,
        data: vec![],
        ctrl: vec![start],
        state: vec![(0, alloc)],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let iv = b.pure(Op::ConstInt(0), int(), vec![]);
    let s1 = b.effectful(Op::Store, Type::Tuple(vec![]), vec![alloc, iv], &[0], 1);
    if let Some(n) = b.graph.node_mut(s1) {
        n.state = vec![(0, phi)];
    }
    let s2 = b.effectful(Op::Store, Type::Tuple(vec![]), vec![alloc, iv], &[0], 1);
    if let Some(n) = b.graph.node_mut(s2) {
        n.state = vec![(0, s1)];
    }
    if let Some(n) = b.graph.node_mut(phi) {
        n.state = vec![(0, s2)];
    }
    let loops = find_loops(&b.graph);
    assert_eq!(loops.len(), 1);
    let lp = loops.first().cloned();
    let body = lp.map(|l| l.body.clone()).unwrap_or_default();
    assert_eq!(body.len(), 2);
    let a0 = AffineAccess { node: body[0], base: alloc, stride: 1, offset: 0, is_write: true };
    let a1 = AffineAccess { node: body[1], base: alloc, stride: 1, offset: 1, is_write: true };
    let deps = dependence_distances(&[a0, a1], Some(4));
    assert_eq!(deps.len(), 1);
    assert_eq!(deps.first().copied().and_then(|d| d.distance), Some(-1));
    let decision = interchange_decision(&loops[0], &loops[0], &deps);
    assert!(decision.0, "inner-carried dependence allows the swap");
    let vp = partial_vector_plan(&[a0, a1], &deps, 8, 4);
    assert!(!vp.legal, "distance-1 dependence blocks width 4");
    let groups = distribute_loop(&[body[0], body[1]], &deps);
    assert_eq!(groups.len(), 1, "cyclic statements stay one group");
}

#[test]
fn schedule_prefetch_and_alignment() {
    let mut b = Builder::new(1);
    let _start = b.start(vec![]);
    let n0 = b.pure(Op::ConstInt(1), int(), vec![]);
    let n1 = b.pure(Op::ConstInt(2), int(), vec![]);
    let deps = Vec::new();
    let sched = affine_schedule(&[n0, n1], &deps);
    assert!(sched.is_some(), "no dependences: identity schedule legal");
    let loop_info = LoopInfo { phi: n0, region: 0, body: vec![n1], entry: None };
    let geo = PrefetchGeometry { line_bytes: 64, distance_bytes: 64, max_ahead: 8 };
    let a = AffineAccess { node: n1, base: n0, stride: 1, offset: 0, is_write: false };
    let hints = loop_prefetch_plan(&loop_info, &[a], &geo);
    assert_eq!(hints.len(), 1);
    assert_eq!(hints.first().map(|h| h.iterations_ahead), Some(8));
    let align = alignment_plan(40, 64);
    assert_eq!(align.map(|p| p.padding_bytes), Some(24));
    assert_eq!(alignment_plan(40, 0), None);
}

#[test]
fn memory_layout_and_plan_helpers() {
    let fields = [(1u32, 8u32, true), (2, 4, false), (3, 8, false)];
    let (order, saved) = field_reorder(&fields, 24);
    assert_eq!(order.first().copied().map(|(n, _)| n), Some(1));
    assert_eq!(saved, 4);
    let packed = cache_aware_layout(&[(1u32, 0u32, 90u64), (2, 8, 10), (3, 72, 5)], 64);
    assert_eq!(packed.1, 2);
    assert_eq!(packed.2, 1);
    assert_eq!(prefetch_insertion(&[0, 8, 16, 24], 64, 8, true), Some((8, 8)));
    assert_eq!(prefetch_insertion(&[0, 3, 7], 64, 8, true), None);
    let co = coalesce_memory(vec![(8, 8), (16, 8), (40, 8)]);
    assert_eq!(co, vec![(8, 16), (40, 8)]);
    let (offs, saved_bytes) = marshalling_plan(&[(4, 4), (8, 8)], 24);
    assert_eq!(offs, vec![8, 0]);
    assert_eq!(saved_bytes, 12);
    let table = eh_table_optimize(
        &EhTable { entries: vec![(0, 8, 1), (8, 16, 1), (16, 24, 9)] },
        &BTreeSet::from([1u32]),
    );
    assert_eq!(table.entries, vec![(0u32, 16u32, 1u32)]);
}

#[test]
fn dce_sibling_and_sccp_end_to_end() {
    let (mut m, _call) = module_main_adder();
    let mut dead_b = Builder::new(0);
    let dstart = dead_b.start(vec![]);
    let dv = dead_b.pure(Op::ConstInt(1), int(), vec![]);
    ret_node(&mut dead_b, dstart, dv);
    m.push("dead_fn", dead_b.graph, false);
    let rep = interprocedural_dce(&mut m);
    assert_eq!(rep.removed, 1);
    assert_eq!(m.funcs.len(), 2);
    let (m3, _c) = module_main_adder();
    let sibs = sibling_call_plan(&m3);
    assert_eq!(sibs.len(), 1, "main returns the call result directly");
    let mut bias = BTreeMap::new();
    let site = m3.funcs[0].graph.iter().find(|(_, n)| n.op == Op::Invoke).map(|(id, _)| id);
    if let Some(sn) = site {
        bias.insert(sn, (0.95f64, 3usize, 7u32));
    }
    assert_eq!(speculative_devirt_plan(&bias).len(), 1);
    let hier = ClassHierarchy::default();
    let mut method_of = BTreeMap::new();
    method_of.insert(site.unwrap_or(m3.funcs[0].graph.iter().next().map(|(id, _)| id).unwrap_or(m3.funcs[0].graph.iter().next().map(|(id, _)| id).unwrap_or(NodeId::from(0usize)))), 1u32);
    let mut m4 = Module::new();
    m4.push("dispatch2", caller_graph().0, true);
    let wstats = whole_program_devirt(&mut m4, &hier, &BTreeSet::new(), &method_of, &BTreeMap::new());
    assert_eq!(wstats.devirtualized, 0);
    let mut m5 = Module::new();
    m5.push("main5", caller_graph().0, true);
    m5.push("adder5", adder_graph(), false);
    let lattice = ipcp(&m5, 16);
    let pure = BTreeSet::from([1usize]);
    let sccp = sccp_interprocedural(&mut m5, &lattice, &pure);
    assert_eq!(sccp.const_returns, 1);
    assert_eq!(sccp.sites_replaced, 1);
    let dce2 = dead_function_elim(&mut m5);
    assert_eq!(dce2.removed, 0);
}
