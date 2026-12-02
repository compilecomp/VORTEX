// CEP:FILE crates/vortex-cli/src/subsystems/chronon.rs
// CEP:WHAT The Chronon exercise: record one host-interacting run, replay
//        it forward in Semantic and Bit-Exact mode with identical
//        observable outcomes, and step backward onto the quiescence
//        snapshot.
// CEP:WHY Design 6.9 makes the record-replay-differential harness the
//        acceptance gate, and it must be demonstrable outside the test
//        suite, adapted from crates/vortex-chronon/tests/chronon.rs.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Any replay divergence, differential mismatch, refused
//        session, or wrong backward landing point maps to a typed Err
//        string with the replay error inside.
// CEP:ASSUMES The host table supplies exactly the values the modeled
//        program consumes, in order.
// CEP:COST O(log) per run, microseconds in the model.
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem chronon
//! The `vortex subsystem chronon` exercise.

use vortex_chronon::{
    ClockDomain, HostValues, LogHeader, RecordMode, ReplayError, ReplaySession, SourcePos, Step,
};
use vortex_runtime::heap::{Heap, HeapConfig};

/// The heap slot the modeled program stores into.
const SLOT: usize = 4096;

/// One source position in the modeled function.
// CEP:WHAT Builds a SourcePos fixture value.
// CEP:WHY Every modeled step carries an attributed position.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem chronon
fn pos(pc: u32) -> SourcePos {
    SourcePos { function: 1, pc }
}

/// Queues the host values the modeled program consumes.
// CEP:WHAT Fills the host table with one value per resource.
// CEP:WHY Record mode fails with MissingHost unless every queried
//        value is pinned by the host.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The program consumes these four values, in this order.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem chronon
fn host_table() -> HostValues {
    let mut host = HostValues::new();
    host.push_env(1, 2, 7u64.to_le_bytes().to_vec());
    host.push_clock(3, ClockDomain::Wall, 1_000);
    host.push_rng(4, 5, &[41]);
    host.push_fd(6, b"abc".to_vec());
    host
}

/// The ten-step modeled program: environment, clock, rng, fd, write,
/// alloc, store, sync grant, gc trigger, halt.
// CEP:WHAT Builds the modeled program.
// CEP:WHY The same step list drives recording and both replays.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem chronon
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

/// A fresh model heap with its region budget.
// CEP:WHAT Builds a fresh runtime heap per session.
// CEP:WHY Record and each replay must start from identical heaps.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem chronon
fn fresh_heap() -> (Heap, usize) {
    let config = HeapConfig::default();
    let max = config.max_regions;
    (Heap::new(config), max)
}

/// The `subsystem chronon` entry point.
// CEP:WHAT The `subsystem chronon` exercise.
// CEP:WHY B1 equals B2 determinism and B1 equals A per mode must hold
//        outside the test binary, and the backward step must land on
//        the earlier quiescence snapshot with the store undone.
// CEP:STATUS complete
// CEP:FAILURE Returns Err when the recorded trace is not replayed
//        identically in either mode, when the Bit-Exact differential
//        check fails, when the rewind leaves the stored word behind, or
//        when a target below the first snapshot is not refused.
// CEP:ASSUMES The host table matches the program consumption.
// CEP:COST O(log).
// CEP:ID: CS-a26
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem chronon
pub fn exercise() -> Result<String, String> {
    let (heap, max) = fresh_heap();
    let run = vortex_chronon::record_run(
        &program(),
        host_table(),
        RecordMode::BitExact,
        LogHeader::default(),
        &[3],
        1,
        heap,
        max,
    )
    .map_err(|e| format!("record refused: {e:?}"))?;
    let events = run.log.event_count();
    let edges = run.log.sync_edges().len();
    let snapshots = run.snapshots.len();
    if run.outcomes.len() != 10 || events != 8 || edges != 1 || snapshots != 1 {
        return Err(format!(
            "record shape wrong, {} outcomes, {events} events, {edges} edges, {snapshots} snapshots",
            run.outcomes.len()
        ));
    }
    let expected = run.log.header().clone();
    let (heap, max) = fresh_heap();
    let mut semantic = ReplaySession::semantic(
        run.log.clone(),
        &expected,
        run.snapshots.clone(),
        program(),
        1,
        heap,
        max,
    )
    .map_err(|e| format!("semantic session refused: {e:?}"))?;
    let semantic_outcomes = semantic
        .run_forward()
        .map_err(|e| format!("semantic forward failed: {e:?}"))?;
    if semantic_outcomes != run.outcomes {
        return Err("semantic replay diverged from the recorded trace".to_string());
    }
    if !ReplaySession::semantic_trace_equal(&run.outcomes, &semantic_outcomes) {
        return Err("semantic trace equality check failed".to_string());
    }
    let (heap, max) = fresh_heap();
    let mut bit_exact =
        ReplaySession::bit_exact(run.log, &expected, run.snapshots, program(), 1, heap, max)
            .map_err(|e| format!("bit-exact session refused: {e:?}"))?;
    let replayed = bit_exact
        .run_forward()
        .map_err(|e| format!("bit-exact forward failed: {e:?}"))?;
    if replayed != run.outcomes {
        return Err("bit-exact replay diverged from the recorded trace".to_string());
    }
    bit_exact
        .differential_check()
        .map_err(|e| format!("differential check failed: {e:?}"))?;
    println!(
        "recorded {} observable outcomes, {events} events, {edges} sync edge, {snapshots} quiescence snapshot",
        run.outcomes.len()
    );
    println!("forward replay identical in both modes, Bit-Exact differential check passed");
    let point = bit_exact
        .step_backward(3)
        .map_err(|e| format!("backward step refused: {e:?}"))?;
    let rewound = bit_exact
        .machine()
        .read_heap_slot(SLOT)
        .map_err(|e| format!("rewound slot read refused: {e:?}"))?;
    if point.seq != 4 || rewound != 0 || !bit_exact.machine().outcomes().is_empty() {
        return Err(format!(
            "rewind landed wrong, seq {}, slot {rewound}, outcomes remain",
            point.seq
        ));
    }
    let refused = bit_exact.step_backward(0).err();
    let loud = matches!(refused, Some(ReplayError::NoSnapshotBefore { target: 0 }));
    if !loud {
        return Err("a target below the first snapshot was not refused".to_string());
    }
    println!(
        "backward step undid the store, landed at sequence {}, a pre-snapshot target is refused loud",
        point.seq
    );
    Ok(format!(
        "trace identical across {} outcomes in both modes, rewind to sequence {} undone",
        run.outcomes.len(),
        point.seq
    ))
}
