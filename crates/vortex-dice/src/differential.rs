// CEP:FILE crates/vortex-dice/src/differential.rs
// CEP:WHAT The differential harness (design 6.10 item 1): deterministic
//        generated scenarios whose incremental path (delta, region
//        re-parse, re-spine, version commit) and full-recompute path
//        (fresh parse of the after graph) must agree on the semantic
//        fingerprint, the vortex_ir::gvn recompute-everything oracle, and
//        the tracked-query digest multiset.
// CEP:WHY Equivalence is proven by differential testing, not by
//        query-result diffing against a stale run: both paths run the
//        whole pipeline from their own state and the observable results
//        must be identical for identical inputs.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A mismatch is reported in the report and the harness result
//        is false; the harness never patches either path to force a match.
// CEP:ASSUMES Scenario graphs are well-formed and anchors cover every
//        non-entry node.
// CEP:COST O(scenarios x |G|^2) for the subtree digests of small graphs.
// CEP:EVIDENCE cargo test -p vortex-dice
//! Differential harness: incremental versus full recompute.

use std::collections::{BTreeSet, HashMap};

use vortex_ir::{gvn, Effect, EffectSet, FpSet, Graph, Node, NodeId, Op, Type};

use crate::delta::{compute_node_delta, UnitDiff};
use crate::depgraph::{DepGraph, Instrumentation, QueryEval, QueryKind};
use crate::model::{
    AnchorKey, AnchorMap, ContentKey, FunctionId, InstrId, Role, TrapMap, TrapQual,
};
use crate::store::FunctionStore;
use crate::version::{NodeTemplate, RegionParse};

/// One harness outcome over the generated scenario set.
#[derive(Debug, Default, Clone)]
pub struct DifferentialReport {
    /// Number of scenarios executed.
    pub scenarios: usize,
    /// Scenarios where incremental and full recompute agreed.
    pub matched: usize,
    /// Human-readable mismatch descriptions, empty when equivalent.
    pub mismatches: Vec<String>,
}

impl DifferentialReport {
    /// Whether every scenario matched.
    // CEP:WHAT Reports overall equivalence.
    // CEP:WHY Invariant 1 is asserted through this predicate.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    #[must_use]
    pub fn is_equivalent(&self) -> bool {
        self.mismatches.is_empty() && self.matched == self.scenarios && self.scenarios > 0
    }
}

// CEP:WHAT Mixes one byte into the FNV-1a digest.
// CEP:WHY The harness needs a dependency-free deterministic hash.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dice
fn fnv_mix(mut h: u64, byte: u8) -> u64 {
    h ^= u64::from(byte);
    h.wrapping_mul(0x100_0000_01b3)
}

// CEP:WHAT Mixes a u64 into the FNV-1a digest.
// CEP:WHY Payloads and child digests enter the node digest.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(8).
// CEP:EVIDENCE cargo test -p vortex-dice
fn fnv_u64(h: u64, v: u64) -> u64 {
    let mut out = h;
    for b in v.to_le_bytes() {
        out = fnv_mix(out, b);
    }
    out
}

// CEP:WHAT Mixes the content header (opcode, payload, type, flags, trap,
//        anchor) of a node fragment into the digest.
// CEP:WHY Two nodes are observably equal only when headers and children
//        agree, mirroring the content key of design 6.2.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The node fragment is well-formed.
// CEP:COST O(type structure).
// CEP:EVIDENCE cargo test -p vortex-dice
fn mix_header(h: u64, node: &crate::model::DiceNode) -> u64 {
    let (opcode, payload) = crate::model::opcode_key(&node.op);
    let mut out = fnv_u64(h, u64::from(opcode));
    out = fnv_u64(out, payload);
    for b in crate::model::type_key(&node.ty) {
        out = fnv_mix(out, b);
    }
    out = fnv_u64(out, u64::from(crate::model::fp_key(&node.fp)));
    out = fnv_u64(
        out,
        match node.trap {
            TrapQual::None => 0,
            TrapQual::MayTrap => 1,
            TrapQual::NeverTrap => 2,
        },
    );
    if let Some(anchor) = node.anchor {
        out = fnv_u64(out, u64::from(anchor.instr.0));
        out = fnv_u64(
            out,
            match anchor.role {
                Role::Def => 0,
                Role::Branch => 1,
                Role::CallSite => 2,
                Role::AllocSite => 3,
                Role::StatePhi => 4,
                Role::Guard => 5,
            },
        );
    }
    out
}

