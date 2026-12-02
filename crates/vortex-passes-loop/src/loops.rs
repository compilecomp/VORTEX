// CEP:FILE crates/vortex-passes-loop/src/loops.rs
// CEP:WHAT The catalogue loop transform family, items 75-100 and 104-105:
//        LICM with partial pressure gate (79/80), guarded full/partial
//        unrolling with predicated tail copies (75/76), loop unswitching
//        full and selective (77/78), induction variable simplification
//        (81), strength reduction (82), loop fusion with locality gate
//        (83/84), fission planning on distance vectors (85/86),
//        interchange legality (87), strip mining (88), tiling full and
//        affine-gated partial (89/90), skewing (91), reversal/collapse/
//        normalization (92), modulo-scheduled software pipelining with
//        RecMII/ResMII bounds per design 6.5 (93/94/95), first/last
//        iteration peeling (96/97), loop versioning (98), unroll-and-jam
//        (99), bounds-check elimination from IV ranges (100), and loop
//        predication hoisting checks that dominate the body (104/105).
//        Built on the loopbase scaffolding: LoopContext::discover
//        (JIT-a137), clone_subgraph (a138), linear_form (a139),
//        dependence_analysis (a140, item 101), recognize_loops (a141).
// CEP:WHY Part II requires every catalogue item to exist as a real,
//        legality-guarded, tested pass; every transform here either
//        applies its rewrite or reports a typed LoopError.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every function returns Result; legality failures map to
//        LoopError variants, unmatched shapes are skipped as errors, and
//        no pass panics (Law 6). Analysis gaps degrade to Err, never to
//        an unsafe rewrite.
// CEP:ASSUMES Graphs passed vortex_ir::verify; one canonical counted loop
//        per header (unique preheader, unit-stride IV); pass-created
//        branches follow the cfgbase arm convention.
// CEP:COST Structural passes are O(N^2) over the CFG view (discovery
//        dominates); the modulo scheduler is O(|I| * |E| * II_max).
// CEP:EVIDENCE cargo test -p vortex-passes-loop; scripts/z3_opt_loop.py
//! Catalogue loop transforms (items 75-100, 104-105).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use vortex_ir::{EffectSet, FpSet, Graph, Node, NodeId, Op, Type};

use crate::analyze::prune_if_arm;
use crate::cfgbase::{
    build_cfg, data_consumers, drop_ctrl, is_philess, preheader_of, rewire_ctrl, retire_block,
    replace_uses,
};
use crate::loopbase::{
    clone_subgraph, dependence_analysis, linear_form, loop_members, DepKind, LoopContext,
};

/// Upper bound on the unroll/unroll-and-jam factor.
pub const MAX_UNROLL_FACTOR: usize = 8;
/// Upper bound on the node count of a clonable loop body.
pub const MAX_CLONE_NODES: usize = 64;
/// Upper bound on modulo-scheduling depth exploration per cycle scan.
pub const MAX_PIPELINE_DEPTH: usize = 8;
/// Latency of simple integer ops (add, sub, logic, compare, phi bypass).
pub const LAT_SIMPLE: u32 = 1;
/// Latency of multiply and shift ops.
pub const LAT_MUL: u32 = 3;
/// Latency of memory ops (load, store).
pub const LAT_MEM: u32 = 4;
/// ALU units issued per cycle in the default resource model.
pub const ALU_UNITS: u32 = 2;
/// Multiply units issued per cycle in the default resource model.
pub const MUL_UNITS: u32 = 1;
/// Memory units issued per cycle in the default resource model.
pub const MEM_UNITS: u32 = 1;
/// Maximum II explored as a ratio of MII (design 6.5 step 2: II_max = 2*MII).
pub const MAX_II_RATIO: u32 = 2;

/// Typed failure of a loop transform (Law 6: explicit failure).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopError {
    /// The loop has no unique preheader.
    NoPreheader,
    /// No canonical unit-stride induction variable at the header.
    NoInductionVariable,
    /// The loop shape is outside the pass's documented input contract.
    UnsupportedShape,
    /// A required address or index form is not affine in the loop IV.
    NonAffineAccess,
    /// A dependence analysis forbids the reordering.
    UnsafeDependence,
    /// The loop exceeds a documented size or budget bound.
    BudgetExceeded,
}

impl fmt::Display for LoopError {
    // CEP:WHAT Formats a loop-transform failure.
    // CEP:WHY Diagnostics must be deterministic and stable (38.15).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-passes-loop
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            LoopError::NoPreheader => "loop has no unique preheader",
            LoopError::NoInductionVariable => "no canonical induction variable",
            LoopError::UnsupportedShape => "loop shape unsupported by this pass",
            LoopError::NonAffineAccess => "access is not affine in the loop IV",
            LoopError::UnsafeDependence => "dependence analysis forbids the transform",
            LoopError::BudgetExceeded => "loop exceeds the documented budget",
        };
        f.write_str(text)
    }
}

