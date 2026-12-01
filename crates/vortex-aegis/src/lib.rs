// CEP:FILE crates/vortex-aegis/src/lib.rs
// CEP:WHAT Check Elimination Subsystem (Aegis): fact table, proof solving,
//        speculative guards, capability leases, the proof ledger, and the
//        ET-SoN-level elimination pass that removes provably or
//        speculatively redundant checks (design.md 9516-9689).
// CEP:WHY Part IV subsystem implementation: proven checks vanish with zero
//        runtime residue, profile-absent checks collapse to one dominating
//        barrier-flagged guard, everything else stays checked, and every
//        erasure leaves a self-contained, re-derivable ledger entry.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every non-eliminable check is retained with a typed reason;
//        the pass refuses what it cannot discharge and the ledger audit
//        reports stale or unresolvable entries instead of trusting them.
// CEP:ASSUMES Graphs pass vortex-ir verification; fact producers carry
//        must- or profile-strength arguments per design 6.3; capability
//        erasures run under the lease protocol of design 6.5.
// CEP:COST O(|checks| * |facts| + |graph|) per elimination pass at T4;
//        O(|checks|) at T3 (conjunction budget 2); audit is O(|ledger|).
// CEP:EVIDENCE cargo test -p vortex-aegis
//! VORTEX Aegis: the Check Elimination Subsystem (design 6).
//!
//! The pipeline is [`eliminate::run_elimination`]: candidate checks come
//! from [`checks::CheckMap`], facts from [`facts::FactTable`], proofs from
//! [`solve`], residual guards from [`guards`], and every erasure is
//! recorded in [`ledger::EliminationLedger`]. Capability erasures ride the
//! lease/rendezvous protocol of [`lease`]. The two elimination classes and
//! their soundness invariants are design 6.4 and 6.8.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod checks;
pub mod eliminate;
pub mod facts;
pub mod guards;
pub mod lease;
pub mod ledger;
pub mod solve;

pub use checks::{build_check_node, CheckKind, CheckMap, CheckSite};
pub use eliminate::{run_elimination, ElimConfig, ElimReport, SiteOutcome};
pub use facts::{CurrentVersions, Fact, FactEntry, FactScope, FactTable, Strength};
pub use guards::{build_guard_node, fuse_member, insert_guard, Guard, GuardFamily, GuardTable,
                 Predicate};
pub use lease::{no_attenuation_violation, validate_token_word, Lease, RevocationMap,
                RevokeOutcome};
pub use ledger::{EliminationLedger, LedgerEntry};
pub use solve::{plan_speculative, solve, Proof, RetainReason, SolveOutcome, SpecPlan, Tier};
