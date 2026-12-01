// CEP:FILE crates/vortex-phoenix/src/residency.rs
// CEP:WHAT Residency accounting over retired code, residency-gated
//        reclamation, the per-function swap gate with drain and chaining,
//        and the chained-map composition (design 6.8).
// CEP:WHY Old code stays executable for deferred and refused frames;
//        reclamation waits for residency zero, and overlapping swaps
//        serialize with drain or compose through chained maps.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Reclamation returns ResidencyNonZero instead of freeing
//        live code; the gate returns typed refusals.
// CEP:ASSUMES Residency is recounted from full frame snapshots of all
//        threads at safepoints.
// CEP:COST O(frames) per recount; O(1) gate operations.
// CEP:EVIDENCE cargo test -p vortex-phoenix
//! Residency, reclamation, swap serialization, and chaining (design 6.8).

use std::collections::{HashMap, HashSet};

use crate::anchor::{FrameDecision, MigrationMap};
use crate::frame::FrameState;
use crate::SwapError;

/// The residency triple for one retired code version (design 6.8):
/// frames executing the code, return addresses into it held by frames of
/// any region, and FFI resume slots targeting it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResidencyRecord {
    /// Frames currently executing the retired code.
    pub executing_frames: u64,
    /// Return addresses into the retired code held elsewhere.
    pub held_return_addresses: u64,
    /// FFI resume slots targeting the retired code.
    pub ffi_resume_slots: u64,
}

impl ResidencyRecord {
    /// The total residency; reclamation waits for zero.
    // CEP:WHAT Sums the residency triple.
    // CEP:WHY Reclamation and the drain rule read the total.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn residency(self) -> u64 {
        self.executing_frames + self.held_return_addresses + self.ffi_resume_slots
    }
}

/// Residency ledger over retired (function, version) pairs. Versions
/// referenced by live migration maps are pinned until residency zero
/// (design 6.8; the pin overrides version pruning).
#[derive(Debug, Default)]
pub struct ResidencyLedger {
    records: HashMap<(u32, u32), ResidencyRecord>,
    pins: HashSet<(u32, u32)>,
}

impl ResidencyLedger {
    /// Registers a retired version and pins it for its migration map.
    // CEP:WHAT Registers and pins one retired version.
    // CEP:WHY No-prune-until-residency-zero is the pinning discipline.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn register(&mut self, function: u32, version: u32) {
        self.records.entry((function, version)).or_default();
        self.pins.insert((function, version));
    }

    /// The total residency of one retired version (0 for unknown).
    // CEP:WHAT Reads one version's residency.
    // CEP:WHY The drain rule compares this against zero.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn residency_of(&self, function: u32, version: u32) -> u64 {
        self.records
            .get(&(function, version))
            .map(|r| r.residency())
            .unwrap_or(0)
    }

    /// The record of one retired version.
    // CEP:WHAT Reads the residency triple.
    // CEP:WHY Tests assert each residency component separately.
    // CEP:STATUS complete
    // CEP:FAILURE None for unregistered versions.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn record_of(&self, function: u32, version: u32) -> Option<ResidencyRecord> {
        self.records.get(&(function, version)).copied()
    }

    /// Whether the version is pinned by a live migration map.
    // CEP:WHAT Reports the pin state.
    // CEP:WHY Version pruning must respect Phoenix pins.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn is_pinned(&self, function: u32, version: u32) -> bool {
        self.pins.contains(&(function, version))
    }

    /// The registered (function, version) pairs, sorted.
    // CEP:WHAT Enumerates resident pairs.
    // CEP:WHY Recount and reclamation walk the ledger.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|records|).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn resident_pairs(&self) -> Vec<(u32, u32)> {
        let mut pairs: Vec<(u32, u32)> = self.records.keys().copied().collect();
        pairs.sort();
        pairs
    }

    /// Recomputes one retired version's residency from the frame
    /// snapshots of all threads (design 6.8: frames executing the code,
    /// return addresses into it from any region, FFI resume slots).
    // CEP:WHAT Recounts residency from a full frame snapshot.
    // CEP:WHY Residency is defined over runtime truth, not estimates.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The snapshot covers every thread the runtime knows.
    // CEP:COST O(frames * (|return_into| + |ffi_resume|)).
    // CEP:ID: PHOENIX-a06
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn recount(
        &mut self,
        function: u32,
        version: u32,
        frames: &[FrameState],
    ) -> ResidencyRecord {
        let mut record = ResidencyRecord::default();
        for frame in frames {
            if frame.function == function && frame.version == version {
                record.executing_frames += 1;
            }
            for target in &frame.return_into {
                if target.function == function && target.version == version {
                    record.held_return_addresses += 1;
                }
            }
            for slot in &frame.ffi_resume {
                if slot.function == function && slot.version == version {
                    record.ffi_resume_slots += 1;
                }
            }
        }
        self.records.insert((function, version), record);
        record
    }

    /// Reclaims one retired version's residency record and pin. Refused
    /// while residency is non-zero (design 6.8: reclamation is
    /// residency-gated).
    // CEP:WHAT Frees the residency record and pin.
    // CEP:WHY Residency zero is the reclamation gate.
    // CEP:STATUS complete
    // CEP:FAILURE ResidencyNonZero when any frame still references the code.
    // CEP:ASSUMES The caller frees the code and maps after this returns Ok.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn reclaim(&mut self, function: u32, version: u32) -> Result<u64, SwapError> {
        let residency = self.residency_of(function, version);
        if residency > 0 {
            return Err(SwapError::ResidencyNonZero {
                function,
                version,
                residency,
            });
        }
        self.records.remove(&(function, version));
        self.pins.remove(&(function, version));
        Ok(0)
    }
}

