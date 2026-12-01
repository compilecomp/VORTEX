// CEP:FILE crates/vortex-aegis/src/solve.rs
// CEP:WHAT The proof discipline (design 6.4): per-kind elimination
//        conditions over the fact table, the no-overflow side conditions,
//        the tier restriction (class 1 at T3, class 2 at T4), and the
//        speculative planning of guards (fusion, widening, peeling,
//        guarded length-reload, unleased generation+permission guards).
// CEP:WHY A wrong proof erases a check that can fail; every condition here
//        is the soundness contract, so each one is explicit and testable.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every non-eliminable site returns a typed RetainReason;
//        unprovable side conditions downgrade the class, never skip them.
// CEP:ASSUMES Graphs pass Valid_IR; facts are current for their scopes.
// CEP:COST O(|facts|) per site; O(region) per dominance walk.
// CEP:EVIDENCE cargo test -p vortex-aegis
//! Proof solving: proven conditions, speculative planning, retain reasons.

use vortex_ir::NodeId;

use crate::checks::CheckKind;
use crate::checks::CheckSite;
use crate::facts::{CurrentVersions, Fact, FactScope, FactTable, Strength};
use crate::guards::{FamilyKind, GuardFamily, Predicate};
use crate::lease::RevocationMap;

/// Compilation tier selecting the elimination class budget (design
/// Constraints: class 1 at T3, class 2 at T4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// T3: per-region hoisting/fusion; proven conjunctions of at most two
    /// facts.
    T3,
    /// T4: full conjunction solving over the fact lattice.
    T4,
}

/// One declarative, self-contained proof: the fact conjunction plus the
/// scope it was proven under (design 6.2 Definitions; 6.6).
#[derive(Debug, Clone)]
pub struct Proof {
    /// The conjunction, in derivation order.
    pub facts: Vec<(Fact, Strength)>,
    /// The scope pinning the proof.
    pub scope: FactScope,
}

/// The speculative plan for one site: fuse into an existing guard or insert
/// one, with the facts the plan rests on.
#[derive(Debug, Clone)]
pub enum SpecPlan {
    /// An enabled guard for the same family already exists; the driver
    /// re-verifies state-chain containment before fusing.
    Fuse {
        /// The existing guard node.
        guard: NodeId,
        /// The facts backing the speculative claim.
        facts: Vec<(Fact, Strength)>,
        /// The scope pinning the claim.
        scope: FactScope,
    },
    /// Insert one dominating barrier-flagged guard. When `peel` is set the
    /// site's own check stays as the peeled first-iteration check and the
    /// guard covers the steady state (iteration >= 1).
    Insert {
        /// The guard family.
        family: GuardFamily,
        /// The guard predicate.
        predicate: Predicate,
        /// First-iteration peeling requested.
        peel: bool,
        /// The facts backing the speculative claim.
        facts: Vec<(Fact, Strength)>,
        /// The scope pinning the claim.
        scope: FactScope,
    },
}

/// Why a site stays checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetainReason {
    /// Language-defined hook or observable evaluation (invariant 4).
    SideEffectBearing,
    /// Mod/ref taint may deliver family tokens into the site.
    CallTainted,
    /// No fact conjunction reaches the site.
    NoFacts,
    /// A fact's scope is no longer current (invariant 2).
    ScopeInvalid,
    /// The index range leaves no room below the length.
    RangeNotBelowLength,
    /// Element-scale overflow cannot be excluded and the access is not
    /// widened; the class downgrades (design Constraints).
    OverflowUnprovable,
    /// The length fact is missing or FFI-pinned.
    LengthUnknown,
    /// The dominating relation required by the fact is absent.
    DominanceMissing,
    /// The conjunction exceeds the T3 hoisting budget.
    TierRestriction,
    /// No lease covers the capability family (checks stay per 6.5.4).
    NotLeased,
    /// The carrier consumes no state token on its region class; the effect
    /// chain cannot be rewound soundly.
    ChainUnwired,
    /// The covering lease, grant, or admission names a generation set that
    /// no longer includes the lease's current generation.
    NoGrant,
    /// The covering lease was poisoned by a rendezvous revocation.
    LeasePoisoned,
    /// No entry admission validated the site's token.
    NoAdmission,
    /// The grant or admission does not cover the required permissions.
    PermissionsInsufficient,
    /// The access offset range exceeds the grant extent.
    ExtentExceeded,
    /// The static no-attenuation precondition fails for the region.
    AttenuationPresent,
    /// The family guard was disabled by a recorded failure (invariant 5).
    GuardDisabled,
    /// Profile does not support speculation at this site.
    ProfileUnsupported,
}

