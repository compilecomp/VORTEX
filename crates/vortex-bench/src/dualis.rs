// CEP:FILE crates/vortex-bench/src/dualis.rs
// CEP:WHAT DUALIS bench: ledger dispatch decisions across world modes,
//        site planning and guarded dispatch in Closed and Open modes
//        over a sealed speculation ledger.
// CEP:WHY Every speculative call site pays a dispatch decision per
//        call; the per-decision cost across both world modes is the
//        AOT tier's headline dispatch number.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A planning or dispatch error contributes zero to the row
//        checksum, which the archive exposes.
// CEP:ASSUMES The assumption fixture mirrors the invariant tests and
//        both world modes plan the same slot table.
// CEP:COST O(sites x dispatches x 2 modes) per workload run.
// CEP:EVIDENCE cargo run -q -p vortex-bench

//! DUALIS bench module.

use crate::{measure, Row};
use vortex_dualis::dispatch::{
    dispatch_call, plan_dispatch_sites, CallSite, DispatchOutcome, PatchSlotTable,
};
use vortex_dualis::ledger::{
    EpochTable, LedgerBuilder, RuntimeEvent, SpeculationLedger, WorldMode,
};
use vortex_dualis::{Assumption, CodeRange};

/// Patch slot targets of the fixture.
const TARGETS: [u32; 5] = [7, 9, 5, 3, 11];
/// Dispatch decisions per site per mode.
const DISPATCHES_PER_MODE: usize = 200;

/// Builds the assumption fixture.
// CEP:WHAT Wraps the assumption table construction.
// CEP:WHY The ledger's speculation set mirrors the invariant test
//        fixtures: five entries, one profile-biased, one payload-carrying.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn sample_assumptions() -> Vec<Assumption> {
    vec![
        Assumption {
            kind_key: 0,
            subject: 7,
            profile_biased: true,
            payload: None,
            ranges: vec![CodeRange { start: 0, end: 10 }],
        },
        Assumption {
            kind_key: 1,
            subject: 9,
            profile_biased: false,
            payload: None,
            ranges: vec![CodeRange { start: 10, end: 20 }],
        },
        Assumption {
            kind_key: 2,
            subject: 5,
            profile_biased: false,
            payload: None,
            ranges: vec![CodeRange { start: 20, end: 30 }],
        },
        Assumption {
            kind_key: 3,
            subject: 3,
            profile_biased: false,
            payload: Some(42),
            ranges: vec![CodeRange { start: 30, end: 40 }],
        },
        Assumption {
            kind_key: 7,
            subject: 11,
            profile_biased: false,
            payload: None,
            ranges: vec![CodeRange { start: 40, end: 50 }],
        },
    ]
}

/// Builds the sealed ledger fixture.
// CEP:WHAT Seals the non-profile entry after registration.
// CEP:WHY Sealed sites carry no guard and guarded sites carry one, so
//        the bench sees both decision shapes.
// CEP:STATUS complete
// CEP:FAILURE Panics if sealing is refused.
// CEP:ASSUMES The fixture's non-profile entry seals by contract.
// CEP:COST O(entries).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn sealed_ledger() -> SpeculationLedger {
    let mut builder = LedgerBuilder::new();
    for a in sample_assumptions() {
        builder.add(a).expect("fixture assumptions are registered");
    }
    let mut ledger = builder.build();
    ledger.seal(1).expect("no_subclass of a world fact seals");
    ledger
}

/// Accumulates one dispatch decision into the checksum.
// CEP:WHAT Folds one DispatchOutcome into the accumulator.
// CEP:WHY Every decision kind contributes, so a bench that stops
//        dispatching cannot hide behind a constant checksum.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; unknown outcomes contribute one.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn fold_decision(acc: u64, outcome: DispatchOutcome) -> u64 {
    match outcome {
        DispatchOutcome::Dispatch(t) => acc.wrapping_add(u64::from(t)),
        DispatchOutcome::GuardFailed { observed, .. } => acc.wrapping_add(observed),
        DispatchOutcome::LedgerFired(e) => acc.wrapping_add(u64::from(e) + 1),
    }
}

/// Runs the DUALIS bench and appends its row.
// CEP:WHAT Measures site planning and dispatch in both world modes.
// CEP:WHY The workload plans sites, dispatches each site many times in
//        Closed mode, bumps one epoch, and repeats in Open mode, so the
//        row covers guarded, fired, and fresh decisions.
// CEP:STATUS complete
// CEP:FAILURE A failed dispatch contributes its zero path; the checksum
//        exposes a stalled stream.
// CEP:ASSUMES None.
// CEP:COST O(samples x iters x sites x dispatches).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a11
pub fn run(rows: &mut Vec<Row>) {
    let mut ledger = sealed_ledger();
    let note = format!(
        "sites per mode: planned from the sealed ledger; {} dispatches per site per mode",
        DISPATCHES_PER_MODE
    );
    let row = measure("dualis/dispatch_modes", &note, 3, 15, 2, move || {
        let slots = PatchSlotTable::install(&TARGETS);
        let mut epochs = EpochTable::default();
        let mut acc = 0u64;
        let sites =
            plan_dispatch_sites(&ledger, WorldMode::Closed, &epochs, &slots).expect("closed sites");
        let closed: Vec<CallSite> = sites.clone();
        for _ in 0..DISPATCHES_PER_MODE {
            for site in &closed {
                acc = fold_decision(
                    acc,
                    dispatch_call(site, &epochs, &slots, &ledger).expect("closed dispatch"),
                );
            }
        }
        let fired = ledger.on_event(RuntimeEvent::OverrideRegistered { target: 7 }, &mut epochs);
        acc = acc.wrapping_add(match &fired {
            vortex_dualis::ledger::LedgerEffect::EpochBumped { new, .. } => *new,
            _ => 1,
        });
        let open_sites =
            plan_dispatch_sites(&ledger, WorldMode::Open, &epochs, &slots).expect("open sites");
        for _ in 0..DISPATCHES_PER_MODE {
            for site in &open_sites {
                acc = fold_decision(
                    acc,
                    dispatch_call(site, &epochs, &slots, &ledger).expect("open dispatch"),
                );
            }
        }
        acc
    });
    rows.push(row);
}
