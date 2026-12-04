// CEP:FILE crates/vortex-t2/src/shape.rs
// CEP:WHAT Shape analysis over a verified ET-SoN graph: the documented
//        supported kernel shape (one counted do-while loop, pure integer
//        data, Phi-carried values) partitioned into the constant,
//        preheader, body, and exit schedules the lowering and the
//        concrete evaluator both consume.
// CEP:WHY The tier's executable contract (design 6.2 postcondition
//        Valid_Code(C_k) and observational equivalence ⟦C_k⟧ = ⟦f⟧)
//        needs a graph-to-code step; that step lowers a documented shape
//        and reports every graph outside it as a typed error instead of
//        guessing.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every unsupported construct (effectful nodes, extra
//        control, non-int phis, exotic opcodes) is a typed ShapeError;
//        analysis never panics and never partial-lowers.
// CEP:ASSUMES The graph passed vortex_ir::verify (dominance, arities,
//        types); analyze re-checks only what verify cannot express.
// CEP:COST O(|IR|) per analysis (backward closures over data edges).
// CEP:EVIDENCE cargo test -p vortex-t2
//! Supported-shape analysis for the graph-to-UGB emit step.

use std::collections::{BTreeSet, HashMap};
use std::fmt;
use vortex_ir::{Graph, NodeClass, NodeId, Op, Type};

/// Analysis and lowering failures for graphs outside the supported
/// kernel shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapeError {
    /// The graph has no Start node.
    NoStart,
    /// The graph has zero or several Return terminators.
    ReturnArity {
        /// How many Return nodes were found.
        found: usize,
    },
    /// The Return does not carry exactly one value.
    ReturnInputs {
        /// How many data inputs the Return carries.
        found: usize,
    },
    /// Zero or several If nodes; the shape lowers one counted loop.
    IfArity {
        /// How many If nodes were found.
        found: usize,
    },
    /// The If condition is not an Eq/Lt comparison node.
    UnsupportedCondition {
        /// The condition node.
        node: NodeId,
    },
    /// The If's control input is not a two-input Region (the header).
    MalformedHeader {
        /// The offending node.
        node: NodeId,
    },
    /// The header's two control inputs do not split into exactly one
    /// preheader side and one latch side that reaches the If.
    UnresolvedLatch {
        /// The header Region.
        header: NodeId,
    },
    /// The Return's control input is not a Region (the exit block).
    MalformedExit {
        /// The offending node.
        node: NodeId,
    },
    /// A Phi init value depends on the loop body it should precede.
    MalformedInit {
        /// The Phi node.
        node: NodeId,
    },
    /// A Phi does not carry Int64 (the lowering emits register moves).
    UnsupportedPhiType {
        /// The Phi node.
        node: NodeId,
    },
    /// The graph carries effectful or state nodes; the kernel lowering
    /// is pure-integer only.
    UnsupportedEffectful {
        /// The offending node.
        node: NodeId,
    },
    /// Control structure beyond Start/preheader/header/latch/exit.
    UnsupportedControl {
        /// The offending node.
        node: NodeId,
    },
    /// A scheduled node's opcode, arity, or types are outside the
    /// supported set.
    UnsupportedNode {
        /// The offending node.
        node: NodeId,
    },
    /// The concrete evaluator exceeded its iteration bound.
    IterationBound {
        /// The bound that was exceeded.
        bound: u64,
    },
    /// The schedule needs more registers than UGB allows.
    RegisterOverflow {
        /// The register count that overflowed.
        count: usize,
    },
}