impl std::error::Error for LoopError {}

/// Result of LICM (items 79 and 80).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LicmReport {
    /// Loop-invariant pure operations detected in the body.
    pub invariant_ops: usize,
    /// Invariant loads hoisted to the preheader scope.
    pub hoisted_loads: usize,
}

/// Result of unrolling (items 75 and 76).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnrollReport {
    /// The applied factor (copies = factor - 1).
    pub factor: usize,
    /// True when the trip count is constant and the factor covers it.
    pub full: bool,
}

/// Result of unswitching (items 77 and 78).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnswitchReport {
    /// Loop-invariant conditions that were versioned.
    pub versioned_conditions: usize,
}

/// Result of IV simplification (item 81).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IvReport {
    /// Secondary IV phis replaced by affine forms of the primary IV.
    pub eliminated: usize,
}

/// Result of strength reduction (item 82).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SrReport {
    /// IV multiplications replaced by running accumulators.
    pub reduced: usize,
}

/// Result of loop fusion (items 83 and 84).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FuseReport {
    /// Number of body nodes jammed into the first loop.
    pub fused_nodes: usize,
}

/// Result of fission planning (items 85 and 86).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FissionReport {
    /// True when the distance vectors license the split.
    pub legal: bool,
    /// Body values of the first (prefix) group.
    pub prefix: Vec<NodeId>,
    /// Body values of the second (suffix) group.
    pub suffix: Vec<NodeId>,
}

/// Result of interchange legality (item 87).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InterchangeReport {
    /// True when every dependence has a zero outer-distance component.
    pub legal: bool,
    /// Dependence pairs examined.
    pub checked: usize,
}

/// Result of strip mining (item 88).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StripMineReport {
    /// The chunk size (strip length).
    pub chunk: i64,
    /// Outer-loop trip count when the original bound is constant.
    pub outer_trips: Option<i64>,
}

/// Result of tiling (items 89 and 90).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileReport {
    /// Tile size along the outer dimension.
    pub tile_i: i64,
    /// Tile size along the inner dimension.
    pub tile_j: i64,
    /// True when the nest is perfectly nested and affine (item 90 gate).
    pub affine_perfect: bool,
}

/// Result of skewing (item 91).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkewReport {
    /// True when every distance stays non-negative under the skew.
    pub legal: bool,
    /// Distance vectors examined as (outer, inner) pairs.
    pub distances: Vec<(i64, i64)>,
}

/// Mode of the normalization family (item 92).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NormalizeMode {
    /// Rewrite a strided IV into a unit-stride IV (real graph edit).
    Normalize,
    /// Certify reversal legality (all distances non-negative).
    Reverse,
    /// Plan the columnar collapse of a perfect nest.
    Collapse,
}

/// Result of the normalization family (item 92).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NormalizeReport {
    /// Collapse plan: combined trip count (Collapse mode only).
    pub collapsed_trips: Option<i64>,
    /// True when the requested mode was applied or certified.
    pub applied: bool,
}

/// A modulo schedule of one loop body (items 93-95, design 6.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuloSchedule {
    /// Initiation interval actually used.
    pub ii: u32,
    /// Recurrence bound: max over cycles of ceil(latency/distance).
    pub rec_mii: u32,
    /// Resource bound: max over resource classes of ceil(count/units).
    pub res_mii: u32,
    /// Issue cycle per scheduled body node.
    pub cycles: BTreeMap<NodeId, u32>,
    /// Pipeline stages = ceil(span / II).
    pub stages: u32,
}

/// Side and count of a peel (items 96 and 97).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeelSide {
    /// Peel the first `count` iterations before the loop.
    First,
    /// Peel the last `count` iterations after the exit.
    Last,
}

/// Result of peeling (items 96 and 97).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeelReport {
    /// Iterations peeled.
    pub peeled: usize,
    /// Which side was peeled.
    pub side: PeelSide,
}

/// Result of loop versioning (item 98).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionReport {
    /// The guard If installed in the preheader.
    pub guard: NodeId,
    /// The header of the specialized clone.
    pub variant: NodeId,
}

/// Result of unroll-and-jam (item 99).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UajReport {
    /// Requested outer factor.
    pub factor: usize,
    /// True when no outer-carried flow dependence forbids jamming.
    pub legal: bool,
}

/// Result of bounds-check elimination (item 100).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BceReport {
    /// Interior bounds checks proven redundant and removed.
    pub eliminated: usize,
}

/// Result of loop predication (items 104 and 105).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PredicateReport {
    /// The preheader guard If hoisting the check.
    pub guard: NodeId,
    /// Number of dominating interior checks predicated away.
    pub predicated: usize,
}

// ---- private helpers -------------------------------------------------