/// The outcome of solving one check site.
#[derive(Debug, Clone)]
pub enum SolveOutcome {
    /// The check is discharged with zero runtime residue.
    Proven(Proof),
    /// One dominating barrier-flagged guard replaces the check.
    Speculative(SpecPlan),
    /// The check stays.
    Retained(RetainReason),
}

/// Everything the solver reads: the graph, the fact table, the lease state,
/// the guard table, current versions, and the tier policy.
pub struct SolveCtx<'a> {
    /// The ET-SoN graph under elimination.
    pub graph: &'a vortex_ir::Graph,
    /// The fact table.
    pub facts: &'a FactTable,
    /// The revocation map.
    pub leases: &'a RevocationMap,
    /// The guards already installed.
    pub guards: &'a crate::guards::GuardTable,
    /// Current DICE version state.
    pub cur: CurrentVersions,
    /// Tier policy.
    pub tier: Tier,
    /// Minimum profile observations for speculation.
    pub min_obs: u64,
    /// Audit mode: structural dominance was verified against the pinned
    /// graph version at proof time; re-derivation re-checks arithmetic and
    /// scope against the declarative facts alone.
    pub audit_mode: bool,
}

/// Whether a conjunction is allowed at the tier (T3 hoisting budget: two
/// facts; T4: unlimited).
// CEP:WHAT Enforces the per-tier conjunction budget.
// CEP:WHY Design 6.9: class 1 at T3, class 2 at T4.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn tier_allows(tier: Tier, conj_len: usize) -> bool {
    match tier {
        Tier::T3 => conj_len <= 2,
        Tier::T4 => true,
    }
}

/// Solves one check site (design 6.4).
///
/// Dispatches by kind after the invariant-4 and taint filters; every path
/// returns exactly one outcome.
// CEP:WHAT Dispatches one site to its kind solver.
// CEP:WHY One entry point keeps the invariant-4 filter ahead of all proofs.
// CEP:STATUS complete
// CEP:FAILURE Typed outcome for every site; no silent skip.
// CEP:ASSUMES site_info describes a carrier node present in the graph.
// CEP:COST O(|facts| + |region|).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a07
pub fn solve(site: NodeId, site_info: &CheckSite, ctx: &SolveCtx) -> SolveOutcome {
    if !site_info.builtin {
        return SolveOutcome::Retained(RetainReason::SideEffectBearing);
    }
    if site_info.call_tainted {
        return SolveOutcome::Retained(RetainReason::CallTainted);
    }
    match site_info.kind {
        CheckKind::Bounds => solve_bounds(site, site_info, ctx),
        CheckKind::Null => solve_null(site, site_info, ctx),
        CheckKind::Type => solve_type(site_info, ctx),
        CheckKind::Capability => solve_capability(site, site_info, ctx),
    }
}

/// The range-fact projection the solvers read: the inclusive (lo, hi)
/// bounds, the fact pair, proved monotonicity, and the first covered
/// iteration.
type RangeFact = (i64, i64, (Fact, Strength), bool, u64);

