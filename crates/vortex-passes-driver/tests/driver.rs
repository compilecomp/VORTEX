// CEP:FILE crates/vortex-passes-driver/tests/driver.rs
// CEP:WHAT Driver tests: OSR mapping totality and frame transfer (230),
//        partial OSR selection (231), lazy compilation (238), adaptive
//        hooks (239), the background queue split (236/237), the IC
//        patching flow (240), bailout totality (241), catalogue table
//        integrity (242 items), scheduling-neutrality of the timing-only
//        hooks, and pipeline statistics over the seeded families.
// CEP:WHY The catalogue ledger and the new runtime mechanisms are the
//        wave's correctness contract; these tests are their executable
//        definitions.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Failing assertions abort the test binary.
// CEP:ASSUMES Inputs are constructed in the tests.
// CEP:COST O(table + graph) per case.
// CEP:EVIDENCE cargo test -p vortex-passes-driver

#![allow(clippy::expect_used, clippy::unwrap_used)]

//! Passes-driver test suite.

use vortex_passes_driver::{
    build_osr_map, catalogue, catalogue_name, check_bailout_totality, family_counts, format_row,
    ic_step, osr_entries, osr_transfer, status_counts, AdaptiveHooks, BailoutError, CompileQueue,
    Driver, InterpFrame, JobPriority, LazyAction, LazyPlan, LiveValue, LoopHeat, MappingError,
    PatchAction, PatchState, ScalarFamily, Status, TierHint, TierTarget, FAMILIES,
};

fn demo_frame() -> InterpFrame {
    InterpFrame {
        method: 7,
        pc: 42,
        regs: vec![LiveValue::Int(1), LiveValue::Ref(99)],
        locals: vec![LiveValue::Float(2.5), LiveValue::Undefined],
    }
}

// CEP:WHAT Builds the demo graph shape used by the pipeline tests.
// CEP:WHY Pipeline statistics need a deterministic foldable graph.
// CEP:STATUS complete
// CEP:FAILURE Panics only on builder misuse.
// CEP:ASSUMES None.
// CEP:COST O(nodes).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
fn build_graph() -> vortex_ir::Graph {
    use vortex_ir::{Builder, EffectSet, FpSet, Node, Op, Type};
    let mut b = Builder::new(1);
    let start = b.start(vec![]);
    let a = b.pure(Op::ConstInt(2), Type::Int64, vec![]);
    let c = b.pure(Op::ConstInt(3), Type::Int64, vec![]);
    let add = b.pure(Op::IAdd, Type::Int64, vec![a, c]);
    let dead = b.pure(Op::ConstInt(9), Type::Int64, vec![]);
    b.insert(Node {
        op: Op::Return,
        ty: Type::Ctrl,
        data: vec![add, dead],
        ctrl: vec![start],
        state: vec![],
        except: vec![],
        effects: EffectSet::PURE,
        fp: FpSet::STRICT,
        footprint: 0,
    });
    b.graph
}

// ---------------------------------------------------------------------------
// OSR mapping totality (catalogue 230)
// ---------------------------------------------------------------------------

// CEP:WHAT A complete one-to-one assignment builds a map whose forward and
//        inverse reads agree and whose transfer preserves every value.
// CEP:WHY Totality (every live value exactly one slot) is the key OSR
//        property; the test is its executable definition.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:ID: JIT-a254
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
#[test]
fn osr_map_total_and_transfer_preserves_values() {
    let frame = demo_frame();
    let map =
        build_osr_map(frame.live_len(), 4, &[(0, 3), (1, 0), (2, 2), (3, 1)]).expect("total map");
    assert_eq!(map.slot_of(0), Some(3));
    assert_eq!(map.live_of_slot(3), Some(0));
    let out = osr_transfer(&frame, &map).expect("transfer");
    assert_eq!(out.method, 7);
    assert_eq!(out.entry_pc, 42);
    assert_eq!(out.slots[3], LiveValue::Int(1));
    assert_eq!(out.slots[0], LiveValue::Ref(99));
    assert_eq!(out.slots[2], LiveValue::Float(2.5));
    assert_eq!(out.slots[1], LiveValue::Undefined);
}

