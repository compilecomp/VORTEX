// CEP:FILE crates/vortex-passes-memory/tests/memory.rs
// CEP:WHAT End-to-end tests for the memory pass family: Steensgaard and
//        Andersen alias analyses, flow-sensitive strong updates,
//        store-to-load forwarding, allocation elimination, GC barriers,
//        GC tuning, concurrency decisions, unboxing, inline caches, and
//        trace/SLP/parallelism plans.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; these tests are the CEP:EVIDENCE for the crate.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary with the
//        failing line; no panics are expected from pass code.
// CEP:ASSUMES Fixtures satisfy the verifier invariants; arm order
//        follows successor NodeId order.
// CEP:COST Test-only; runtime cost irrelevant.
// CEP:EVIDENCE cargo test -p vortex-passes-memory
//! End-to-end tests for the memory/alias/speculation pass family.

#![forbid(unsafe_code)]

use vortex_ir::{Builder, NodeId, Op, Type};
use vortex_passes_memory::*;

// ---- graph fixture: Start, two allocs, store, load on one region ----
// CEP:WHAT Exercises: alloc store load.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(6 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
fn alloc_store_load() -> (Builder, NodeId, NodeId, NodeId, NodeId) {
    let mut b = Builder::new(2);
    b.start(vec![]);
    let a = b.effectful(
        Op::Allocate,
        Type::Ptr(Box::new(Type::Int64)),
        vec![],
        &[0],
        1 << 0,
    );
    let v = b.effectful(Op::Allocate, Type::Int64, vec![], &[0], 1 << 0);
    let s = b.effectful(Op::Store, Type::Tuple(vec![]), vec![a, v], &[0], 1 << 0);
    let l = b.effectful(Op::Load, Type::Int64, vec![a], &[0], 1 << 0);
    (b, a, v, s, l)
}

// CEP:WHAT Exercises: steensgaard and andersen soundness basics.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(10 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn steensgaard_and_andersen_soundness_basics() {
    let mut p = PointsToProgram::new();
    p.push(Constraint::Base {
        var: LocId(1),
        target: LocId(3),
    });
    p.push(Constraint::Base {
        var: LocId(2),
        target: LocId(3),
    });
    p.push(Constraint::Base {
        var: LocId(4),
        target: LocId(5),
    });
    let st = solve_steensgaard(&p);
    assert!(steensgaard_may_alias(&st, LocId(1), LocId(2)));
    assert!(!steensgaard_may_alias(&st, LocId(1), LocId(4)));
    let an = solve_andersen(&p);
    assert!(andersen_may_alias(&an, (LocId(1), None), (LocId(2), None)));
    assert!(!andersen_may_alias(&an, (LocId(1), None), (LocId(4), None)));
}

// CEP:WHAT Exercises: andersen field sensitivity is precise and total.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(9 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn andersen_field_sensitivity_is_precise_and_total() {
    let mut p = PointsToProgram::new();
    p.push(Constraint::Store {
        base: LocId(7),
        rhs: LocId(1),
        offset: Some(0),
    });
    p.push(Constraint::Store {
        base: LocId(7),
        rhs: LocId(2),
        offset: Some(8),
    });
    p.push(Constraint::Base {
        var: LocId(1),
        target: LocId(9),
    });
    let f = solve_andersen(&p);
    assert!(!andersen_may_alias(
        &f,
        (LocId(7), Some(0)),
        (LocId(7), Some(8))
    ));
    assert!(andersen_may_alias(
        &f,
        (LocId(7), None),
        (LocId(7), Some(0))
    ));
    assert!(!andersen_may_alias(&f, (LocId(1), None), (LocId(2), None)));
    assert!(!f.truncated);
}

