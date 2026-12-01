// CEP:FILE crates/vortex-aegis/src/ledger.rs
// CEP:WHAT The proof ledger and verification mode (design 6.6): one
//        self-contained, declarative entry per erasure (check summary,
//        fact conjunction, scope pin), coverage counters per outcome
//        class, deterministic text serialization for code metadata, and
//        the audit that re-derives every entry and diffs.
// CEP:WHY Every erasure must stay resolvable and re-derivable for the
//        code's lifetime; unresolved or stale entries are audit failures
//        whose checks are re-expanded, never silently trusted (invariant
//        6, design 6.8).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE The audit reports every stale, mismatched, or guard-detached
//        entry as a typed AuditFailure; recording never overwrites an
//        entry and never trusts node ids for re-derivation.
// CEP:ASSUMES Entries reference node ids for addressability only; the
//        declarative re-derivation in this module mirrors the solver of
//        crate::solve and must be kept aligned with it (audit mechanism,
//        not formal verification, per design 6.6).
// CEP:COST O(1) amortized per record; O(|ledger| * |facts|) per audit;
//        O(|ledger|) for serialization.
// CEP:EVIDENCE cargo test -p vortex-aegis
//! Proof ledger, coverage counters, and verification mode (design 6.6).

use vortex_ir::{NodeId, Type};

use crate::checks::{CheckKind, CheckSite};
use crate::facts::{scope_current, CurrentVersions, Fact, FactScope, Strength};
use crate::guards::{GuardFamily, GuardTable};
use crate::lease::RevocationMap;
use crate::solve::Proof;

/// The declarative summary of one discharged check (design 6.2: a proof
/// names the check it discharges). Numeric and type operands only; node
/// operands stay addressability references in the facts.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckSummary {
    /// The check family.
    pub kind: CheckKind,
    /// Element scale driving the bounds no-overflow side condition.
    pub elem_scale: u64,
    /// Whether the access uses the non-overflowing widened form.
    pub widened_form: bool,
    /// Cast target for type checks.
    pub cast_target: Option<Type>,
    /// Capability family for capability checks.
    pub cap_family: Option<u64>,
    /// Permission mask the access requires (capability checks).
    pub cap_required: u64,
}

impl CheckSummary {
    /// Projects the declarative operands out of one check site.
    // CEP:WHAT Projects a CheckSite into its declarative summary.
    // CEP:WHY Ledger entries must be self-contained: the numeric operands
    //        join the fact conjunction in re-derivation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn of(site: &CheckSite) -> CheckSummary {
        CheckSummary {
            kind: site.kind,
            elem_scale: site.elem_scale,
            widened_form: site.widened_form,
            cast_target: site.cast_target.clone(),
            cap_family: site.cap_family,
            cap_required: site.cap_required,
        }
    }
}

/// The elimination class of one ledger entry (design 6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerClass {
    /// Proven: zero runtime residue; the conjunction implies the failure
    /// state is unreachable.
    Proven,
    /// Speculative: one dominating barrier-flagged guard remains.
    Speculative,
}

impl LedgerClass {
    /// The stable lowercase name used in serializations.
    // CEP:WHAT Maps an entry class to its serialized name.
    // CEP:WHY Ledger text is a stable post-mortem format.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn name(self) -> &'static str {
        match self {
            LedgerClass::Proven => "proven",
            LedgerClass::Speculative => "speculative",
        }
    }
}

/// One self-contained ledger entry (design 6.6): check summary, declarative
/// fact conjunction, and the scope pin (graph version + lease generation
/// set). Speculative entries additionally name the guard family they ride.
#[derive(Debug, Clone)]
pub struct LedgerEntry {
    /// Monotonic entry sequence (installation order).
    pub seq: u64,
    /// The erased check site (addressability only, never re-derivation).
    pub site: NodeId,
    /// The discharged check, declaratively.
    pub check: CheckSummary,
    /// The elimination class.
    pub class: LedgerClass,
    /// The declarative fact conjunction in derivation order.
    pub facts: Vec<(Fact, Strength)>,
    /// The scope pin: graph version, profile version, lease generations.
    pub scope: FactScope,
    /// The guard family for speculative entries.
    pub guard: Option<GuardFamily>,
}