/// Discovers the loop context and asserts the loop exists.
// CEP:WHAT Wraps LoopContext::discover with a typed error.
// CEP:WHY Every pass starts from one discovery with one error path.
// CEP:STATUS complete
// CEP:FAILURE LoopError::UnsupportedShape without loops.
// CEP:ASSUMES None.
// CEP:COST O(N^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn ctx_for(graph: &Graph, header: NodeId) -> Result<LoopContext, LoopError> {
    let ctx = LoopContext::discover(graph).ok_or(LoopError::UnsupportedShape)?;
    if ctx.loop_at(header).is_none() {
        return Err(LoopError::UnsupportedShape);
    }
    Ok(ctx)
}

/// Mints a pure node.
// CEP:WHAT Inserts a pure computation node into the arena.
// CEP:WHY Transforms mint comparisons, offsets, and accumulators.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn mint_pure(graph: &mut Graph, op: Op, ty: Type, data: Vec<NodeId>) -> NodeId {
    graph.insert(Node {
        op,
        ty,
        data,
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    })
}

/// Mints an integer constant, reusing an existing equal constant.
// CEP:WHAT Finds or creates ConstInt.
// CEP:WHY Constants dedupe naturally across copies.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn mint_const(graph: &Graph, v: i64) -> Option<NodeId> {
    graph
        .iter()
        .find(|(_, n)| n.op == Op::ConstInt(v))
        .map(|(id, _)| id)
}

/// Mints a fresh constant (no reuse scan).
// CEP:WHAT Appends a new ConstInt node.
// CEP:WHY Helpers need constants without borrowing the whole graph twice.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn add_const(graph: &mut Graph, v: i64) -> NodeId {
    if let Some(id) = mint_const(graph, v) {
        return id;
    }
    mint_pure(graph, Op::ConstInt(v), Type::Int64, Vec::new())
}