impl fmt::Display for ShapeError {
    // CEP:WHAT Renders a shape failure naming the offending node.
    // CEP:WHY Diagnostics must state which documented rule rejected the
    //        graph; the bench prints these verbatim in its cells.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t2
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ShapeError::NoStart => write!(f, "graph has no Start node"),
            ShapeError::ReturnArity { found } => {
                write!(f, "expected exactly one Return, found {found}")
            }
            ShapeError::ReturnInputs { found } => {
                write!(f, "expected a one-value Return, found {found} inputs")
            }
            ShapeError::IfArity { found } => {
                write!(f, "expected exactly one If (one counted loop), found {found}")
            }
            ShapeError::UnsupportedCondition { node } => {
                write!(f, "If condition {node:?} is not an Eq/Lt comparison")
            }
            ShapeError::MalformedHeader { node } => {
                write!(f, "If {node:?} does not sit on a two-input Region header")
            }
            ShapeError::UnresolvedLatch { header } => {
                write!(
                    f,
                    "header Region {header:?} inputs do not split into preheader and latch"
                )
            }
            ShapeError::MalformedExit { node } => {
                write!(f, "Return control input {node:?} is not a Region")
            }
            ShapeError::MalformedInit { node } => {
                write!(f, "Phi {node:?} init depends on the loop body")
            }
            ShapeError::UnsupportedPhiType { node } => {
                write!(f, "Phi {node:?} is not Int64")
            }
            ShapeError::UnsupportedEffectful { node } => {
                write!(
                    f,
                    "node {node:?} is effectful or stateful; the kernel lowering is pure-integer only"
                )
            }
            ShapeError::UnsupportedControl { node } => {
                write!(f, "node {node:?} is control structure outside the supported shape")
            }
            ShapeError::UnsupportedNode { node } => {
                write!(f, "node {node:?} has no lowering pattern in the supported kernel shape")
            }
            ShapeError::IterationBound { bound } => {
                write!(f, "evaluator exceeded its iteration bound of {bound}")
            }
            ShapeError::RegisterOverflow { count } => {
                write!(f, "schedule needs {count} registers, above the UGB register domain")
            }
        }
    }
}

impl std::error::Error for ShapeError {}

/// One loop-carried Phi: its node id, init (preheader) value, and step
/// (backedge) value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhiPair {
    /// The Phi node.
    pub phi: NodeId,
    /// The init value computed in the preheader.
    pub init: NodeId,
    /// The step value computed in the loop body (may be another Phi).
    pub step: NodeId,
}

/// The analyzed supported shape: schedules in topological order.
#[derive(Debug, Clone)]
pub struct LoopShape {
    /// The Return terminator.
    pub ret: NodeId,
    /// The returned value (register source of RETURN).
    pub ret_value: NodeId,
    /// The Eq/Lt condition node driving the loop branch.
    pub cond: NodeId,
    /// The If node.
    pub iff: NodeId,
    /// The loop header Region.
    pub header: NodeId,
    /// The preheader side of the header (a Region or the Start node).
    pub pre: NodeId,
    /// The latch Region (the If's true arm).
    pub latch: NodeId,
    /// Loop-carried Phis in ascending id order.
    pub phis: Vec<PhiPair>,
    /// Referenced ConstInt nodes in ascending id order.
    pub consts: Vec<NodeId>,
    /// Preheader computations in topological order (excludes constants).
    pub pre_nodes: Vec<NodeId>,
    /// Loop-body computations in topological order (excludes the cond).
    pub body_nodes: Vec<NodeId>,
    /// Post-loop computations in topological order.
    pub exit_nodes: Vec<NodeId>,
}

/// The pure opcodes the schedules may carry. The If's condition is
/// emitted as the counted-loop CMP by the lowering itself; other
/// comparison occurrences lower as value-producing CMP instructions
/// (UGB CMP writes the 0/1 truth into a register).
// CEP:WHAT Classifies a pure opcode as schedulable.
// CEP:WHY The supported kernel shape is an exact, documented subset.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
fn is_supported_pure(op: Op) -> bool {
    matches!(
        op,
        Op::IAdd
            | Op::ISub
            | Op::IMul
            | Op::IAnd
            | Op::IOr
            | Op::IXor
            | Op::IShl
            | Op::IShr
            | Op::Not
            | Op::Eq
            | Op::Lt
            | Op::Identity
            | Op::IntCast
    )
}

/// Structural checks per scheduled node: opcode arity and same-type
/// IntCast inputs.
// CEP:WHAT Validates one scheduled node's operand shape.
// CEP:WHY The lowering maps arities directly to instruction signatures.
// CEP:STATUS complete
// CEP:FAILURE False for nodes the emit step cannot encode.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
fn node_shape_ok(graph: &Graph, id: NodeId) -> bool {
    let Some(n) = graph.node(id) else {
        return false;
    };
    match n.op {
        Op::IAdd | Op::ISub | Op::IMul | Op::IAnd | Op::IOr | Op::IXor | Op::IShl | Op::IShr
        | Op::Eq | Op::Lt => n.data.len() == 2,
        Op::Not | Op::Identity => n.data.len() == 1,
        Op::IntCast => {
            n.data.len() == 1
                && graph
                    .node(n.data[0])
                    .is_some_and(|src| src.ty == n.ty && src.ty == Type::Int64)
        }
        _ => false,
    }
}