/// Per-site outcome coverage counters (design 6.4 Retained: the counters
/// feed the tiered system's cost-benefit model).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OutcomeCounters {
    /// Sites discharged with zero runtime residue.
    pub proven: u64,
    /// Sites collapsed to one dominating guard.
    pub speculative: u64,
    /// Sites that stayed checked.
    pub retained: u64,
}

/// One audit failure (invariant 6): the entry is stale, its proof does not
/// re-derive, or its speculative guard is gone or disabled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditFailure {
    /// The scope pin is no longer current (graph version bump, profile
    /// bump, or lease poisoned/bumped): the entry's checks are re-expanded.
    StaleScope {
        /// The failing entry.
        seq: u64,
        /// The erased site.
        site: NodeId,
    },
    /// The declarative conjunction no longer proves the recorded class.
    ReDerivationMismatch {
        /// The failing entry.
        seq: u64,
        /// The erased site.
        site: NodeId,
    },
    /// A speculative entry's guard family has no enabled installed guard.
    GuardMissing {
        /// The failing entry.
        seq: u64,
        /// The erased site.
        site: NodeId,
    },
}

/// The audit result over the whole ledger (verification mode).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditReport {
    /// Number of entries audited.
    pub checked: usize,
    /// Failures in entry-sequence order.
    pub failures: Vec<AuditFailure>,
}

impl AuditReport {
    /// Whether the audit found nothing to revert.
    // CEP:WHAT Reports audit cleanliness.
    // CEP:WHY Drivers gate install on a clean audit.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn is_clean(&self) -> bool {
        self.failures.is_empty()
    }
}

/// The elimination ledger: append-only, ordered by installation sequence.
#[derive(Debug, Default)]
pub struct EliminationLedger {
    entries: Vec<LedgerEntry>,
    counters: OutcomeCounters,
    next_seq: u64,
}