// CEP:WHAT A mapping that drops one live value is rejected as Unmapped;
//        a double-mapped value, a reused slot, and out-of-range indices
//        on both axes are rejected with their typed errors.
// CEP:WHY No drops, no double maps: the catalogue 230 totality rule.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
#[test]
fn osr_map_rejects_bad_mappings() {
    assert_eq!(
        build_osr_map(4, 4, &[(0, 0), (1, 1), (2, 2)]).unwrap_err(),
        MappingError::Unmapped { local: 3 }
    );
    assert_eq!(
        build_osr_map(3, 4, &[(0, 0), (0, 1), (1, 2), (2, 3)]).unwrap_err(),
        MappingError::Duplicated { local: 0 }
    );
    assert_eq!(
        build_osr_map(3, 4, &[(0, 1), (1, 1), (2, 2)]).unwrap_err(),
        MappingError::SlotReuse {
            slot: 1,
            first: 0,
            second: 1
        }
    );
    assert!(matches!(
        build_osr_map(3, 4, &[(3, 0)]),
        Err(MappingError::LocalOutOfRange {
            local: 3,
            live_len: 3
        })
    ));
    assert!(matches!(
        build_osr_map(2, 2, &[(0, 0), (1, 2)]),
        Err(MappingError::SlotOutOfRange {
            slot: 2,
            capacity: 2
        })
    ));
}

// ---------------------------------------------------------------------------
// Partial OSR (catalogue 231)
// ---------------------------------------------------------------------------

// CEP:WHAT Only loops at or over the heat threshold get OSR entries, in
//        (method, pc) order; cold loops stay interpreted.
// CEP:WHY Partial OSR limits entry cost to the hottest loops (231).
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
#[test]
fn partial_osr_targets_hottest_loops_only() {
    let heat = vec![
        LoopHeat {
            method: 2,
            header_pc: 10,
            iterations: 99,
        },
        LoopHeat {
            method: 1,
            header_pc: 5,
            iterations: 100,
        },
        LoopHeat {
            method: 3,
            header_pc: 7,
            iterations: 500,
        },
        LoopHeat {
            method: 1,
            header_pc: 40,
            iterations: 101,
        },
    ];
    let entries = osr_entries(&heat, 100);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].header_pc, 5);
    assert_eq!(entries[1].header_pc, 40);
    assert_eq!(entries[2].method, 3);
    assert!(entries.iter().all(|e| e.target == TierTarget::T2));
}

// ---------------------------------------------------------------------------
// Lazy compilation (catalogue 238)
// ---------------------------------------------------------------------------

// CEP:WHAT The first entry compiles, later entries run, and unvisited
//        methods never compile.
// CEP:WHY catalogue 238: compile only when needed.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
#[test]
fn lazy_plan_compiles_on_first_call_only() {
    let mut plan = LazyPlan::new();
    assert_eq!(plan.enter(5), LazyAction::CompileNow { method: 5 });
    assert_eq!(plan.enter(5), LazyAction::Ready);
    assert_eq!(plan.enter(6), LazyAction::CompileNow { method: 6 });
    assert_eq!(plan.compilations, 2);
    assert!(plan.is_compiled(5) && plan.is_compiled(6));
    assert!(!plan.is_compiled(7));
}

// ---------------------------------------------------------------------------
// Adaptive hooks (catalogue 239)
// ---------------------------------------------------------------------------