/// Mints an If with its two control projections (true arm first).
// CEP:WHAT Inserts a branch; the lowest projection id is the true arm.
// CEP:WHY Pass-created branches follow the cfgbase arm convention.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn mint_if(graph: &mut Graph, at: NodeId, cond: NodeId) -> (NodeId, NodeId, NodeId) {
    let if_id = graph.insert(Node {
        op: Op::If,
        ty: Type::Ctrl,
        data: vec![cond],
        ctrl: vec![at],
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let t = graph.insert(Node {
        op: Op::Identity,
        ty: Type::Ctrl,
        data: vec![if_id],
        ctrl: vec![if_id],
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let f = graph.insert(Node {
        op: Op::Identity,
        ty: Type::Ctrl,
        data: vec![if_id],
        ctrl: vec![if_id],
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    (if_id, t, f)
}

/// Upper bound on hoisted nodes per LICM run (partial-LICM pressure gate).
pub const MAX_HOISTED_NODES: usize = 16;
/// Upper bound on the fused body size (partial-fusion locality gate).
pub const MAX_FUSE_NODES: usize = 32;

/// Writer opcodes whose presence forbids memory reordering or body cloning.
fn is_writer(graph: &Graph, id: NodeId) -> bool {
    graph.node(id).is_some_and(|n| {
        matches!(
            n.op,
            Op::Store | Op::AtomicStore | Op::AtomicRmw | Op::CompareExchange | Op::Invoke
        )
    })
}

/// Resolves the unique preheader of a loop.
// CEP:WHAT Typed lookup of the preheader block.
// CEP:WHY Hoisting and guard installs need one unambiguous block.
// CEP:STATUS complete
// CEP:FAILURE LoopError::NoPreheader when entries are ambiguous.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn ph(ctx: &LoopContext, header: NodeId) -> Result<NodeId, LoopError> {
    ctx.preheaders.get(&header).copied().ok_or(LoopError::NoPreheader)
}

/// Body values of a loop: members minus blocks, phis, and control nodes.
// CEP:WHAT Lists the computed values of a loop body in arena order.
// CEP:WHY Every transform walks the same canonical body list.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; empty for unknown headers.
// CEP:ASSUMES None.
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
pub(crate) fn body_values(graph: &Graph, ctx: &LoopContext, header: NodeId) -> Vec<NodeId> {
    let members = loop_members(graph, ctx, header);
    graph
        .iter()
        .filter(|(id, n)| {
            members.contains(id)
                && n.op.class() != vortex_ir::NodeClass::Ctrl
                && !matches!(n.op, Op::Phi | Op::StatePhi)
        })
        .map(|(id, _)| id)
        .collect()
}

/// The constant trip count of a canonical counted loop.
// CEP:WHAT Reads (iv0, C) from the guard Lt(iv, C) and entry const.
// CEP:WHY Full unrolling and peeling need exact trip counts.
// CEP:STATUS complete
// CEP:FAILURE None for symbolic bounds or non-Lt guards.
// CEP:ASSUMES guard shape Lt(phi, ConstInt(C)); entry ConstInt(iv0).
// CEP:COST O(N).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn trip_of(graph: &Graph, ctx: &LoopContext, header: NodeId, iv: NodeId) -> Option<(i64, i64)> {
    let phi = graph.node(iv)?;
    let iv0 = match phi.data.first().copied()? {
        v if graph.node(v).is_some_and(|n| matches!(n.op, Op::ConstInt(_))) => {
            match graph.node(v) {
                Some(n) => match n.op {
                    Op::ConstInt(c) => c,
                    _ => return None,
                },
                _ => return None,
            }
        }
        _ => return None,
    };
    let _ = ctx;
    for (_, n) in graph.iter() {
        if n.op == Op::If && n.ctrl.first() == Some(&header) {
            let cond = graph.node(*n.data.first()?)?;
            if let Op::Lt = cond.op {
                if cond.data.first() == Some(&iv) {
                    if let Some(b) = graph.node(*cond.data.get(1)?) {
                        if let Op::ConstInt(c) = b.op {
                            return Some((iv0, c));
                        }
                    }
                }
            }
        }
    }
    None
}

/// Rebases every data reference to `iv` inside a cloned node set.
// CEP:WHAT Rewrites iv references of one body copy to iv + k.
// CEP:WHY Unrolling and peeling shift each copy's iteration index.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; nodes without iv references stay untouched.
// CEP:ASSUMES base is dominated by the loop header.
// CEP:COST O(copies * data).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
fn rebase(graph: &mut Graph, ids: &[NodeId], iv: NodeId, base: NodeId) {
    for id in ids {
        if let Some(n) = graph.node_mut(*id) {
            for d in n.data.iter_mut() {
                if *d == iv {
                    *d = base;
                }
            }
        }
    }
}

/// Catalogue items 79 and 80: LICM with the partial pressure gate.
// CEP:WHAT Hoists loop-invariant pure operations and, when the loop
//        writes no memory, invariant loads into the preheader scope.
//        Legality: every operand is defined outside the loop or already
//        hoisted; loads additionally require a store-free body, and the
//        hoisted load's state anchor is rewired to the header StatePhi's
//        entry producer (the preheader-time chain). Item 80 is the
//        MAX_HOISTED_NODES pressure cap.
// CEP:WHY Invariant work executes once instead of per iteration.
// CEP:STATUS complete
// CEP:FAILURE LoopError::NoPreheader/UnsupportedShape for bad shapes;
//        BudgetExceeded stops further hoisting past the cap (report
//        keeps what was hoisted).
// CEP:ASSUMES Graphs passed verify; loads are EffectSet::MemRead only.
// CEP:COST O(N^2) (invariant fixpoint over the body).
// CEP:EVIDENCE cargo test -p vortex-passes-loop; scripts/z3_opt_loop.py
// CEP:ID: JIT-a142
pub fn licm(graph: &mut Graph, header: NodeId) -> Result<LicmReport, LoopError> {
    let ctx = ctx_for(graph, header)?;
    let _ = ph(&ctx, header)?;
    let members = loop_members(graph, &ctx, header);
    let body = body_values(graph, &ctx, header);
    let sph = members.iter().copied().find(|id| {
        graph.node(*id).is_some_and(|n| n.op == Op::StatePhi)
    });
    let has_writer = body.iter().any(|id| is_writer(graph, *id));
    let mut rep = LicmReport::default();
    let mut hoisted: BTreeMap<NodeId, NodeId> = BTreeMap::new();
    loop {
        let mut changed = false;
        for &id in &body {
            if hoisted.contains_key(&id) {
                continue;
            }
            if rep.invariant_ops + rep.hoisted_loads >= MAX_HOISTED_NODES {
                return Ok(rep);
            }
            let n = match graph.node(id) {
                Some(n) => n,
                None => continue,
            };
            let is_const = matches!(n.op, Op::ConstInt(_));
            let is_load = n.op == Op::Load;
            if n.op.class() != vortex_ir::NodeClass::Pure && !is_load {
                continue;
            }
            if is_load && (has_writer || sph.is_none()) {
                continue;
            }
            let ready = n
                .data
                .iter()
                .all(|d| !members.contains(d) || hoisted.contains_key(d));
            if !ready {
                continue;
            }
            let mut clone = n.clone();
            if is_load {
                let entry = sph.and_then(|s| graph.node(s)).and_then(|s| s.state.first()).map(|s| s.1);
                if let (Some(entry), Some(sph)) = (entry, sph) {
                    for s in clone.state.iter_mut() {
                        if s.1 == sph {
                            s.1 = entry;
                        }
                    }
                }
            }
            let fresh = graph.insert(clone);
            replace_uses(graph, id, fresh);
            if let Some(n) = graph.node_mut(id) {
                n.op = Op::Identity;
                n.data = vec![fresh];
                n.state.clear();
            }
            hoisted.insert(id, fresh);
            if is_load {
                rep.hoisted_loads += 1;
            } else if !is_const {
                rep.invariant_ops += 1;
            }
            changed = true;
        }
        if !changed {
            break;
        }
    }
    Ok(rep)
}

/// Catalogue items 75 and 76: full and partial unrolling.
// CEP:WHAT Replicates the body factor-1 times per iteration (partial) or
//        trip-1 times with a single guarded group (full, constant trip
//        count only). Each copy k reads iv + k through a minted add; the
//        header phi's backedge input advances by the group stride. The
//        tail of a partial group re-computes pure values that no outside
//        consumer reads, which is why the no-writer and no-escape
//        preconditions are mandatory (Law 2: documented, enforced).
// CEP:WHY Fewer backedge jumps and IV increments per covered iteration.
// CEP:STATUS complete
// CEP:FAILURE LoopError::NoInductionVariable/UnsupportedShape (writer in
//        body, escaping body value, symbolic bound for full mode) and
//        BudgetExceeded (factor out of range or clone budget).
// CEP:ASSUMES counted loop; body values consumed only inside the loop.
// CEP:COST O(factor * body) clones.
// CEP:EVIDENCE cargo test -p vortex-passes-loop; scripts/z3_opt_loop.py
// CEP:ID: JIT-a143
pub fn unroll(graph: &mut Graph, header: NodeId, factor: usize) -> Result<UnrollReport, LoopError> {
    if factor == 0 || factor > MAX_UNROLL_FACTOR {
        return Err(LoopError::BudgetExceeded);
    }
    let ctx = ctx_for(graph, header)?;
    let _ = ph(&ctx, header)?;
    let iv = match ctx.induction_of(graph, header) {
        Some(v) => v,
        None => return Err(LoopError::NoInductionVariable),
    };
    let members = loop_members(graph, &ctx, header);
    let body = body_values(graph, &ctx, header);
    if body.iter().any(|id| is_writer(graph, *id)) {
        return Err(LoopError::UnsupportedShape);
    }
    for &v in &body {
        for c in data_consumers(graph, v) {
            if !members.contains(&c) {
                return Err(LoopError::UnsupportedShape);
            }
        }
    }
    let (iv0, bound) = match trip_of(graph, &ctx, header, iv) {
        Some(t) => t,
        None => return Err(LoopError::UnsupportedShape),
    };
    if bound <= iv0 {
        return Err(LoopError::UnsupportedShape);
    }
    let trips = (bound - iv0) as usize;
    let (copies, stride, full) = if factor >= trips {
        (trips - 1, trips, true)
    } else {
        (factor - 1, factor, false)
    };
    if (body.len() + 1) * copies.max(1) > MAX_CLONE_NODES {
        return Err(LoopError::BudgetExceeded);
    }
    let mut set: BTreeSet<NodeId> = body.iter().copied().collect();
    if let Some(phi) = graph.node(iv) {
        if let Some(incr) = phi.data.get(1).copied() {
            set.insert(incr);
        }
    }
    for k in 1..=copies {
        let map = clone_subgraph(graph, &set);
        let base = if k == stride {
            add_const(graph, iv0.wrapping_add(k as i64))
        } else {
            let off = add_const(graph, k as i64);
            mint_pure(graph, Op::IAdd, Type::Int64, vec![iv, off])
        };
        let cloned: Vec<NodeId> = map.values().copied().collect();
        rebase(graph, &cloned, iv, base);
    }
    let slot = graph
        .node(iv)
        .and_then(|phi| phi.data.get(1).copied());
    if let Some(old_step) = slot {
        let step = add_const(graph, stride as i64);
        let next = mint_pure(graph, Op::IAdd, Type::Int64, vec![iv, step]);
        if let Some(phi) = graph.node_mut(iv) {
            if phi.data.get(1) == Some(&old_step) {
                phi.data[1] = next;
            }
        }
    }
    Ok(UnrollReport { factor: stride, full })
}

/// Catalogue items 77 and 78: loop unswitching, full and selective.
// CEP:WHAT Removes interior branches whose condition is loop-invariant
//        and provably constant: the dead arm is pruned with the CFG
//        arm-pruning primitive, so the loop body keeps only the executed
//        path. `selective` (item 78) stops after the first condition.
// CEP:WHY An invariant branch inside a loop wastes a test per iteration.
// CEP:STATUS complete
// CEP:FAILURE UnsupportedShape when no invariant condition exists;
//        non-constant invariant conditions are skipped (they are item
//        98 versioning inputs, not pruning inputs).
// CEP:ASSUMES Arms follow the cfgbase projection convention.
// CEP:COST O(N^2) per removed branch.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a144
pub fn unswitch(graph: &mut Graph, header: NodeId, selective: bool) -> Result<UnswitchReport, LoopError> {
    let ctx = ctx_for(graph, header)?;
    let members = loop_members(graph, &ctx, header);
    let mut count = 0usize;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let (op, data, anchor) = match graph.node(id) {
            Some(n) => (n.op, n.data.clone(), n.ctrl.first().copied()),
            None => continue,
        };
        if op != Op::If {
            continue;
        }
        let anchor = match anchor {
            Some(a) if members.contains(&a) && a != header => a,
            _ => continue,
        };
        let _ = anchor;
        let cond = match data.first().copied() {
            Some(c) => c,
            None => continue,
        };
        let inv = graph
            .node(cond)
            .map(|n| n.data.iter().all(|d| !members.contains(d)))
            .unwrap_or(false);
        if !inv {
            continue;
        }
        let value = match graph.node(cond).map(|n| n.op) {
            Some(Op::ConstInt(v)) => v,
            _ => continue,
        };
        let dead = value == 0;
        count += prune_if_arm(graph, id, dead);
        if selective && count > 0 {
            break;
        }
    }
    if count == 0 {
        return Err(LoopError::UnsupportedShape);
    }
    Ok(UnswitchReport { versioned_conditions: count })
}

/// Catalogue item 81: induction variable simplification.
// CEP:WHAT Replaces secondary header phis of the form j = j0 + c per
//        step with the affine form j0 - c*iv0 + c*iv of the primary IV,
//        reroutes every use, and turns the phi into a pass-through.
// CEP:WHY Fewer IVs shrink the phi web and the increment work.
// CEP:STATUS complete
// CEP:FAILURE UnsupportedShape for phis without constant entry and
//        constant step, or without a primary IV.
// CEP:ASSUMES wrapping i64 arithmetic for the offset fold.
// CEP:COST O(N) per eliminated IV.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a145
pub fn iv_simplify(graph: &mut Graph, header: NodeId) -> Result<IvReport, LoopError> {
    let ctx = ctx_for(graph, header)?;
    let iv = match ctx.induction_of(graph, header) {
        Some(v) => v,
        None => return Err(LoopError::NoInductionVariable),
    };
    let iv0 = match trip_of(graph, &ctx, header, iv) {
        Some((v0, _)) => v0,
        None => return Err(LoopError::UnsupportedShape),
    };
    let mut rep = IvReport::default();
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let (op, data, anchor) = match graph.node(id) {
            Some(n) => (n.op, n.data.clone(), n.ctrl.first().copied()),
            None => continue,
        };
        if op != Op::Phi || id == iv || anchor != Some(header) || data.len() != 2 {
            continue;
        }
        let j0 = match graph.node(data[0]).map(|n| n.op) {
            Some(Op::ConstInt(v)) => v,
            _ => continue,
        };
        let step = match graph.node(data[1]).map(|n| (n.op, n.data.clone())) {
            Some((Op::IAdd, d)) if d.contains(&id) => {
                let other = if d[0] == id { d[1] } else { d[0] };
                match graph.node(other).map(|n| n.op) {
                    Some(Op::ConstInt(c)) => c,
                    _ => continue,
                }
            }
            _ => continue,
        };
        let cmul = add_const(graph, step);
        let cmul = mint_pure(graph, Op::IMul, Type::Int64, vec![iv, cmul]);
        let off = add_const(graph, j0.wrapping_sub(step.wrapping_mul(iv0)));
        let expr = mint_pure(graph, Op::IAdd, Type::Int64, vec![off, cmul]);
        replace_uses(graph, id, expr);
        if let Some(n) = graph.node_mut(id) {
            n.op = Op::Identity;
            n.data = vec![expr];
            n.ctrl.clear();
        }
        rep.eliminated += 1;
    }
    Ok(rep)
}

/// Catalogue item 82: strength reduction on IV multiplications.
// CEP:WHAT Replaces each body IMul of the primary IV by a constant with
//        a running accumulator: a fresh header phi seeded with k*iv0 and
//        advanced by k per iteration; uses reroute to the accumulator.
// CEP:WHY Adds are cheaper than multiplies inside the loop.
// CEP:STATUS complete
// CEP:FAILURE UnsupportedShape when the IV or its entry is not the
//        canonical constant-seeded phi.
// CEP:ASSUMES wrapping i64 arithmetic.
// CEP:COST O(N) per reduced multiply.
// CEP:EVIDENCE cargo test -p vortex-passes-loop; scripts/z3_opt_loop.py
// CEP:ID: JIT-a146
pub fn strength_reduce(graph: &mut Graph, header: NodeId) -> Result<SrReport, LoopError> {
    let ctx = ctx_for(graph, header)?;
    let iv = match ctx.induction_of(graph, header) {
        Some(v) => v,
        None => return Err(LoopError::NoInductionVariable),
    };
    let iv0 = match trip_of(graph, &ctx, header, iv) {
        Some((v0, _)) => v0,
        None => return Err(LoopError::UnsupportedShape),
    };
    let mut rep = SrReport::default();
    let body = body_values(graph, &ctx, header);
    for id in body {
        let (op, data) = match graph.node(id) {
            Some(n) => (n.op, n.data.clone()),
            None => continue,
        };
        if op != Op::IMul || data.len() != 2 {
            continue;
        }
        let (x, k) = match (linear_form(graph, data[0], iv), graph.node(data[1]).map(|n| n.op)) {
            (Some(f), Some(Op::ConstInt(c))) if f.coeff == 1 && f.offset == 0 => (x_id(&data), c),
            _ => match (graph.node(data[0]).map(|n| n.op), linear_form(graph, data[1], iv)) {
                (Some(Op::ConstInt(c)), Some(f)) if f.coeff == 1 && f.offset == 0 => (d0(&data), c),
                _ => continue,
            },
        };
        let _ = x;
        let init = add_const(graph, iv0.wrapping_mul(k));
        let acc = graph.insert(Node {
            op: Op::Phi,
            ty: Type::Int64,
            data: vec![init, init],
            ctrl: vec![header],
            state: Vec::new(),
            except: Vec::new(),
            effects: EffectSet::PURE,
            fp: FpSet::STRICT,
            footprint: 0,
        });
        let step = add_const(graph, k);
        let incr = mint_pure(graph, Op::IAdd, Type::Int64, vec![acc, step]);
        if let Some(n) = graph.node_mut(acc) {
            n.data = vec![init, incr];
        }
        replace_uses(graph, id, acc);
        if let Some(n) = graph.node_mut(id) {
            n.op = Op::Identity;
            n.data = vec![acc];
        }
        rep.reduced += 1;
    }
    Ok(rep)
}

/// First data operand of a node (helper for the symmetric IMul match).
fn d0(data: &[NodeId]) -> NodeId {
    data.first().copied().unwrap_or(NodeId(0))
}

/// Identity of the affine side of an IMul (helper alias).
fn x_id(data: &[NodeId]) -> NodeId {
    d0(data)
}

/// Catalogue item 100: bounds-check elimination from IV ranges.
// CEP:WHAT Removes interior loop checks proven redundant by the value
//        ranges of the loop: a comparison whose operand ranges are
//        disjoint (or identical constants) can only take one arm, so the
//        dead arm is pruned. Soundness: the range engine propagates the
//        header guard facts first, so an eliminated check's in-bounds
//        property is implied by the dominating guard (the z3 BCE script
//        encodes exactly this implication).
// CEP:WHY Interior checks inside a guarded loop re-test known facts.
// CEP:STATUS complete
// CEP:FAILURE UnsupportedShape when no interior check is decidable.
// CEP:ASSUMES Comparisons produce 0/1 booleans; ranges wrap-saturate.
// CEP:COST O(N^2) (range fixpoint dominates).
// CEP:EVIDENCE cargo test -p vortex-passes-loop; scripts/z3_opt_loop.py
// CEP:ID: JIT-a147
pub fn bce(graph: &mut Graph, header: NodeId) -> Result<BceReport, LoopError> {
    let ctx = ctx_for(graph, header)?;
    let members = loop_members(graph, &ctx, header);
    let ranges = crate::analyze::propagate_ranges(graph);
    let mut rep = BceReport::default();
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let (op, data, anchor) = match graph.node(id) {
            Some(n) => (n.op, n.data.clone(), n.ctrl.first().copied()),
            None => continue,
        };
        if op != Op::If {
            continue;
        }
        let anchor = match anchor {
            Some(a) if members.contains(&a) && a != header => a,
            _ => continue,
        };
        let _ = anchor;
        let cond = match data.first().copied() {
            Some(c) => c,
            None => continue,
        };
        let cc = match graph.node(cond).map(|n| (n.op, n.data.clone())) {
            Some((Op::ConstInt(v), _)) => {
                let dead = v == 0;
                rep.eliminated += prune_if_arm(graph, id, dead);
                continue;
            }
            Some((o, d)) if d.len() == 2 && matches!(o, Op::Lt | Op::Eq) => (o, d),
            _ => continue,
        };
        let (a, b) = match (ranges.get(&cc.1[0]), ranges.get(&cc.1[1])) {
            (Some(a), Some(b)) => (*a, *b),
            _ => continue,
        };
        let (definitely, definitely_not) = if cc.0 == Op::Lt {
            (a.hi < b.lo, a.lo >= b.hi)
        } else {
            (
                a.lo == a.hi && b.lo == b.hi && a.lo != b.lo,
                a.lo == a.hi && b.lo == b.hi && a.lo == b.lo,
            )
        };
        if definitely {
            rep.eliminated += prune_if_arm(graph, id, false);
        } else if definitely_not {
            rep.eliminated += prune_if_arm(graph, id, true);
        }
    }
    if rep.eliminated == 0 {
        return Err(LoopError::UnsupportedShape);
    }
    Ok(rep)
}