impl EliminationLedger {
    /// An empty ledger.
    // CEP:WHAT Creates an empty ledger.
    // CEP:WHY Passes and tests start from an empty ledger.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn new() -> EliminationLedger {
        EliminationLedger::default()
    }

    /// Number of recorded erasures.
    // CEP:WHAT Reports the entry count.
    // CEP:WHY Tests and audits read the size.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no erasure was recorded.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// All entries in installation order.
    // CEP:WHAT Enumerates ledger entries deterministically.
    // CEP:WHY Audits and post-mortem tooling walk the ledger in order.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) to create the iterator.
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn iter(&self) -> impl Iterator<Item = &LedgerEntry> {
        self.entries.iter()
    }

    /// The coverage counters (proven, speculative, retained).
    // CEP:WHAT Reports the outcome counters.
    // CEP:WHY Design 6.4 exports per-outcome coverage for tuning.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn counters(&self) -> &OutcomeCounters {
        &self.counters
    }

    /// Records one proven erasure with its retained proof object: the
    /// declarative conjunction and scope are copied into the entry so the
    /// proof stays re-derivable after the graph moves on (design 6.6).
    // CEP:WHAT Appends one proven ledger entry.
    // CEP:WHY Every erasure must leave a self-contained proof object.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; entries are append-only.
    // CEP:ASSUMES The proof was produced by crate::solve for this site.
    // CEP:COST O(|conjunction|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    // CEP:ID: AEGIS-a18
    pub fn record_proven(&mut self, site: NodeId, check: CheckSummary, proof: &Proof) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.entries.push(LedgerEntry {
            seq,
            site,
            check,
            class: LedgerClass::Proven,
            facts: proof.facts.clone(),
            scope: proof.scope.clone(),
            guard: None,
        });
        self.counters.proven += 1;
        seq
    }

    /// Records one speculative erasure tied to its guard family: the plan's
    /// profile facts and scope are copied into the entry and the family is
    /// recorded so the audit can require an installed, enabled guard.
    // CEP:WHAT Appends one speculative ledger entry.
    // CEP:WHY Speculative erasures are only as sound as their guard; the
    //        entry pins the family the guard serves.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; entries are append-only.
    // CEP:ASSUMES The guard family is installed by the caller.
    // CEP:COST O(|facts|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    // CEP:ID: AEGIS-a19
    pub fn record_speculative(
        &mut self,
        site: NodeId,
        check: CheckSummary,
        family: GuardFamily,
        facts: Vec<(Fact, Strength)>,
        scope: FactScope,
    ) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.entries.push(LedgerEntry {
            seq,
            site,
            check,
            class: LedgerClass::Speculative,
            facts,
            scope,
            guard: Some(family),
        });
        self.counters.speculative += 1;
        seq
    }

    /// Counts one retained site: retained checks produce no ledger entry
    /// (the ledger records erasures only); they increment the coverage
    /// counter exported for tuning (design 6.4).
    // CEP:WHAT Counts one retained site.
    // CEP:WHY Coverage regressions must be observable without erasures.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn record_retained(&mut self) {
        self.counters.retained += 1;
    }

    /// Verification mode (design 6.6): re-derives every entry and diffs.
    ///
    /// Scope currency is checked against the live version state and
    /// revocation map (invariant 2); the declarative conjunction is
    /// re-derived without the graph (entries are self-contained); a
    /// speculative entry additionally requires its guard family to still
    /// have an enabled installed guard (invariant 5 linkage). Stale,
    /// mismatched, and guard-detached entries are reported, never trusted:
    /// the caller re-expands their checks (invariant 6).
    // CEP:WHAT Audits every ledger entry by re-derivation.
    // CEP:WHY Machine-checkable soundness: wrong or stale proofs must
    //        surface as typed audit failures, not silent trust.
    // CEP:STATUS complete
    // CEP:FAILURE The AuditReport lists every failure in sequence order.
    // CEP:ASSUMES The declarative re-derivation mirrors crate::solve.
    // CEP:COST O(|ledger| * |facts|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    // CEP:ID: AEGIS-a20
    pub fn audit(
        &self,
        cur: &CurrentVersions,
        leases: &RevocationMap,
        guards: &GuardTable,
    ) -> AuditReport {
        let mut failures = Vec::new();
        for entry in &self.entries {
            let stale = entry
                .facts
                .iter()
                .any(|(_, s)| !scope_current(*s, &entry.scope, cur, leases));
            if stale {
                failures.push(AuditFailure::StaleScope {
                    seq: entry.seq,
                    site: entry.site,
                });
                continue;
            }
            match entry.class {
                LedgerClass::Proven => {
                    if rederive_proven(entry).is_err() {
                        failures.push(AuditFailure::ReDerivationMismatch {
                            seq: entry.seq,
                            site: entry.site,
                        });
                    }
                }
                LedgerClass::Speculative => {
                    let installed = entry.guard.as_ref().is_some_and(|fam| {
                        guards
                            .find_family(fam)
                            .is_some_and(|g| !guards.is_disabled(g))
                    });
                    if !installed {
                        failures.push(AuditFailure::GuardMissing {
                            seq: entry.seq,
                            site: entry.site,
                        });
                    } else if !entry
                        .facts
                        .iter()
                        .any(|(_, s)| *s == Strength::Profile)
                    {
                        failures.push(AuditFailure::ReDerivationMismatch {
                            seq: entry.seq,
                            site: entry.site,
                        });
                    }
                }
            }
        }
        AuditReport {
            checked: self.entries.len(),
            failures,
        }
    }

    /// Deterministic text serialization of the whole ledger (design 6.6:
    /// the ledger is serialized with the code metadata so post-mortem
    /// tooling can audit shipped code). Entries appear in sequence order;
    /// maps and facts serialize in key order.
    // CEP:WHAT Serializes the ledger to deterministic text.
    // CEP:WHY Post-mortem tooling audits shipped code from its metadata.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; the output is pure text.
    // CEP:ASSUMES None.
    // CEP:COST O(|ledger| * |facts|).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    // CEP:ID: AEGIS-a21
    pub fn to_text(&self) -> String {
        let mut out = format!(
            "aegis-ledger v1 entries={} proven={} speculative={} retained={}\n",
            self.entries.len(),
            self.counters.proven,
            self.counters.speculative,
            self.counters.retained
        );
        for e in &self.entries {
            let facts: Vec<String> = e
                .facts
                .iter()
                .map(|(f, s)| format!("{}/{}", fact_text(f), strength_text(*s)))
                .collect();
            let pins: Vec<String> = e
                .scope
                .lease_generations
                .iter()
                .map(|(k, v)| format!("{k}:{v}"))
                .collect();
            out.push_str(&format!(
                "entry seq={} site={} class={} kind={} scale={} widened={} cast={:?} family={} required={} guard={:?} facts=[{}] scope=graph@{},profile@{},leases{{{}}}\n",
                e.seq,
                e.site.0,
                e.class.name(),
                e.check.kind.name(),
                e.check.elem_scale,
                e.check.widened_form,
                e.check.cast_target,
                e.check.cap_family.map(|f| f.to_string()).unwrap_or_else(|| "-".into()),
                e.check.cap_required,
                e.guard.as_ref().map(|g| format!("{:?}", g.kind)).unwrap_or_else(|| "-".into()),
                facts.join(", "),
                e.scope.graph_version,
                e.scope.profile_version,
                pins.join(","),
            ));
        }
        out
    }
}

