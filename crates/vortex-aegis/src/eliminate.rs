// CEP:FILE crates/vortex-aegis/src/eliminate.rs
// CEP:WHAT The elimination pass (design 6.4): wires checks, facts, solving,
//        guards, and the graph rewrite at the ET-SoN level; proven checks
//        are erased with zero residue, profile-supported checks collapse
//        into one dominating barrier-flagged guard per family, and
//        everything the pass cannot discharge stays checked with a typed
//        reason and a coverage count.
// CEP:WHY Elimination lives at the ET-SoN level because that is where the
//        facts, the guard nodes, and the state-chain discipline live
//        (design 6.1); a wrong or unprovable rewrite is refused here
//        instead of silently skipped.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Erasure requires a rewirable state chain (typed retain
//        otherwise); fusion refuses members the guard does not
//        state-dominate; the pass verifies guard barriers and graph
//        validity afterwards and reports both in the ElimReport.
// CEP:ASSUMES Graphs pass vortex-ir verification before the pass; the
//        caller provides the front end's capability-mutation annotations.
// CEP:COST O(|checks| * |facts| + |checks| * |N|) per pass (consumer
//        sweeps dominate); tier budgets bound the conjunction length.
// CEP:EVIDENCE cargo test -p vortex-aegis
//! The ET-SoN elimination pass wiring checks, facts, solving, and guards.

use std::collections::BTreeSet;

use vortex_ir::{NodeId, VerifyError};

use crate::checks::{neutralize_carrier, CheckKind, CheckMap, CheckSite};
use crate::facts::{CurrentVersions, Fact, FactScope, FactTable, Strength};
use crate::guards::{
    build_guard_node, fuse_member, insert_guard, repoint_state_consumers, state_consumers,
    state_reaches, verify_guard_barriers, Guard, GuardFamily, GuardTable,
};
use crate::lease::{no_attenuation_violation, CapMutations, RevocationMap};
use crate::ledger::{CheckSummary, EliminationLedger};
use crate::solve::{solve, RetainReason, SolveCtx, SolveOutcome, SpecPlan, Tier};

/// The pass policy: tier class, speculation threshold, audit mode, and the
/// capability-lease registration switch with the code ranges to register.
#[derive(Debug, Clone)]
pub struct ElimConfig {
    /// Tier policy: class 1 at T3 (conjunction budget two), class 2 at T4.
    pub tier: Tier,
    /// Minimum profile observations before speculation.
    pub min_obs: u64,
    /// Audit mode: structural dominance was verified at proof time and the
    /// solver skips its own state-chain walks.
    pub audit_mode: bool,
    /// Whether the pass registers leases for capability families with
    /// grant facts (design 6.5 item 1). High-frequency revocation
    /// workloads leave this off; their checks stay or downgrade to
    /// generation+permission guards.
    pub lease_capability: bool,
    /// Code ranges registered with new leases (inclusive pc intervals).
    pub code_ranges: Vec<(u64, u64)>,
}

impl ElimConfig {
    /// The T4 default policy: full conjunction solving, speculation above
    /// 1000 observations, audit mode on, lease registration on.
    // CEP:WHAT Builds the default T4 pass policy.
    // CEP:WHY Callers need one canonical policy to start from.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-aegis
    pub fn t4() -> ElimConfig {
        ElimConfig {
            tier: Tier::T4,
            min_obs: 1000,
            audit_mode: false,
            lease_capability: true,
            code_ranges: Vec::new(),
        }
    }
}

/// The outcome the pass produced for one candidate site.
#[derive(Debug, Clone, PartialEq)]
pub enum SiteOutcome {
    /// Erased with zero runtime residue; a proof object entered the ledger.
    Proven,
    /// Collapsed into one dominating barrier-flagged guard (`fused` reports
    /// whether an existing family guard absorbed the site).
    Speculative {
        /// True when an existing family guard absorbed the site.
        fused: bool,
        /// The guard carrier node.
        guard: NodeId,
    },
    /// The check stays; the reason is typed.
    Retained(RetainReason),
}