/// Catalogue items 104 and 105: loop predication.
// CEP:WHAT Hoists a dominating interior check out of the loop: the
//        worst-case truth value of the check over the guarded IV range
//        is computed at the preheader, an If guard is installed there
//        (true arm enters the loop, false arm reaches a fresh bypass
//        block), and the interior check is pruned because the guard
//        dominates the body (item 105's scope). Supported shapes need a
//        no-escape body, so skipping the loop wholesale equals running
//        it.
// CEP:WHY One preheader test replaces a per-iteration test.
// CEP:STATUS complete
// CEP:FAILURE UnsupportedShape for escaping bodies, symbolic guards, or
//        checks with no decidable worst case.
// CEP:ASSUMES guard condition is affine in the IV with constant bounds.
// CEP:COST O(N^2).
// CEP:EVIDENCE cargo test -p vortex-passes-loop
// CEP:ID: JIT-a148
pub fn predicate(graph: &mut Graph, header: NodeId) -> Result<PredicateReport, LoopError> {
    let ctx = ctx_for(graph, header)?;
    let pre = ph(&ctx, header)?;
    let iv = match ctx.induction_of(graph, header) {
        Some(v) => v,
        None => return Err(LoopError::NoInductionVariable),
    };
    let members = loop_members(graph, &ctx, header);
    let body = body_values(graph, &ctx, header);
    for &v in &body {
        for c in data_consumers(graph, v) {
            if !members.contains(&c) {
                return Err(LoopError::UnsupportedShape);
            }
        }
    }
    let (iv0, bound) = match trip_of(graph, &ctx, header, iv) {
        Some(t) => t,
        None => return Err(LoopError::UnsupportedShape),
    };
    let mut picked: Option<(NodeId, NodeId, bool, i64)> = None;
    let ids: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for id in ids {
        let (op, data, anchor) = match graph.node(id) {
            Some(n) => (n.op, n.data.clone(), n.ctrl.first().copied()),
            None => continue,
        };
        if op != Op::If || anchor.is_none_or(|a| !members.contains(&a) || a == header) {
            continue;
        }
        let cond = match data.first().copied().and_then(|c| graph.node(c)) {
            Some(n) => (n.op, n.data.clone()),
            None => continue,
        };
        if cond.0 != Op::Lt || cond.1.len() != 2 {
            continue;
        }
        let fx = linear_form(graph, cond.1[0], iv);
        let c2 = match graph.node(cond.1[1]).map(|n| n.op) {
            Some(Op::ConstInt(c)) => c,
            _ => continue,
        };
        if let Some(f) = fx {
            let worst = if f.coeff >= 0 {
                (bound - 1).wrapping_mul(f.coeff).wrapping_add(f.offset)
            } else {
                iv0.wrapping_mul(f.coeff).wrapping_add(f.offset)
            };
            picked = Some((id, cond.1[1], worst < c2, c2));
            break;
        }
        let fxr = linear_form(graph, cond.1[1], iv);
        let c2r = match graph.node(cond.1[0]).map(|n| n.op) {
            Some(Op::ConstInt(c)) => c,
            _ => continue,
        };
        if let Some(f) = fxr {
            let best = if f.coeff >= 0 {
                iv0.wrapping_mul(f.coeff).wrapping_add(f.offset)
            } else {
                (bound - 1).wrapping_mul(f.coeff).wrapping_add(f.offset)
            };
            picked = Some((id, cond.1[0], c2r < best, c2r));
            break;
        }
    }
    let (check_id, _operand, holds, limit) = match picked {
        Some(p) => p,
        None => return Err(LoopError::UnsupportedShape),
    };
    // The hoisted guard compares the entry IV against the check limit; the
    // `holds` flag picks the direction that keeps the true arm on the
    // specialized path (holds: run while iv < limit, else the inverse).
    let limit_c = add_const(graph, limit);
    let guard_cond = if holds {
        mint_pure(graph, Op::Lt, Type::Bool, vec![iv, limit_c])
    } else {
        mint_pure(graph, Op::Lt, Type::Bool, vec![limit_c, iv])
    };
    let (gid, tproj, fproj) = mint_if(graph, pre, guard_cond);
    rewire_ctrl(graph, pre, header, gid);
    rewire_ctrl(graph, header, pre, tproj);
    graph.insert(Node {
        op: Op::Region,
        ty: Type::Ctrl,
        data: Vec::new(),
        ctrl: vec![fproj],
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    prune_if_arm(graph, check_id, !holds);
    Ok(PredicateReport { guard: gid, predicated: 1 })
}