// CEP:WHAT Exercises: flow sensitive strong updates kill and revive aliases.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(10 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn flow_sensitive_strong_updates_kill_and_revive_aliases() {
    let mut p = PointsToProgram::new();
    p.push(Constraint::Base {
        var: LocId(1),
        target: LocId(10),
    });
    p.push(Constraint::Base {
        var: LocId(2),
        target: LocId(11),
    });
    let base = solve_andersen(&p);
    let ops = [
        FlowOp::Alloc { dst: LocId(1) },
        FlowOp::Alloc { dst: LocId(2) },
        FlowOp::Store {
            base: LocId(1),
            offset: None,
            rhs: LocId(1),
            definite: true,
        },
        FlowOp::Store {
            base: LocId(2),
            offset: None,
            rhs: LocId(2),
            definite: true,
        },
    ];
    let ff = flow_sensitive(&base, &ops);
    assert!(!ff.may_alias_at(4, LocId(1), LocId(2)));
    let ops2 = [
        FlowOp::Alloc { dst: LocId(1) },
        FlowOp::Store {
            base: LocId(1),
            offset: None,
            rhs: LocId(2),
            definite: true,
        },
    ];
    let ff2 = flow_sensitive(&base, &ops2);
    assert!(ff2.may_alias_at(2, LocId(1), LocId(2)));
}

#[test]
fn modref_projects_callee_effects_through_actuals() {
    let callee = CgNode {
        formals: vec![LocId(FORMAL_BASE)],
        direct_mod: [LocId(FORMAL_BASE)].into(),
        direct_ref: [].into(),
        calls: vec![],
    };
    let caller = CgNode {
        formals: vec![],
        direct_mod: [].into(),
        direct_ref: [].into(),
        calls: vec![CallSite {
            callee: 0,
            actuals: vec![LocId(9)],
            results: vec![],
        }],
    };
    let sums = modref_summaries(&[callee, caller]);
    assert!(sums[&1].mods.contains(&LocId(9)));
}

// CEP:WHAT Exercises: graph assign escape and camt hook.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(9 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn graph_assign_escape_and_camt_hook() {
    let (b, a, v, _s, _l) = alloc_store_load();
    let esc = escape_facts_for_graph(&b.graph);
    assert_eq!(
        esc.facts.get(&(a.0 as u32)),
        Some(&AllocEscape::NonEscaping)
    );
    assert!(matches!(
        esc.facts.get(&(v.0 as u32)),
        Some(AllocEscape::EscapesInto(_))
    ));
    let facts = assign_graph(&b.graph, Level::L2, &esc);
    assert!(facts.non_escaping.contains(&a));
    let camt = publish_camt_facts(&facts.region, true);
    assert!(camt.versioning_available && camt.region_classes >= 2);
    assert!(camt.may_alias_pairs.contains(&(0, 1)));
}

// CEP:WHAT Exercises: store to load forwarding promotes and splices.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(9 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn store_to_load_forwarding_promotes_and_splices() {
    let (mut b, _a, v, _s, l) = alloc_store_load();
    let esc = escape_facts_for_graph(&b.graph);
    let facts = assign_graph(&b.graph, Level::L2, &esc);
    let n = store_to_load_forwarding(&mut b.graph, &facts);
    assert_eq!(n, 1);
    let ln = b.graph.node(l).expect("load node");
    assert_eq!(ln.op, Op::Identity);
    assert_eq!(ln.data, vec![v]);
    assert!(ln.state.is_empty());
}

// CEP:WHAT Exercises: allocation elimination and zero cost lowering.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(18 builder/graph steps).
// CEP:ID: JIT-a285
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn allocation_elimination_and_zero_cost_lowering() {
    let (b, a, _v, _s, _l) = alloc_store_load();
    let esc = escape_facts_for_graph(&b.graph);
    let facts = assign_graph(&b.graph, Level::L2, &esc);
    let mut g = b.graph;
    assert!(allocation_eliminable(&g, &facts, a));
    assert!(eliminate_allocation(&mut g, &facts, a));
    assert_eq!(g.node(a).expect("alloc").op, Op::ConstInt(0));
    // The elimination left no Identity shims in this fixture, so the
    // lowering is a no-op here; the shim case is covered below.
    assert_eq!(lower_zero_cost_abstraction(&mut g), 0);
    // One abstraction shim: an Identity passthrough consumed by an add;
    // the lowering must redirect the consumer edge onto the shim source.
    let mut b2 = Builder::new(1);
    b2.start(vec![]);
    let x = b2.pure(Op::ConstInt(1), Type::Int64, vec![]);
    let shim = b2.pure(Op::Identity, Type::Int64, vec![x]);
    let add = b2.pure(Op::IAdd, Type::Int64, vec![shim, x]);
    let mut g2 = b2.graph;
    assert_eq!(lower_zero_cost_abstraction(&mut g2), 1);
    assert_eq!(g2.node(add).map(|n| n.data.clone()), Some(vec![x, x]));
}