/// Analyzes a verified graph into the supported kernel shape.
// CEP:WHAT Finds the counted loop (header, latch, If, Phis), classifies
//        every scheduled node into constant/preheader/body/exit sets,
//        and topologically orders each set.
// CEP:WHY The lowering and the concrete evaluator share one shape so a
//        cell that evaluates and a cell that executes reason over the
//        same schedule.
// CEP:STATUS complete
// CEP:FAILURE Typed ShapeError for every construct outside the shape;
//        the analysis reads the graph only.
// CEP:ASSUMES The graph passed vortex_ir::verify.
// CEP:COST O(|IR|); backward closures visit each data edge once.
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a476
pub fn analyze(graph: &Graph) -> Result<LoopShape, ShapeError> {
    // The lowering is pure-integer only; reject state up front so no
    // schedule can silently drop memory effects.
    for (id, n) in graph.iter() {
        if n.op.class() == NodeClass::Eff || n.op == Op::StatePhi {
            return Err(ShapeError::UnsupportedEffectful { node: id });
        }
        let control_outside = matches!(
            n.op,
            Op::Stop | Op::Throw | Op::TrapNode | Op::Safepoint | Op::Invoke
        );
        if control_outside {
            return Err(ShapeError::UnsupportedControl { node: id });
        }
    }
    let start = graph
        .iter()
        .find(|(_, n)| n.op == Op::Start)
        .map(|(id, _)| id)
        .ok_or(ShapeError::NoStart)?;
    let returns: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::Return)
        .map(|(id, _)| id)
        .collect();
    if returns.len() != 1 {
        return Err(ShapeError::ReturnArity {
            found: returns.len(),
        });
    }
    let ret = returns[0];
    let ret_node = graph.node(ret).ok_or(ShapeError::ReturnArity { found: 1 })?;
    if ret_node.data.len() != 1 {
        return Err(ShapeError::ReturnInputs {
            found: ret_node.data.len(),
        });
    }
    let ret_value = ret_node.data[0];
    let exit_region = ret_node
        .ctrl
        .first()
        .copied()
        .ok_or(ShapeError::MalformedExit { node: ret })?;
    if graph.node(exit_region).map(|n| n.op) != Some(Op::Region) {
        return Err(ShapeError::MalformedExit { node: exit_region });
    }
    let ifs: Vec<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::If)
        .map(|(id, _)| id)
        .collect();
    if ifs.len() != 1 {
        return Err(ShapeError::IfArity { found: ifs.len() });
    }
    let iff = ifs[0];
    let if_node = graph.node(iff).ok_or(ShapeError::IfArity { found: 1 })?;
    let cond = if_node
        .data
        .first()
        .copied()
        .ok_or(ShapeError::UnsupportedCondition { node: iff })?;
    let cond_op = graph.node(cond).map(|n| n.op).unwrap_or(Op::Start);
    if !matches!(cond_op, Op::Eq | Op::Lt) {
        return Err(ShapeError::UnsupportedCondition { node: cond });
    }
    let header = if_node
        .ctrl
        .first()
        .copied()
        .ok_or(ShapeError::MalformedHeader { node: iff })?;
    let header_node = graph
        .node(header)
        .ok_or(ShapeError::MalformedHeader { node: header })?;
    if header_node.op != Op::Region || header_node.ctrl.len() != 2 {
        return Err(ShapeError::MalformedHeader { node: header });
    }
    // Split the header's two control inputs: the side whose control
    // chain reaches the If is the latch (true arm), the other is the
    // preheader. Identity control arms resolve transparently.
    let reaches_if = |graph: &Graph, mut cur: NodeId| -> bool {
        for _ in 0..graph.len() {
            if cur == iff {
                return true;
            }
            match graph.node(cur).and_then(|n| n.ctrl.first().copied()) {
                Some(next) => cur = next,
                None => return false,
            }
        }
        false
    };
    let (mut latch, mut pre): (Option<NodeId>, Option<NodeId>) = (None, None);
    for input in &header_node.ctrl {
        if reaches_if(graph, *input) {
            if latch.is_some() {
                return Err(ShapeError::UnresolvedLatch { header });
            }
            latch = Some(*input);
        } else {
            if pre.is_some() {
                return Err(ShapeError::UnresolvedLatch { header });
            }
            pre = Some(*input);
        }
    }
    let (Some(latch), Some(pre)) = (latch, pre) else {
        return Err(ShapeError::UnresolvedLatch { header });
    };
    // The preheader side must be the Start node or a Region.
    if pre != start && graph.node(pre).map(|n| n.op) != Some(Op::Region) {
        return Err(ShapeError::UnsupportedControl { node: pre });
    }
    // Regions beyond the skeleton (and Phis hanging on them) are
    // outside the shape.
    for (id, n) in graph.iter() {
        if n.op == Op::Region && ![header, latch, exit_region, pre].contains(&id) {
            return Err(ShapeError::UnsupportedControl { node: id });
        }
    }
    let own_phis: BTreeSet<NodeId> = graph
        .iter()
        .filter(|(_, n)| n.op == Op::Phi && n.ctrl.first() == Some(&header))
        .map(|(id, _)| id)
        .collect();
    let mut phi_pairs = Vec::new();
    for id in &own_phis {
        let n = graph.node(*id).ok_or(ShapeError::UnsupportedNode { node: *id })?;
        if n.ty != Type::Int64 {
            return Err(ShapeError::UnsupportedPhiType { node: *id });
        }
        if n.data.len() != 2 {
            return Err(ShapeError::UnsupportedNode { node: *id });
        }
        phi_pairs.push(PhiPair {
            phi: *id,
            init: n.data[0],
            step: n.data[1],
        });
    }
    let phi_pairs = phi_pairs; // ascending id order via the BTreeSet scan

    // Backward closures: scheduled sets grow through pure data edges,
    // stopping at constants (materialized once) and the loop's own Phis
    // (registers). A foreign Phi is outside the shape.
    let mut body_set = BTreeSet::new();
    let mut const_set = BTreeSet::new();
    let mut work: Vec<NodeId> = phi_pairs.iter().map(|p| p.step).collect();
    work.push(cond);
    if let Err(e) = closure(
        graph,
        &mut work,
        &own_phis,
        None,
        &mut body_set,
        &mut const_set,
    ) {
        return Err(e);
    }
    // Preheader closure from the Phi inits. No node reached here may
    // live in the body set: an init depending on the body would read a
    // value that does not dominate the header.
    let mut pre_set = BTreeSet::new();
    let mut work: Vec<NodeId> = phi_pairs.iter().map(|p| p.init).collect();
    if let Err(e) = closure(
        graph,
        &mut work,
        &own_phis,
        Some(&body_set),
        &mut pre_set,
        &mut const_set,
    ) {
        return Err(e);
    }
    // Exit closure from the returned value; exit nodes may read body
    // registers (the last iteration's values persist after the loop).
    let mut exit_set = BTreeSet::new();
    let mut work: Vec<NodeId> = vec![ret_value];
    if let Err(e) = closure(
        graph,
        &mut work,
        &own_phis,
        None,
        &mut exit_set,
        &mut const_set,
    ) {
        return Err(e);
    }
    // An init scheduled after the loop would not dominate the header.
    for p in &phi_pairs {
        if exit_set.contains(&p.init) && !pre_set.contains(&p.init) && !body_set.contains(&p.init)
        {
            return Err(ShapeError::MalformedInit { node: p.phi });
        }
    }
    // The returned value must be a scheduled register source.
    let ret_is_phi = phi_pairs.iter().any(|p| p.phi == ret_value);
    if !ret_is_phi
        && !const_set.contains(&ret_value)
        && !body_set.contains(&ret_value)
        && !pre_set.contains(&ret_value)
        && !exit_set.contains(&ret_value)
    {
        return Err(ShapeError::UnsupportedNode { node: ret_value });
    }
    let consts: Vec<NodeId> = const_set.into_iter().collect();
    let pre_nodes = topo_order(graph, &pre_set)?;
    let body_nodes = topo_order(graph, &body_set)?
        .into_iter()
        .filter(|id| *id != cond)
        .collect();
    let exit_nodes = topo_order(graph, &exit_set)?;
    Ok(LoopShape {
        ret,
        ret_value,
        cond,
        iff,
        header,
        pre,
        latch,
        phis: phi_pairs,
        consts,
        pre_nodes,
        body_nodes,
        exit_nodes,
    })
}

