// CEP:FILE crates/vortex-aegis/tests/aegis.rs
// CEP:WHAT Aegis soundness tests (design 6.8 invariants 1-6): proven
//        bounds with scope currency and candidate discipline, capability
//        revocation between proof and use with the poisoned-lease re-check
//        and the recompilation queue, and the mid-region mutation,
//        fusion containment, and speculation-hygiene refusals.
// CEP:WHY The six validity invariants are the subsystem's soundness
//        contract; each mandatory scenario must discharge on the public
//        API before any check is erased in a production pass.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Failing assertions abort the test binary; each test names
//        the invariants it discharges.
// CEP:ASSUMES Deterministic single-threaded model; graphs are built
//        directly with vortex-ir nodes and (region, producer) chains.
// CEP:COST O(facts + graph size) per scenario.
// CEP:EVIDENCE cargo test -p vortex-aegis

#![forbid(unsafe_code)]

//! Aegis integration tests: design 6.8 invariants 1-6 and the mandatory
//! soundness scenarios (revocation between proof and use, mid-region
//! mutation, fusion containment, duplicate annotation).

use vortex_aegis::checks::{build_check_node, CheckKind, CheckMap, CheckSite};
use vortex_aegis::eliminate::{prepare_capability_leases, ElimConfig};
use vortex_aegis::facts::{scope_current, CurrentVersions, Fact, FactScope, FactTable, Strength};
use vortex_aegis::guards::{
    fuse_member, insert_guard, verify_guard_barriers, FamilyKind, Guard, GuardFamily, GuardTable,
};
use vortex_aegis::lease::{no_attenuation_violation, CapMutations, RevocationMap, RevokeOutcome};
use vortex_aegis::ledger::{AuditFailure, CheckSummary, EliminationLedger};
use vortex_aegis::solve::{guard_family_of, solve, RetainReason, SolveCtx, SolveOutcome, Tier};
use vortex_ir::types::Effect;
use vortex_ir::{EffectSet, FpSet, Graph, Node, NodeId, Op, Type};

/// The capability family used by the revocation scenario.
const FAMILY_A: u64 = 7;
/// The permission mask every fixture check requires.
const PERM: u64 = 0b11;

/// The version state every fixture starts from.
// CEP:WHAT Builds the zeroed version state.
// CEP:WHY Scenarios share one canonical starting world.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn cur_v0() -> CurrentVersions {
    CurrentVersions {
        graph_version: 0,
        profile_version: 0,
    }
}

/// A must-strength scope pinned to version zero with no lease pins.
// CEP:WHAT Builds the default fact scope.
// CEP:WHY Scenarios share one canonical starting scope.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn scope_v0() -> FactScope {
    FactScope {
        graph_version: 0,
        profile_version: 0,
        lease_generations: Default::default(),
    }
}

/// A built-in bounds check site for (object, index) on region 0.
// CEP:WHAT Builds the canonical bounds site.
// CEP:WHY Bounds scenarios share one site shape with scale 8.
// CEP:STATUS complete
// CEP:FAILURE Panics on misuse of the fixed shape.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn bounds_site(object: NodeId, index: NodeId) -> CheckSite {
    CheckSite {
        kind: CheckKind::Bounds,
        object,
        index: Some(index),
        handler: NodeId(60),
        region: 0,
        builtin: true,
        cast_target: None,
        cap_family: None,
        cap_required: 0,
        elem_scale: 8,
        widened_form: false,
        call_tainted: false,
    }
}

/// A built-in capability check site for (token, offset) on one family.
// CEP:WHAT Builds the canonical capability site.
// CEP:WHY Capability scenarios share one site shape and permission mask.
// CEP:STATUS complete
// CEP:FAILURE Panics on misuse of the fixed shape.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn cap_site(token: NodeId, offset: NodeId, family: u64) -> CheckSite {
    CheckSite {
        kind: CheckKind::Capability,
        object: token,
        index: Some(offset),
        handler: NodeId(60),
        region: 0,
        builtin: true,
        cast_target: None,
        cap_family: Some(family),
        cap_required: PERM,
        elem_scale: 8,
        widened_form: false,
        call_tainted: false,
    }
}