// CEP:WHAT Exercises: gc barrier cards bitmap and cycles.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(15 builder/graph steps).
// CEP:ID: JIT-a286
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn gc_barrier_cards_bitmap_and_cycles() {
    let sites = [
        WriteBarrierSite {
            region: 0,
            target: GcGeneration::Young,
            non_escaping_field: false,
        },
        WriteBarrierSite {
            region: 0,
            target: GcGeneration::Old,
            non_escaping_field: false,
        },
        WriteBarrierSite {
            region: 0,
            target: GcGeneration::Old,
            non_escaping_field: true,
        },
    ];
    let d = write_barrier_elimination(&sites);
    assert_eq!(d[0], BarrierDecision::Eliminate);
    assert_eq!(d[1], BarrierDecision::Keep);
    assert_eq!(d[2], BarrierDecision::Eliminate);
    let cards = card_table_opt(&[
        CardSite {
            card: 1,
            already_dirty: false,
        },
        CardSite {
            card: 2,
            already_dirty: false,
        },
        CardSite {
            card: 3,
            already_dirty: true,
        },
    ]);
    assert_eq!(cards[0], CardAction::Mark);
    assert_eq!(cards[1], CardAction::MergeWithAdjacent);
    assert_eq!(cards[2], CardAction::SkipAlreadyDirty);
    let mut bm = [0u64; 2];
    assert_eq!(heap_bitmap_ops(&mut bm, 0, 64, BitmapOp::Mark), Some(false));
    assert_eq!(heap_bitmap_ops(&mut bm, 0, 64, BitmapOp::Test), Some(true));
    let roots = cycle_collection_roots(&[
        RefNode {
            references: vec![1],
            external_refs: 0,
        },
        RefNode {
            references: vec![0],
            external_refs: 1,
        },
    ]);
    assert_eq!(roots, vec![0]);
}

// CEP:WHAT Exercises: gc tuning tlab regions oops tm.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(13 builder/graph steps).
// CEP:ID: JIT-a287
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn gc_tuning_tlab_regions_oops_tm() {
    let plan = generational_tuning(
        &NurseryStats {
            survival_rate: 0.1,
            allocation_rate_bps: 500_000_000,
            promotion_cost_ratio: 2.0,
        },
        1 << 30,
    );
    assert!(plan.nursery_bytes >= 64 * 1024 && plan.promotion_age_threshold >= 1);
    let t = lower_bump_alloc(&TlabState { top: 3, end: 100 }, 8, 8);
    assert!(t.fast_path && t.new_top == 16);
    let t2 = lower_bump_alloc(&TlabState { top: 3, end: 10 }, 8, 8);
    assert!(!t2.fast_path);
    assert_eq!(
        region_lowering(
            &[RegionAllocSite {
                size: 8,
                in_region: true
            }],
            64
        ),
        RegionLowering::RegionBatch
    );
    let o = compress_oop(1 << 32, 0, (1 << 32) + 12).expect("compress");
    assert_eq!(decompress_oop(1 << 32, 0, o), (1 << 32) + 12);
    assert!(partial_compression_ok((1 << 32) - 1, 0));
    assert!(!partial_compression_ok(1 << 32, 0));
    assert_eq!(
        lower_tm_block(&TmBlock {
            writes_bytes: 8,
            irrevocable: false,
            conflict_rate: 0.1
        }),
        TmDecision::Htm
    );
    assert_eq!(
        lower_tm_block(&TmBlock {
            writes_bytes: 8,
            irrevocable: true,
            conflict_rate: 0.0
        }),
        TmDecision::LockFallback
    );
}

