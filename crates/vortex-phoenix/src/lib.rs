// CEP:FILE crates/vortex-phoenix/src/lib.rs
// CEP:WHAT Crate root for live hot code swapping: versioned dispatch,
//        migration maps and certificates, resume stubs as structured
//        data, per-thread safepoint migration, and residency-gated
//        reclamation (design 6.1 through 6.10).
// CEP:WHY Phoenix replaces the compiled code of a running function while
//        preserving live state; every live frame has a defined outcome.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE See per-module docs; SwapError is the typed failure surface.
// CEP:ASSUMES The anchor diff arrives from the DICE shared service; the
//        deopt-metadata held_monitors extension and tier forcing hooks
//        integrate through the plain interfaces in frame.rs and the
//        SwapRequest fields.
// CEP:COST Library crate.
// CEP:EVIDENCE cargo test -p vortex-phoenix
//! VORTEX Phoenix: live hot code swapping.
//!
//! The swap pipeline (design 6.3): receive the new unit, consume the
//! anchor diff, build migration maps with per-anchor certificates, emit
//! resume stubs as structured data, run the O(1) static validation,
//! publish atomically through the version table, migrate per thread at
//! cooperative safepoints, and reclaim old code when residency reaches
//! zero. The default model is natural-exit versioned dispatch (Erlang
//! OTP semantics); optimized re-entry is certificate-gated opt-in. The
//! top invariant: no live frame ever loses state.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod anchor;
pub mod dispatch;
pub mod frame;
pub mod migrate;
pub mod pipeline;
pub mod residency;
pub mod stub;

pub use anchor::{
    AnchorDiff, AnchorRole, FrameDecision, FrameExpectation, MapError, MigrationMap, NewAnchor,
    OldAnchor, StubFactory, T0Reason,
};
pub use dispatch::{
    pack, prepare_publication, static_validate, unpack, Dispatch, PendingPublication, StaticFacts,
    StaticReject, VersionConstraint, VersionTable,
};
pub use frame::{CodeRef, FrameState, GuestPredicate, LiveVar, StateToken};
pub use migrate::{
    migrate_frames, AdoptionModel, FrameOutcome, FrameRefusal, MigrationReport, RefusalReason,
};
pub use pipeline::{PhoenixRuntime, PublicationReceipt, Reclaimed, SwapPlan, SwapRequest};
pub use residency::{compose_decision, ResidencyLedger, ResidencyRecord, SwapGate};
pub use stub::{emit_stub, int_var, ResumeStub, SlotTransfer, StubError};

/// Swap failures; each is a defined, typed outcome with no silent
/// fallback (doc standard 3.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwapError {
    /// The function has no installed version.
    UnknownFunction {
        /// The function id.
        function: u32,
    },
    /// A swap for the function is already in flight (design 6.8).
    SwapInFlight {
        /// The function id.
        function: u32,
    },
    /// The previous swap's residency has not drained and the request did
    /// not opt into chaining (design 6.8).
    DrainPending {
        /// The function id.
        function: u32,
    },
    /// The new unit failed Valid_UGB (pipeline precondition, design 6.3).
    InvalidUnit(vortex_ugb::VerifyError),
    /// Publication-time static validation failed before publication.
    StaticValidation(StaticReject),
    /// Migration-map construction failed.
    Map(MapError),
    /// Reclamation was attempted while residency is non-zero.
    ResidencyNonZero {
        /// The function id.
        function: u32,
        /// The retired version.
        version: u32,
        /// The residency that blocks reclamation.
        residency: u64,
    },
}

impl std::fmt::Display for SwapError {
    // CEP:WHAT Renders a swap error.
    // CEP:WHY Diagnostics must name the function and the failed step.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SwapError::UnknownFunction { function } => {
                write!(f, "function {function} has no installed version")
            }
            SwapError::SwapInFlight { function } => {
                write!(f, "a swap for function {function} is already in flight")
            }
            SwapError::DrainPending { function } => {
                write!(
                    f,
                    "function {function} has undrained residency and chaining was not requested"
                )
            }
            SwapError::InvalidUnit(e) => write!(f, "new unit failed Valid_UGB: {e}"),
            SwapError::StaticValidation(e) => write!(f, "static validation refused the swap: {e}"),
            SwapError::Map(e) => write!(f, "migration map construction failed: {e}"),
            SwapError::ResidencyNonZero {
                function,
                version,
                residency,
            } => {
                write!(
                    f,
                    "function {function} version {version} still has residency {residency}"
                )
            }
        }
    }
}

impl std::error::Error for SwapError {
    // CEP:WHAT Chains the underlying typed errors.
    // CEP:WHY Callers can inspect Valid_UGB and validation causes.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SwapError::InvalidUnit(e) => Some(e),
            SwapError::StaticValidation(e) => Some(e),
            SwapError::Map(e) => Some(e),
            _ => None,
        }
    }
}
