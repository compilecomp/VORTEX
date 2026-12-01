// CEP:FILE crates/vortex-dice/src/gate.rs
// CEP:WHAT The break-even model (design 6.9): the engagement gate, the
//        event-time delta estimate, and the CompilationRequest extension
//        fields (design 6.8).
// CEP:WHY Below the threshold the fixed bookkeeping cost dominates, so the
//        gate delegates to full recompilation; the estimate is computed at
//        event time where Delta already ran.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the gate is a pure decision function.
// CEP:ASSUMES Node counts are the delta and graph sizes of one function.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dice
//! Break-even gate and CompilationRequest extension.

/// Numerator of the break-even ratio theta = 0.2 (exact rational form).
pub const THETA_NUM: u64 = 1;
/// Denominator of the break-even ratio theta = 0.2 (exact rational form).
pub const THETA_DEN: u64 = 5;
/// Minimum graph size for incremental engagement (design 6.9 N_min).
pub const N_MIN_NODES: usize = 512;

/// The compilation route chosen by the break-even gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileRoute {
    /// Incremental re-optimization engages.
    Incremental,
    /// Delegate to full recompilation.
    FullRecompile,
}

/// Decides the route at event time: incremental engages when
/// (|delta| / |G|) < theta = 0.2 and |G| >= N_min = 512. Comparisons use
/// exact integer arithmetic, never floating point.
// CEP:WHAT Evaluates the break-even gate.
// CEP:WHY Design 6.9 fixes theta and N_min; integer math keeps the
//        boundary exact and deterministic.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dice
// CEP:ID: DICE-a16
#[must_use]
pub fn engage(delta_nodes: usize, graph_nodes: usize) -> CompileRoute {
    if graph_nodes < N_MIN_NODES {
        return CompileRoute::FullRecompile;
    }
    let d = delta_nodes as u64;
    let g = graph_nodes as u64;
    if d.saturating_mul(THETA_DEN) < g.saturating_mul(THETA_NUM) {
        CompileRoute::Incremental
    } else {
        CompileRoute::FullRecompile
    }
}

/// The event-time delta estimate carried by the redefinition handler
/// (design 6.8 owned extension): (graph_version, delta_estimate).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeltaEstimate {
    /// Touched node count of the delta.
    pub delta_nodes: usize,
    /// Current graph node count.
    pub graph_nodes: usize,
    /// The route the gate chose.
    pub route: CompileRoute,
}

/// The CompilationRequest extension (design 6.8): the redefinition handler
/// computes both fields at event time so the tiered system's enqueue gate
/// needs no new estimation pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompilationRequestExt {
    /// The graph version the request is based on.
    pub graph_version: Option<crate::version::GraphVersion>,
    /// The event-time delta estimate.
    pub delta_estimate: Option<DeltaEstimate>,
}

impl CompilationRequestExt {
    /// Builds the extension from an event-time delta computation.
    // CEP:WHAT Builds the request extension at event time.
    // CEP:WHY Delta runs in the redefinition handler anyway (6.8), so the
    //        estimate costs nothing extra.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Counts reflect the delta and the current graph.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dice
    // CEP:ID: DICE-a17
    #[must_use]
    pub fn at_event_time(
        graph_version: Option<crate::version::GraphVersion>,
        delta_nodes: usize,
        graph_nodes: usize,
    ) -> CompilationRequestExt {
        CompilationRequestExt {
            graph_version,
            delta_estimate: Some(DeltaEstimate {
                delta_nodes,
                graph_nodes,
                route: engage(delta_nodes, graph_nodes),
            }),
        }
    }
}