/// Whether one entry's scope is current for every fact it pins.
// CEP:WHAT Checks entry-scope currency across the conjunction.
// CEP:WHY Invariant 2 applies per fact; one stale fact poisons the proof.
// CEP:STATUS complete
// CEP:FAILURE False when any fact's scope is no longer current.
// CEP:ASSUMES None.
// CEP:COST O(|facts| * pinned leases).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn entry_scope_current(
    entry: &LedgerEntry,
    cur: &CurrentVersions,
    leases: &RevocationMap,
) -> bool {
    entry
        .facts
        .iter()
        .all(|(_, s)| scope_current(*s, &entry.scope, cur, leases))
}

/// Whether a permission mask covers a requirement (subset test, mirrored
/// from the solver).
// CEP:WHAT Tests permission-mask coverage.
// CEP:WHY Capability re-derivation re-checks the mask subset relation.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn mask_covers(mask: u64, required: u64) -> bool {
    mask & required == required
}

/// The error of one failed declarative re-derivation.
// CEP:WHAT Names the re-derivation gap of one entry.
// CEP:WHY Audit failures must say which condition broke.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
type RederiveError = &'static str;

/// Re-derives one proven entry from its declarative conjunction alone
/// (design 6.6: node ids are addressability, the facts suffice). Mirrors
/// crate::solve's proven paths: bounds with length facts and the
/// no-overflow side condition, null from refinement/freshness/dominating
/// deref, type from the refined type, capability from grant + admission +
/// no-attenuation + extent.
// CEP:WHAT Re-derives one proven entry from declarative facts.
// CEP:WHY Verification mode diffs a re-derived proof against the record.
// CEP:STATUS complete
// CEP:FAILURE Err with the first broken condition, in kind order.
// CEP:ASSUMES The entry's class is Proven.
// CEP:COST O(|conjunction|).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn rederive_proven(entry: &LedgerEntry) -> Result<(), RederiveError> {
    let conj = &entry.facts;
    match entry.check.kind {
        CheckKind::Bounds => rederive_bounds(entry, conj),
        CheckKind::Null => rederive_null(conj),
        CheckKind::Type => rederive_type(entry, conj),
        CheckKind::Capability => rederive_capability(entry, conj),
    }
}

/// The must-strength range fact of a conjunction: (lo, hi) of the first
/// IvRange or ValueRange fact.
// CEP:WHAT Extracts the range fact of a conjunction.
// CEP:WHY Bounds and capability re-derivation read the index range.
// CEP:STATUS complete
// CEP:FAILURE None when no must range fact exists.
// CEP:ASSUMES None.
// CEP:COST O(|conjunction|).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn conj_range(conj: &[(Fact, Strength)]) -> Option<(i64, i64)> {
    conj.iter().find_map(|(f, s)| match (f, *s) {
        (Fact::IvRange { lo, hi, .. }, Strength::Must)
        | (Fact::ValueRange { lo, hi, .. }, Strength::Must) => Some((*lo, *hi)),
        _ => None,
    })
}

/// Re-derives the bounds proof: a non-negative must range strictly below a
/// must length (constant-length, guarded reload, or dominating check), plus
/// the no-overflow side condition unless the widened form is used.
// CEP:WHAT Re-derives a bounds conjunction.
// CEP:WHY The side condition downgrade rule must hold in the ledger too.
// CEP:STATUS complete
// CEP:FAILURE Err when the range, length, or overflow condition fails.
// CEP:ASSUMES None.
// CEP:COST O(|conjunction|).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn rederive_bounds(entry: &LedgerEntry, conj: &[(Fact, Strength)]) -> Result<(), RederiveError> {
    let (lo, hi) = conj_range(conj).ok_or("no must range fact in the conjunction")?;
    if lo < 0 {
        return Err("range reaches below zero");
    }
    let mut len = None;
    for (f, s) in conj {
        if *s != Strength::Must {
            continue;
        }
        match f {
            Fact::ConstLength {
                length, ffi_pinned, ..
            } if !*ffi_pinned => len = Some(*length),
            Fact::LengthGuarded { len0, .. } => len = Some(*len0),
            Fact::DominatingBounds { covered_hi, .. } => len = Some(*covered_hi + 1),
            _ => {}
        }
    }
    let len = len.ok_or("no must length fact in the conjunction")?;
    if hi >= len {
        return Err("index range is not below the proven length");
    }
    if !entry.check.widened_form {
        let scaled = (hi as u64)
            .checked_mul(entry.check.elem_scale)
            .and_then(|v| v.checked_add(entry.check.elem_scale));
        if scaled.is_none() {
            return Err("no-overflow side condition does not re-derive");
        }
    }
    Ok(())
}