// CEP:WHAT Exercises: concurrency pass family decisions.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(10 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn concurrency_pass_family_decisions() {
    let sites = [
        ConcurrentSite {
            kind: ConcurrentKind::Lock { lock: 1 },
            thread_local: true,
            contention: 0.0,
            hb_established: false,
            aliased_cross_thread: false,
            already_recorded: false,
        },
        ConcurrentSite {
            kind: ConcurrentKind::Lock { lock: 1 },
            thread_local: false,
            contention: 0.5,
            hb_established: false,
            aliased_cross_thread: false,
            already_recorded: false,
        },
        ConcurrentSite {
            kind: ConcurrentKind::Barrier,
            thread_local: false,
            contention: 0.0,
            hb_established: true,
            aliased_cross_thread: false,
            already_recorded: false,
        },
        ConcurrentSite {
            kind: ConcurrentKind::Barrier,
            thread_local: false,
            contention: 0.0,
            hb_established: false,
            aliased_cross_thread: true,
            already_recorded: false,
        },
        ConcurrentSite {
            kind: ConcurrentKind::GcFold,
            thread_local: false,
            contention: 0.0,
            hb_established: false,
            aliased_cross_thread: false,
            already_recorded: true,
        },
        ConcurrentSite {
            kind: ConcurrentKind::Layout { offset: 8, size: 8 },
            thread_local: false,
            contention: 0.0,
            hb_established: false,
            aliased_cross_thread: false,
            already_recorded: false,
        },
        ConcurrentSite {
            kind: ConcurrentKind::Ordered {
                order: MemoryOrder::SeqCst,
            },
            thread_local: false,
            contention: 0.0,
            hb_established: true,
            aliased_cross_thread: false,
            already_recorded: false,
        },
        ConcurrentSite {
            kind: ConcurrentKind::Ordered {
                order: MemoryOrder::Relaxed,
            },
            thread_local: false,
            contention: 0.0,
            hb_established: true,
            aliased_cross_thread: false,
            already_recorded: false,
        },
    ];
    let d = concurrency_pass(&sites);
    assert_eq!(d[0], ConcurrentDecision::Elide);
    assert_eq!(d[1], ConcurrentDecision::Coarsen);
    assert_eq!(d[2], ConcurrentDecision::Elide);
    assert_eq!(d[3], ConcurrentDecision::Keep);
    assert_eq!(d[4], ConcurrentDecision::Elide);
    assert_eq!(d[5], ConcurrentDecision::Pad { pad: 56 });
    assert_eq!(d[6], ConcurrentDecision::Relax(MemoryOrder::Acquire));
    assert_eq!(d[7], ConcurrentDecision::Keep);
}

// CEP:WHAT Exercises: mem opt decisions and alignment.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(18 builder/graph steps).
// CEP:ID: JIT-a288
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn mem_opt_decisions_and_alignment() {
    let mut b = Builder::new(1);
    b.start(vec![]);
    let c64 = b.pure(Op::ConstInt(64), Type::Int64, vec![]);
    let al = infer_alignment(&b.graph, c64);
    assert_eq!(al, 64);
    let co = memory_coalescing(&[
        CoalesceSite {
            base: 1,
            offset: 0,
            width: 4,
            alignment: 8,
        },
        CoalesceSite {
            base: 1,
            offset: 4,
            width: 4,
            alignment: 8,
        },
        CoalesceSite {
            base: 1,
            offset: 8,
            width: 4,
            alignment: 4,
        },
    ]);
    assert_eq!(co[0], CoalesceDecision::Merge(8));
    // Pair (offset 4, width 4, align 8) + (offset 8, width 4): offsets
    // touch, 8 is a legal width, and the first access's proven alignment
    // of 8 covers the merged 8-byte access at its own address, so the
    // pair merges regardless of the second access's individual alignment.
    assert_eq!(co[1], CoalesceDecision::Merge(8));
    let plan = stack_slot_coloring(
        &[
            StackSlot {
                live_start: 0,
                live_end: 10,
                size: 8,
                alignment: 8,
            },
            StackSlot {
                live_start: 10,
                live_end: 20,
                size: 8,
                alignment: 8,
            },
        ],
        false,
    );
    assert_eq!(plan.saved_bytes, 8);
    let nt = non_temporal_eligible(&[NtStore {
        base: 1,
        offset: 0,
        width: 4096,
        exceeds_cache: true,
    }]);
    assert_eq!(nt[0], NtDecision::NonTemporal);
    assert!(field_hoistable(false, false) && !field_hoistable(true, false));
    assert_eq!(write_combining_plan(0, 4, 4, 4), Some(8));
    assert_eq!(primitive_specialize(&[Some(3), Some(3)]), Some(3));
    assert_eq!(
        dictionary_lookup_plan(&[5, 5]),
        LookupOutcome::Monomorphic(5)
    );
    let sc = speculative_class_check(&[(7, 0.99), (8, 0.01)], true);
    assert_eq!(sc, SpecCheckDecision::Hoist(7, true));
}