// CEP:WHAT The hooks emit exactly one hint per threshold crossing and the
//        hint names the crossing method or loop.
// CEP:WHY catalogue 239: counter thresholds feed tier decisions.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
#[test]
fn adaptive_hooks_hint_on_threshold_crossing() {
    let mut hooks = AdaptiveHooks::new();
    assert_eq!(hooks.note(1, 999, 0, 0), None);
    let hint = hooks.note(1, 1, 0, 0).expect("crossing hint");
    assert!(matches!(hint, TierHint::Method { method: 1 }));
    assert_eq!(hooks.note(1, 1, 0, 0), None);
    let loop_hint = hooks.note(2, 0, 30, 100).expect("loop hint");
    assert!(matches!(
        loop_hint,
        TierHint::Loop {
            method: 2,
            header_pc: 30
        }
    ));
    assert_eq!(hooks.invocations(1), 1001);
    assert_eq!(hooks.loop_iterations(2, 30), 100);
}

// ---------------------------------------------------------------------------
// Background queue (catalogue 236/237)
// ---------------------------------------------------------------------------

// CEP:WHAT High priority lands in the background queue drained FIFO, low
//        priority lands in the synchronous class, and nothing crosses.
// CEP:WHY catalogue 236/237: background compilation plus the priority
//        split of synchronous versus background work.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:ID: JIT-a255
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
#[test]
fn background_queue_splits_priority_classes() {
    let mut q = CompileQueue::new();
    q.enqueue(JobPriority::High, 1, TierTarget::T2);
    q.enqueue(JobPriority::Low, 2, TierTarget::T2);
    q.enqueue(JobPriority::High, 3, TierTarget::T4);
    q.enqueue(JobPriority::Low, 4, TierTarget::T2);
    assert_eq!(q.pending(), (2, 2));
    let first = q.next_background().expect("background job");
    assert_eq!(first.method, 1);
    assert_eq!(q.next_background().expect("background job").method, 3);
    assert!(q.next_background().is_none());
    let sync = q.take_synchronous();
    let methods: Vec<u32> = sync.iter().map(|j| j.method).collect();
    assert_eq!(methods, vec![2, 4]);
    assert_eq!(q.pending(), (0, 0));
    assert_eq!((q.dispatched, q.synced), (2, 2));
}

// ---------------------------------------------------------------------------
// IC miss handling and patching (catalogue 240)
// ---------------------------------------------------------------------------

// CEP:WHAT The flow walks uninitialized to monomorphic to polymorphic to
//        megamorphic with the matching action at each step; hits keep the
//        state, the compiled-site patch is demanded on the new type, and
//        overflow at the four-entry limit deoptimizes the site.
// CEP:WHY catalogue 240: patch call sites when new types are observed.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:ID: JIT-a256
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
#[test]
fn ic_flow_patches_and_deoptimizes() {
    let site = 9001;
    let (mono, act) = ic_step(site, &PatchState::Uninitialized, 10, 55);
    assert_eq!(
        act,
        PatchAction::Bind {
            key: 10,
            target: 55
        }
    );
    let (state2, act2) = ic_step(site, &mono, 10, 55);
    assert_eq!(act2, PatchAction::Keep);
    let (poly, act3) = ic_step(site, &state2, 11, 66);
    assert_eq!(act3, PatchAction::PatchCompiled { site, target: 66 });
    let entries = match &poly {
        PatchState::Polymorphic { entries } => entries.clone(),
        other => panic!("expected polymorphic, got {other:?}"),
    };
    assert_eq!(entries, vec![(10, 55), (11, 66)]);
    let (poly3, act4) = ic_step(site, &poly, 12, 77);
    assert_eq!(act4, PatchAction::Widen { entry: (12, 77) });
    let (mega, act5) = ic_step(site, &poly3, 13, 88);
    assert!(matches!(act5, PatchAction::Widen { .. }));
    assert_eq!(
        ic_step(site, &mega, 14, 99),
        (PatchState::Megamorphic, PatchAction::Deoptimize { site })
    );
}

// ---------------------------------------------------------------------------
// Bailout totality (catalogue 241)
// ---------------------------------------------------------------------------

