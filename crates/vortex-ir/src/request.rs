// CEP:FILE crates/vortex-ir/src/request.rs
// CEP:WHAT The CompilationRequest delta fields (DICE design 6.8/6.9,
//        owned extension): the (graph_version, delta_estimate) record
//        the redefinition handler fills at event time, the break-even
//        enqueue gate, and the skip-on-unchanged codegen shortcut.
// CEP:WHY The tiered system's enqueue gate needs no estimation pass: the
//        estimate is computed where Delta runs, and the queue decides
//        from the record's fields.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Estimate validation is a typed RequestError; the gate is
//        total and deterministic over the fields.
// CEP:ASSUMES The graph node count and delta counts come from the same
//        graph version.
// CEP:COST O(1) per gate evaluation.
// CEP:EVIDENCE cargo test -p vortex-ir
//! CompilationRequest delta fields (DICE design 6.8, 6.9).

use std::fmt;

/// Break-even ratio theta of DICE design 6.9: incremental mode engages
/// when (|delta| / |G|) < 0.2.
pub const DELTA_RATIO_THRESHOLD: f64 = 0.2;

/// Minimum graph size for incremental mode (DICE design 6.9): below
/// 512 nodes the fixed bookkeeping cost dominates.
pub const MIN_INCREMENTAL_NODES: usize = 512;

/// Request/estimate failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestError {
    /// killed + added + changed exceeds the graph node count, or the
    /// counts are internally inconsistent with a total kill.
    CountsExceedGraph {
        /// Sum of the delta counts.
        sum: usize,
        /// The graph node count.
        graph_nodes: usize,
    },
}

impl fmt::Display for RequestError {
    // CEP:WHAT Renders a request validation failure.
    // CEP:WHY Diagnostics name the inconsistent counts.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-ir
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RequestError::CountsExceedGraph { sum, graph_nodes } => {
                write!(f, "delta counts {sum} exceed graph size {graph_nodes}")
            }
        }
    }
}

impl std::error::Error for RequestError {}

/// The event-time delta estimate of one redefinition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DeltaEstimate {
    /// Nodes whose anchors were retired (kills).
    pub killed: usize,
    /// Nodes with fresh anchors (adds).
    pub added: usize,
    /// Preserved anchors whose payloads changed.
    pub changed: usize,
    /// Node count of the graph version the estimate refers to.
    pub graph_nodes: usize,
}

impl DeltaEstimate {
    /// Validates and builds an estimate.
    // CEP:WHAT Validates the delta counts against the graph size.
    // CEP:WHY An inconsistent estimate would corrupt the enqueue gate.
    // CEP:STATUS complete
    // CEP:FAILURE RequestError::CountsExceedGraph on inconsistent
    //        counts; a total kill is any estimate with zero added and
    //        zero changed and killed equal to the graph size.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn new(
        killed: usize,
        added: usize,
        changed: usize,
        graph_nodes: usize,
    ) -> Result<DeltaEstimate, RequestError> {
        let sum = killed.saturating_add(added).saturating_add(changed);
        if sum > graph_nodes {
            return Err(RequestError::CountsExceedGraph { sum, graph_nodes });
        }
        Ok(DeltaEstimate {
            killed,
            added,
            changed,
            graph_nodes,
        })
    }

    /// The estimate for a total kill (legacy unit, unmatched structure):
    /// every node recomputes, nothing is reused.
    // CEP:WHAT Builds the total-kill estimate.
    // CEP:WHY DICE 6.4: kills cost recompute, never correctness.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn total_kill(graph_nodes: usize) -> DeltaEstimate {
        DeltaEstimate {
            killed: graph_nodes,
            added: 0,
            changed: 0,
            graph_nodes,
        }
    }

    /// |delta| / |G| over killed, added, and changed nodes.
    // CEP:WHAT Computes the delta ratio.
    // CEP:WHY The 6.9 break-even gate compares this with theta.
    // CEP:STATUS complete
    // CEP:FAILURE 0.0 for an empty graph.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn delta_ratio(&self) -> f64 {
        if self.graph_nodes == 0 {
            return 0.0;
        }
        let sum = self.killed + self.added + self.changed;
        sum as f64 / self.graph_nodes as f64
    }

    /// The 6.9 break-even gate: incremental mode engages when the ratio
    /// is below theta and the graph is at least N_min nodes.
    // CEP:WHAT Evaluates the incremental-mode eligibility gate.
    // CEP:WHY Below the threshold full recompilation is cheaper; the
    //        gate is evaluated at event time from the estimate.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:ID: IR-z09
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn incremental_eligible(&self) -> bool {
        self.graph_nodes >= MIN_INCREMENTAL_NODES && self.delta_ratio() < DELTA_RATIO_THRESHOLD
    }
}