/// Collects the current must-strength range fact of one index operand.
// CEP:WHAT Finds the current must range fact of an index.
// CEP:WHY Bounds and capability extent conditions read the index range.
// CEP:STATUS complete
// CEP:FAILURE None when no current must range exists.
// CEP:ASSUMES None.
// CEP:COST O(|facts|).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn index_range(index: NodeId, ctx: &SolveCtx) -> Option<RangeFact> {
    for entry in ctx.facts.facts_for(index) {
        let current =
            crate::facts::scope_current(entry.strength, &entry.scope, &ctx.cur, ctx.leases);
        if !current {
            continue;
        }
        match (&entry.fact, entry.strength) {
            (
                Fact::IvRange {
                    var,
                    lo,
                    hi,
                    monotone_up,
                    from_iteration,
                },
                Strength::Must,
            ) if *var == index => {
                return Some((
                    *lo,
                    *hi,
                    (entry.fact.clone(), entry.strength),
                    *monotone_up,
                    *from_iteration,
                ));
            }
            (Fact::ValueRange { value, lo, hi }, Strength::Must) if *value == index => {
                return Some((*lo, *hi, (entry.fact.clone(), entry.strength), false, 0));
            }
            _ => {
                // Only range facts bound the index here.
            }
        }
    }
    None
}

/// Solves one bounds check (design 6.4 Proven bounds; Speculative fusion,
/// widening, peeling, guarded length-reload).
// CEP:WHAT Applies the bounds elimination conditions and spec planning.
// CEP:WHY Bounds is the flagship family: IV ranges plus length facts plus
//        the no-overflow side condition, downgrading on any gap.
// CEP:STATUS complete
// CEP:FAILURE Typed retain reasons for every gap; overflow downgrade only.
// CEP:ASSUMES The index operand exists when the site carries one.
// CEP:COST O(|facts| + |region|).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a08
pub fn solve_bounds(site: NodeId, site_info: &CheckSite, ctx: &SolveCtx) -> SolveOutcome {
    let Some(index) = site_info.index else {
        return SolveOutcome::Retained(RetainReason::NoFacts);
    };
    if let Some((lo, hi, range_fact, _monotone, from_iter)) = index_range(index, ctx) {
        if lo < 0 {
            return SolveOutcome::Retained(RetainReason::RangeNotBelowLength);
        }
        if let Some(outcome) = proven_bounds(site, site_info, ctx, hi, &range_fact) {
            return outcome;
        }
        // Overflow unprovable downgrades the class (design Constraints);
        // the retained fallback names the downgrade reason.
        if let Some(plan) = plan_speculative(site, site_info, ctx, from_iter) {
            return SolveOutcome::Speculative(plan);
        }
        return SolveOutcome::Retained(RetainReason::OverflowUnprovable);
    }
    match plan_speculative(site, site_info, ctx, 0) {
        Some(plan) => SolveOutcome::Speculative(plan),
        None => SolveOutcome::Retained(RetainReason::NoFacts),
    }
}