/// The pass report: per-site outcomes in ascending node-id order, coverage
/// counts, and the post-rewrite verification verdicts.
#[derive(Debug)]
pub struct ElimReport {
    /// One outcome per candidate site, ascending node-id order.
    pub outcomes: Vec<(NodeId, CheckKind, SiteOutcome)>,
    /// Proven erasures.
    pub proven: usize,
    /// Speculative erasures (inserted and fused guards).
    pub speculative: usize,
    /// Sites that stayed checked.
    pub retained: usize,
    /// Whether every installed guard still state-dominates its protected
    /// accesses after the rewrite (the barrier-flag contract, AEGIS-a16).
    pub barriers_ok: bool,
    /// Whether the rewritten graph still passes vortex-ir verification.
    pub graph_ok: bool,
}

/// Runs the elimination pass over one graph (design 6.4).
///
/// Order of operations: capability lease preparation (no-attenuation scan,
/// lease registration per policy), candidate filtering (invariant 4), one
/// solver dispatch per candidate with an immediate rewrite of its outcome,
/// then barrier and graph verification. Every candidate gets exactly one
/// outcome; the ledger records every erasure and counts every retention.
// CEP:WHAT Runs the full elimination pipeline over one graph.
// CEP:WHY One pass owns the wiring of checks, facts, solving, guards, and
//        the rewrite so the soundness rules apply in one place.
// CEP:STATUS complete
// CEP:FAILURE Retained outcomes are typed; the report carries the barrier
//        and graph verification verdicts.
// CEP:ASSUMES mutations holds the front end's capability annotations.
// CEP:COST O(|checks| * (|facts| + |N|)).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a22
#[allow(clippy::too_many_arguments)]
pub fn run_elimination(
    graph: &mut vortex_ir::Graph,
    checks: &mut CheckMap,
    facts: &mut FactTable,
    leases: &mut RevocationMap,
    guards: &mut GuardTable,
    ledger: &mut EliminationLedger,
    mutations: &CapMutations,
    cur: CurrentVersions,
    cfg: &ElimConfig,
) -> ElimReport {
    prepare_capability_leases(graph, checks, facts, leases, mutations, cur, cfg);
    let (cands, excluded) = checks.candidates();
    let mut outcomes = Vec::new();
    let mut proven = 0usize;
    let mut speculative = 0usize;
    let mut retained = 0usize;
    for site in &excluded {
        let kind = checks
            .site(*site)
            .map(|s| s.kind)
            .unwrap_or(CheckKind::Null);
        let reason = if checks.site(*site).is_some_and(|s| s.call_tainted) {
            RetainReason::CallTainted
        } else {
            RetainReason::SideEffectBearing
        };
        ledger.record_retained();
        retained += 1;
        outcomes.push((*site, kind, SiteOutcome::Retained(reason)));
    }
    for (site, site_info) in cands {
        let outcome = {
            let ctx = SolveCtx {
                graph,
                facts,
                leases,
                guards,
                cur,
                tier: cfg.tier,
                min_obs: cfg.min_obs,
                audit_mode: cfg.audit_mode,
            };
            solve(site, &site_info, &ctx)
        };
        match outcome {
            SolveOutcome::Proven(proof) => {
                if erase_proven(graph, checks, site, &site_info).is_some() {
                    ledger.record_proven(site, CheckSummary::of(&site_info), &proof);
                    proven += 1;
                    outcomes.push((site, site_info.kind, SiteOutcome::Proven));
                } else {
                    ledger.record_retained();
                    retained += 1;
                    outcomes.push((
                        site,
                        site_info.kind,
                        SiteOutcome::Retained(RetainReason::ChainUnwired),
                    ));
                }
            }
            SolveOutcome::Speculative(plan) => {
                match apply_speculative(graph, checks, guards, ledger, site, &site_info, plan, cfg)
                {
                    Some((fused, guard)) => {
                        speculative += 1;
                        outcomes.push((
                            site,
                            site_info.kind,
                            SiteOutcome::Speculative { fused, guard },
                        ));
                    }
                    None => {
                        ledger.record_retained();
                        retained += 1;
                        outcomes.push((
                            site,
                            site_info.kind,
                            SiteOutcome::Retained(RetainReason::DominanceMissing),
                        ));
                    }
                }
            }
            SolveOutcome::Retained(reason) => {
                ledger.record_retained();
                retained += 1;
                outcomes.push((site, site_info.kind, SiteOutcome::Retained(reason)));
            }
        }
    }
    let barriers_ok = verify_guard_barriers(graph, guards).is_ok();
    let graph_ok = vortex_ir::verify(graph).is_ok();
    ElimReport {
        outcomes,
        proven,
        speculative,
        retained,
        barriers_ok,
        graph_ok,
    }
}

