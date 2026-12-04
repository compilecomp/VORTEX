// CEP:FILE crates/vortex-t2/src/lib.rs
// CEP:WHAT T2 tier: the Class-0 (O(1) per node) pass pipeline in one
//        scan each under the B_2 budget, plus the tier's executable
//        contract — kernel-shape analysis, graph-to-UGB emission, and a
//        concrete evaluator that prove and produce working code.
// CEP:WHY Tier taxonomy 6.3: T2 applies every O(1)-complexity pass once
//        in O(|IR|); design 6.2 makes compiled code C_k the tier's
//        codomain, so the tier also lowers verified kernel graphs to
//        UGB artifacts the T0/T1 executors run.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Budget exhaustion caps optimization at the current pass;
//        out-of-shape graphs are typed T2ExecError/ShapeError.
// CEP:ASSUMES Graphs pass Valid_IR before compilation.
// CEP:COST O(|IR|) per pass, one pass each; B_2 = 100 ns per node.
// CEP:EVIDENCE cargo test -p vortex-t2
//! VORTEX T2: the O(1) passes tier.
//!
//! Passes (order = dependency order, computed once at startup per 6.4):
//! constant folding first (exposes constants), type specialization
//! second (rewrites redundant casts), peephole third (rewires identity
//! chains), single-pass DCE last (sweeps what became dead). Each pass
//! visits every node a constant number of times.
//!
//! Executable contract (design 6.2: every tier's codomain is compiled
//! code C_k with ⟦C_k⟧ = ⟦f⟧): beyond the pass statistics, the tier
//! lowers verified kernel graphs to UGB code (`emit`) that the T0
//! interpreter and the T1 executor run, and evaluates graphs concretely
//! (`eval`) so pass application is provably semantics-preserving.
//! `kernel` ships the pinned verification kernels.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod emit;
pub mod eval;
pub mod kernel;
pub mod passes;
pub mod shape;

use std::fmt;
use vortex_ir::{verify, Graph, VerifyError};

pub use emit::{lower_graph, lower_shape, LoweredMethod};
pub use eval::{eval_graph, eval_shape, EVAL_ITERATION_BOUND};
pub use shape::{analyze, LoopShape, PhiPair, ShapeError};

/// T2 policy and budget parameters.
// CEP:WHAT Holds the B_2 budget model and pass toggles.
// CEP:WHY Budget enforcement (6.5) is policy, not algorithm.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
#[derive(Debug, Clone, Copy)]
pub struct T2Config {
    /// Modeled nanoseconds per node per pass (B_2 = 100 by design 6.5).
    pub budget_per_node_ns: u64,
    /// Run constant folding.
    pub fold: bool,
    /// Run type specialization.
    pub specialize: bool,
    /// Run peephole rewiring.
    pub peephole: bool,
    /// Run single-pass dead code elimination.
    pub dce: bool,
}

impl Default for T2Config {
    fn default() -> Self {
        T2Config {
            budget_per_node_ns: 100,
            fold: true,
            specialize: true,
            peephole: true,
            dce: true,
        }
    }
}

/// Counters produced by one T2 compilation.
// CEP:WHAT Reports what each pass did and how the budget was spent.
// CEP:WHY Tests, the tier controller, and budgets read these counters.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct T2Stats {
    /// Nodes in the compiled graph.
    pub nodes: usize,
    /// Constants folded into literal nodes.
    pub folded: usize,
    /// Redundant casts rewritten to identity.
    pub specialized: usize,
    /// Uses rewired through peephole identities.
    pub peepholed: usize,
    /// Dead pure nodes neutralized.
    pub dead_eliminated: usize,
    /// Modeled compile cost spent (nanoseconds).
    pub budget_used_ns: u64,
    /// True when the budget capped the pass pipeline.
    pub budget_exhausted: bool,
}

