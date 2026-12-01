// CEP:FILE crates/vortex-opt/tests/guard_reorder.rs
// CEP:WHAT Guard anti-reorder tests (Aegis design, owned scheduling
//        extension): barrier-flagged guards never reorder across each
//        other or the guarded access.
// CEP:WHY The Aegis owned scheduling extension requires fence edges
//        around guard nodes; these tests pin both the builder and the
//        validator to that invariant.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt
//! Guard anti-reorder tests (Aegis design, owned scheduling extension):
//! barrier-flagged guards never reorder across each other or the
//! guarded access.

use vortex_opt::mach::{MInstr, MOp, MachineFunction};
use vortex_opt::sched::{
    build_dependencies, build_dependencies_with_guards, is_ordering_barrier, list_schedule,
    validate, validate_with_guards, TargetModel,
};

// CEP:WHAT Builds a three-instruction function: alu, guard, load-shaped
//        alu.
// CEP:WHY The anti-reorder tests need one barrier-flagged guard between
//        two ordinary instructions.
// CEP:STATUS complete
// CEP:FAILURE Panics on construction failure; the shape is static.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt
fn guard_block() -> (MachineFunction, Vec<bool>) {
    let mut func = MachineFunction::default();
    func.instrs = vec![
        MInstr {
            op: MOp::AddRR,
            operands: vec![1, 2],
            label: None,
        },
        MInstr {
            op: MOp::AddRR,
            operands: vec![3, 4],
            label: None,
        },
        MInstr {
            op: MOp::AddRR,
            operands: vec![5, 6],
            label: None,
        },
    ];
    (func, vec![false, true, false])
}

// CEP:WHAT Barrier-flagged guards produce fence edges in the dependency
//        graph and list scheduling keeps them in place.
// CEP:WHY The Aegis owned scheduling extension: guards never reorder
//        across each other or the guarded access.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt
// CEP:ID: JIT-z17
#[test]
fn guard_barrier_never_reorders() {
    let (func, flags) = guard_block();
    assert!(is_ordering_barrier(&flags, 1));
    assert!(!is_ordering_barrier(&flags, 0));
    // The guarded access (index 2) cannot cross the guard (index 1):
    // fence edges exist in both directions.
    let deps = build_dependencies_with_guards(&func, &flags);
    assert!(deps
        .iter()
        .any(|e| e.ordering_only && e.from == 1 && e.to == 2));
    assert!(deps
        .iter()
        .any(|e| e.ordering_only && e.from == 0 && e.to == 1));
    let schedule = list_schedule(&func, &deps, TargetModel::default());
    let cycle_of = |i: usize| {
        schedule
            .iter()
            .find(|s| s.index == i)
            .map(|s| s.cycle)
            .unwrap_or(0)
    };
    assert!(cycle_of(1) <= cycle_of(2));
    assert!(cycle_of(0) <= cycle_of(1));
    validate_with_guards(&func, &deps, &schedule, TargetModel::default(), 1, &flags)
        .expect("schedule respects guard barriers");
}

// CEP:WHAT A schedule that sinks the guard below a later instruction is
//        rejected by validation.
// CEP:WHY Validation must enforce the anti-reorder invariant, not just
//        the builder.
// CEP:STATUS complete
// CEP:FAILURE A failing assertion aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-opt
#[test]
fn guard_sinking_rejected_by_validation() {
    let (func, flags) = guard_block();
    let deps = build_dependencies(&func);
    // Swap the guard (1) and the later instruction (2).
    let bad = vec![
        vortex_opt::sched::Scheduled { index: 0, cycle: 0 },
        vortex_opt::sched::Scheduled { index: 2, cycle: 1 },
        vortex_opt::sched::Scheduled { index: 1, cycle: 2 },
    ];
    validate(&func, &deps, &bad, TargetModel::default(), 1).expect("base rules pass");
    assert!(validate_with_guards(&func, &deps, &bad, TargetModel::default(), 1, &flags).is_err());
    // Without barrier flags the same schedule stays valid.
    let no_flags = vec![false, false, false];
    validate_with_guards(&func, &deps, &bad, TargetModel::default(), 1, &no_flags)
        .expect("no barriers, no anti-reorder constraint");
}