/// Grows one scheduled set through pure data edges.
// CEP:WHAT Backward closure from a work list over supported pure nodes.
// CEP:WHY Constants, Phis, and control are schedule boundaries; anything
//        else pure must be in the set or the shape is unsupported. The
//        preheader pass forbids body nodes (they do not dominate the
//        header, so a Phi init reaching one is malformed).
// CEP:STATUS complete
// CEP:FAILURE Typed ShapeError for foreign Phis, float constants,
//        unsupported opcodes or arities, and forbidden-set members.
// CEP:ASSUMES The graph passed vortex_ir::verify.
// CEP:COST O(|edges reached|).
// CEP:EVIDENCE cargo test -p vortex-t2
fn closure(
    graph: &Graph,
    work: &mut Vec<NodeId>,
    own_phis: &BTreeSet<NodeId>,
    forbidden: Option<&BTreeSet<NodeId>>,
    set: &mut BTreeSet<NodeId>,
    const_set: &mut BTreeSet<NodeId>,
) -> Result<(), ShapeError> {
    while let Some(cur) = work.pop() {
        let Some(n) = graph.node(cur) else {
            return Err(ShapeError::UnsupportedNode { node: cur });
        };
        match n.op {
            Op::ConstInt(_) => {
                const_set.insert(cur);
            }
            Op::ConstFloat(_) => return Err(ShapeError::UnsupportedNode { node: cur }),
            // The loop's own Phis are schedule boundaries: their values
            // live in registers across iterations, so the closure stops
            // here without an error.
            Op::Phi if own_phis.contains(&cur) => {
                // Intentional no-op: own Phis already hold registers.
            }
            Op::Phi => return Err(ShapeError::UnsupportedNode { node: cur }),
            _ if n.op.class() == NodeClass::Pure => {
                if forbidden.is_some_and(|f| f.contains(&cur)) {
                    return Err(ShapeError::MalformedInit { node: cur });
                }
                if is_supported_pure(n.op) && node_shape_ok(graph, cur) {
                    if set.insert(cur) {
                        work.extend(n.data.iter().copied());
                    }
                } else {
                    return Err(ShapeError::UnsupportedNode { node: cur });
                }
            }
            _ => return Err(ShapeError::UnsupportedControl { node: cur }),
        }
    }
    Ok(())
}