/// The proven bounds paths: constant length, guarded length-reload, or a
/// dominating earlier check on the same value number. Returns None when no
/// path applies (the caller downgrades).
// CEP:WHAT Derives the proven bounds conjunction.
// CEP:WHY The three length fact paths are the only must-backed routes.
// CEP:STATUS complete
// CEP:FAILURE None when a path fails; the caller handles the downgrade.
// CEP:ASSUMES The range fact is current and non-negative.
// CEP:COST O(|facts| + |region|).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a32
fn proven_bounds(
    site: NodeId,
    site_info: &CheckSite,
    ctx: &SolveCtx,
    hi: i64,
    range_fact: &(Fact, Strength),
) -> Option<SolveOutcome> {
    let mut len_path: Option<(i64, Vec<(Fact, Strength)>)> = None;
    for entry in ctx.facts.facts_for(site_info.object) {
        let current =
            crate::facts::scope_current(entry.strength, &entry.scope, &ctx.cur, ctx.leases);
        if !current || entry.strength != Strength::Must {
            continue;
        }
        match &entry.fact {
            Fact::ConstLength {
                object,
                length,
                ffi_pinned,
                ..
            } if *object == site_info.object && !*ffi_pinned => {
                len_path = Some((
                    *length,
                    vec![range_fact.clone(), (entry.fact.clone(), entry.strength)],
                ));
            }
            Fact::LengthGuarded {
                object,
                guard,
                len0,
            } if *object == site_info.object => {
                let dominated = ctx.audit_mode
                    || crate::guards::state_reaches(ctx.graph, *guard, site, site_info.region);
                if dominated {
                    len_path = Some((
                        *len0,
                        vec![range_fact.clone(), (entry.fact.clone(), entry.strength)],
                    ));
                }
            }
            Fact::DominatingBounds {
                object,
                site: dom_site,
                covered_hi,
            } if *object == site_info.object => {
                let same_vn = ctx.facts.facts_for(site_info.object).iter().any(|e| {
                    matches!(&e.fact,
                        Fact::RefIdentity { a, b }
                        if (*a == site_info.object && *b == *object)
                            || (*b == site_info.object && *a == *object))
                }) || *object == site_info.object;
                let dominated = ctx.audit_mode
                    || crate::guards::state_reaches(ctx.graph, *dom_site, site, site_info.region);
                if same_vn && dominated && hi <= *covered_hi {
                    let conj = vec![
                        range_fact.clone(),
                        (entry.fact.clone(), entry.strength),
                        (
                            Fact::RefIdentity {
                                a: site_info.object,
                                b: *object,
                            },
                            Strength::Must,
                        ),
                    ];
                    len_path = Some((*covered_hi + 1, conj));
                }
            }
            _ => {
                // Other fact kinds provide no length path.
            }
        }
    }
    let (len, conj) = len_path?;
    if hi >= len {
        return Some(SolveOutcome::Retained(RetainReason::RangeNotBelowLength));
    }
    if !tier_allows(ctx.tier, conj.len()) {
        return None;
    }
    if !site_info.widened_form {
        let scaled = (hi as u64).checked_mul(site_info.elem_scale);
        let ok = scaled.is_some_and(|v| v.checked_add(site_info.elem_scale).is_some());
        if !ok {
            return None;
        }
    }
    let scope = FactScope {
        graph_version: ctx.cur.graph_version,
        profile_version: ctx.cur.profile_version,
        lease_generations: Default::default(),
    };
    Some(SolveOutcome::Proven(Proof { facts: conj, scope }))
}

/// Solves one null check (design 6.4 Proven null).
// CEP:WHAT Applies the null elimination conditions.
// CEP:WHY Non-nullness comes from refinement, allocation freshness, or a
//        dominating dereference on the same value number.
// CEP:STATUS complete
// CEP:FAILURE Typed retain reasons otherwise.
// CEP:ASSUMES None.
// CEP:COST O(|facts| + |region|).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a09
pub fn solve_null(site: NodeId, site_info: &CheckSite, ctx: &SolveCtx) -> SolveOutcome {
    let mut conj: Vec<(Fact, Strength)> = Vec::new();
    for entry in ctx.facts.facts_for(site_info.object) {
        let current =
            crate::facts::scope_current(entry.strength, &entry.scope, &ctx.cur, ctx.leases);
        if !current || entry.strength != Strength::Must {
            continue;
        }
        match &entry.fact {
            Fact::RefinedNonNull { reference } | Fact::Allocated { object: reference }
                if *reference == site_info.object =>
            {
                conj = vec![(entry.fact.clone(), entry.strength)];
            }
            Fact::DominatingDeref {
                reference,
                site: deref_site,
            } if *reference == site_info.object => {
                let dominated = ctx.audit_mode
                    || crate::guards::state_reaches(ctx.graph, *deref_site, site, site_info.region);
                if dominated {
                    conj = vec![(entry.fact.clone(), entry.strength)];
                }
            }
            _ => {
                // Other fact kinds say nothing about nullness.
            }
        }
        if !conj.is_empty() {
            break;
        }
    }
    if !conj.is_empty() {
        let scope = FactScope {
            graph_version: ctx.cur.graph_version,
            profile_version: ctx.cur.profile_version,
            lease_generations: Default::default(),
        };
        return SolveOutcome::Proven(Proof { facts: conj, scope });
    }
    match plan_speculative(site, site_info, ctx, 0) {
        Some(plan) => SolveOutcome::Speculative(plan),
        None => SolveOutcome::Retained(RetainReason::NoFacts),
    }
}