// CEP:WHAT Exercises: unboxing and object inlining plans.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(12 builder/graph steps).
// CEP:ID: JIT-a289
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn unboxing_and_object_inlining_plans() {
    let mut b = Builder::new(2);
    b.start(vec![]);
    let boxn = b.effectful(
        Op::Allocate,
        Type::Ptr(Box::new(Type::Int64)),
        vec![],
        &[0],
        1 << 0,
    );
    let prim = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let _s = b.effectful(
        Op::Store,
        Type::Tuple(vec![]),
        vec![boxn, prim],
        &[0],
        1 << 0,
    );
    let ld = b.effectful(Op::Load, Type::Int64, vec![boxn], &[0], 1 << 0);
    let esc = escape_facts_for_graph(&b.graph);
    let facts = assign_graph(&b.graph, Level::L2, &esc);
    assert_eq!(unboxing_plan(&b.graph, &facts, boxn), Some(prim));
    let acc = [FieldAccess {
        outer: 1,
        offset: 8,
        is_reference: true,
        inner: Some(2),
    }];
    assert_eq!(object_inlining_plan(&acc, 2), Some(8));
    let _ = ld;
}

// CEP:WHAT Exercises: unboxing plan ignores state chain edges.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(22 builder/graph steps).
// CEP:ID: JIT-a290
// CEP:EVIDENCE cargo test -p vortex-passes-memory
/// Regression for the unboxing consumer-classification bug: an effectful
/// allocation is a region state-chain producer, so the next effect on the
/// chain holds a State edge to it. State edges are chain edges, not value
/// consumers, and must not veto the plan. The pre-fix pass returned None
/// on the first State-edge consumer it met.
#[test]
fn unboxing_plan_ignores_state_chain_edges() {
    // Variant 1: the load follows the allocation on the state chain, so
    // the allocation holds State edges into both the load and the store;
    // the single data-store plus single data-load shape stays eliminable.
    let mut b = Builder::new(2);
    b.start(vec![]);
    let boxn = b.effectful(
        Op::Allocate,
        Type::Ptr(Box::new(Type::Int64)),
        vec![],
        &[0],
        1 << 0,
    );
    let prim = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let ld = b.effectful(Op::Load, Type::Int64, vec![boxn], &[0], 1 << 0);
    let _st = b.effectful(
        Op::Store,
        Type::Tuple(vec![]),
        vec![boxn, prim],
        &[0],
        1 << 0,
    );
    let esc = escape_facts_for_graph(&b.graph);
    let facts = assign_graph(&b.graph, Level::L2, &esc);
    let consumers = b.graph.consumers(boxn);
    assert!(
        consumers
            .iter()
            .any(|(cid, slot)| *cid == ld && *slot == vortex_ir::EdgeSlot::State),
        "fixture must hold a state edge into the load"
    );
    assert_eq!(unboxing_plan(&b.graph, &facts, boxn), Some(prim));

    // Variant 2 (negative): two value loads through the box still veto
    // the plan even when every non-data edge is ignored.
    let mut b2 = Builder::new(2);
    b2.start(vec![]);
    let box2 = b2.effectful(
        Op::Allocate,
        Type::Ptr(Box::new(Type::Int64)),
        vec![],
        &[0],
        1 << 0,
    );
    let prim2 = b2.pure(Op::ConstInt(9), Type::Int64, vec![]);
    let _s2 = b2.effectful(
        Op::Store,
        Type::Tuple(vec![]),
        vec![box2, prim2],
        &[0],
        1 << 0,
    );
    let _l1 = b2.effectful(Op::Load, Type::Int64, vec![box2], &[0], 1 << 0);
    let _l2 = b2.effectful(Op::Load, Type::Int64, vec![box2], &[0], 1 << 0);
    let esc2 = escape_facts_for_graph(&b2.graph);
    let facts2 = assign_graph(&b2.graph, Level::L2, &esc2);
    assert_eq!(unboxing_plan(&b2.graph, &facts2, box2), None);
}