/// Orders a node set by data dependencies (Kahn, ascending-id ready set).
// CEP:WHAT Produces a deterministic topological order of the set.
// CEP:WHY Emission and evaluation both need producers before consumers.
// CEP:STATUS complete
// CEP:FAILURE A data cycle inside the set (impossible after verify
//        because Phis are excluded) is a typed UnsupportedNode.
// CEP:ASSUMES Edges leaving the set point at already-defined registers
//        (constants, Phis, other sets).
// CEP:COST O(|set| + |edges|).
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a500
fn topo_order(graph: &Graph, set: &BTreeSet<NodeId>) -> Result<Vec<NodeId>, ShapeError> {
    let ids: Vec<NodeId> = set.iter().copied().collect();
    let index: HashMap<NodeId, usize> =
        ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut indeg = vec![0usize; ids.len()];
    let mut consumers: Vec<Vec<usize>> = vec![Vec::new(); ids.len()];
    for (i, &id) in ids.iter().enumerate() {
        let n = graph.node(id).ok_or(ShapeError::UnsupportedNode { node: id })?;
        for d in &n.data {
            if let Some(&j) = index.get(d) {
                indeg[i] += 1;
                consumers[j].push(i);
            }
        }
    }
    let mut ready: BTreeSet<usize> = (0..ids.len()).filter(|&i| indeg[i] == 0).collect();
    let mut order = Vec::with_capacity(ids.len());
    while let Some(&i) = ready.iter().next() {
        ready.remove(&i);
        order.push(ids[i]);
        for &c in &consumers[i] {
            indeg[c] -= 1;
            if indeg[c] == 0 {
                ready.insert(c);
            }
        }
    }
    if order.len() != ids.len() {
        let node = ids
            .iter()
            .find(|id| !order.contains(id))
            .copied()
            .unwrap_or(NodeId(0));
        return Err(ShapeError::UnsupportedNode { node });
    }
    Ok(order)
}
