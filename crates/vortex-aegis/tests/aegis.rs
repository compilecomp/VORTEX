// CEP:FILE crates/vortex-aegis/tests/aegis.rs
// CEP:WHAT Aegis soundness tests (design 6.8 invariants 1, 2, and 4):
//        proven bounds discharge and refusal pairs, scope-currency
//        invalidation under version bumps, the candidate filter for
//        language-defined hooks and call-tainted sites, and the
//        speculative widening downgrade.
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

//! Aegis integration tests: proven bounds, scope currency, and the
//! candidate filter (design 6.8 invariants 1, 2, and 4).

use vortex_aegis::checks::{build_check_node, CheckKind, CheckMap, CheckSite};
use vortex_aegis::facts::{scope_current, CurrentVersions, Fact, FactScope, FactTable, Strength};
use vortex_aegis::guards::{FamilyKind, GuardTable};
use vortex_aegis::lease::RevocationMap;
use vortex_aegis::solve::{solve, RetainReason, SolveCtx, SolveOutcome, Tier};
use vortex_ir::types::Effect;
use vortex_ir::{EffectSet, FpSet, Graph, Node, NodeId, Op, Type};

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