/// Solves one type check (design 6.4 Proven type, catalogue 120).
// CEP:WHAT Applies the type elimination condition.
// CEP:WHY A cast cannot fail when the value's refined type inhabits the
//        target.
// CEP:STATUS complete
// CEP:FAILURE Typed retain reasons otherwise.
// CEP:ASSUMES cast_target is present on type sites.
// CEP:COST O(|facts|).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a10
pub fn solve_type(site_info: &CheckSite, ctx: &SolveCtx) -> SolveOutcome {
    if let Some(target) = site_info.cast_target.clone() {
        for entry in ctx.facts.facts_for(site_info.object) {
            let current =
                crate::facts::scope_current(entry.strength, &entry.scope, &ctx.cur, ctx.leases);
            if !current || entry.strength != Strength::Must {
                continue;
            }
            if let Fact::RefinedType { value, ty } = &entry.fact {
                if *value == site_info.object && ty.is_subtype(&target) {
                    let scope = FactScope {
                        graph_version: ctx.cur.graph_version,
                        profile_version: ctx.cur.profile_version,
                        lease_generations: Default::default(),
                    };
                    return SolveOutcome::Proven(Proof {
                        facts: vec![(entry.fact.clone(), entry.strength)],
                        scope,
                    });
                }
            }
        }
    }
    match plan_speculative(NodeId(usize::MAX), site_info, ctx, 0) {
        Some(plan) => SolveOutcome::Speculative(plan),
        None => SolveOutcome::Retained(RetainReason::NoFacts),
    }
}

