// CEP:FILE crates/vortex-passes-driver/src/lib.rs
// CEP:WHAT Crate root for the catalogue pipeline driver: the 242-item
//        catalogue ledger, the runtime mechanisms this wave implements
//        (OSR entry and partial OSR, lazy compilation, adaptive hooks,
//        the background queue model, the IC patching flow, bailout
//        totality), and the pass pipeline driver with per-stage stats.
// CEP:WHY The catalogue ledger is the wave's auditable contract; the
//        runtime mechanisms close the design gap at design.md line 6383
//        (OSR entry is not covered elsewhere).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE See per-module docs; every fallible constructor returns a
//        typed error and never panics on documented inputs.
// CEP:ASSUMES Pass-family crates are wired by the integrator through
//        pipeline::Driver::add_family, not imported here.
// CEP:COST Library crate.
// CEP:EVIDENCE cargo test -p vortex-passes-driver
//! VORTEX catalogue pipeline driver and JIT runtime mechanisms.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod catalogue;
mod catalogue_names;
pub mod osr;
pub mod pipeline;
pub mod runtime_mech;

pub use catalogue::{
    catalogue, catalogue_name, family_counts, format_row, status_counts, Item, Status, FAMILIES,
};
pub use pipeline::{
    Driver, GlobalFamily, PassFamily, PipelineReport, ScalarFamily, StageStat, SEEDED_STAGES,
};
pub use runtime_mech::{
    build_osr_map, check_bailout_totality, ic_step, osr_entries, osr_transfer, AdaptiveHooks,
    AdaptiveThresholds, BailoutError, CompileJob, CompileQueue, InterpFrame, JobPriority,
    LazyAction, LazyPlan, LiveValue, LoopHeat, MappingError, OptimizedFrame, OsrMap, OsrPoint,
    PatchAction, PatchState, TierHint, TierTarget,
};
