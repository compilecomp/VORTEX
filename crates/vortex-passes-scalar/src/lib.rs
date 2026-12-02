// CEP:FILE crates/vortex-passes-scalar/src/lib.rs
// CEP:WHAT Crate root of the scalar catalogue pass family: local value
//        passes, algebraic simplification, control-flow passes, global
//        value and memory passes, redundancy motion (PRE/LCM/partial
//        code motion), SSA transformations (live-range splitting, phi
//        optimization, SSI, forwarding, out-of-SSA, phi-web coalescing),
//        aggressive dead code elimination, hoisting/sinking plans, and
//        analysis wrappers over the ET-SoN graph.
// CEP:WHY Part II requires every catalogue item to exist as a real,
//        tested pass with an owning module and a stable crate surface.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Passes never remove effectful nodes and never splice state
//        chains except through the documented surgery helpers; every pass
//        returns a rewrite count or a typed result instead of failing.
// CEP:ASSUMES Graphs passed vortex-ir verification before optimization;
//        If arms are ordered by successor NodeId order (lowest id is the
//        true arm).
// CEP:COST O(rounds * |N|^2) worst case across the family.
// CEP:EVIDENCE cargo test -p vortex-passes-scalar
//! Scalar catalogue passes (catalogue items 1-52 subset).
#![forbid(unsafe_code)]

pub mod aggressive_dce;
pub mod analyses;
pub mod eval;
pub mod flow;
pub mod global;
pub mod hoisting;
pub mod local;
pub mod motion;
pub mod redundancy;
pub mod simplify;
pub mod sinking;
pub mod ssa;
pub mod surgery;
pub mod value;

/// Typed failure values of the scalar catalogue pass family (Law 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PassError {
    /// A nonempty graph without a Start node: control-shaped passes
    /// cannot root their reachability model and refuse to run.
    MissingStart,
    /// The graph shape defeats the pass's legality model; no rewrite is
    /// attempted and the caller receives the honest unsupported error.
    UnsupportedShape {
        /// Pass that refused the shape.
        pass: &'static str,
        /// What shape was unsupported.
        detail: &'static str,
    },
}