// CEP:WHAT Exercises: jit ic states and speculation.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(14 builder/graph steps).
// CEP:ID: JIT-a291
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn jit_ic_states_and_speculation() {
    let (seen, k1) = ic_update(&[], 3);
    assert_eq!(k1, IcKind::Monomorphic);
    let (seen, k2) = ic_update(&seen, 4);
    assert_eq!(k2, IcKind::Polymorphic);
    let mut seen = seen;
    for t in 5..12 {
        seen = ic_update(&seen, t).0;
    }
    assert_eq!(ic_state(&seen), IcKind::Megamorphic);
    let d = speculative_inline(3, 0.95, 40, 100);
    assert!(matches!(d, SpecDecision::GuardedInline { receiver: 3, .. }));
    let dv = guarded_devirtualization(&[(2, 0.5), (9, 0.99)]);
    assert!(matches!(dv[0], SpecDecision::Generic));
    assert!(matches!(dv[1], SpecDecision::GuardedInline { .. }));
    assert_eq!(specialize_types(&[(1, 5), (2, 9), (3, 1)], 2), vec![2, 1]);
    assert_eq!(method_handle_plan(2, 2, true), HandleKind::DirectCall);
}

// CEP:WHAT Exercises: jit traces slp parallelism and the corrected
//        equal-stride Diophantine distance of the dependence test.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(17 builder/graph steps).
// CEP:ID: JIT-a292
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn jit_traces_slp_and_parallelism() {
    let traces = trace_plan(&[(0, 9_999), (1, 50_000), (2, 20_000)], 2);
    assert_eq!(traces, vec![1, 2]);
    assert_eq!(megamorphic_split(&[1, 1, 2]), Some(vec![1, 2]));
    assert_eq!(megamorphic_split(&[1]), None);
    let groups = slp_pack_plan(&[0, 0, 1], &[0, 8, 100]);
    assert_eq!(groups, vec![vec![0, 1], vec![2]]);
    assert_eq!(
        dependence_direction(8, 0, 16, 24),
        Some((-3, Direction::Anti))
    );
    assert_eq!(
        dependence_direction(16, 0, 8, 8),
        Some((1, Direction::Flow))
    );
    // Equal strides s = 8 divide the offset difference 0 - 16: the
    // Diophantine distance is (0 - 16) / 8 = -2, sink before source.
    assert_eq!(
        dependence_direction(8, 0, 8, 16),
        Some((-2, Direction::Anti))
    );
    let leg = loop_vectorization_legality(&[], true, 64, 8);
    assert_eq!(leg, VecLegality::Vectorize(8));
    let leg2 = loop_vectorization_legality(&[(1, Direction::Flow)], true, 64, 8);
    assert_eq!(leg2, VecLegality::Scalar);
    let par = parallel_legality_plan(&[], &[vec![0, 1]], 128, 64);
    assert!(matches!(
        par,
        ParallelDecision::Parallel {
            polyhedral_entry: true,
            ..
        }
    ));
    assert_eq!(
        simd_intrinsic_lowering(SimdForm::IAddLanes),
        SimdTarget::VectorInstr
    );
    assert_eq!(
        multi_version_plan(false, true),
        VersionPlan::VectorScalar { align_check: true }
    );
}

