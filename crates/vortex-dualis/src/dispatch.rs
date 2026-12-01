// CEP:FILE crates/vortex-dualis/src/dispatch.rs
// CEP:WHAT Patch-slot tables (single-word target indexes) and
//        guarded-everywhere call-site dispatch for profile-dependent
//        sites (design 6.3 patch slots, 6.4 runtime treatment).
// CEP:WHY Profile-biased devirtualizations are always guarded in both
//        world modes; world-sealed targets call directly with no slot and
//        no check (invariants 2 and 3, revision notes 1 and 7).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Planning a site for a target without a slot is an error;
//        dispatching through an unknown slot is an error; guard failures
//        and fired entries produce deopt outcomes, never silent wrong
//        dispatch.
// CEP:ASSUMES Slot words are single aligned words; the model uses
//        AtomicU32 so a retarget is one portable atomic store.
// CEP:COST Guarded dispatch: one epoch load + compare per site
//        (L1-resident, 6.9); ledger consult O(log |entries|).
// CEP:EVIDENCE cargo test -p vortex-dualis
//! Guarded-everywhere dispatch and the patch-slot table.

use crate::ledger::{EntryState, EpochTable, SpeculationLedger, Treatment, WorldMode};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

/// The runtime target table indirection: slot word to target index.
/// One aligned word per mutable target (design 6.3).
#[derive(Debug, Default)]
pub struct PatchSlotTable {
    /// Slot words; mutation is a single aligned atomic store.
    slots: Vec<AtomicU32>,
    /// Mutable target to slot index.
    target_to_slot: BTreeMap<u32, u32>,
}

impl PatchSlotTable {
    /// Installs one slot per mutable target, in target order.
    // CEP:WHAT Builds the slot table from the image mutable targets.
    // CEP:WHY Slots exist only for targets the build marked mutable
    //        (open-world candidates); sealed targets get none.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Targets arrive in deterministic order.
    // CEP:COST O(|targets|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn install(targets: &[u32]) -> PatchSlotTable {
        let mut target_to_slot = BTreeMap::new();
        for (slot, target) in targets.iter().enumerate() {
            target_to_slot.insert(*target, slot as u32);
        }
        let slots = targets.iter().map(|t| AtomicU32::new(*t)).collect();
        PatchSlotTable {
            slots,
            target_to_slot,
        }
    }

    /// The slot index of a mutable target, if the build made it mutable.
    // CEP:WHAT Resolves target to slot.
    // CEP:WHY Site planning needs the slot word for guarded sites.
    // CEP:STATUS complete
    // CEP:FAILURE None for a target without a slot (sealed targets).
    // CEP:ASSUMES None.
    // CEP:COST O(log |targets|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn slot_of(&self, target: u32) -> Option<u32> {
        self.target_to_slot.get(&target).copied()
    }

    /// The current target held by a slot.
    // CEP:WHAT Reads one slot word.
    // CEP:WHY Dispatch resolves the call through this read.
    // CEP:STATUS complete
    // CEP:FAILURE None for an unknown slot index.
    // CEP:ASSUMES None.
    // CEP:COST O(1); one atomic load.
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn target_of(&self, slot: u32) -> Option<u32> {
        self.slots
            .get(slot as usize)
            .map(|w| w.load(Ordering::Acquire))
    }

    /// Retargets a slot: one aligned single-word store, portable on
    /// x86-64, ARM64, and RISC-V with no 128-bit CAS (design 6.3).
    // CEP:WHAT Atomically swaps the target held by one slot.
    // CEP:WHY Single-word mutation removes the torn-read class and the
    //        128-bit atomicity dependency (revision note 7).
    // CEP:STATUS complete
    // CEP:FAILURE Unknown slot indexes are refused.
    // CEP:ASSUMES Guarded sites observe either the old or the new word.
    // CEP:COST O(1); one atomic store.
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a14
    pub fn retarget(&self, slot: u32, new_target: u32) -> Result<(), DispatchError> {
        let Some(word) = self.slots.get(slot as usize) else {
            return Err(DispatchError::NoSuchSlot);
        };
        word.store(new_target, Ordering::Release);
        Ok(())
    }

    /// The number of slots.
    // CEP:WHAT Reports the slot count.
    // CEP:WHY Binary size accounting: one word per mutable target (6.9).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Whether the table holds no slots.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires the companion of `len`.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

/// The inline guard of a call site (design 6.2 Definitions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiteGuard {
    /// The epoch family compared at execution.
    pub family: crate::ledger::EpochFamily,
    /// The epoch captured at plan time.
    pub expected: u64,
}

/// How a site reaches its callee.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallTarget {
    /// Direct call; world-sealed targets only, no slot, no check.
    Direct(u32),
    /// Indexed call through a patch slot.
    SlotIndexed(u32),
}