/// Erases one proven check: rewires the site's state consumers to its
/// producer, detaches the annotation, and neutralizes the carrier. Returns
/// None when the site consumes no state token on its region class, in
/// which case the effect chain cannot be rewound soundly and the check
/// stays.
// CEP:WHAT Rewinds the effect chain past one erased check.
// CEP:WHY Proven erasure must leave zero residue and a valid state chain.
// CEP:STATUS complete
// CEP:FAILURE None when the carrier has no state edge on its region.
// CEP:ASSUMES The annotation belongs to a carrier of the AEGIS-a01 shape.
// CEP:COST O(|N|) for the consumer sweep.
// CEP:EVIDENCE cargo test -p vortex-aegis
fn erase_proven(
    graph: &mut vortex_ir::Graph,
    checks: &mut CheckMap,
    site: NodeId,
    site_info: &CheckSite,
) -> Option<Vec<NodeId>> {
    let region = site_info.region;
    let producer = graph
        .node(site)?
        .state
        .iter()
        .find(|(r, _)| *r == region)
        .map(|(_, p)| *p)?;
    let consumers = state_consumers(graph, site, region);
    repoint_state_consumers(graph, &consumers, region, site, producer);
    checks.detach(site);
    neutralize_carrier(graph, site);
    Some(consumers)
}

/// Applies one speculative plan: fuses into the family guard when the plan
/// names one and the guard state-dominates the site (refusal keeps the
/// check), or inserts a dominating barrier-flagged guard at the site's
/// chain position. Peeled plans keep the site's own check as the
/// first-iteration check and place the guard after it for the steady
/// state. Returns (fused, guard node) or None on fusion refusal.
// CEP:WHAT Applies one speculative guard plan to the graph.
// CEP:WHY Guards must take over the site's chain position, not float.
// CEP:STATUS complete
// CEP:FAILURE None when fusion containment fails; the member stays checked.
// CEP:ASSUMES The plan was produced for this site by crate::solve.
// CEP:COST O(|N|) per insertion or fusion.
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a29
#[allow(clippy::too_many_arguments)]
fn apply_speculative(
    graph: &mut vortex_ir::Graph,
    checks: &mut CheckMap,
    guards: &mut GuardTable,
    ledger: &mut EliminationLedger,
    site: NodeId,
    site_info: &CheckSite,
    plan: SpecPlan,
    cfg: &ElimConfig,
) -> Option<(bool, NodeId)> {
    let region = site_info.region;
    match plan {
        SpecPlan::Fuse {
            guard,
            facts,
            scope,
        } => {
            if !state_reaches(graph, guard, site, region) {
                return None;
            }
            let members = fuse_member(graph, checks, guard, site, region)?;
            let family = guard_family_of(site_info)?;
            ledger.record_speculative(site, CheckSummary::of(site_info), family, facts, scope);
            guards.add_protected(guard, members);
            Some((true, guard))
        }
        SpecPlan::Insert {
            family,
            predicate,
            peel,
            facts,
            scope,
        } => {
            let (guard, consumers) = if peel {
                // The check stays as the peeled first-iteration check; the
                // guard consumes its token and covers the steady state.
                let consumers = state_consumers(graph, site, region);
                let guard = graph.insert(build_guard_node(&predicate, region, site));
                repoint_state_consumers(graph, &consumers, region, site, guard);
                (guard, consumers)
            } else {
                let (guard, consumers) =
                    insert_guard(graph, checks, site, region, &predicate, true);
                (guard, consumers)
            };
            guards.insert(Guard {
                node: guard,
                family,
                predicate,
                barrier: true,
                protected: consumers,
                failures: 0,
                disabled: false,
                last_failure: None,
            });
            ledger.record_speculative(site, CheckSummary::of(site_info), family, facts, scope);
            let _ = &cfg.code_ranges;
            Some((false, guard))
        }
    }
}

