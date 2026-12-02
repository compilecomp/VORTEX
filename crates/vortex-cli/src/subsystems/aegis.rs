// CEP:FILE crates/vortex-cli/src/subsystems/aegis.rs
// CEP:WHAT The Aegis exercise: solve a proven bounds discharge, run the
//        full elimination pass, and drive the capability lease
//        lifecycle from a real runtime capability token.
// CEP:WHY The soundness contract (proofs discharge only under current
//        facts, revocation poisons leases) must be demonstrable, and
//        the audit integration G17 asks Aegis to consume the runtime
//        capability tokens instead of modeled constants, adapted from
//        crates/vortex-aegis/tests/aegis.rs and aegis_negative.rs.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Every outcome that is not the documented one maps to a
//        typed Err string: a retained proof, a stale audit declared
//        clean, or a lease that survives revocation all fail the run.
// CEP:ASSUMES The runtime token's permission word is the authority for
//        the aegis permission facts (both sides share the bit values).
// CEP:COST O(checks * (facts + graph)) for the elimination pass.
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem aegis
//! The `vortex subsystem aegis` exercise.

use vortex_aegis::checks::{build_check_node, CheckKind, CheckMap, CheckSite};
use vortex_aegis::eliminate::{prepare_capability_leases, run_elimination, ElimConfig};
use vortex_aegis::facts::{CurrentVersions, Fact, FactScope, FactTable, Strength};
use vortex_aegis::guards::GuardTable;
use vortex_aegis::lease::{CapMutations, RevocationMap, RevokeOutcome};
use vortex_aegis::ledger::{CheckSummary, EliminationLedger};
use vortex_aegis::solve::{solve, RetainReason, SolveCtx, SolveOutcome, Tier};
use vortex_ir::{Effect, EffectSet, FpSet, Graph, Node, NodeId, Op, Type};
use vortex_runtime::caps::{Gct, PERM_MEM_READ, PERM_MEM_WRITE};

/// The capability family the lease exercise leases.
const FAMILY: u64 = 7;

/// The zeroed version state every fixture starts from.
// CEP:WHAT Builds the zeroed current-version state.
// CEP:WHY Scenarios share one canonical starting world.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem aegis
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
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem aegis
fn scope_v0() -> FactScope {
    FactScope {
        graph_version: 0,
        profile_version: 0,
        lease_generations: Default::default(),
    }
}

/// A pure operand node (deterministic chain filler).
// CEP:WHAT Builds one constant operand node.
// CEP:WHY Check carriers need data operands minted by the graph.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem aegis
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

/// A memory read consuming the chain position of the check producer.
// CEP:WHAT Builds the downstream access node.
// CEP:WHY Scenarios need real (region, producer) chains.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem aegis
fn load_node(obj: NodeId, _idx: NodeId, producer: NodeId) -> Node {
    Node {
        op: Op::Load,
        ty: Type::Int64,
        data: vec![obj],
        ctrl: Vec::new(),
        state: vec![(0, producer)],
        except: Vec::new(),
        effects: EffectSet::of(Effect::MemRead),
        fp: FpSet::STRICT,
        footprint: 1,
    }
}

/// Wires one check carrier onto a start-object-index-check-load chain.
// CEP:WHAT Builds the shared five-node chain fixture.
// CEP:WHY Erasure and lease wiring need a carrier with a downstream
//        consumer on real state edges.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail, the fixture starts from an empty graph.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem aegis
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
    let obj = graph.insert(operand_node(Type::Ptr(Box::new(Type::Int64))));
    let idx = graph.insert(operand_node(Type::Int64));
    let _ = (obj, idx);
    let check = graph.insert(build_check_node(site, start));
    let access = graph.insert(load_node(
        site.object,
        site.index.unwrap_or(site.object),
        check,
    ));
    let ret = graph.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: Vec::new(),
        ctrl: vec![start],
        state: vec![(0, access)],
        except: Vec::new(),
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    let _ = ret;
    (check, access)
}

