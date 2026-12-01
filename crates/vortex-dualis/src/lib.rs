// CEP:FILE crates/vortex-dualis/src/lib.rs
// CEP:WHAT Crate root for the AOT/JIT Duality subsystem: the Speculation
//        Ledger, the build-time-initialized AOT image plan, patch-slot
//        guarded dispatch, and the TA tier mode (design 6.1-6.9).
// CEP:WHY Dualis owns the single-binary duality contract: one image starts
//        executing AOT code immediately and the JIT activates lazily only
//        for dynamic edge cases, with every assumption either sealed,
//        guarded, or ledger-tracked (design goals 1-5).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE See per-module docs.
// CEP:ASSUMES The AOT image serialization format is the local deterministic
//        model of image.rs; the real image format is owned by the AOT
//        Native Image Subsystem document 6.3-6.11.
// CEP:COST Library crate.
// CEP:EVIDENCE cargo test -p vortex-dualis
//! VORTEX AOT/JIT Duality (Dualis).
//!
//! Subsystems, in dependency order:
//! - [`ledger`]: the closed assumption-kind registry and the Speculation
//!   Ledger with per-kind indexes and event-driven invalidation.
//! - [`image`]: the build-time-initialized image as a serializable plan,
//!   boot validation and re-qualification, and lazy JIT activation.
//! - [`dispatch`]: patch-slot tables and guarded-everywhere call-site
//!   dispatch for profile-dependent sites.
//! - [`ta`]: the TA mode: image functions at logical tier T1-equivalent
//!   with provenance-tagged profiles, stepwise promotion, and Dualis-owned
//!   TA OSR stubs.
//!
//! Machinery living in other subsystems is consumed through models here:
//! region deoptimization is modeled as a [`ledger::DeoptPlan`] handed to
//! the deopt machinery, and the real AOT image byte format is modeled by
//! the deterministic local encoding of [`image::ImagePlan`].
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod dispatch;
pub mod image;
pub mod ledger;
pub mod ta;

pub use dispatch::{
    dispatch_call, plan_dispatch_sites, CallSite, CallTarget, DispatchError, DispatchOutcome,
    PatchSlotTable, SiteGuard,
};
pub use image::{
    ActivationDecision, ActivationTrigger, BootReport, ImageBuildError, ImageDecodeError,
    ImageFacts, ImageFunction, ImagePlan, JitConfig, RecompileRequest, RelocEntry, Sections,
    StartExecutable,
};
pub use ledger::{
    Assumption, AssumptionKind, CodeRange, DeoptPlan, EpochFamily, EpochTable, FiredCause,
    KindRegistry, LedgerBuildError, LedgerBuilder, LedgerEffect, LedgerEntry, EntryState,
    Priority, RuntimeEvent, SpeculationLedger, WorldMode,
};
pub use ta::{
    emit_osr_stubs, migrate_on_osr, ControllerForcing, HookLog, MigrationPlan, PgoProfile,
    TaDecision, TaError, TaOsrStub, TaRuntime, TierForcing,
};