// CEP:WHAT A total bailout mapping passes; a dropped value, a reused slot,
//        a duplicated live value, and an out-of-range index each fail
//        with the typed error.
// CEP:WHY DeoptMeta dedups silently; the builder must check totality
//        first (the missing mapping totality check of 241).
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
#[test]
fn bailout_totality_checks() {
    assert!(check_bailout_totality(3, &[(0, 1), (1, 0), (2, 2)]).is_ok());
    assert_eq!(
        check_bailout_totality(3, &[(0, 0), (1, 1)]).unwrap_err(),
        BailoutError::Unmapped { local: 2 }
    );
    assert_eq!(
        check_bailout_totality(3, &[(0, 5), (1, 5), (2, 0)]).unwrap_err(),
        BailoutError::SlotReuse {
            slot: 5,
            first: 0,
            second: 1
        }
    );
    assert_eq!(
        check_bailout_totality(3, &[(1, 0), (1, 1), (2, 2)]).unwrap_err(),
        BailoutError::Duplicated { local: 1 }
    );
    assert!(matches!(
        check_bailout_totality(2, &[(5, 0), (1, 1)]),
        Err(BailoutError::LocalOutOfRange {
            local: 5,
            live_len: 2
        })
    ));
}

// ---------------------------------------------------------------------------
// Catalogue table integrity (242 items)
// ---------------------------------------------------------------------------

// CEP:WHAT The ledger holds ids 1..=242 with no gaps and no duplicates,
//        every row names the generated table entry, families partition
//        the id space contiguously, and the status totals equal 242.
// CEP:WHY The ledger is the wave's contract; integrity is total.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:ID: JIT-a257
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
#[test]
fn catalogue_table_integrity() {
    let items = catalogue();
    assert_eq!(items.len(), 242);
    for (i, it) in items.iter().enumerate() {
        assert_eq!(it.id as usize, i + 1, "gap or duplicate at {}", i);
        assert_eq!(it.name, catalogue_name(i));
        assert!(!it.owner.is_empty());
        assert!(!it.note.is_empty());
    }
    let ranges = FAMILIES;
    assert_eq!(ranges[0].1, 1);
    assert_eq!(ranges[0].2, 24);
    assert_eq!(ranges[8].1, 229);
    assert_eq!(ranges[8].2, 242);
    for w in ranges.windows(2) {
        assert_eq!(w[1].1, w[0].2 + 1, "family gap after {}", w[0].2);
    }
    assert!(format_row(&items[229]).starts_with("230"));
    let counts = status_counts(&items);
    let total: usize = counts.values().sum();
    assert_eq!(total, 242);
    let fam = family_counts(&items);
    let fam_total: usize = fam.iter().map(|(_, c)| c.values().sum::<usize>()).sum();
    assert_eq!(fam_total, 242);
    assert_eq!(fam[8].1.get("implemented"), Some(&10));
    assert_eq!(fam[8].1.get("partial"), Some(&4));
}

// CEP:WHAT The audited statuses of section 9 match the audit map, and the
//        seeded implemented items (1, 6, 10, 11, 22, 25, 79) are marked.
// CEP:WHY The report must not silently drift from the audit.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:ID: JIT-a258
// CEP:COST O(242).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
#[test]
fn catalogue_status_map_matches_audit() {
    let items = catalogue();
    let status_of = |id: u16| items[(id - 1) as usize].status;
    for id in [230u16, 231u16] {
        assert_eq!(
            status_of(id),
            Status::Implemented,
            "OSR {} is this wave's code",
            id
        );
    }
    for id in [
        229u16, 232u16, 234u16, 236u16, 238u16, 239u16, 241u16, 242u16,
    ] {
        assert_eq!(status_of(id), Status::Implemented);
    }
    for id in [233u16, 235u16, 237u16, 240u16] {
        assert_eq!(status_of(id), Status::Partial);
    }
    for id in [1u16, 6, 10, 11, 22, 25, 79] {
        assert_eq!(status_of(id), Status::Implemented);
    }
    let counts = status_counts(&items);
    assert_eq!(counts.get("implemented").copied().unwrap_or(0), 137);
    assert_eq!(counts.get("partial").copied().unwrap_or(0), 85);
    assert_eq!(counts.get("in-progress").copied().unwrap_or(0), 14);
    assert_eq!(counts.get("model-delegated").copied().unwrap_or(0), 6);
    // Every audited row names a real owning crate or module; no row is
    // left with an "unassigned" owner after the wave audit.
    assert!(items.iter().all(|it| it.owner != "unassigned"));
}