/// A memory read consuming the chain position of `producer` on region 0.
// CEP:WHAT Builds the downstream access node.
// CEP:WHY Scenarios need real (region, producer) chains for containment
//        and dominance walks.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn load_node(obj: NodeId, idx: NodeId, producer: NodeId) -> Node {
    Node {
        op: Op::Load,
        ty: Type::Int64,
        data: vec![obj, idx],
        ctrl: Vec::new(),
        state: vec![(0, producer)],
        except: Vec::new(),
        effects: EffectSet::of(Effect::MemRead),
        fp: FpSet::STRICT,
        footprint: 1,
    }
}

/// A pure operand node (deterministic chain filler).
// CEP:WHAT Builds one constant operand node.
// CEP:WHY Check carriers need data operands minted by the graph.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn operand_node(ty: Type) -> Node {
    Node {
        op: Op::ConstInt(0),
        ty,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    }
}

/// Wires one check carrier onto a deterministic state chain: start,
/// object, index, check, load, in that mint order on an empty graph.
// CEP:WHAT Builds the shared five-node chain fixture.
// CEP:WHY Scenarios need a carrier mid-chain with a downstream consumer
//        so erasure and insertion rewire real state edges.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; fixture graphs must be empty at call time.
// CEP:ASSUMES The site's data operands name minted ids where realism
//        matters; ordering and containment ride the state edges only.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn wire_chain(graph: &mut Graph, site: &CheckSite) -> (NodeId, NodeId) {
    let start = graph.insert(Node {
        op: Op::Start,
        ty: Type::Ctrl,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let obj = graph.insert(operand_node(Type::Ptr(Box::new(Type::Int8))));
    let idx = graph.insert(operand_node(Type::Int64));
    let _ = (obj, idx);
    let check = graph.insert(build_check_node(site, start));
    let access = graph.insert(load_node(
        site.object,
        site.index.unwrap_or(site.object),
        check,
    ));
    (check, access)
}

/// The grant, admission, and range facts of the capability fixture.
// CEP:WHAT Builds the capability fact table.
// CEP:WHY Capability solving needs grant, admission, and a range inside
//        the grant extent before any proof applies.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The site token is NodeId(1) and the offset is NodeId(2).
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn cap_facts(family: u64, gens: Vec<u64>) -> FactTable {
    let mut facts = FactTable::new();
    facts.add(
        Fact::CapGrant {
            family,
            generations: gens.clone(),
            permissions: PERM,
            extent_lo: 0,
            extent_hi: 15,
        },
        Strength::Must,
        scope_v0(),
    );
    facts.add(
        Fact::CapAdmission {
            family,
            token: NodeId(1),
            generations: gens,
            permissions: PERM,
        },
        Strength::Must,
        scope_v0(),
    );
    facts.add(
        Fact::ValueRange {
            value: NodeId(2),
            lo: 0,
            hi: 12,
        },
        Strength::Must,
        scope_v0(),
    );
    facts
}

/// The T4 pass policy every fixture uses.
// CEP:WHAT Builds the fixture pass policy.
// CEP:WHY Lease preparation and speculation need one canonical policy.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
fn t4_cfg() -> ElimConfig {
    ElimConfig {
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
        lease_capability: true,
        code_ranges: vec![(0x100, 0x200)],
    }
}

/// Invariants 1, 2, and 4: a proven bounds conjunction discharges only
/// under current facts and non-negative ranges, scope bumps invalidate
/// the proof, and side-effect-bearing checks are never candidates.
// CEP:WHAT Exercises proof soundness, scope currency, and the candidate
//        filter end to end.
// CEP:WHY Invariant 1 needs a discharge and a refusal pair, invariant 2
//        needs the version-bump invalidations, and invariant 4 needs the
//        hook and taint refusals.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(facts).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a24
#[test]
fn inv124_proven_bounds_scope_and_candidates() {
    let mut graph = Graph::new(1);
    let site = bounds_site(NodeId(1), NodeId(2));
    let (check, access) = wire_chain(&mut graph, &site);
    // The chain is real: the access consumes the check's token.
    assert!(vortex_aegis::guards::state_reaches(
        &graph, check, access, 0
    ));

    let mut facts = FactTable::new();
    facts.add(
        Fact::IvRange {
            var: NodeId(2),
            lo: 0,
            hi: 3,
            monotone_up: true,
            from_iteration: 0,
        },
        Strength::Must,
        scope_v0(),
    );
    facts.add(
        Fact::ConstLength {
            object: NodeId(1),
            length: 8,
            escaping: false,
            ffi_pinned: false,
        },
        Strength::Must,
        scope_v0(),
    );
    let empty_guards = GuardTable::new();
    let empty_leases = RevocationMap::new();
    let ctx = SolveCtx {
        graph: &graph,
        facts: &facts,
        leases: &empty_leases,
        guards: &empty_guards,
        cur: cur_v0(),
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
    };
    // Invariant 1: the conjunction proves the check and names both facts.
    match solve(check, &site, &ctx) {
        SolveOutcome::Proven(proof) => {
            assert_eq!(proof.facts.len(), 2);
            assert!(proof.facts.iter().any(|(f, s)| {
                matches!(f, Fact::ConstLength { length: 8, .. }) && *s == Strength::Must
            }));
        }
        other => panic!("expected a proven discharge, got {other:?}"),
    }
    // The proven class is a proof, not a guess: one past the length is
    // retained with a typed reason.
    facts.add(
        Fact::IvRange {
            var: NodeId(7),
            lo: 0,
            hi: 8,
            monotone_up: true,
            from_iteration: 0,
        },
        Strength::Must,
        scope_v0(),
    );
    let at_len = bounds_site(NodeId(1), NodeId(7));
    let mut graph2 = Graph::new(1);
    let (at_len_check, _at_len_access) = wire_chain(&mut graph2, &at_len);
    let ctx2 = SolveCtx {
        graph: &graph2,
        facts: &facts,
        leases: &empty_leases,
        guards: &empty_guards,
        cur: cur_v0(),
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
    };
    assert!(
        matches!(
            solve(at_len_check, &at_len, &ctx2),
            SolveOutcome::Retained(RetainReason::RangeNotBelowLength)
        ),
        "one past the proven length stays checked"
    );
    // Invariant 2: a graph-version bump invalidates the fact scope.
    let bumped = CurrentVersions {
        graph_version: 1,
        profile_version: 0,
    };
    assert!(scope_current(
        Strength::Must,
        &scope_v0(),
        &cur_v0(),
        &empty_leases
    ));
    assert!(!scope_current(
        Strength::Must,
        &scope_v0(),
        &bumped,
        &empty_leases
    ));
    // Invariant 2: a profile-version bump invalidates profile facts only.
    let profile_scope = FactScope {
        graph_version: 0,
        profile_version: 3,
        lease_generations: Default::default(),
    };
    let profile_cur = CurrentVersions {
        graph_version: 0,
        profile_version: 4,
    };
    assert!(!scope_current(
        Strength::Profile,
        &profile_scope,
        &profile_cur,
        &empty_leases
    ));
    assert!(scope_current(
        Strength::Must,
        &profile_scope,
        &profile_cur,
        &empty_leases
    ));

    // Invariant 4: language-defined hooks and call-tainted sites are
    // never candidates; solving retains them with typed reasons.
    let mut checks = CheckMap::new();
    let mut hook = bounds_site(NodeId(1), NodeId(2));
    hook.builtin = false;
    checks.attach(NodeId(30), hook.clone());
    let mut tainted = bounds_site(NodeId(1), NodeId(2));
    tainted.call_tainted = true;
    checks.attach(NodeId(31), tainted.clone());
    checks.attach(check, site.clone());
    let (cands, excluded) = checks.candidates();
    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].0, check);
    assert_eq!(excluded, vec![NodeId(30), NodeId(31)]);
    let ctx3 = SolveCtx {
        graph: &graph,
        facts: &facts,
        leases: &empty_leases,
        guards: &empty_guards,
        cur: cur_v0(),
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
    };
    assert!(matches!(
        solve(NodeId(30), &hook, &ctx3),
        SolveOutcome::Retained(RetainReason::SideEffectBearing)
    ));
    assert!(matches!(
        solve(NodeId(31), &tainted, &ctx3),
        SolveOutcome::Retained(RetainReason::CallTainted)
    ));
    // The speculative downgrade: with the length fact gone and a profile
    // above the threshold, the site plans one widening guard, not a proof.
    let mut spec_facts = FactTable::new();
    spec_facts.add(
        Fact::IvRange {
            var: NodeId(2),
            lo: 0,
            hi: 3,
            monotone_up: true,
            from_iteration: 0,
        },
        Strength::Must,
        scope_v0(),
    );
    spec_facts.add(
        Fact::ProfileNoFailure {
            site: check,
            observations: 2000,
        },
        Strength::Profile,
        scope_v0(),
    );
    let ctx4 = SolveCtx {
        graph: &graph,
        facts: &spec_facts,
        leases: &empty_leases,
        guards: &empty_guards,
        cur: cur_v0(),
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
    };
    match solve(check, &site, &ctx4) {
        SolveOutcome::Speculative(vortex_aegis::solve::SpecPlan::Insert {
            family,
            predicate,
            peel,
            ..
        }) => {
            assert_eq!(family.kind, FamilyKind::BoundsIv);
            assert_eq!(family.object, Some(NodeId(1)));
            assert_eq!(
                predicate,
                vortex_aegis::guards::Predicate::BoundsLimit {
                    iv: NodeId(2),
                    limit: 3,
                }
            );
            assert!(!peel, "from_iteration 0 plans no peeled first check");
        }
        other => panic!("expected a speculative insert plan, got {other:?}"),
    }
}

