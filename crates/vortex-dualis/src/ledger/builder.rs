// CEP:FILE crates/vortex-dualis/src/ledger/builder.rs
// CEP:WHAT Build-time ledger construction: the emitter-facing assumption
//        input, the construction-error taxonomy, and the LedgerBuilder
//        with registry-closure enforcement (design 6.4).
// CEP:WHY Invariant 1 is a construction rule: assumptions outside the
//        closed registry K are refused here, at build time, so no ledger
//        entry can exist without a defined runtime treatment.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Registration of an assumption outside K is a build error;
//        an empty or inverted dependent range is a build error.
// CEP:ASSUMES Entry ids equal their insertion-order index in `entries`.
// CEP:COST Registration O(ranges); freeze O(|entries| log |entries|).
// CEP:EVIDENCE cargo test -p vortex-dualis
//! Ledger builder: build-time entry construction with closure checks.

use crate::ledger::{CodeRange, EntryState, KindRegistry, LedgerEntry, SpeculationLedger};

/// One build-time assumption supplied by the AOT compiler emitter.
#[derive(Debug, Clone)]
pub struct Assumption {
    /// Registry key; must resolve through [`KindRegistry`].
    pub kind_key: u16,
    /// Subject the predicate talks about.
    pub subject: u32,
    /// True when the assumption came from PGO training data.
    pub profile_biased: bool,
    /// Optional predicate payload (for example the expected field value).
    pub payload: Option<u64>,
    /// Dependent code ranges R(e).
    pub ranges: Vec<CodeRange>,
}

/// Build-time ledger construction errors (design 6.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerBuildError {
    /// The emitter supplied a kind key outside the closed registry K
    /// (invariant 1: unregistered assumption is a build error).
    UnregisteredAssumption {
        /// The key that has no registry entry.
        key: u16,
    },
    /// Sealing was requested for a profile-biased entry (revision note 1).
    ProfileBiasedSeal,
    /// A dependent range is empty or inverted.
    InvalidRange,
}

/// Build-time ledger constructor with registry-closure enforcement.
#[derive(Debug, Clone)]
pub struct LedgerBuilder {
    registry: KindRegistry,
    entries: Vec<LedgerEntry>,
}

impl Default for LedgerBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl LedgerBuilder {
    /// Starts a builder over the complete closed registry.
    // CEP:WHAT Constructs an empty ledger builder.
    // CEP:WHY Emitters start from the closed registry; no other starting
    //        point exists, so closure cannot be bypassed.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn new() -> LedgerBuilder {
        LedgerBuilder {
            registry: KindRegistry::complete(),
            entries: Vec::new(),
        }
    }

    /// Adds one assumption; the kind key must resolve in the closed
    /// registry K, all ranges must be non-empty, and ids are sequential.
    // CEP:WHAT Validates and appends one ledger entry.
    // CEP:WHY Invariant 1 is a construction rule: the AOT compiler refuses
    //        assumptions outside K here, at build time.
    // CEP:STATUS complete
    // CEP:FAILURE `UnregisteredAssumption` for a key outside K,
    //        `InvalidRange` for an empty or inverted range.
    // CEP:ASSUMES The emitter derives kind keys from the design 6.4 table.
    // CEP:COST O(ranges).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a04
    pub fn add(&mut self, assumption: Assumption) -> Result<u32, LedgerBuildError> {
        let Some(kind) = self.registry.kind_of(assumption.kind_key) else {
            return Err(LedgerBuildError::UnregisteredAssumption {
                key: assumption.kind_key,
            });
        };
        for range in &assumption.ranges {
            if range.start >= range.end {
                return Err(LedgerBuildError::InvalidRange);
            }
        }
        let id = self.entries.len() as u32;
        self.entries.push(LedgerEntry {
            id,
            kind,
            subject: assumption.subject,
            profile_biased: assumption.profile_biased,
            payload: assumption.payload,
            ranges: assumption.ranges,
            state: EntryState::Active,
        });
        Ok(id)
    }

    /// Freezes the ledger and builds its per-kind index.
    // CEP:WHAT Finishes construction.
    // CEP:WHY The index exists from build time so the first runtime event
    //        already consults O(dependents).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; ids are sequential by construction.
    // CEP:ASSUMES None.
    // CEP:COST O(|entries| log |entries|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn build(self) -> SpeculationLedger {
        self.build_result()
            .expect("builder-produced ids are sequential; construction cannot fail")
    }

    /// The checked form of `build` for callers that prefer errors.
    // CEP:WHAT Finishes construction with an explicit error path.
    // CEP:WHY The image loader path reuses the checked constructor.
    // CEP:STATUS complete
    // CEP:FAILURE Duplicate ids or index failures surface as errors.
    // CEP:ASSUMES None.
    // CEP:COST O(|entries| log |entries|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    pub fn build_result(self) -> Result<SpeculationLedger, LedgerBuildError> {
        SpeculationLedger::from_entries(self.entries)
    }
}