/// Re-derives the null proof: refinement, allocation freshness, or a
/// dominating dereference fact must be present.
// CEP:WHAT Re-derives a null conjunction.
// CEP:WHY Every null discharge names one of the three must producers.
// CEP:STATUS complete
// CEP:FAILURE Err when none of the three fact forms is present.
// CEP:ASSUMES None.
// CEP:COST O(|conjunction|).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn rederive_null(conj: &[(Fact, Strength)]) -> Result<(), RederiveError> {
    let ok = conj.iter().any(|(f, s)| {
        *s == Strength::Must
            && matches!(
                f,
                Fact::RefinedNonNull { .. } | Fact::Allocated { .. } | Fact::DominatingDeref { .. }
            )
    });
    if ok {
        Ok(())
    } else {
        Err("no non-null must fact in the conjunction")
    }
}

/// Re-derives the type proof: the refined type must be a subtype of the
/// discharged cast target.
// CEP:WHAT Re-derives a type conjunction.
// CEP:WHY Cast discharge requires the target to be inhabited.
// CEP:STATUS complete
// CEP:FAILURE Err when no refined type covers the cast target.
// CEP:ASSUMES The entry carries the cast target in its check summary.
// CEP:COST O(|conjunction|).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn rederive_type(entry: &LedgerEntry, conj: &[(Fact, Strength)]) -> Result<(), RederiveError> {
    let target = entry
        .check
        .cast_target
        .as_ref()
        .ok_or("type entry without a cast target")?;
    let ok = conj.iter().any(|(f, s)| match (f, *s) {
        (Fact::RefinedType { ty, .. }, Strength::Must) => ty.is_subtype(target),
        _ => false,
    });
    if ok {
        Ok(())
    } else {
        Err("no refined type fact inhabits the cast target")
    }
}

/// Re-derives the capability proof: no-attenuation, grant and admission
/// masks covering the requirement, and the range inside the grant extent.
/// Generation and lease validity are the scope currency check's job.
// CEP:WHAT Re-derives a capability conjunction.
// CEP:WHY The per-access semantics decompose into these four conditions.
// CEP:STATUS complete
// CEP:FAILURE Err at the first broken condition.
// CEP:ASSUMES None.
// CEP:COST O(|conjunction|).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn rederive_capability(
    entry: &LedgerEntry,
    conj: &[(Fact, Strength)],
) -> Result<(), RederiveError> {
    let mut grant = None;
    let mut admission = None;
    let mut no_att = false;
    for (f, s) in conj {
        if *s != Strength::Must {
            continue;
        }
        match f {
            Fact::NoAttenuation { .. } => no_att = true,
            Fact::CapGrant {
                permissions,
                extent_lo,
                extent_hi,
                ..
            } => grant = Some((*permissions, *extent_lo, *extent_hi)),
            Fact::CapAdmission { permissions, .. } => admission = Some(*permissions),
            _ => {}
        }
    }
    if !no_att {
        return Err("no no-attenuation fact in the conjunction");
    }
    let Some((perms_g, ext_lo, ext_hi)) = grant else {
        return Err("no grant fact in the conjunction");
    };
    let Some(perms_a) = admission else {
        return Err("no admission fact in the conjunction");
    };
    if !mask_covers(perms_g, entry.check.cap_required)
        || !mask_covers(perms_a, entry.check.cap_required)
    {
        return Err("permission masks do not cover the requirement");
    }
    let (lo, hi) = conj_range(conj).ok_or("no must range fact in the conjunction")?;
    if lo < 0 || lo < ext_lo || hi > ext_hi {
        return Err("access extent leaves the grant extent");
    }
    Ok(())
}