/// A duplicate annotation on one carrier node is a producer bug and
/// panics (documented invariant panic behind invariant 4).
// CEP:WHAT Exercises the CheckMap attach panic path.
// CEP:WHY One node carries exactly one check; duplicates must fail
//        loudly instead of overwriting the annotation.
// CEP:STATUS complete
// CEP:FAILURE The panic is the expected outcome.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-aegis
#[test]
#[should_panic(expected = "already carries a check annotation")]
fn duplicate_check_attach_panics() {
    let mut map = CheckMap::new();
    let site = bounds_site(NodeId(1), NodeId(2));
    map.attach(NodeId(3), site.clone());
    map.attach(NodeId(3), site);
}

/// Invariant 3: revocation between proof and use. A proven capability
/// check stays provable while the lease is live and quiescence fails,
/// turns LeasePoisoned once rendezvous revocation poisons the lease,
/// enqueues check-restoring recompilation, and the stale entry becomes an
/// audit failure instead of being trusted (invariant 6).
// CEP:WHAT Exercises the full revocation arc on the public API.
// CEP:WHY Lease totality means no erased-check code runs after
//        revocation: the re-check must fail and the ledger must flag the
//        stale entry.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(facts + family depth).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a25
#[test]
fn inv3_revocation_between_proof_and_use() {
    let mut graph = Graph::new(1);
    let site = cap_site(NodeId(1), NodeId(2), FAMILY_A);
    let (check, _access) = wire_chain(&mut graph, &site);
    let mut checks = CheckMap::new();
    checks.attach(check, site.clone());
    let mut facts = cap_facts(FAMILY_A, vec![5]);
    let mut leases = RevocationMap::new();
    let guards = GuardTable::new();
    let cfg = t4_cfg();
    // Lease preparation registers the lease from the grant and adds the
    // no-attenuation fact for the clean region.
    prepare_capability_leases(
        &graph,
        &checks,
        &mut facts,
        &mut leases,
        &CapMutations::new(),
        cur_v0(),
        &cfg,
    );
    let ctx = SolveCtx {
        graph: &graph,
        facts: &facts,
        leases: &leases,
        guards: &guards,
        cur: cur_v0(),
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
    };
    let proof = match solve(check, &site, &ctx) {
        SolveOutcome::Proven(proof) => proof,
        other => panic!("expected a proven capability discharge, got {other:?}"),
    };
    assert_eq!(
        proof.scope.lease_generations.get(&FAMILY_A),
        Some(&5),
        "the proof pins the lease generation it was proven under"
    );
    let mut ledger = EliminationLedger::new();
    ledger.record_proven(check, CheckSummary::of(&site), &proof);
    assert!(ledger.audit(&cur_v0(), &leases, &guards).is_clean());

    // Invariant 3: revocation cannot complete while the leased region
    // runs; a failed quiescence returns Wait and the lease stays live.
    let in_range = [(9u64, 0x150u64), (10, 0x999)];
    assert_eq!(
        leases.revoke(FAMILY_A, &in_range, false),
        RevokeOutcome::Wait
    );
    let ctx = SolveCtx {
        graph: &graph,
        facts: &facts,
        leases: &leases,
        guards: &guards,
        cur: cur_v0(),
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
    };
    assert!(matches!(solve(check, &site, &ctx), SolveOutcome::Proven(_)));
    // The rendezvous revocation: range-selective parking, generation
    // bump, poison, and the check-restoring recompilation queue.
    match leases.revoke(FAMILY_A, &in_range, true) {
        RevokeOutcome::Rendezvous {
            parked,
            deopted,
            generation,
            recompiled,
        } => {
            assert_eq!(parked, vec![9]);
            assert_eq!(deopted, vec![9], "resume is the synthetic deopt to T0");
            assert_eq!(generation, 6);
            assert_eq!(
                recompiled,
                vec![(FAMILY_A, vec![(0x100, 0x200)])],
                "poisoned leases enqueue check-restoring recompilation"
            );
        }
        other => panic!("expected a completed rendezvous, got {other:?}"),
    }
    assert_eq!(leases.recompilations().len(), 1);
    // The re-check after revocation fails with a typed reason.
    let ctx = SolveCtx {
        graph: &graph,
        facts: &facts,
        leases: &leases,
        guards: &guards,
        cur: cur_v0(),
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
    };
    assert!(matches!(
        solve(check, &site, &ctx),
        SolveOutcome::Retained(RetainReason::LeasePoisoned)
    ));
    // The recorded proof's scope is no longer current, and the audit
    // reports the stale entry instead of trusting it.
    assert!(!scope_current(
        Strength::Must,
        &proof.scope,
        &cur_v0(),
        &leases
    ));
    let report = ledger.audit(&cur_v0(), &leases, &guards);
    assert_eq!(report.checked, 1);
    assert_eq!(
        report.failures,
        vec![AuditFailure::StaleScope {
            seq: 0,
            site: check,
        }]
    );

    // A grant naming a stale generation set is refused with NoGrant: the
    // lease generation moved past the grant's proven set.
    let family_b = FAMILY_A + 4;
    let site_b = cap_site(NodeId(1), NodeId(2), family_b);
    let mut graph_b = Graph::new(1);
    let (check_b, _access_b) = wire_chain(&mut graph_b, &site_b);
    let mut checks_b = CheckMap::new();
    checks_b.attach(check_b, site_b.clone());
    let mut facts_b = cap_facts(family_b, vec![5]);
    leases.register_lease(family_b, vec![5, 9], vec![(0x300, 0x400)]);
    prepare_capability_leases(
        &graph_b,
        &checks_b,
        &mut facts_b,
        &mut leases,
        &CapMutations::new(),
        cur_v0(),
        &cfg,
    );
    let ctx_b = SolveCtx {
        graph: &graph_b,
        facts: &facts_b,
        leases: &leases,
        guards: &guards,
        cur: cur_v0(),
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
    };
    assert!(matches!(
        solve(check_b, &site_b, &ctx_b),
        SolveOutcome::Retained(RetainReason::NoGrant)
    ));
}