// CEP:WHAT Exercises: hidden classes and modref contexts.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(8 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn hidden_classes_and_modref_contexts() {
    let edges = [
        ShapeEdge {
            from: 1,
            to: 2,
            prop: 9,
        },
        ShapeEdge {
            from: 3,
            to: 4,
            prop: 7,
        },
    ];
    let plan = hidden_class_plan(&edges, &[1, 3]);
    assert_eq!(plan[0], ShapeAction::TransitionCheck(1, 9, 2));
    assert_eq!(plan[1], ShapeAction::TransitionCheck(3, 7, 4));
    let empty = hidden_class_plan(&[], &[]);
    assert_eq!(empty[0], ShapeAction::GenericFallback);
    let all = context_sensitive_summaries(&[CgNode {
        formals: vec![],
        direct_mod: [LocId(1)].into(),
        direct_ref: [].into(),
        calls: vec![],
    }]);
    assert!(all[&ContextKey {
        callee: 0,
        actuals: vec![]
    }]
        .mods
        .contains(&LocId(1)));
}

// CEP:WHAT Exercises: equal-stride Diophantine dependence distances.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Affine accesses share one induction variable.
// CEP:COST O(1).
// CEP:ID: JIT-a293
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn dependence_direction_equal_stride_diophantine() {
    // s = 8 divides the offset difference 0 - 16: d = -2, sink first.
    assert_eq!(
        dependence_direction(8, 0, 8, 16),
        Some((-2, Direction::Anti))
    );
    assert_eq!(
        dependence_direction(8, 16, 8, 0),
        Some((2, Direction::Flow))
    );
    // s = 8 does not divide 4: no integer distance exists.
    assert_eq!(dependence_direction(8, 0, 8, 4), None);
    // Negative stride: s = -4 divides (8 - 0), d = -2.
    assert_eq!(
        dependence_direction(-4, 8, -4, 0),
        Some((-2, Direction::Anti))
    );
    // Zero strides: loop-invariant addresses collide only when equal.
    assert_eq!(dependence_direction(0, 5, 0, 5), Some((0, Direction::Equal)));
    assert_eq!(dependence_direction(0, 5, 0, 7), None);
}

// CEP:WHAT Exercises: per-context Mod/Ref summaries are stored and
//        transitive through call sites.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Formals are numbered from FORMAL_BASE upward.
// CEP:COST O(3 call-graph nodes).
// CEP:ID: JIT-a294
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn modref_context_summaries_are_stored_and_transitive() {
    let leaf = CgNode {
        formals: vec![LocId(FORMAL_BASE)],
        direct_mod: [LocId(FORMAL_BASE)].into(),
        direct_ref: [].into(),
        calls: vec![],
    };
    // mid has no direct effects: its summary is purely transitive, so a
    // downgraded (direct-only) fallback would leave it empty.
    let mid = CgNode {
        formals: vec![LocId(FORMAL_BASE)],
        direct_mod: [].into(),
        direct_ref: [].into(),
        calls: vec![CallSite {
            callee: 0,
            actuals: vec![LocId(FORMAL_BASE)],
            results: vec![],
        }],
    };
    let caller = CgNode {
        formals: vec![],
        direct_mod: [].into(),
        direct_ref: [].into(),
        calls: vec![CallSite {
            callee: 1,
            actuals: vec![LocId(9)],
            results: vec![],
        }],
    };
    let all = context_sensitive_summaries(&[leaf, mid, caller]);
    let ctx = ContextKey {
        callee: 1,
        actuals: vec![9],
    };
    assert!(all.contains_key(&ctx), "per-context key must be stored");
    assert!(
        all[&ctx].mods.contains(&LocId(FORMAL_BASE)),
        "context entry holds the full fixpoint value"
    );
    let caller_key = ContextKey {
        callee: 2,
        actuals: vec![],
    };
    assert!(
        all[&caller_key].mods.contains(&LocId(9)),
        "transitive mod reaches the caller through the context entry"
    );
}

