// CEP:FILE crates/vortex-passes-ipc/src/interprocedural/specialize.rs
// CEP:WHAT The function cloning engine: constant-specialized clones
//        with formal substitution and Start re-rooting (catalogue items
//        126 and 127; partial cloning is the caller's policy over the
//        same engine).
// CEP:WHY Cloning turns constant knowledge into folded code (catalogues
//        126, 127); items 140 and 148 reuse this engine.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed SpecializeError; the module is untouched on error.
// CEP:ASSUMES The crate-root formal convention; state chains re-root to
//        the clone's Start, preserving verifier invariants 2 and 4.
// CEP:COST O(|callee|) per clone.
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
//! Function specialization/cloning (catalogue items 126-127).

use crate::interprocedural::callgraph::{FuncHandle, Module};
use crate::loop_analysis::const_int_of;
use std::collections::BTreeMap;
use vortex_ir::{EffectSet, FpSet, Graph, Node, NodeId, Op, Type};

/// A specialization request: the constants substituted per formal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpecializationSpec {
    /// Formal index to constant value.
    pub const_formals: BTreeMap<usize, i64>,
}

/// Clone failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecializeError {
    /// Function index out of range.
    UnknownFunction,
    /// The function has no Start node (never for valid graphs).
    NoStart,
}

impl std::fmt::Display for SpecializeError {
    // CEP:WHAT Renders a specialization failure.
    // CEP:WHY Diagnostics name the failure.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-ipc
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            SpecializeError::UnknownFunction => "function index out of range",
            SpecializeError::NoStart => "function graph has no Start node",
        };
        f.write_str(text)
    }
}

impl std::error::Error for SpecializeError {}

/// Catalogue 126 and 127: the specialization engine. Clones function
/// `f`, substituting `spec.const_formals` by constants and re-rooting
/// the clone's Start; remaining formals keep TupleExtract reads on the
/// new Start. The clone is appended to the module and its index
/// returned. Catalogue 127 (partial cloning) is the caller's policy:
/// clone only the profiled-constant subset of formals, which is exactly
/// what a smaller `const_formals` map expresses.
// CEP:WHAT Creates a constant-specialized clone of one function.
// CEP:WHY Cloning turns constant knowledge into folded code (catalogues
//        126, 127); items 140 and 148 reuse this engine.
// CEP:STATUS complete
// CEP:FAILURE Typed SpecializeError; the module is untouched on error.
// CEP:ASSUMES The crate-root formal convention; state chains re-root to
//        the clone's Start, preserving verifier invariants 2 and 4.
// CEP:COST O(|callee|).
// CEP:ID: JIT-a178
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
pub fn specialize_function(
    module: &mut Module,
    f: usize,
    spec: &SpecializationSpec,
) -> Result<usize, SpecializeError> {
    if f >= module.funcs.len() {
        return Err(SpecializeError::UnknownFunction);
    }
    let callee: &FuncHandle = &module.funcs[f];
    let callee_start = callee
        .graph
        .iter()
        .find(|(_, n)| n.op == Op::Start)
        .map(|(nid, _)| nid)
        .ok_or(SpecializeError::NoStart)?;
    let mut clone = Graph::new(callee.graph.region_classes);
    let new_start = clone.insert(Node {
        op: Op::Start,
        ty: callee
            .graph
            .node(callee_start)
            .map(|n| n.ty.clone())
            .unwrap_or(Type::Tuple(Vec::new())),
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let mut remap: BTreeMap<NodeId, NodeId> = BTreeMap::from([(callee_start, new_start)]);
    for (nid, n) in callee.graph.iter() {
        if nid == callee_start {
            continue;
        }
        let fresh = clone_formal_or_node(
            &callee.graph,
            &mut clone,
            n,
            callee_start,
            new_start,
            spec,
            &mut remap,
        );
        remap.insert(nid, fresh);
    }
    let suffix: String = spec
        .const_formals
        .iter()
        .map(|(i, v)| format!(".f{i}={v}"))
        .collect();
    Ok(module.push(&format!("{}{}", callee.name, suffix), clone, false))
}

/// Clones one node of the source function into the clone graph,
/// substituting specified formals by constants and re-rooting the rest.
// CEP:WHAT The per-node clone step of specialization.
// CEP:WHY The engine loop stays readable with the node logic factored.
// CEP:STATUS complete
// CEP:FAILURE Returns the fresh node id; edges to unmapped producers
//        re-root to the clone's Start.
// CEP:ASSUMES The crate-root formal convention.
// CEP:COST O(node).
// CEP:EVIDENCE cargo test -p vortex-passes-ipc
#[allow(clippy::too_many_arguments)]
fn clone_formal_or_node(
    src: &Graph,
    dst: &mut Graph,
    n: &Node,
    src_start: NodeId,
    dst_start: NodeId,
    spec: &SpecializationSpec,
    remap: &mut BTreeMap<NodeId, NodeId>,
) -> NodeId {
    if n.op == Op::TupleExtract && n.data.first() == Some(&src_start) && n.data.len() == 2 {
        let formal = n
            .data
            .get(1)
            .and_then(|&d| const_int_of(src, d))
            .and_then(|v| usize::try_from(v).ok());
        if let Some(&v) = formal.and_then(|i| spec.const_formals.get(&i)) {
            return dst.insert(Node {
                op: Op::ConstInt(v),
                ty: n.ty.clone(),
                data: Vec::new(),
                ctrl: Vec::new(),
                state: Vec::new(),
                except: Vec::new(),
                effects: EffectSet::PURE,
                fp: FpSet::STRICT,
                footprint: 0,
            });
        }
        return dst.insert(Node {
            op: Op::TupleExtract,
            ty: n.ty.clone(),
            data: vec![dst_start, n.data[1]],
            ctrl: Vec::new(),
            state: Vec::new(),
            except: Vec::new(),
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
    }
    let data: Vec<NodeId> = n
        .data
        .iter()
        .map(|d| remap.get(d).copied().unwrap_or(dst_start))
        .collect();
    let state: Vec<(u32, NodeId)> = n
        .state
        .iter()
        .map(|&(r, p)| (r, remap.get(&p).copied().unwrap_or(dst_start)))
        .collect();
    dst.insert(Node {
        op: n.op,
        ty: n.ty.clone(),
        data,
        ctrl: n.ctrl.clone(),
        state,
        except: n.except.clone(),
        effects: n.effects,
        fp: n.fp,
        footprint: n.footprint,
    })
}