/// Prepares the capability side before solving (design 6.5 items 1 and 3):
/// runs the static no-attenuation scan per candidate family and records the
/// must-strength fact when the region is clean, and registers the family's
/// lease from its grant facts when the policy leases capabilities. Families
/// that fail the precondition get no fact, so their proofs cannot apply.
// CEP:WHAT Prepares leases and no-attenuation facts for capability sites.
// CEP:WHY Lease totality (invariant 3) starts before the first proof: the
//        lease and the static precondition are its named producers.
// CEP:STATUS complete
// CEP:FAILURE Families in violation get no NoAttenuation fact; the solver
//        retains their checks (AttenuationPresent).
// CEP:ASSUMES mutations annotates every capability-mutating node.
// CEP:COST O(|checks| * (|N| + family depth)).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a23
pub fn prepare_capability_leases(
    graph: &vortex_ir::Graph,
    checks: &CheckMap,
    facts: &mut FactTable,
    leases: &mut RevocationMap,
    mutations: &CapMutations,
    cur: CurrentVersions,
    cfg: &ElimConfig,
) {
    let families: BTreeSet<u64> = checks
        .candidates()
        .0
        .iter()
        .filter(|(_, s)| s.kind == CheckKind::Capability && s.cap_family.is_some())
        .map(|(_, s)| s.cap_family.unwrap())
        .collect();
    let region_nodes: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    for family in families {
        if no_attenuation_violation(&region_nodes, mutations, family, leases) {
            continue;
        }
        facts.add(
            Fact::NoAttenuation { family },
            Strength::Must,
            FactScope {
                graph_version: cur.graph_version,
                profile_version: cur.profile_version,
                lease_generations: Default::default(),
            },
        );
        if !cfg.lease_capability || leases.lease_covering(family).is_some() {
            continue;
        }
        let mut generations: Vec<u64> = Vec::new();
        for entry in facts.facts_for_family(family) {
            if entry.strength != Strength::Must {
                continue;
            }
            if let Fact::CapGrant { generations: g, .. } = &entry.fact {
                generations = g.clone();
            }
        }
        if generations.is_empty() {
            continue;
        }
        leases.register_lease(family, generations, cfg.code_ranges.clone());
    }
}

/// Converts one vortex-ir verification error into its report-facing fact.
// CEP:WHAT Reports whether a verification error exists.
// CEP:WHY The ElimReport carries the graph verdict, not the error detail.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
pub fn report_verify_error(err: &VerifyError) -> String {
    format!("{err:?}")
}

/// The guard family of one check site (the solver's family rule, exposed
/// for the pass and the ledger).
// CEP:WHAT Derives the fusion family of one site.
// CEP:WHY Fusion, insertion, and ledger entries must agree on families.
// CEP:STATUS complete
// CEP:FAILURE None for sites without an object operand.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
pub fn guard_family_of(site_info: &CheckSite) -> Option<GuardFamily> {
    crate::solve::guard_family_of(site_info)
}