/// Compiles a graph at tier T2: one single-scan pass per enabled Class-0
/// transformation, capped by the B_2 budget (6.5).
// CEP:WHAT Runs the T2 pass pipeline in dependency order.
// CEP:WHY Monotonicity 6.3: T2 applies all Class-0 passes exactly once.
// CEP:STATUS complete
// CEP:FAILURE Budget exhaustion skips remaining passes and reports it.
// CEP:ASSUMES The graph satisfies Valid_IR on entry and exit.
// CEP:COST O(|IR|); modeled budget = B_2 * |IR|.
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a50
pub fn compile_t2(graph: &mut Graph, config: T2Config) -> T2Stats {
    let mut stats = T2Stats {
        nodes: graph.len(),
        ..T2Stats::default()
    };
    let budget = config
        .budget_per_node_ns
        .saturating_mul(stats.nodes.max(1) as u64);
    // Modeled per-pass cost: each pass is one linear scan with O(1) node
    // work; the cost model charges B_2-class rates per node.
    let per_pass_ns: [(&'static str, u64); 4] = [
        ("fold", 30),
        ("specialize", 20),
        ("peephole", 40),
        ("dce", 10),
    ];
    let mut exhausted = false;
    for (name, rate) in per_pass_ns {
        let cost = (rate as usize)
            .saturating_mul(stats.nodes)
            .min(u64::MAX as usize) as u64;
        if stats.budget_used_ns.saturating_add(cost) > budget {
            exhausted = true;
            break;
        }
        match name {
            "fold" if config.fold => stats.folded = passes::fold_constants(graph),
            "specialize" if config.specialize => {
                stats.specialized = passes::specialize(graph);
            }
            "peephole" if config.peephole => stats.peepholed = passes::peephole(graph),
            "dce" if config.dce => stats.dead_eliminated = passes::dead_code(graph),
            _ => {
                // Disabled pass: no work, no charge beyond the scan.
            }
        }
        stats.budget_used_ns = stats.budget_used_ns.saturating_add(cost);
    }
    stats.budget_exhausted = exhausted;
    stats
}

/// Failures of the executable compile path.
// CEP:WHAT Wraps the verifier and the shape/lowering failure types.
// CEP:WHY Executable compiles must report which stage rejected the
//        graph; callers print the typed reason verbatim.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum T2ExecError {
    /// The graph failed Valid_IR verification.
    InvalidIr(VerifyError),
    /// The graph is outside the supported kernel shape.
    Shape(ShapeError),
}

impl fmt::Display for T2ExecError {
    // CEP:WHAT Renders the typed failure with its stage.
    // CEP:WHY The bench prints these reasons in its cells.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t2
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            T2ExecError::InvalidIr(e) => write!(f, "invalid IR: {e}"),
            T2ExecError::Shape(e) => write!(f, "graph outside the supported kernel shape: {e}"),
        }
    }
}

impl std::error::Error for T2ExecError {}

/// The executable artifact of one T2 compile: pass statistics plus the
/// lowered UGB method.
// CEP:WHAT Carries what the passes did and the code they produced.
// CEP:WHY A working tier reports both halves: rewrites and executable
//        output.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-t2
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct T2Executable {
    /// Counters from the T2 pass pipeline.
    pub stats: T2Stats,
    /// The lowered, assemblable UGB method.
    pub method: LoweredMethod,
}

/// Compiles a graph at tier T2 and lowers the result to executable UGB
/// code: verify, run the Class-0 pass pipeline under the B_2 budget,
/// then emit through the documented kernel shape.
// CEP:WHAT Runs compile_t2 and lower_graph as one typed pipeline.
// CEP:WHY The tier contract ends in code: the bench assembles this
//        output, verifies it with the UGB verifier, and executes it on
//        T0/T1, comparing the result word against the reference pins.
// CEP:STATUS complete
// CEP:FAILURE Typed T2ExecError for invalid IR and out-of-shape graphs.
// CEP:ASSUMES The graph satisfies Valid_IR on entry and exit.
// CEP:COST O(|IR|) passes + O(|IR|) emission.
// CEP:EVIDENCE cargo test -p vortex-t2
// CEP:ID: JIT-a487
pub fn compile_t2_executable(graph: &mut Graph, config: T2Config) -> Result<T2Executable, T2ExecError> {
    verify(graph).map_err(T2ExecError::InvalidIr)?;
    let stats = compile_t2(graph, config);
    let method = lower_graph(graph).map_err(T2ExecError::Shape)?;
    Ok(T2Executable { stats, method })
}

pub use passes::fold_fp_constants;
