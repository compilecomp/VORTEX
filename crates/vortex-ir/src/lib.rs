// CEP:FILE crates/vortex-ir/src/lib.rs
// CEP:WHAT Crate root for the ET-SoN IR: types and lattices, the arena
//        graph, the verifier, GVN, and deoptimization metadata.
// CEP:WHY ET-SoN is the central target-independent representation; every
//        optimizing tier consumes it through this crate.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE See per-module docs.
// CEP:ASSUMES None.
// CEP:COST Library crate.
// CEP:EVIDENCE cargo test -p vortex-ir
//! ET-SoN: Effect-Typed Sea of Nodes IR.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod alias;
pub mod analysis;
pub mod deopt;
pub mod fold_fp;
pub mod graph;
pub mod gvn;
pub mod request;
pub mod types;
pub mod verify;

pub use alias::{AliasError, AliasFacts, AliasSnapshot};
pub use analysis::{
    control_adjacency, control_nodes, expr_key, need_fixpoint, phi_free, reverse_postorder,
    start_of, AvailableExpressions, ControlDependence, Dominators, Liveness, PostDominators,
};
pub use deopt::{DeoptMeta, DeoptValue, ProofRef};
pub use fold_fp::{
    fold_f32_to_f64, fold_f64_binop, fold_f64_to_f32, fold_fcmp, fold_float_to_int,
    fold_int_to_float, fold_sqrt, foldable_flags,
};
pub use graph::{Builder, EdgeSlot, Graph, Node, NodeClass, NodeId, Op, FpOrdering};
pub use gvn::gvn;
pub use request::{
    CompilationRequest, DeltaEstimate, RequestError, DELTA_RATIO_THRESHOLD, MIN_INCREMENTAL_NODES,
};
pub use types::{Effect, EffectSet, FpFlag, FpSet, Type};
pub use verify::{verify, VerifyError};
