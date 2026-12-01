// CEP:FILE crates/vortex-phoenix/src/pipeline.rs
// CEP:WHAT The swap pipeline runtime: requests, prepared plans, atomic
//        publication, per-thread safepoint migration with frame updates,
//        and residency-gated reclamation (design 6.3, 6.5, 6.8).
// CEP:WHY One authority must own the version table, the maps, the gate,
//        and the frame snapshots so every invariant holds by construction.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every request failure aborts before visible state changes;
//        publication and migration have no partial states.
// CEP:ASSUMES Safepoint events arrive as explicit deterministic calls;
//        frame snapshots cover every thread the runtime tracks.
// CEP:COST O(|frames|) per safepoint; O(|diff|) per swap request.
// CEP:EVIDENCE cargo test -p vortex-phoenix
//! The swap pipeline runtime (design 6.3 steps 1-8).

use std::collections::HashMap;

use vortex_tier::Tier;

use crate::anchor::{
    build_migration_map, AnchorDiff, MigrationMap, NewAnchor, OldAnchor, StubFactory,
};
use crate::dispatch::{
    prepare_publication, static_validate, unpack, Dispatch, PendingPublication, StaticFacts,
    VersionConstraint, VersionTable,
};
use crate::frame::FrameState;
use crate::migrate::{migrate_frames, AdoptionModel, FrameOutcome, MigrationReport};
use crate::residency::{ResidencyLedger, SwapGate};
use crate::SwapError;

/// One swap request: everything pipeline steps 2 through 5 consume.
#[derive(Debug, Clone)]
pub struct SwapRequest {
    /// The function whose code is replaced.
    pub function: u32,
    /// The version id of the new code.
    pub new_version: u32,
    /// The new UGB unit (Valid_UGB precondition, design 6.3).
    pub new_unit: vortex_ugb::Program,
    /// The anchor diff delivered by the DICE shared service.
    pub diff: AnchorDiff,
    /// The old safepoints (for trampoline accounting).
    pub old_anchors: Vec<OldAnchor>,
    /// The new anchors with their state expectations.
    pub new_anchors: Vec<NewAnchor>,
    /// The version constraints the new unit carries.
    pub constraint: VersionConstraint,
    /// The registry facts for static validation.
    pub facts: StaticFacts,
    /// The adoption model for the function.
    pub adoption: AdoptionModel,
    /// Whether the request opts into chaining (design 6.8).
    pub chained: bool,
}

/// A validated, prepared swap awaiting the atomic flip.
#[derive(Debug, Clone)]
pub struct SwapPlan {
    /// The swapped function.
    pub function: u32,
    /// The version being retired.
    pub old_version: u32,
    /// The prepared publication (patch records complete).
    pub pending: PendingPublication,
    /// The migration map with its certificates and stubs.
    pub map: MigrationMap,
    /// The version constraints for migration-time predicate checks.
    pub constraint: VersionConstraint,
    /// The adoption model for migration.
    pub adoption: AdoptionModel,
}

/// The receipt of one atomic publication.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicationReceipt {
    /// The swapped function.
    pub function: u32,
    /// The version that was retired.
    pub old_version: u32,
    /// The version that is now dispatched.
    pub new_version: u32,
    /// The publication epoch after the flip.
    pub epoch: u64,
}

/// A completed reclamation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reclaimed {
    /// The reclaimed function.
    pub function: u32,
    /// The reclaimed version.
    pub version: u32,
}

/// The Phoenix runtime model: version table, residency ledger, swap
/// gate, active migration maps, per-function swap policy, and per-thread
/// frame snapshots.
#[derive(Debug, Default)]
pub struct PhoenixRuntime {
    table: VersionTable,
    ledger: ResidencyLedger,
    gate: SwapGate,
    maps: HashMap<u32, MigrationMap>,
    constraints: HashMap<u32, VersionConstraint>,
    adoption: HashMap<u32, AdoptionModel>,
    retired: HashMap<u32, u32>,
    threads: HashMap<u32, Vec<FrameState>>,
    next_frame_id: u64,
}