// CEP:WHAT Exercises: Incl re-fires inside the fixpoint after loads.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Programs are type-safe constraint programs.
// CEP:COST O(4 constraints x ANDERSEN_ROUNDS).
// CEP:ID: JIT-a295
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn andersen_inclusion_reaches_fixpoint_after_loads() {
    let mut p = PointsToProgram::new();
    // pt(1) = {10} and pt(10) = {11}: the load reads 11 through 1.
    p.push(Constraint::Base {
        var: LocId(1),
        target: LocId(10),
    });
    p.push(Constraint::Base {
        var: LocId(10),
        target: LocId(11),
    });
    // The load grows pt(2) inside the fixpoint rounds.
    p.push(Constraint::Load {
        lhs: LocId(2),
        base: LocId(1),
        offset: None,
    });
    // The copy must re-fire after the load to reach the fixpoint.
    p.push(Constraint::Incl {
        src: LocId(2),
        dst: LocId(3),
    });
    let f = solve_andersen(&p);
    assert!(f
        .pt
        .get(&(LocId(2), None))
        .is_some_and(|s| s.contains(&(LocId(11), None))));
    assert!(andersen_may_alias(
        &f,
        (LocId(3), None),
        (LocId(11), None)
    ));
    assert!(!f.truncated);
}

// CEP:WHAT Exercises: store-blocker-load forwarding refusals.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(7 builder/graph steps).
// CEP:EVIDENCE cargo test -p vortex-passes-memory
fn store_blocker_load(blocker: Op) -> (Builder, NodeId, NodeId) {
    let mut b = Builder::new(1);
    b.start(vec![]);
    let addr = b.pure(Op::ConstInt(4096), Type::Int64, vec![]);
    let val = b.pure(Op::ConstInt(7), Type::Int64, vec![]);
    let _st = b.effectful(Op::Store, Type::Tuple(vec![]), vec![addr, val], &[0], 1 << 0);
    let _blk = b.effectful(blocker, Type::Tuple(vec![]), vec![], &[0], 1 << 0);
    let ld = b.effectful(Op::Load, Type::Int64, vec![addr], &[0], 1 << 0);
    (b, addr, ld)
}

// CEP:WHAT Exercises: forwarding never crosses call or collector ops.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Builder inputs satisfy the verifier invariants.
// CEP:COST O(9 builder/graph steps).
// CEP:ID: JIT-a296
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn forwarding_never_crosses_call_or_collector_ops() {
    // Op::Invoke is the call form of this IR; Allocate and Safepoint are
    // the collector-side ops whose state effects block forwarding.
    let blockers = [Op::Invoke, Op::Allocate, Op::Safepoint];
    for blocker in blockers {
        let (mut b, _addr, ld) = store_blocker_load(blocker);
        let esc = escape_facts_for_graph(&b.graph);
        let facts = assign_graph(&b.graph, Level::L2, &esc);
        let promoted = store_to_load_forwarding(&mut b.graph, &facts);
        assert_eq!(promoted, 0, "{blocker:?} must block forwarding");
        let ln = b.graph.node(ld).expect("load node");
        assert_eq!(ln.op, Op::Load, "{blocker:?} keeps the load a load");
    }
}

// CEP:WHAT Exercises: volatile and atomic accesses are kept verbatim.
// CEP:WHY Every owned catalogue item needs observable end-to-end
//        evidence; this assertion is part of that evidence.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES Site facts over-approximate the runtime truth.
// CEP:COST O(2 sites).
// CEP:ID: JIT-a297
// CEP:EVIDENCE cargo test -p vortex-passes-memory
#[test]
fn concurrency_keeps_volatile_and_atomic_accesses() {
    // Both sites carry the exact facts the pre-fix arm used to elide on
    // (hb established and already recorded): the pass must still keep them.
    let sites = [
        ConcurrentSite {
            kind: ConcurrentKind::Volatile,
            thread_local: false,
            contention: 0.0,
            hb_established: true,
            aliased_cross_thread: false,
            already_recorded: true,
        },
        ConcurrentSite {
            kind: ConcurrentKind::Atomic,
            thread_local: false,
            contention: 0.9,
            hb_established: true,
            aliased_cross_thread: true,
            already_recorded: true,
        },
    ];
    let d = concurrency_pass(&sites);
    assert_eq!(d[0], ConcurrentDecision::Keep);
    assert_eq!(d[1], ConcurrentDecision::Keep);
}