/// Solves one capability check (design 6.4 Proven capability; 6.5 lease
/// protocol and unleased policy).
// CEP:WHAT Applies the capability elimination conditions.
// CEP:WHY Grant + admission + lease + no-attenuation + extent together
//        re-establish the per-access check semantics inside the region.
// CEP:STATUS complete
// CEP:FAILURE Typed retain reasons: unleased, poisoned, admission,
//        permissions, extent, attenuation.
// CEP:ASSUMES cap_family is present on capability sites.
// CEP:COST O(|facts| + family depth).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a11
pub fn solve_capability(site: NodeId, site_info: &CheckSite, ctx: &SolveCtx) -> SolveOutcome {
    let Some(family) = site_info.cap_family else {
        return SolveOutcome::Retained(RetainReason::NoFacts);
    };
    let mut grant = None;
    let mut admission = None;
    let mut no_att = false;
    for entry in ctx.facts.facts_for_family(family) {
        let current =
            crate::facts::scope_current(entry.strength, &entry.scope, &ctx.cur, ctx.leases);
        if !current || entry.strength != Strength::Must {
            continue;
        }
        match &entry.fact {
            Fact::CapGrant {
                generations,
                permissions,
                extent_lo,
                extent_hi,
                ..
            } => {
                grant = Some((generations.clone(), *permissions, *extent_lo, *extent_hi));
            }
            Fact::CapAdmission {
                token,
                generations,
                permissions,
                ..
            } if *token == site_info.object => {
                admission = Some((generations.clone(), *permissions));
            }
            Fact::NoAttenuation { family: f } if *f == family => no_att = true,
            _ => {
                // Other fact kinds are not capability facts.
            }
        }
    }
    let Some(lease) = ctx.leases.lease_covering(family) else {
        // Unleased policy (6.5 item 4): retained, or reduced to the
        // generation+permission guard when profile supports it.
        let unleased_ok = ctx.facts.facts_for_family(family).iter().any(|e| {
            crate::facts::scope_current(e.strength, &e.scope, &ctx.cur, ctx.leases)
                && matches!(&e.fact, Fact::ProfileNoMidRegionMutation { family: f } if *f == family)
        });
        return match plan_speculative(site, site_info, ctx, 0) {
            Some(plan) if unleased_ok => SolveOutcome::Speculative(plan),
            _ => SolveOutcome::Retained(RetainReason::NotLeased),
        };
    };
    if lease.poisoned {
        return SolveOutcome::Retained(RetainReason::LeasePoisoned);
    }
    let Some((gens_g, perms_g, ext_lo, ext_hi)) = grant else {
        return SolveOutcome::Retained(RetainReason::NoFacts);
    };
    let Some((gens_a, perms_a)) = admission else {
        return SolveOutcome::Retained(RetainReason::NoAdmission);
    };
    if !no_att {
        return SolveOutcome::Retained(RetainReason::AttenuationPresent);
    }
    if !gens_g.contains(&lease.generation) || !gens_a.contains(&lease.generation) {
        return SolveOutcome::Retained(RetainReason::NoGrant);
    }
    if !mask_covers(perms_g, site_info.cap_required)
        || !mask_covers(perms_a, site_info.cap_required)
    {
        return SolveOutcome::Retained(RetainReason::PermissionsInsufficient);
    }
    let Some(index) = site_info.index else {
        return SolveOutcome::Retained(RetainReason::NoFacts);
    };
    let Some((lo, hi, range_fact, _, _)) = index_range(index, ctx) else {
        return SolveOutcome::Retained(RetainReason::NoFacts);
    };
    if lo < ext_lo || hi > ext_hi || lo < 0 {
        return SolveOutcome::Retained(RetainReason::ExtentExceeded);
    }
    let conj = vec![
        (Fact::NoAttenuation { family }, Strength::Must),
        (
            Fact::CapGrant {
                family,
                generations: gens_g.clone(),
                permissions: perms_g,
                extent_lo: ext_lo,
                extent_hi: ext_hi,
            },
            Strength::Must,
        ),
        (
            Fact::CapAdmission {
                family,
                token: site_info.object,
                generations: gens_a.clone(),
                permissions: perms_a,
            },
            Strength::Must,
        ),
        range_fact,
    ];
    if !tier_allows(ctx.tier, conj.len()) {
        return SolveOutcome::Retained(RetainReason::TierRestriction);
    }
    let mut pins = FactScope::default();
    pins.lease_generations.insert(family, lease.generation);
    let scope = FactScope {
        graph_version: ctx.cur.graph_version,
        profile_version: ctx.cur.profile_version,
        lease_generations: pins.lease_generations,
    };
    SolveOutcome::Proven(Proof { facts: conj, scope })
}

/// Whether a permission mask covers a requirement (subset test).
// CEP:WHAT Tests permission-mask coverage.
// CEP:WHY Admission and grants must cover the check requirements.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn mask_covers(mask: u64, required: u64) -> bool {
    mask & required == required
}

