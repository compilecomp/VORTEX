// CEP:FILE crates/vortex-passes-loop/src/loops/types.rs
// CEP:WHAT The loop catalogue's data types: the typed LoopError, the
//        per-pass reports (LICM, unroll, unswitch, IV simplify, strength
//        reduction, fuse, fission, interchange, strip-mine, tile, skew,
//        modulo schedule, peeling, versioning, unreachable-adjacency,
//        BCE, predication), and the normalize mode.
// CEP:WHY Reports are the observable contract of every loop pass;
//        isolating them keeps the transform file inside the atomic-file
//        line limits (62.5.1).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE None; pure data.
// CEP:ASSUMES Field meanings match the pass documentation.
// CEP:COST Library types.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
//! Loop catalogue data types.

use super::*;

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
