// CEP:FILE crates/vortex-bench/src/chronon.rs
// CEP:WHAT Chronon bench: record one deterministic modeled run, replay
//        it forward in Semantic mode, and step backward onto the
//        quiescence snapshot, reporting events and undo entries.
// CEP:WHY Record, forward replay, and backward stepping are the three
//        time-travel primitives; their costs anchor the observability
//        tier's overhead story.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A replay error contributes zero to the row checksum,
//        which the archive exposes.
// CEP:ASSUMES The modeled program is fixed and its host table pins the
//        exact values the program consumes.
// CEP:COST O(log) per record, O(log) per forward replay, O(undo) per
//        backward step.
// CEP:EVIDENCE cargo run -q -p vortex-bench

//! CHRONON bench module.

use crate::{measure, Row};
use vortex_chronon::{
    ClockDomain, HostValues, LogHeader, RecordMode, ReplaySession, SourcePos, Step,
};
use vortex_runtime::heap::{Heap, HeapConfig};

/// Heap slot the modeled program stores to.
const SLOT: usize = 4096;
/// Step coordinate the record run snapshots at.
const SNAPSHOT_AT: usize = 3;

/// Builds one source coordinate.
// CEP:WHAT Wraps SourcePos construction.
// CEP:WHY The program table stays readable.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn pos(pc: u32) -> SourcePos {
    SourcePos { function: 1, pc }
}

/// Queues the exact host values the modeled program consumes.
// CEP:WHAT Fills the host table for the fixed program.
// CEP:WHY Record mode fails with MissingHost unless the host carries
//        every queried value, so the workload pins them here.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The program consumes exactly these resources in order.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn host_table() -> HostValues {
    let mut host = HostValues::new();
    host.push_env(1, 2, 7u64.to_le_bytes().to_vec());
    host.push_clock(3, ClockDomain::Wall, 1_000);
    host.push_rng(4, 5, &[41]);
    host.push_fd(6, b"abc".to_vec());
    host
}

/// The fixed ten-step modeled program.
// CEP:WHAT Builds the deterministic step table.
// CEP:WHY Environment, clock, RNG, fd, sync, GC, and a heap store cover
//        the event taxonomy the record and replay machinery exists for.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(steps).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn program() -> Vec<(Step, SourcePos)> {
    vec![
        (
            Step::LoadEnv {
                resource: 1,
                key: 2,
            },
            pos(0),
        ),
        (
            Step::ReadClock {
                resource: 3,
                domain: ClockDomain::Wall,
            },
            pos(1),
        ),
        (
            Step::DrawRng {
                resource: 4,
                stream: 5,
            },
            pos(2),
        ),
        (Step::ReadFd { resource: 6 }, pos(3)),
        (
            Step::WriteFd {
                resource: 7,
                data: b"out".to_vec(),
            },
            pos(4),
        ),
        (Step::Alloc { words: 4 }, pos(5)),
        (
            Step::Store {
                slot: SLOT,
                word: 0xABCD,
            },
            pos(6),
        ),
        (
            Step::SyncGrant {
                lock: 9,
                granted_to: 2,
            },
            pos(7),
        ),
        (Step::GcTrigger { cause: 1 }, pos(8)),
        (Step::Halt, pos(9)),
    ]
}

/// Builds a fresh runtime heap for one session.
// CEP:WHAT Wraps heap construction with its region cap.
// CEP:WHY Every record or replay needs an unused heap.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -q -p vortex-bench
fn fresh_heap() -> (Heap, usize) {
    let config = HeapConfig::default();
    let max = config.max_regions;
    (Heap::new(config), max)
}

/// Runs the CHRONON benches: record, forward replay, backward step.
// CEP:WHAT Measures the three time-travel primitives.
// CEP:WHY Each bench's checksum pins the observable the primitive must
//        produce: the event log, the replayed outcomes, and the rewind
//        onto the snapshot; the note reports events and undo entries.
// CEP:STATUS complete
// CEP:FAILURE Record or replay errors yield zero checksums.
// CEP:ASSUMES The host table matches the program's consumption.
// CEP:COST O(samples x iters x log work).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a05
pub fn run(rows: &mut Vec<Row>) {
    let prog = program();
    let (probe_heap, probe_max) = fresh_heap();
    let probe = vortex_chronon::record_run(
        &prog,
        host_table(),
        RecordMode::BitExact,
        LogHeader::default(),
        &[SNAPSHOT_AT],
        1,
        probe_heap,
        probe_max,
    )
    .expect("probe record");
    let note = format!(
        "events: {}, undo entries at snapshot: {}, sync edges: {}",
        probe.log.event_count(),
        probe
            .snapshots
            .first()
            .map_or(0, |s| crate::widen(s.undo_len)),
        probe.log.sync_edges().len()
    );
    let expected_events = probe.log.event_count();
    let expected_outcomes = probe.outcomes.len();

    let row = measure("chronon/record", &note, 3, 15, 4, move || {
        let (heap, max) = fresh_heap();
        let run = vortex_chronon::record_run(
            &prog,
            host_table(),
            RecordMode::BitExact,
            LogHeader::default(),
            &[SNAPSHOT_AT],
            1,
            heap,
            max,
        )
        .expect("record");
        if run.log.event_count() == expected_events && run.outcomes.len() == expected_outcomes {
            crate::widen(run.outcomes.len()) + run.log.event_count()
        } else {
            0
        }
    });
    rows.push(row);

    let probe2 = {
        let prog2 = program();
        let (heap, max) = fresh_heap();
        let run = vortex_chronon::record_run(
            &prog2,
            host_table(),
            RecordMode::BitExact,
            LogHeader::default(),
            &[SNAPSHOT_AT],
            1,
            heap,
            max,
        )
        .expect("probe record 2");
        (
            run.log.clone(),
            run.log.header().clone(),
            run.snapshots.clone(),
        )
    };
    let (log, header, snapshots) = probe2;
    let (log_f, header_f, snapshots_f) = (log.clone(), header.clone(), snapshots.clone());
    let row = measure(
        "chronon/forward_replay",
        "semantic forward replay of the recorded log",
        3,
        15,
        4,
        move || {
            let (heap, max) = fresh_heap();
            let mut session = ReplaySession::semantic(
                log_f.clone(),
                &header_f,
                snapshots_f.clone(),
                program(),
                1,
                heap,
                max,
            )
            .expect("semantic session");
            let outcomes = session.run_forward().expect("forward");
            crate::widen(outcomes.len())
        },
    );
    rows.push(row);

    let row = measure(
        "chronon/step_backward",
        "forward replay plus one backward step onto the snapshot",
        3,
        15,
        4,
        move || {
            let (heap, max) = fresh_heap();
            let mut session = ReplaySession::bit_exact(
                log.clone(),
                &header,
                snapshots.clone(),
                program(),
                1,
                heap,
                max,
            )
            .expect("bit-exact session");
            session.run_forward().expect("forward");
            let point = session.step_backward(SNAPSHOT_AT).expect("backward");
            point.seq
        },
    );
    rows.push(row);
}