/// Plans the speculative replacement for one site (design 6.4 Speculative).
///
/// Requires a current profile-absence fact above the observation threshold
/// and no disabled guard on the family (invariant 5). Chooses the widened
/// limit test for monotone IVs, the guarded length-reload for observed
/// lengths, and the kind-specific predicate otherwise.
// CEP:WHAT Builds the guard plan for one profile-supported site.
// CEP:WHY Speculation is the downgrade path: one cheap dominating guard
//        instead of a proof, amortized per family.
// CEP:STATUS complete
// CEP:FAILURE None when profile, hygiene, or scope fails.
// CEP:ASSUMES None.
// CEP:COST O(|facts| + |guards|).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a12
pub fn plan_speculative(
    site: NodeId,
    site_info: &CheckSite,
    ctx: &SolveCtx,
    from_iteration: u64,
) -> Option<SpecPlan> {
    let profile = ctx.facts.facts_for(site).iter().find_map(|e| {
        let current = crate::facts::scope_current(e.strength, &e.scope, &ctx.cur, ctx.leases);
        match (&e.fact, current) {
            (
                Fact::ProfileNoFailure {
                    site: s,
                    observations,
                },
                true,
            ) if *s == site && *observations >= ctx.min_obs => Some((e.fact.clone(), e.strength)),
            _ => None,
        }
    })?;
    let family = guard_family_of(site_info)?;
    if let Some(g) = ctx.guards.find_family(&family) {
        if ctx.guards.is_disabled(g) {
            return None;
        }
        let scope = FactScope {
            graph_version: ctx.cur.graph_version,
            profile_version: ctx.cur.profile_version,
            lease_generations: Default::default(),
        };
        return Some(SpecPlan::Fuse {
            guard: g,
            facts: vec![profile],
            scope,
        });
    }
    let predicate = match site_info.kind {
        CheckKind::Bounds => {
            let index = site_info.index?;
            let observed = ctx.facts.facts_for(site_info.object).iter().find_map(|e| {
                let current =
                    crate::facts::scope_current(e.strength, &e.scope, &ctx.cur, ctx.leases);
                match (&e.fact, current) {
                    (Fact::ProfileObservedLength { object, len0, .. }, true)
                        if *object == site_info.object =>
                    {
                        Some(*len0)
                    }
                    _ => None,
                }
            });
            match observed {
                Some(len0) => Predicate::LenEq {
                    object: site_info.object,
                    len0,
                },
                None => {
                    let limit = ctx.facts.facts_for(index).iter().find_map(|e| {
                        let current =
                            crate::facts::scope_current(e.strength, &e.scope, &ctx.cur, ctx.leases);
                        match (&e.fact, current) {
                            (Fact::IvRange { var, hi, .. }, true) if *var == index => Some(*hi),
                            _ => None,
                        }
                    })?;
                    Predicate::BoundsLimit { iv: index, limit }
                }
            }
        }
        CheckKind::Null => Predicate::NullTest {
            reference: site_info.object,
        },
        CheckKind::Type => Predicate::TypeTest {
            value: site_info.object,
            target: site_info.cast_target.clone()?,
        },
        CheckKind::Capability => Predicate::GenPerm {
            family: site_info.cap_family?,
        },
    };
    // Length-family guards cache len0 for the region: record the observed
    // length so later bounds proofs cache against it (guarded reload).
    let scope = FactScope {
        graph_version: ctx.cur.graph_version,
        profile_version: ctx.cur.profile_version,
        lease_generations: Default::default(),
    };
    Some(SpecPlan::Insert {
        family,
        predicate,
        peel: from_iteration >= 1,
        facts: vec![profile],
        scope,
    })
}

/// The guard family of one check site.
// CEP:WHAT Derives the fusion family of a site.
// CEP:WHY Fusion, insertion, and ledger entries must agree on families.
// CEP:STATUS complete
// CEP:FAILURE None for sites without operands.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
pub fn guard_family_of(site_info: &CheckSite) -> Option<GuardFamily> {
    let kind = match site_info.kind {
        CheckKind::Bounds => FamilyKind::BoundsIv,
        CheckKind::Null => FamilyKind::NullRef,
        CheckKind::Type => FamilyKind::TypeCast,
        CheckKind::Capability => FamilyKind::CapGenPerm,
    };
    Some(GuardFamily {
        kind,
        object: Some(site_info.object),
        iv: site_info.index,
        region: site_info.region,
        cap_family: site_info.cap_family,
    })
}