/// The serialized name of a strength.
// CEP:WHAT Maps a strength to its serialized name.
// CEP:WHY Ledger text needs stable fact/strength spellings.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn strength_text(s: Strength) -> &'static str {
    match s {
        Strength::Must => "must",
        Strength::Profile => "profile",
    }
}

/// The serialized form of one declarative fact (design 6.6: facts are
/// recorded in declarative form). Field order is fixed per variant.
// CEP:WHAT Serializes one fact deterministically.
// CEP:WHY Self-contained entries need a stable fact spelling.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn fact_text(f: &Fact) -> String {
    match f {
        Fact::IvRange {
            var,
            lo,
            hi,
            monotone_up,
            from_iteration,
        } => format!(
            "iv_range(node={},lo={lo},hi={hi},up={monotone_up},iter={from_iteration})",
            var.0
        ),
        Fact::ValueRange { value, lo, hi } => {
            format!("value_range(node={},lo={lo},hi={hi})", value.0)
        }
        Fact::RefIdentity { a, b } => format!("ref_identity(a={},b={})", a.0, b.0),
        Fact::ConstLength {
            object,
            length,
            escaping,
            ffi_pinned,
        } => format!(
            "const_length(node={},len={length},esc={escaping},ffi={ffi_pinned})",
            object.0
        ),
        Fact::LengthGuarded { object, guard, len0 } => {
            format!("length_guarded(node={},guard={},len0={len0})", object.0, guard.0)
        }
        Fact::DominatingBounds {
            object,
            site,
            covered_hi,
        } => format!(
            "dominating_bounds(node={},site={},covered_hi={covered_hi})",
            object.0,
            site.0
        ),
        Fact::DominatingDeref { reference, site } => {
            format!("dominating_deref(node={},site={})", reference.0, site.0)
        }
        Fact::Allocated { object } => format!("allocated(node={})", object.0),
        Fact::RefinedNonNull { reference } => format!("refined_non_null(node={})", reference.0),
        Fact::RefinedType { value, ty } => format!("refined_type(node={:?},{:?})", value.0, ty),
        Fact::CapGrant {
            family,
            generations,
            permissions,
            extent_lo,
            extent_hi,
        } => format!(
            "cap_grant(family={family},gens={generations:?},perms={permissions},ext=[{extent_lo},{extent_hi}])"
        ),
        Fact::CapAdmission {
            family,
            token,
            generations,
            permissions,
        } => format!(
            "cap_admission(family={family},node={},gens={generations:?},perms={permissions})",
            token.0
        ),
        Fact::ProfileNoFailure { site, observations } => {
            format!("profile_no_failure(site={},obs={observations})", site.0)
        }
        Fact::ProfileNoMidRegionMutation { family } => {
            format!("profile_no_mid_region_mutation(family={family})")
        }
        Fact::NoAttenuation { family } => format!("no_attenuation(family={family})"),
        Fact::ProfileObservedLength {
            object,
            len0,
            observations,
        } => format!(
            "profile_observed_length(node={},len0={len0},obs={observations})",
            object.0
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// to_text serializes deterministically and entry_scope_current gates
    /// on scope currency.
    // CEP:WHAT Exercises ledger serialization and scope gating.
    // CEP:WHY The post-mortem text must be stable across runs.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    #[test]
    fn ledger_text_and_scope() {
        use crate::facts::FactScope;
        let mut ledger = EliminationLedger::new();
        ledger.record_retained();
        let proof = Proof {
            facts: vec![(
                Fact::Allocated { object: NodeId(4) },
                Strength::Must,
            )],
            scope: FactScope::default(),
        };
        let summary = CheckSummary {
            kind: CheckKind::Null,
            elem_scale: 0,
            widened_form: false,
            cast_target: None,
            cap_family: None,
            cap_required: 0,
        };
        ledger.record_proven(NodeId(7), summary, &proof);
        let text = ledger.to_text();
        assert!(text.contains("class=proven kind=null"));
        assert!(text.contains("allocated(node=4)/must"));
        let cur = CurrentVersions {
            graph_version: 0,
            profile_version: 0,
        };
        let leases = RevocationMap::new();
        let guards = GuardTable::new();
        let report = ledger.audit(&cur, &leases, &guards);
        assert!(report.is_clean());
        assert_eq!(report.checked, 1);
        assert!(entry_scope_current(&ledger.iter().next().unwrap(), &cur, &leases));
    }
}