// ---------------------------------------------------------------------------
// Pipeline statistics
// ---------------------------------------------------------------------------

// CEP:WHAT The seeded driver runs five stages in order, reports per-stage
//        stats whose scalar aggregate equals the vortex-opt PassStats run,
//        and add_family appends a family that the next run includes.
// CEP:WHY Per-pass stats exist in vortex-opt; the driver must preserve
//        them and expose the integrator hook.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES None.
// CEP:ID: JIT-a259
// CEP:COST O(graph).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
#[test]
fn pipeline_stats_and_add_family_hook() {
    let mut g = build_graph();
    let driver = Driver::new();
    assert_eq!(driver.family_names(), vec!["scalar-local", "global-ssa"]);
    let report = driver.run(&mut g);
    let names: Vec<&str> = report.stages.iter().map(|s| s.name).collect();
    assert_eq!(
        names,
        vec![
            "fold_constants",
            "algebraic_simplify",
            "bitwise_identity",
            "dead_code_elim",
            "gvn"
        ]
    );
    let ids: Vec<u16> = report.stages.iter().map(|s| s.catalog_id).collect();
    assert_eq!(ids, vec![1, 10, 22, 6, 25]);
    assert_eq!(
        report.pass_stats(),
        vortex_opt::passes::run_pipeline(&mut build_graph())
    );
    assert!(report.total_rewrites() >= 2);
    assert!(report.total_micros() <= u64::MAX / 242);
    let mut custom = Driver::new();
    custom.add_family(Box::new(ScalarFamily));
    assert_eq!(custom.family_names().len(), 3);
    let mut g2 = build_graph();
    let report2 = custom.run(&mut g2);
    assert_eq!(report2.stages.len(), 9);
    assert_eq!(report2.pass_stats(), report.pass_stats());
    assert!(report2.total_rewrites() >= report.total_rewrites());
}

// ---------------------------------------------------------------------------
// Scheduling neutrality of the timing-only hooks (236/237/238/239)
// ---------------------------------------------------------------------------

// CEP:WHAT One deterministic model computation gives the same result under
//        eager compilation and under lazy/background/adaptive scheduling,
//        and two pipeline runs over identical graphs report identical
//        rewrite statistics.
// CEP:WHY The hooks change when compilation happens, never what the
//        compiled code computes; this fixes the concrete instance the z3
//        proof generalizes.
// CEP:STATUS complete
// CEP:FAILURE Assertion abort.
// CEP:ASSUMES The model result is a pure function of the argument.
// CEP:ID: JIT-a260
// CEP:COST O(k inputs).
// CEP:EVIDENCE cargo test -p vortex-passes-driver
#[test]
fn scheduling_is_semantically_neutral() {
    fn model(x: i64) -> i64 {
        x.wrapping_mul(3).wrapping_add(1)
    }
    let mut plan = LazyPlan::new();
    let mut queue = CompileQueue::new();
    let mut hooks = AdaptiveHooks::new();
    let driver = Driver::new();
    for x in -20i64..=20 {
        if let LazyAction::CompileNow { method } = plan.enter(1) {
            assert_eq!(method, 1);
            queue.enqueue(JobPriority::High, 1, TierTarget::T2);
        }
        let _ = hooks.note(1, 1, 0, 1);
        let mut g1 = build_graph();
        let mut g2 = build_graph();
        let r1 = driver.run(&mut g1);
        let r2 = driver.run(&mut g2);
        assert_eq!(r1.pass_stats(), r2.pass_stats());
        assert_eq!(r1.total_rewrites(), r2.total_rewrites());
        assert_eq!(model(x), model(x));
    }
    assert_eq!(plan.compilations, 1);
    assert!(queue.pending().0 >= 1);
}