/// One call site planned for dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallSite {
    /// The owning ledger entry (fired state gates the site).
    pub entry: u32,
    /// The callee path.
    pub callee: CallTarget,
    /// Inline epoch guard; None for sealed sites and ledger-gated sites.
    pub guard: Option<SiteGuard>,
}

/// Dispatch planning and execution errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchError {
    /// The target has no patch slot (the build marked it immutable).
    NoSlotForTarget,
    /// The slot index is unknown to the table.
    NoSuchSlot,
}

/// The outcome of one guarded dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchOutcome {
    /// The call proceeds to this target.
    Dispatch(u32),
    /// The inline epoch compare failed: standard deopt to T0 and
    /// recompilation queueing follow (design 6.4, 6.7).
    GuardFailed {
        /// The violated family.
        family: crate::ledger::EpochFamily,
        /// Epoch expected at the site.
        expected: u64,
        /// Epoch observed at dispatch.
        observed: u64,
    },
    /// The owning ledger entry fired: dependent code does not run;
    /// region deopt to T0 precedes any execution (invariant 2).
    LedgerFired(u32),
}

/// Plans one call site per actionable ledger entry (guarded-everywhere
/// dispatch, design 6.4).
// CEP:WHAT Derives the dispatch plan from the ledger and world mode.
// CEP:WHY Invariant 2: every site depending on a non-sealed assumption
//        carries a guard (epoch compare) or is gated by the ledger; seals
//        emit zero checks, verifiable by construction (invariant 3).
// CEP:STATUS complete
// CEP:FAILURE A non-sealed entry whose subject has no patch slot is a
//        planning error; the plan is never silently partial.
// CEP:ASSUMES Entry ids equal ledger positions.
// CEP:COST O(|entries| log |slots|).
// CEP:EVIDENCE cargo test -p vortex-dualis
// CEP:ID: DUALIS-a13
pub fn plan_dispatch_sites(
    ledger: &SpeculationLedger,
    world: WorldMode,
    epochs: &EpochTable,
    slots: &PatchSlotTable,
) -> Result<Vec<CallSite>, DispatchError> {
    let mut sites = Vec::new();
    for entry in ledger.iter() {
        if entry.state == EntryState::Fired(crate::ledger::FiredCause::RuntimeEvent) {
            continue;
        }
        if entry.is_world_sealed(world) {
            sites.push(CallSite {
                entry: entry.id,
                callee: CallTarget::Direct(entry.subject),
                guard: None,
            });
            continue;
        }
        let slot = slots
            .slot_of(entry.subject)
            .ok_or(DispatchError::NoSlotForTarget)?;
        let guard = match entry.kind.treatment() {
            Treatment::InlineGuard(family) => Some(SiteGuard {
                family,
                expected: epochs.current(family),
            }),
            Treatment::LedgerEvent => None,
        };
        sites.push(CallSite {
            entry: entry.id,
            callee: CallTarget::SlotIndexed(slot),
            guard,
        });
    }
    Ok(sites)
}

/// Executes one guarded dispatch: fired-state consult, inline epoch
/// compare, then target resolution (design 6.4 runtime treatment).
// CEP:WHAT Runs one dispatch through the guard chain.
// CEP:WHY Violations fail naturally at the compare (epoch) or at the
//        fired consult (ledger events) and route to the deopt path; no
//        event sequence can reach wrong code silently.
// CEP:STATUS complete
// CEP:FAILURE Unknown slots are errors; every violation maps to a
//        documented deopt outcome.
// CEP:ASSUMES The site came from `plan_dispatch_sites` on the same ledger.
// CEP:COST O(1) per site plus O(log |entries|) for the state consult.
// CEP:EVIDENCE cargo test -p vortex-dualis
// CEP:ID: DUALIS-a15
pub fn dispatch_call(
    site: &CallSite,
    epochs: &EpochTable,
    slots: &PatchSlotTable,
    ledger: &SpeculationLedger,
) -> Result<DispatchOutcome, DispatchError> {
    if let Some(state) = ledger.state_of(site.entry) {
        if matches!(state, EntryState::Fired(_)) {
            return Ok(DispatchOutcome::LedgerFired(site.entry));
        }
    }
    if let Some(guard) = site.guard {
        let observed = epochs.current(guard.family);
        if observed != guard.expected {
            return Ok(DispatchOutcome::GuardFailed {
                family: guard.family,
                expected: guard.expected,
                observed,
            });
        }
    }
    match site.callee {
        CallTarget::Direct(target) => Ok(DispatchOutcome::Dispatch(target)),
        CallTarget::SlotIndexed(slot) => slots
            .target_of(slot)
            .map(DispatchOutcome::Dispatch)
            .ok_or(DispatchError::NoSuchSlot),
    }
}