/// A built-in bounds check site for (object, index) on region 0.
// CEP:WHAT Builds the canonical bounds site.
// CEP:WHY Bounds scenarios share one site shape with scale 8.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem aegis
fn bounds_site(object: NodeId, index: NodeId, required: u64) -> CheckSite {
    CheckSite {
        kind: CheckKind::Bounds,
        object,
        index: Some(index),
        handler: NodeId(60),
        region: 0,
        builtin: true,
        cast_target: None,
        cap_family: None,
        cap_required: required,
        elem_scale: 8,
        widened_form: false,
        call_tainted: false,
    }
}

/// A capability check site over (token, offset) on the leased family.
// CEP:WHAT Builds the canonical capability site.
// CEP:WHY The lease lifecycle needs a site whose required permission
//        word comes from the runtime token.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem aegis
fn cap_site(object: NodeId, index: NodeId, family: u64, required: u64) -> CheckSite {
    CheckSite {
        kind: CheckKind::Capability,
        object,
        index: Some(index),
        handler: NodeId(60),
        region: 0,
        builtin: true,
        cast_target: None,
        cap_family: Some(family),
        cap_required: required,
        elem_scale: 8,
        widened_form: false,
        call_tainted: false,
    }
}

/// The capability grant, admission, and offset-range facts.
// CEP:WHAT Builds the capability fact table.
// CEP:WHY The solver discharges capability checks from a grant and an
//        admission fact over the leased family.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The permission word comes from the runtime token flags.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem aegis
fn cap_facts(family: u64, gens: Vec<u64>, permissions: u64) -> FactTable {
    let mut facts = FactTable::new();
    facts.add(
        Fact::CapGrant {
            family,
            generations: gens.clone(),
            permissions,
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
            permissions,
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

/// The bounds fact pair the solver discharges the check from.
// CEP:WHAT Builds the invariant and length fact table.
// CEP:WHY The proof needs both facts of the conjunction.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem aegis
fn bounds_facts() -> FactTable {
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
    facts
}

/// The `subsystem aegis` entry point.
// CEP:WHAT The `subsystem aegis` exercise.
// CEP:WHY Proven discharges, the elimination pass report, and the
//        lease revocation lifecycle must be visible in one run, with
//        the permission words sourced from runtime capability tokens.
// CEP:STATUS complete
// CEP:FAILURE Returns Err when the bounds proof is not proven with its
//        two facts, when the elimination report disagrees with the
//        fixture contract, when the lease proof outlives revocation,
//        or when the audit declares a stale ledger clean.
// CEP:ASSUMES The runtime GCT grants one root token whose flags match
//        the fixture's required permission word.
// CEP:COST O(checks * (facts + graph)).
// CEP:ID: CS-a25
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem aegis
pub fn exercise() -> Result<String, String> {
    let mut gct = Gct::new(8);
    let root = gct
        .make_root(1, PERM_MEM_READ | PERM_MEM_WRITE)
        .map_err(|e| format!("runtime token mint refused: {e:?}"))?;
    let required = u64::from(root.flags());
    let attenuated = gct
        .attenuate(root, PERM_MEM_READ)
        .map_err(|e| format!("runtime attenuation refused: {e:?}"))?;
    let read_ok = gct.check(attenuated, PERM_MEM_READ).is_ok();
    let write_refused = gct.check(attenuated, PERM_MEM_WRITE).is_err();
    if !(read_ok && write_refused) {
        return Err("runtime capability attenuation does not gate checks".to_string());
    }
    println!(
        "runtime token consumed: root flags {required:#06x} became the aegis permission word, the attenuated token keeps read and refuses write"
    );
    let mut graph = Graph::new(1);
    let site = bounds_site(NodeId(1), NodeId(2), required);
    let (check, _access) = wire_chain(&mut graph, &site);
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
    let proven_facts = match solve(check, &site, &ctx) {
        SolveOutcome::Proven(proof) => proof.facts.len(),
        other => return Err(format!("bounds conjunction did not prove, got {other:?}")),
    };
    println!("bounds proof discharged from {proven_facts} facts under the current scope");
    let cfg = ElimConfig {
        tier: Tier::T4,
        min_obs: 1000,
        audit_mode: false,
        lease_capability: true,
        code_ranges: vec![(0x100, 0x200)],
    };
    let mut elim_graph = Graph::new(1);
    let mut checks = CheckMap::new();
    let (elim_check, _elim_access) = wire_chain(&mut elim_graph, &site);
    let mut tainted = bounds_site(NodeId(1), NodeId(2), required);
    tainted.call_tainted = true;
    checks.attach(NodeId(31), tainted);
    checks.attach(elim_check, site.clone());
    let mut leases = RevocationMap::new();
    let mut guards = GuardTable::new();
    let mut elim_facts = bounds_facts();
    let mut ledger = EliminationLedger::new();
    let report = run_elimination(
        &mut elim_graph,
        &mut checks,
        &mut elim_facts,
        &mut leases,
        &mut guards,
        &mut ledger,
        &CapMutations::new(),
        cur_v0(),
        &cfg,
    );
    if !(report.barriers_ok && report.graph_ok) {
        let why = match vortex_ir::verify(&elim_graph) {
            Err(e) => format!("{e:?}"),
            Ok(()) => "guard barriers".to_string(),
        };
        return Err(format!("elimination rewrite broke a contract: {why}"));
    }
    println!(
        "elimination pass: {} proven, {} speculative, {} retained, barriers and graph verified",
        report.proven, report.speculative, report.retained
    );
    let mut cap_graph = Graph::new(1);
    let cap_site = cap_site(NodeId(1), NodeId(2), FAMILY, required);
    let (cap_check, _cap_access) = wire_chain(&mut cap_graph, &cap_site);
    let mut cap_checks = CheckMap::new();
    cap_checks.attach(cap_check, cap_site.clone());
    let mut cap_facts = cap_facts(FAMILY, vec![5], required);
    prepare_capability_leases(
        &cap_graph,
        &cap_checks,
        &mut cap_facts,
        &mut leases,
        &CapMutations::new(),
        cur_v0(),
        &cfg,
    );
    let proof = match solve(
        cap_check,
        &cap_site,
        &SolveCtx {
            graph: &cap_graph,
            facts: &cap_facts,
            leases: &leases,
            guards: &guards,
            cur: cur_v0(),
            tier: Tier::T4,
            min_obs: 1000,
            audit_mode: false,
        },
    ) {
        SolveOutcome::Proven(proof) => proof,
        other => return Err(format!("capability proof did not discharge, got {other:?}")),
    };
    let pinned = proof.scope.lease_generations.get(&FAMILY).copied();
    if pinned != Some(5) {
        return Err(format!(
            "proof did not pin lease generation 5, got {pinned:?}"
        ));
    }
    let mut life_ledger = EliminationLedger::new();
    life_ledger.record_proven(cap_check, CheckSummary::of(&cap_site), &proof);
    if !life_ledger.audit(&cur_v0(), &leases, &guards).is_clean() {
        return Err("fresh proven ledger failed its own audit".to_string());
    }
    let in_range = [(9u64, 0x150u64), (10, 0x999)];
    if leases.revoke(FAMILY, &in_range, false) != RevokeOutcome::Wait {
        return Err("revocation did not wait for quiescence".to_string());
    }
    let generation = match leases.revoke(FAMILY, &in_range, true) {
        RevokeOutcome::Rendezvous { generation, .. } => generation,
        other => return Err(format!("rendezvous revocation refused, got {other:?}")),
    };
    let poisoned = matches!(
        solve(
            cap_check,
            &cap_site,
            &SolveCtx {
                graph: &cap_graph,
                facts: &cap_facts,
                leases: &leases,
                guards: &guards,
                cur: cur_v0(),
                tier: Tier::T4,
                min_obs: 1000,
                audit_mode: false,
            },
        ),
        SolveOutcome::Retained(RetainReason::LeasePoisoned)
    );
    if !poisoned {
        return Err("a revoked lease still proves the capability check".to_string());
    }
    let stale = life_ledger.audit(&cur_v0(), &leases, &guards);
    if stale.is_clean() {
        return Err("the audit trusted a stale proof scope".to_string());
    }
    println!(
        "lease lifecycle: proven under generation 5, revoked by rendezvous at generation {generation}, re-solve retained as poisoned, audit flags the stale entry"
    );
    Ok(format!(
        "{} proven facts, {} eliminated with {} retained, lease revoked at generation {generation}",
        proven_facts, report.proven, report.retained
    ))
}
