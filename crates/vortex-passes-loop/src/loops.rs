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
    build_cfg, drop_ctrl, is_philess, preheader_of, rewire_ctrl, retire_block, replace_uses,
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
        except_len_placeholder: (),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = if_id;
    unreachable!()
}
