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

// Stable crate surface: every catalogue pass and its strategy/result
// types are re-exported at the crate root, mirroring the sibling pass
// crates, so consumers glob-import one family.
pub use aggressive_dce::{aggressive_dce, AdceResult};
pub use analyses::{
    available_expressions, control_dependence, live_variables, phi_placement, post_dominators,
};
pub use eval::{cast_const, const_f64, const_of, eval_binary, eval_unary};
pub use flow::{
    dead_store_elim, eliminate_unreachable, fold_branches, split_critical_edges, tail_call_sites,
    DseMode,
};
pub use global::{
    global_value_number, redundant_load_elim, sccp, RleMode, SccpMode, SccpResult, SccpValue,
};
pub use hoisting::{hoist_candidates, HoistCandidate};
pub use local::{
    compact, constant_propagate, copy_propagate, dead_code_elim, fold_constants, kept_ids,
    CopyMode, DceMode, PropMode,
};
pub use motion::{partial_code_motion, MotionOutcome};
pub use redundancy::{lazy_motion_plan, pre_eliminate, LcmPlacement};
pub use simplify::{
    algebraic_simplify, bitwise_identity, combine_pairs, eliminate_ext_casts, lower_mul_const,
    peephole, strength_reduce, SrMode,
};
pub use sinking::{sink_candidates, SinkCandidate};
pub use ssa::{
    coalesce_phi_webs, forward_copies, optimize_phis, out_of_ssa, split_live_ranges, ssi_rename,
    CoalesceOutcome, OutOfSsaOutcome,
};
pub use surgery::{
    blank, bypass_state, ensure_const_int, insert_identity, insert_leaf, is_husk, resolve_copy,
    rewrite_inputs, rewrite_inputs_except, state_pred, state_succs,
};
pub use value::{common_subexpr_elim, flag_eliminate, reassociate, CseMode};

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