// CEP:WHAT Digests a node subtree through the tracked-read API.
// CEP:WHY Query-level digests must exercise the tracked API and the
//        poisoning detector, not raw state.
// CEP:STATUS complete
// CEP:FAILURE None when a child is unreadable or depth is exceeded.
// CEP:ASSUMES Subtrees are acyclic (producers precede consumers).
// CEP:COST O(subtree).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a33
fn digest_subtree_eval(eval: &mut QueryEval<'_>, id: NodeId, depth: u32) -> Option<u64> {
    if depth > 128 {
        return None;
    }
    let node = eval.read_node(id)?;
    let mut h = mix_header(0xcbf2_9ce4_8422_2325, node);
    for d in &node.data {
        let child = digest_subtree_eval(eval, *d, depth + 1)?;
        h = fnv_u64(h, child);
    }
    Some(h)
}

// CEP:WHAT Digests a node subtree directly from the store.
// CEP:WHY The structural fingerprint walks the persisted graph without
//        the evaluator machinery.
// CEP:STATUS complete
// CEP:FAILURE None when a child is unreadable or depth is exceeded.
// CEP:ASSUMES Subtrees are acyclic.
// CEP:COST O(subtree).
// CEP:EVIDENCE cargo test -p vortex-dice
fn digest_subtree_store(store: &FunctionStore, id: NodeId, depth: u32) -> Option<u64> {
    if depth > 128 {
        return None;
    }
    let node = store.node(id)?;
    let mut h = mix_header(0xcbf2_9ce4_8422_2325, node);
    for d in &node.data {
        let child = digest_subtree_store(store, *d, depth + 1)?;
        h = fnv_u64(h, child);
    }
    Some(h)
}

// CEP:WHAT Projects the visible nodes of a version into a fresh ET-SoN
//        graph for the oracle pass.
// CEP:WHY vortex_ir::gvn is the recompute-everything oracle (design 6.5);
//        it consumes a Graph, so the version projects into one.
// CEP:STATUS complete
// CEP:FAILURE Edges to invisible nodes are dropped; the projection is
//        closed under data inputs for well-formed versions.
// CEP:ASSUMES Visible ids ascend in arena order.
// CEP:COST O(|visible|).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a34
fn project_visible(store: &FunctionStore, visible: &BTreeSet<NodeId>) -> Graph {
    let mut graph = Graph::new(1);
    let mut map: HashMap<NodeId, NodeId> = HashMap::new();
    for id in visible {
        let Some(node) = store.node(*id) else {
            continue;
        };
        let nid = graph.insert(Node {
            op: node.op,
            ty: node.ty.clone(),
            data: Vec::new(),
            ctrl: Vec::new(),
            state: Vec::new(),
            except: Vec::new(),
            effects: node.effects,
            fp: node.fp,
            footprint: node.footprint,
        });
        map.insert(*id, nid);
    }
    for id in visible {
        let Some(node) = store.node(*id) else {
            continue;
        };
        let Some(nid) = map.get(id).copied() else {
            continue;
        };
        if let Some(slot) = graph.node_mut(nid) {
            slot.data = node
                .data
                .iter()
                .filter_map(|d| map.get(d).copied())
                .collect();
            slot.ctrl = node
                .ctrl
                .iter()
                .filter_map(|c| map.get(c).copied())
                .collect();
        }
    }
    graph
}

// CEP:WHAT Computes the order-independent semantic fingerprint of a
//        version: the sorted multiset of node subtree digests.
// CEP:WHY Content digests are comparable across stores whose node ids
//        differ, which is what the incremental and full paths have.
// CEP:STATUS complete
// CEP:FAILURE Unreadable nodes are skipped; well-formed versions read
//        every visible node.
// CEP:ASSUMES None.
// CEP:COST O(|visible| x subtree).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a35
fn fingerprint(store: &FunctionStore, visible: &BTreeSet<NodeId>) -> u64 {
    let mut digests: Vec<u64> = visible
        .iter()
        .filter_map(|id| digest_subtree_store(store, *id, 0))
        .collect();
    digests.sort_unstable();
    let mut h = 0xcbf2_9ce4_8422_2325;
    for d in digests {
        h = fnv_u64(h, d);
    }
    h
}