/// The CompilationRequest record with the owned delta fields
/// (graph_version, delta_estimate).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompilationRequest {
    /// Version of the optimized graph the request refers to; equal
    /// installed versions take the skip-on-unchanged shortcut.
    pub graph_version: u64,
    /// The event-time delta estimate from the redefinition handler.
    pub delta_estimate: DeltaEstimate,
}

impl CompilationRequest {
    /// Builds a request the way the redefinition handler does at event
    /// time (Delta runs there anyway).
    // CEP:WHAT Fills the delta fields of a CompilationRequest.
    // CEP:WHY DICE 6.8: the handler computes the estimate at event time
    //        so the enqueue gate needs no new estimation pass.
    // CEP:STATUS complete
    // CEP:FAILURE RequestError for inconsistent counts.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:ID: IR-z10
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn for_redefinition(
        graph_version: u64,
        killed: usize,
        added: usize,
        changed: usize,
        graph_nodes: usize,
    ) -> Result<CompilationRequest, RequestError> {
        Ok(CompilationRequest {
            graph_version,
            delta_estimate: DeltaEstimate::new(killed, added, changed, graph_nodes)?,
        })
    }

    /// The skip-on-unchanged shortcut: a function whose optimized graph
    /// version did not change skips scheduling and emission.
    // CEP:WHAT Reports whether codegen can be skipped.
    // CEP:WHY DICE 6.8 code generation rule: unchanged functions skip
    //        codegen.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    pub fn skip_on_unchanged(&self, installed_version: u64) -> bool {
        self.graph_version == installed_version
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // CEP:WHAT The break-even gate separates small deltas on large
    //        graphs from kills and small graphs.
    // CEP:WHY The 6.9 constants must gate exactly as specified.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    #[test]
    fn gate_matches_design_constants() {
        // 5% delta on a 1000-node graph: eligible.
        let ok = DeltaEstimate::new(10, 20, 20, 1000).expect("valid");
        assert!(ok.incremental_eligible());
        // Ratio at theta (0.2 exactly): not below theta, not eligible.
        let edge = DeltaEstimate::new(200, 0, 0, 1000).expect("valid");
        assert_eq!(edge.delta_ratio(), 0.2);
        assert!(!edge.incremental_eligible());
        // Small graph below N_min: not eligible regardless of ratio.
        let small = DeltaEstimate::new(1, 0, 0, 100).expect("valid");
        assert!(!small.incremental_eligible());
        // Total kill: ratio 1.0.
        assert_eq!(DeltaEstimate::total_kill(512).delta_ratio(), 1.0);
        assert!(!DeltaEstimate::total_kill(512).incremental_eligible());
    }

    // CEP:WHAT Inconsistent counts reject; skip-on-unchanged compares
    //        versions.
    // CEP:WHY Negative cases of the request contract.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ir
    #[test]
    fn invalid_counts_reject_and_skip_shortcut() {
        let e = DeltaEstimate::new(600, 0, 0, 512).expect_err("over counts");
        assert!(matches!(
            e,
            RequestError::CountsExceedGraph { sum: 600, .. }
        ));
        let req = CompilationRequest::for_redefinition(7, 10, 20, 20, 1000).expect("valid");
        assert!(req.skip_on_unchanged(7));
        assert!(!req.skip_on_unchanged(8));
        assert!(CompilationRequest::for_redefinition(7, 600, 0, 0, 512).is_err());
    }
}