/// The per-function swap gate (design 6.8: swaps of one function
/// serialize with drain; explicit chaining is the opt-in).
#[derive(Debug, Default)]
pub struct SwapGate {
    in_flight: HashSet<u32>,
}

impl SwapGate {
    /// Begins a swap lease. The previous swap must have drained (its
    /// residency reached zero) unless the request opts into chaining.
    // CEP:WHAT Grants or refuses a swap lease.
    // CEP:WHY Swap B begins only after swap A's residency reaches zero,
    //        or through the explicit chaining opt-in.
    // CEP:STATUS complete
    // CEP:FAILURE DrainPending without drain or chaining; SwapInFlight
    //        when a lease is already held.
    // CEP:ASSUMES The caller computed drained from the ledger.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn begin(&mut self, function: u32, drained: bool, chained: bool) -> Result<(), SwapError> {
        if !drained && !chained {
            return Err(SwapError::DrainPending { function });
        }
        if self.in_flight.contains(&function) {
            return Err(SwapError::SwapInFlight { function });
        }
        self.in_flight.insert(function);
        Ok(())
    }

    /// Ends the function's swap lease.
    // CEP:WHAT Releases the lease.
    // CEP:WHY Publish and abort both release the gate.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn end(&mut self, function: u32) {
        self.in_flight.remove(&function);
    }

    /// Whether a swap lease is held.
    // CEP:WHAT Reports gate state.
    // CEP:WHY Tests observe serialization directly.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-phoenix
    pub fn in_flight(&self, function: u32) -> bool {
        self.in_flight.contains(&function)
    }
}

/// Composes a frame's decision through two chained maps (design 6.8: M_B
/// composed over M_A's remaining entries). The frame runs R_old_A; when
/// A certifies it into A_new at anchor n, A_new is B's old code, so the
/// decision continues through B; a T0 decision stays T0.
// CEP:WHAT Composes chained swap decisions for one frame.
// CEP:WHY Chaining lets swap B start before A's residency drains; the
//        frame must reach B's new code or T0 in one decision.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; untranslated anchors yield NoMappedAnchor.
// CEP:ASSUMES Both maps belong to the same function.
// CEP:COST Two decision walks.
// CEP:ID: PHOENIX-a07
// CEP:EVIDENCE cargo test -p vortex-phoenix
pub fn compose_decision(a: &MigrationMap, b: &MigrationMap, frame: &FrameState) -> FrameDecision {
    match a.decide(frame) {
        FrameDecision::MaterializeT0 { reason } => FrameDecision::MaterializeT0 { reason },
        FrameDecision::Certified { new_anchor, .. } => {
            let mut translated = frame.clone();
            translated.anchor = new_anchor;
            b.decide(&translated)
        }
    }
}