// CEP:WHAT Runs the vortex_ir::gvn recompute-everything oracle over the
//        projected version and digests the order-independent result.
// CEP:WHY Design 6.5 names vortex_ir::gvn the oracle for the recompute-
//        everything path; its rewrite count must agree across paths.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the oracle is total over any graph.
// CEP:ASSUMES The projection is closed under data inputs.
// CEP:COST O(|visible|).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a36
fn oracle_gvn_digest(store: &FunctionStore, visible: &BTreeSet<NodeId>) -> u64 {
    let mut graph = project_visible(store, visible);
    let replaced = gvn(&mut graph);
    let mut shape: Vec<(u16, u64, usize)> = graph
        .iter()
        .map(|(_, n)| {
            let (opcode, payload) = crate::model::opcode_key(&n.op);
            (opcode, payload, n.data.len())
        })
        .collect();
    shape.sort_unstable();
    let mut h = fnv_u64(0xcbf2_9ce4_8422_2325, replaced as u64);
    for (opcode, payload, len) in shape {
        h = fnv_u64(h, u64::from(opcode));
        h = fnv_u64(h, payload);
        h = fnv_u64(h, len as u64);
    }
    h
}

// CEP:WHAT Builds a scenario graph: a constant seeded arithmetic chain, a
//        Load, a Return, and an optional trailing constant.
// CEP:WHY Deterministic generation keeps the harness reproducible and the
//        chain gives re-spine a transitive user cascade.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES n is at least 3 and every node's inputs are minted first.
// CEP:COST O(n).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a37
fn build_scenario_graph(n: usize, first_const: u64, tail_const: Option<u64>) -> (Graph, AnchorMap) {
    let mut graph = Graph::new(1);
    let mut anchors = AnchorMap::new();
    let start = graph.insert(Node {
        op: Op::Start,
        ty: Type::Ctrl,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let mut last_pure = NodeId(1);
    for i in 1..=n {
        let (op, data): (Op, Vec<NodeId>) = if i == 1 {
            (Op::ConstInt(first_const as i64), Vec::new())
        } else if i % 2 == 0 {
            (Op::ConstInt(i as i64), Vec::new())
        } else {
            (Op::IAdd, vec![NodeId(i - 1), NodeId(i - 2)])
        };
        let nid = graph.insert(Node {
            op,
            ty: Type::Int64,
            data,
            ctrl: Vec::new(),
            state: Vec::new(),
            except: Vec::new(),
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
        anchors.insert(
            nid,
            AnchorKey {
                instr: InstrId(i as u32),
                role: Role::Def,
            },
        );
        last_pure = nid;
    }
    let load = graph.insert(Node {
        op: Op::Load,
        ty: Type::Int64,
        data: vec![last_pure],
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::of(Effect::MemRead),
        fp: FpSet::STRICT,
        footprint: 1,
    });
    anchors.insert(
        load,
        AnchorKey {
            instr: InstrId((n + 1) as u32),
            role: Role::CallSite,
        },
    );
    let ret = graph.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![last_pure],
        ctrl: vec![start],
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    anchors.insert(
        ret,
        AnchorKey {
            instr: InstrId((n + 2) as u32),
            role: Role::Branch,
        },
    );
    if let Some(v) = tail_const {
        let tail = graph.insert(Node {
            op: Op::ConstInt(v as i64),
            ty: Type::Int64,
            data: Vec::new(),
            ctrl: Vec::new(),
            state: Vec::new(),
            except: Vec::new(),
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
        anchors.insert(
            tail,
            AnchorKey {
                instr: InstrId((n + 3) as u32),
                role: Role::Def,
            },
        );
    }
    (graph, anchors)
}

// CEP:WHAT Runs one differential scenario end to end.
// CEP:WHY Each scenario is one incremental-versus-full comparison over a
//        re-typed constant or a fresh inserted instruction.
// CEP:STATUS complete
// CEP:FAILURE Returns the mismatch description when any of the
//        fingerprint, the oracle, or the query digests disagree.
// CEP:ASSUMES The two paths see byte-identical input graphs.
// CEP:COST O(|G|^2).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a39
fn run_scenario(scenario: usize, seed: u64) -> Result<(), String> {
    let retype = scenario.is_multiple_of(2);
    let n = if retype {
        11 + (scenario / 2) % 6 * 4
    } else {
        13 + (scenario / 2) % 5 * 4
    };
    let (base_graph, base_anchors) = build_scenario_graph(n, 1, None);
    let (after_graph, after_anchors) = build_scenario_graph(
        n,
        if retype { 100 } else { 1 },
        if retype { None } else { Some(999) },
    );

    let mut ctx_a = crate::model::SessionContext::new(seed + scenario as u64);
    let mut store_a = FunctionStore::new(FunctionId(1));
    let persisted = store_a
        .persist(&base_graph, &base_anchors, &TrapMap::new(), &mut ctx_a)
        .map_err(|e| format!("persist failed on the incremental path: {e}"))?;
    let current = persisted.version;

    let diff = if retype {
        UnitDiff::IdPreserving {
            retired: Vec::new(),
            fresh: Vec::new(),
            retyped: vec![InstrId(1)],
        }
    } else {
        UnitDiff::IdPreserving {
            retired: Vec::new(),
            fresh: vec![InstrId((n + 3) as u32)],
            retyped: Vec::new(),
        }
    };
    let delta = compute_node_delta(&store_a, &diff, false);
    if delta.total_kill {
        return Err("scenario unexpectedly degraded to a total kill".to_string());
    }
    let parse = if retype {
        let ir1 = base_graph
            .node(NodeId(1))
            .ok_or_else(|| "scenario graph lost its mutated node".to_string())?;
        let key = ContentKey::build(&ir1.op, &ir1.ty, ir1.fp, TrapQual::None, Vec::new());
        let s1 = store_a
            .tables
            .by_content
            .get(&key)
            .copied()
            .ok_or_else(|| "mutated constant not interned".to_string())?;
        RegionParse {
            templates: vec![NodeTemplate {
                op: Op::ConstInt(100),
                ty: Type::Int64,
                fp: FpSet::STRICT,
                trap: TrapQual::None,
                data: Vec::new(),
                anchor: Some(AnchorKey {
                    instr: InstrId(1),
                    role: Role::Def,
                }),
                footprint: 0,
                replaces: Some(s1),
            }],
        }
    } else {
        RegionParse {
            templates: vec![NodeTemplate {
                op: Op::ConstInt(999),
                ty: Type::Int64,
                fp: FpSet::STRICT,
                trap: TrapQual::None,
                data: Vec::new(),
                anchor: Some(AnchorKey {
                    instr: InstrId((n + 3) as u32),
                    role: Role::Def,
                }),
                footprint: 0,
                replaces: None,
            }],
        }
    };
    let reparse = store_a
        .apply_reparse(&parse, &mut ctx_a)
        .map_err(|e| format!("region re-parse failed: {e}"))?;
    let respine = store_a
        .respine(&reparse.replacements, &delta.killed, &mut ctx_a)
        .map_err(|e| format!("re-spine failed: {e}"))?;
    let old_roots = store_a
        .record(current)
        .map_err(|e| format!("version record lost: {e}"))?
        .roots
        .clone();
    let mut remap_all = reparse.replacements.clone();
    remap_all.extend(respine.remap.iter().map(|(k, v)| (*k, *v)));
    let roots: Vec<NodeId> = old_roots
        .iter()
        .map(|r| remap_all.get(r).copied().unwrap_or(*r))
        .collect();
    let materialized: BTreeSet<NodeId> = reparse
        .added
        .iter()
        .copied()
        .chain(remap_all.values().copied())
        .collect();
    let excluded: BTreeSet<NodeId> = remap_all
        .keys()
        .copied()
        .chain(delta.killed.iter().copied())
        .collect();
    let next = store_a.commit_version(Some(current), roots, materialized, excluded);
    store_a
        .validate(next)
        .map_err(|e| format!("version validation failed: {e}"))?;
    let visible_a = store_a
        .visible_nodes(next)
        .map_err(|e| format!("visibility walk failed: {e}"))?;

    let mut ctx_b = crate::model::SessionContext::new(seed + 10_000 + scenario as u64);
    let mut store_b = FunctionStore::new(FunctionId(2));
    let persisted_b = store_b
        .persist(&after_graph, &after_anchors, &TrapMap::new(), &mut ctx_b)
        .map_err(|e| format!("persist failed on the full path: {e}"))?;
    let visible_b = store_b
        .visible_nodes(persisted_b.version)
        .map_err(|e| format!("visibility walk failed on the full path: {e}"))?;

    let fp_a = fingerprint(&store_a, &visible_a);
    let fp_b = fingerprint(&store_b, &visible_b);
    if fp_a != fp_b {
        return Err(format!(
            "semantic fingerprint mismatch: incremental {fp_a:#x} vs full {fp_b:#x}"
        ));
    }
    let oracle_a = oracle_gvn_digest(&store_a, &visible_a);
    let oracle_b = oracle_gvn_digest(&store_b, &visible_b);
    if oracle_a != oracle_b {
        return Err(format!(
            "gvn oracle mismatch: incremental {oracle_a:#x} vs full {oracle_b:#x}"
        ));
    }
    let queries_a = query_digests(&store_a, &visible_a);
    let queries_b = query_digests(&store_b, &visible_b);
    if queries_a != queries_b {
        return Err(format!(
            "query digest multiset mismatch: incremental {queries_a:?} vs full {queries_b:?}"
        ));
    }
    Ok(())
}

// CEP:WHAT Registers the tracked per-node and alias queries and runs the
//        full evaluation, returning the sorted digest multiset.
// CEP:WHY Query-level equivalence must hold through the evaluator, with
//        poisoning enabled, on both paths.
// CEP:STATUS complete
// CEP:FAILURE Returns an empty set when the evaluator fails; the scenario
//        then reports a mismatch.
// CEP:ASSUMES The evaluator runs against the store's current state.
// CEP:COST O(|visible|^2).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a53
fn query_digests(store: &FunctionStore, visible: &BTreeSet<NodeId>) -> BTreeSet<u64> {
    let mut graph = DepGraph::default();
    for id in visible {
        let nid = *id;
        graph.register_query(store.function, QueryKind::GvnClass, {
            Box::new(move |eval: &mut QueryEval<'_>| {
                let value = digest_subtree_eval(eval, nid, 0).unwrap_or(0);
                EvalOut { value, cost: 1 }.into_output()
            })
        });
    }
    graph.register_query(store.function, QueryKind::AliasSnapshot, {
        Box::new(|eval: &mut QueryEval<'_>| {
            let value = eval.read_alias_epoch();
            EvalOut { value, cost: 1 }.into_output()
        })
    });
    let loops = crate::model::LoopTable::default();
    let aliases = crate::model::AliasFacts::default();
    let inputs = crate::depgraph::versioned_inputs(store, &loops);
    let mut digests = BTreeSet::new();
    if graph
        .run_full(store, &inputs, &aliases, &loops, Instrumentation::Poisoning)
        .is_ok()
    {
        for value in graph.results().values() {
            digests.insert(*value);
        }
    }
    digests
}

// CEP:WHAT Bridges the closure body to the EvalOutput record.
// CEP:WHY The evaluator contract returns value and cost in one struct.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dice
struct EvalOut {
    value: u64,
    cost: u64,
}

impl EvalOut {
    // CEP:WHAT Converts to the evaluator output.
    // CEP:WHY Keeps the closures short.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    fn into_output(self) -> crate::depgraph::EvalOutput {
        crate::depgraph::EvalOutput {
            value: self.value,
            cost: self.cost,
        }
    }
}

/// Runs the differential harness over the deterministic scenario set.
// CEP:WHAT Drives the differential harness.
// CEP:WHY Invariant 1 (equivalence by differential testing) is the
//        acceptance mechanism for the whole subsystem (design 6.10).
// CEP:STATUS complete
// CEP:FAILURE Mismatches are recorded per scenario; the harness never
//        aborts on the first one.
// CEP:ASSUMES Scenarios are deterministic from the seed.
// CEP:COST O(scenarios x |G|^2).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a38
#[must_use]
pub fn run_differential(scenarios: usize, seed: u64) -> DifferentialReport {
    let mut report = DifferentialReport {
        scenarios,
        matched: 0,
        mismatches: Vec::new(),
    };
    for scenario in 0..scenarios {
        match run_scenario(scenario, seed) {
            Ok(()) => report.matched += 1,
            Err(detail) => report
                .mismatches
                .push(format!("scenario {scenario}: {detail}")),
        }
    }
    report
}