impl PhoenixRuntime {
    /// A runtime with an empty table and no threads.
    // CEP:WHAT Constructs the runtime.
    // CEP:WHY Tests and the host install versions before any swap.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn new() -> PhoenixRuntime {
        PhoenixRuntime::default()
    }

    /// Installs the first version of a function.
    // CEP:WHAT Seeds the version table.
    // CEP:WHY Swaps need an old version to retire.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn install(&mut self, function: u32, version: u32) {
        self.table.install(function, version);
    }

    /// Dispatches new calls for a function.
    // CEP:WHAT Reads the dispatch decision.
    // CEP:WHY Versioned dispatch is the swap's visible surface.
    // CEP:STATUS complete
    // CEP:FAILURE None for unknown functions.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn dispatch(&self, function: u32) -> Option<Dispatch> {
        self.table.dispatch(function)
    }

    /// The active migration map of a function, if a swap is published
    /// and the old code has not been reclaimed yet.
    // CEP:WHAT Reads the active map.
    // CEP:WHY Tests verify publication atomicity and map lifetime.
    // CEP:STATUS complete
    // CEP:FAILURE None before publication and after reclamation.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn map_of(&self, function: u32) -> Option<&MigrationMap> {
        self.maps.get(&function)
    }

    /// The residency of one retired version.
    // CEP:WHAT Reads residency.
    // CEP:WHY Tests observe drain and reclamation gates.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn residency_of(&self, function: u32, version: u32) -> u64 {
        self.ledger.residency_of(function, version)
    }

    /// Whether a retired version is pinned by its live map.
    // CEP:WHAT Reads the pin state.
    // CEP:WHY The no-prune rule is observable through this accessor.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn is_pinned(&self, function: u32, version: u32) -> bool {
        self.ledger.is_pinned(function, version)
    }

    /// Whether a swap lease is held for the function.
    // CEP:WHAT Reads the gate state.
    // CEP:WHY Tests observe swap serialization.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn swap_in_flight(&self, function: u32) -> bool {
        self.gate.in_flight(function)
    }

    /// Registers a thread's frames as a census without migration. This
    /// models frames that exist before the first observed safepoint.
    // CEP:WHAT Records a thread snapshot.
    // CEP:WHY Publish-time residency must count pre-swap frames.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Frames carry frame_id 0 to receive model ids.
    // CEP:COST O(frames).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn register_frames(&mut self, thread: u32, frames: Vec<FrameState>) {
        let mut frames = frames;
        self.assign_ids(&mut frames);
        self.threads.insert(thread, frames);
        self.recount_all();
    }

    /// Pipeline steps 2 through 5: gate, Valid_UGB, map construction,
    /// static validation, and patch preparation. Every failure aborts
    /// before any visible state change (T1 fallback-safety discipline).
    // CEP:WHAT Runs the swap request through the pre-publication steps.
    // CEP:WHY Steps 3-5 abort cleanly; nothing is published until step 6.
    // CEP:STATUS complete
    // CEP:FAILURE Typed SwapError; the gate releases on abort.
    // CEP:ASSUMES The request describes one consistent swap.
    // CEP:COST O(|diff| + |new anchors| * |live| + |required caps|).
    // CEP:ID: PHOENIX-a08
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn request_swap(&mut self, request: SwapRequest) -> Result<SwapPlan, SwapError> {
        let old = self
            .table
            .dispatch(request.function)
            .ok_or(SwapError::UnknownFunction {
                function: request.function,
            })?;
        // Drain rule (design 6.8): swap B begins only after the previous
        // swap's retired version reached residency zero, unless the
        // request opts into chaining. A function with no retired version
        // is always drained.
        let drained = match self.retired.get(&request.function) {
            Some(&previous_old) => self.ledger.residency_of(request.function, previous_old) == 0,
            None => true,
        };
        self.gate
            .begin(request.function, drained, request.chained)?;
        let prepared = self.prepare(&request, old.version);
        match prepared {
            Ok((pending, map)) => Ok(SwapPlan {
                function: request.function,
                old_version: old.version,
                pending,
                map,
                constraint: request.constraint,
                adoption: request.adoption,
            }),
            Err(error) => {
                self.gate.end(request.function);
                Err(error)
            }
        }
    }

    /// Runs the pure pre-publication steps for one request.
    // CEP:WHAT Verifies, validates, builds the map, and prepares patches.
    // CEP:WHY Keeping these pure lets tests interleave observations
    //        between preparation and the atomic flip.
    // CEP:STATUS complete
    // CEP:FAILURE InvalidUnit, StaticValidation, or Map errors.
    // CEP:ASSUMES The request's facts come from the registry.
    // CEP:COST O(|diff| + |new anchors| * |live|).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    fn prepare(
        &self,
        request: &SwapRequest,
        old_version: u32,
    ) -> Result<(PendingPublication, MigrationMap), SwapError> {
        vortex_ugb::verify(&request.new_unit).map_err(SwapError::InvalidUnit)?;
        static_validate(&request.constraint, &request.facts)
            .map_err(SwapError::StaticValidation)?;
        let mut factory = StubFactory::default();
        let map = build_migration_map(
            request.function,
            old_version,
            request.new_version,
            &request.diff,
            &request.new_anchors,
            &mut factory,
        )
        .map_err(SwapError::Map)?;
        let pending = prepare_publication(
            request.function,
            old_version,
            request.new_version,
            request.adoption,
            &request.old_anchors,
        );
        Ok((pending, map))
    }

    /// Pipeline step 6: the atomic publication. Patch rewiring completed
    /// at preparation; the version-table flip is one atomic word, and
    /// the map becomes active with the flip (invariant 4).
    // CEP:WHAT Commits a prepared swap.
    // CEP:WHY Publication is the T1 install-atomicity pattern: the flip
    //        is one atomic word and the map activates with it.
    // CEP:STATUS complete
    // CEP:FAILURE UnknownFunction when the table entry vanished.
    // CEP:ASSUMES The plan came from request_swap on this runtime.
    // CEP:COST O(1) flip plus O(|frames|) recount.
    // CEP:ID: PHOENIX-a09
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn publish(&mut self, plan: SwapPlan) -> Result<PublicationReceipt, SwapError> {
        let SwapPlan {
            function,
            old_version,
            pending,
            map,
            constraint,
            adoption,
        } = plan;
        let previous = self
            .table
            .flip(function, pending.new_version)
            .ok_or(SwapError::UnknownFunction { function })?;
        self.ledger.register(function, old_version);
        self.maps.insert(function, map);
        self.constraints.insert(function, constraint);
        self.adoption.insert(function, adoption);
        self.retired.insert(function, old_version);
        self.gate.end(function);
        self.recount_all();
        self.reclaim_zero();
        let (epoch, _) = unpack(previous);
        Ok(PublicationReceipt {
            function,
            old_version,
            new_version: pending.new_version,
            epoch: epoch as u64 + 1,
        })
    }

    /// Pipeline steps 7 and 8: per-thread migration at a cooperative
    /// safepoint event, residency recount over all threads, and
    /// residency-gated reclamation of drained code.
    // CEP:WHAT Migrates one thread and updates the runtime model.
    // CEP:WHY Migration is per thread and cooperative; reclamation
    //        follows the recount in the same event.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; outcomes are defined per frame.
    // CEP:ASSUMES The delivered frames are the thread's stack snapshot.
    // CEP:COST O(|frames| * decision cost + |resident pairs| * |frames|).
    // CEP:ID: PHOENIX-a10
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn at_safepoint(&mut self, thread: u32, frames: Vec<FrameState>) -> MigrationReport {
        let mut frames = frames;
        self.assign_ids(&mut frames);
        let snapshot = frames.clone();
        let report = migrate_frames(&snapshot, |function| {
            let map = self.maps.get(&function)?;
            let adoption = self
                .adoption
                .get(&function)
                .copied()
                .unwrap_or(AdoptionModel::NaturalExit);
            let constraint = self.constraints.get(&function).cloned();
            Some((map, adoption, constraint))
        });
        self.apply_outcomes(&mut frames, &report);
        self.threads.insert(thread, frames);
        self.recount_all();
        self.reclaim_zero();
        report
    }

    /// Applies migration outcomes to the thread's frames.
    // CEP:WHAT Updates frame versions, anchors, and tiers.
    // CEP:WHY Re-entered frames run new code at the stub anchor; T0
    //        frames carry the materialized state for re-escalation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Outcomes reference frame ids of this snapshot.
    // CEP:COST O(|outcomes| * |frames|).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    fn apply_outcomes(&self, frames: &mut [FrameState], report: &MigrationReport) {
        for (frame_id, outcome) in &report.outcomes {
            let Some(frame) = frames.iter_mut().find(|f| f.frame_id == *frame_id) else {
                continue;
            };
            if let FrameOutcome::ReEnter { stub_id, .. } = outcome {
                if let Some(map) = self.maps.get(&frame.function) {
                    if let Some(stub) = map.stub(*stub_id) {
                        frame.version = map.new_version;
                        frame.anchor = stub.new_anchor;
                        frame.tier = stub.tier;
                    }
                }
            } else if let FrameOutcome::MaterializeT0 { .. } = outcome {
                frame.tier = Tier::T0;
                frame.version = 0;
            }
        }
    }

    /// Reclaims every retired version whose residency reached zero and
    /// frees its map (design 6.8; overrides two-quiet-epochs for
    /// swap-retired code).
    // CEP:WHAT Reclaims drained retired versions.
    // CEP:WHY Old code, metadata, and maps free at residency zero.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Residency was recounted before this call.
    // CEP:COST O(|resident pairs|).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    fn reclaim_zero(&mut self) {
        let pairs = self.ledger.resident_pairs();
        for (function, version) in pairs {
            if self.ledger.residency_of(function, version) == 0
                && self.ledger.reclaim(function, version).is_ok()
                && self.maps.get(&function).map(|m| m.old_version) == Some(version)
            {
                self.maps.remove(&function);
                self.retired.remove(&function);
                self.constraints.remove(&function);
                self.adoption.remove(&function);
            }
        }
    }

    /// Manual reclamation for deployment tooling (design 6.8).
    // CEP:WHAT Reclaims the current retired version on request.
    // CEP:WHY Tooling drives reclamation without a safepoint event.
    // CEP:STATUS complete
    // CEP:FAILURE None when the version is unknown or residency is
    //        non-zero (the ledger refuses and stays intact).
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn try_reclaim(&mut self, function: u32) -> Option<Reclaimed> {
        let version = self.retired.get(&function).copied()?;
        self.ledger.reclaim(function, version).ok()?;
        self.maps.remove(&function);
        self.retired.remove(&function);
        Some(Reclaimed { function, version })
    }

    /// Recounts residency for every registered retired version.
    // CEP:WHAT Refreshes the residency ledger.
    // CEP:WHY Publish and safepoint events both need fresh residency.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|pairs| * |frames|).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    fn recount_all(&mut self) {
        let all: Vec<FrameState> = self.threads.values().flatten().cloned().collect();
        for (function, version) in self.ledger.resident_pairs() {
            self.ledger.recount(function, version, &all);
        }
    }

    /// Assigns model frame ids to frames that carry id 0.
    // CEP:WHAT Mints frame ids.
    // CEP:WHY Outcomes and refusals reference stable frame ids.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Caller frames use id 0 to request an id.
    // CEP:COST O(frames).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    fn assign_ids(&mut self, frames: &mut [FrameState]) {
        for frame in frames.iter_mut() {
            if frame.frame_id == 0 {
                self.next_frame_id += 1;
                frame.frame_id = self.next_frame_id;
            }
        }
    }
}