/// Invariants 3 and 5: a mid-region capability mutation invalidates the
/// no-attenuation precondition and with it the proof, fusion refuses
/// members the guard does not state-contain, and a guard failure records
/// the assumption and disables the specialization.
// CEP:WHAT Exercises mutation invalidation, containment refusal, barrier
//        verification, and speculation hygiene.
// CEP:WHY Lease totality starts at the static precondition, fusion is
//        sound only under containment, and hygiene keeps wrong guards
//        from retrying.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(facts + graph size).
// CEP:EVIDENCE cargo test -p vortex-aegis
// CEP:ID: AEGIS-a26
#[test]
fn inv35_mutation_fusion_containment_and_hygiene() {
    // A clean region proves the capability check; a mid-region mutation
    // on the family (or a descendant) invalidates the precondition and
    // with it the proof.
    let mut graph = Graph::new(1);
    let site = cap_site(NodeId(1), NodeId(2), FAMILY_A);
    let (check, access) = wire_chain(&mut graph, &site);
    let mut checks = CheckMap::new();
    checks.attach(check, site.clone());
    let mut facts = cap_facts(FAMILY_A, vec![5]);
    let mut leases = RevocationMap::new();
    let cfg = t4_cfg();
    let empty_guards = GuardTable::new();
    prepare_capability_leases(
        &graph,
        &checks,
        &mut facts,
        &mut leases,
        &CapMutations::new(),
        cur_v0(),
        &cfg,
    );
    let ctx = SolveCtx {
        graph: &graph,
        facts: &facts,
        leases: &leases,
        guards: &empty_guards,
        cur: cur_v0(),
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
    };
    assert!(matches!(solve(check, &site, &ctx), SolveOutcome::Proven(_)));
    // The mutation appears mid-region, on a descendant family: the
    // syntactic scan refuses both the family and its descendants.
    leases.set_family_parent(FAMILY_A + 1, FAMILY_A);
    let mut muts = CapMutations::new();
    muts.insert(access, FAMILY_A + 1);
    let region_nodes: Vec<NodeId> = graph.iter().map(|(id, _)| id).collect();
    assert!(no_attenuation_violation(
        &region_nodes,
        &muts,
        FAMILY_A,
        &leases
    ));
    assert!(!no_attenuation_violation(
        &region_nodes,
        &CapMutations::new(),
        FAMILY_A,
        &leases
    ));
    // Re-preparation on a fresh fact table adds no no-attenuation fact,
    // so the re-check is retained: the proof is invalidated.
    let mut facts2 = cap_facts(FAMILY_A, vec![5]);
    prepare_capability_leases(
        &graph,
        &checks,
        &mut facts2,
        &mut leases,
        &muts,
        cur_v0(),
        &cfg,
    );
    let ctx2 = SolveCtx {
        graph: &graph,
        facts: &facts2,
        leases: &leases,
        guards: &empty_guards,
        cur: cur_v0(),
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
    };
    assert!(
        matches!(
            solve(check, &site, &ctx2),
            SolveOutcome::Retained(RetainReason::AttenuationPresent)
        ),
        "the mid-region mutation invalidates the no-attenuation proof"
    );

    // Fusion containment: a guard inserted at one chain position may
    // erase the checks it precedes and refuses the ones it does not.
    let mut fgraph = Graph::new(1);
    let member_site = bounds_site(NodeId(1), NodeId(2));
    let (first, _first_access) = wire_chain(&mut fgraph, &member_site);
    let mut fchecks = CheckMap::new();
    fchecks.attach(first, member_site.clone());
    // Second chain: start(5), object(6), index(7), check(8), load(9).
    let start_b = fgraph.insert(Node {
        op: Op::Start,
        ty: Type::Ctrl,
        data: Vec::new(),
        ctrl: Vec::new(),
        state: Vec::new(),
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let obj_b = fgraph.insert(operand_node(Type::Ptr(Box::new(Type::Int8))));
    let idx_b = fgraph.insert(operand_node(Type::Int64));
    let site_b = bounds_site(obj_b, idx_b);
    let check_b = fgraph.insert(build_check_node(&site_b, start_b));
    let access_b = fgraph.insert(load_node(obj_b, idx_b, check_b));
    fchecks.attach(check_b, site_b.clone());
    let predicate = vortex_aegis::guards::Predicate::LenEq {
        object: obj_b,
        len0: 8,
    };
    let (guard, consumers) = insert_guard(&mut fgraph, &mut fchecks, check_b, 0, &predicate, true);
    assert_eq!(consumers, vec![access_b]);
    assert!(fchecks.site(check_b).is_none(), "the erased family check");
    assert!(vortex_aegis::guards::state_reaches(
        &fgraph, guard, access_b, 0
    ));
    // A new member downstream of the guard fuses: annotation detached,
    // carrier neutralized, consumers returned.
    let member = fgraph.insert(build_check_node(&site_b, guard));
    let member_access = fgraph.insert(load_node(obj_b, idx_b, member));
    fchecks.attach(member, site_b.clone());
    let fused = fuse_member(&mut fgraph, &mut fchecks, guard, member, 0);
    assert_eq!(fused, Some(vec![member_access]));
    assert!(fchecks.site(member).is_none());
    assert_eq!(fgraph.node(member).map(|n| n.op), Some(Op::ConstInt(0)));
    // Containment refusal: the first chain's check is not downstream of
    // the guard, so fusion refuses and the member stays checked.
    assert_eq!(
        fuse_member(&mut fgraph, &mut fchecks, guard, first, 0),
        None
    );
    assert!(fchecks.site(first).is_some());
    // A live steady-state member downstream of the guard for the hygiene
    // scenario below.
    let member2 = fgraph.insert(build_check_node(&site_b, member_access));
    let _member2_access = fgraph.insert(load_node(obj_b, idx_b, member2));
    fchecks.attach(member2, site_b.clone());
    // Barrier verification: the installed guard covers its protected
    // access; a guard claiming an access it does not precede violates.
    let mut fguards = GuardTable::new();
    let family = guard_family_of(&site_b).expect("bounds sites have families");
    fguards.insert(Guard {
        node: guard,
        family,
        predicate: predicate.clone(),
        barrier: true,
        protected: vec![member_access],
        failures: 0,
        disabled: false,
        last_failure: None,
    });
    assert!(verify_guard_barriers(&fgraph, &fguards).is_ok());
    fguards.insert(Guard {
        node: NodeId(0),
        // A different family keeps the hygiene scenario below pointed at
        // the real guard; the barrier walk only reads node and protected.
        family: GuardFamily {
            kind: FamilyKind::BoundsIv,
            object: Some(NodeId(90)),
            iv: Some(NodeId(91)),
            region: 0,
            cap_family: None,
        },
        predicate: predicate.clone(),
        barrier: true,
        protected: vec![member_access],
        failures: 0,
        disabled: false,
        last_failure: None,
    });
    assert!(verify_guard_barriers(&fgraph, &fguards).is_err());

    // Invariant 5: a guard failure records the broken assumption and
    // disables the specialization; the planner refuses the family.
    assert!(fguards.record_failure(guard, "len(object) held at 8 on observed states"));
    let disabled = fguards.guard(guard).expect("the fused guard is installed");
    assert_eq!(disabled.failures, 1);
    assert!(disabled.disabled);
    assert_eq!(
        disabled.last_failure.as_deref(),
        Some("len(object) held at 8 on observed states")
    );
    let mut hygiene_facts = FactTable::new();
    hygiene_facts.add(
        Fact::ProfileNoFailure {
            site: member2,
            observations: 5000,
        },
        Strength::Profile,
        scope_v0(),
    );
    let ctx3 = SolveCtx {
        graph: &fgraph,
        facts: &hygiene_facts,
        leases: &leases,
        guards: &fguards,
        cur: cur_v0(),
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
    };
    assert!(vortex_aegis::solve::plan_speculative(member2, &site_b, &ctx3, 0).is_none());
    assert!(
        matches!(
            solve(member2, &site_b, &ctx3),
            SolveOutcome::Retained(RetainReason::NoFacts)
        ),
        "the disabled family guard keeps the check in place"
    );
}
