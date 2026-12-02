// CEP:FILE crates/vortex-chronon/tests/chronon.rs
// CEP:WHAT The replay-differential harness (design 6.9): record one run,
//        replay it forward in both modes with identical observable
//        results, step backward onto an earlier quiescence snapshot, and
//        verify the loud negatives: bad magic, corrupt block, unknown
//        kind, truncated refusal, and unseen nondeterminism.
// CEP:WHY Design 6.9 makes this harness the acceptance gate: Semantic
//        mode holds the observable trace identical, Bit-Exact mode holds
//        the decision trace identical (differential check), and every
//        integrity or coverage failure must stop the replay loudly.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES The modeled program is fixed and deterministic; the host
//        table supplies exactly the values the program consumes.
// CEP:COST O(harness size); every test runs in microseconds.
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Integration tests: record, forward, backward, negatives (design 6.9).

use vortex_chronon::event::{decode_event, DecodeError};
use vortex_chronon::machine::env_instance;
use vortex_chronon::{
    ClockDomain, FailureKind, HostValues, LogError, LogHeader, RecordMode, RecordedSnapshot,
    Recorder, ReplayError, ReplaySession, SourcePos, Step,
};
use vortex_runtime::heap::{Heap, HeapConfig};

const SLOT: usize = 4096;

fn pos(pc: u32) -> SourcePos {
    SourcePos { function: 1, pc }
}

/// Queues the exact host values the modeled program consumes.
// CEP:WHAT Fills the host table with one value per modeled resource.
// CEP:WHY Record mode fails with MissingHost unless the host carries
//        every value the program queries, so the harness pins them here.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES The modeled program of this harness consumes exactly these
//        values, in this order.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-chronon
fn host_table() -> HostValues {
    let mut host = HostValues::new();
    host.push_env(1, 2, 7u64.to_le_bytes().to_vec());
    host.push_clock(3, ClockDomain::Wall, 1_000);
    host.push_rng(4, 5, &[41]);
    host.push_fd(6, b"abc".to_vec());
    host
}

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

fn fresh_heap() -> (Heap, usize) {
    let config = HeapConfig::default();
    let max = config.max_regions;
    (Heap::new(config), max)
}

/// The mandatory scenario: record one run, replay it forward in Semantic
/// and Bit-Exact mode with the same observable results, and pass the
/// Bit-Exact differential check (design 6.9 acceptance gate).
// CEP:WHAT Records and forward-replays in both modes.
// CEP:WHY Design 6.9: B1 = B2 determinism and B1 = A per mode.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES The host table matches the program's consumption.
// CEP:COST O(log).
// CEP:EVIDENCE cargo test -p vortex-chronon
// CEP:ID: CHRONON-a19
#[test]
fn record_then_forward_replay_both_modes() {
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
    .expect("record");
    assert_eq!(run.outcomes.len(), 10);
    assert_eq!(run.snapshots.len(), 1);
    // Eight events, not nine. The event taxonomy (design.md line 9764,
    // section 6.2 Definitions) is closed at E1 scheduler, E2 environment,
    // E3 runtime decisions, and E4 monitor attribution, and design.md
    // line 9823 (validity invariant 1) makes that taxonomy enumerable, so
    // no heap-write kind may be invented without breaking the wire format.
    // Heap-reference writes are recorded in the barrier-fed undo log, not
    // the event stream (design.md line 9794, section 6.5), so the Store
    // step stamps no event and the count stays at eight.
    assert_eq!(run.log.event_count(), 8);
    assert_eq!(run.log.sync_edges().len(), 1);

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
    .expect("semantic session");
    let semantic_outcomes = semantic.run_forward().expect("semantic forward");
    assert_eq!(semantic_outcomes, run.outcomes);
    assert!(ReplaySession::semantic_trace_equal(
        &run.outcomes,
        &semantic_outcomes
    ));

    let (heap, max) = fresh_heap();
    let mut bit_exact =
        ReplaySession::bit_exact(run.log, &expected, run.snapshots, program(), 1, heap, max)
            .expect("bit-exact session");
    let replayed = bit_exact.run_forward().expect("bit-exact forward");
    assert_eq!(replayed, run.outcomes);
    bit_exact.differential_check().expect("differential");
}

/// Backward stepping lands on the earlier quiescence snapshot: the heap
/// store is undone, registers return to the snapshot, and a target below
/// the first snapshot is refused (design 6.5).
// CEP:WHAT Steps backward onto the snapshot and checks refusals.
// CEP:WHY Design 6.5: reference state rewinds through undo inverses,
//        control state at snapshot granularity, and the backward
//        granularity contract is enforced.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES A snapshot exists at step 3, before the store at step 7.
// CEP:COST O(undo inverses).
// CEP:EVIDENCE cargo test -p vortex-chronon
// CEP:ID: CHRONON-a20
#[test]
fn step_backward_lands_on_earlier_snapshot() {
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
    .expect("record");
    let expected = run.log.header().clone();
    let (heap, max) = fresh_heap();
    let mut session =
        ReplaySession::bit_exact(run.log, &expected, run.snapshots, program(), 1, heap, max)
            .expect("session");
    session.run_forward().expect("forward");
    assert_eq!(
        session.machine().read_heap_slot(SLOT).expect("stored word"),
        0xABCD
    );
    let point = session.step_backward(3).expect("backward");
    assert_eq!(point.seq, 4);
    assert_eq!(
        session
            .machine()
            .read_heap_slot(SLOT)
            .expect("rewound word"),
        0
    );
    assert!(session.machine().outcomes().is_empty());
    let err = session
        .step_backward(0)
        .expect_err("no snapshot before step 0");
    assert_eq!(err, ReplayError::NoSnapshotBefore { target: 0 });
}

/// Log integrity negatives: a flipped magic fails loudly, a flipped
/// block payload byte fails the checksum loudly (invariant 5).
// CEP:WHAT Refuses bad magic and corrupt blocks.
// CEP:WHY Invariant 5: corruption fails the log loudly, never replays
//        divergent state silently.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES The container has one block and no edges or points, so the
//        last payload byte sits four bytes from the end.
// CEP:COST O(log bytes).
// CEP:EVIDENCE cargo test -p vortex-chronon
// CEP:ID: CHRONON-a21
#[test]
fn log_negatives_bad_magic_and_corrupt_block() {
    let mut recorder = Recorder::new(RecordMode::Semantic, LogHeader::default());
    recorder.record_event(
        1,
        pos(0),
        vortex_chronon::EventKind::RngDraw {
            resource: 4,
            stream: 5,
            value: 41,
        },
    );
    let bytes = recorder.into_log().to_bytes();
    let mut bad_magic = bytes.clone();
    bad_magic[0] ^= 0xFF;
    assert_eq!(
        vortex_chronon::ReplayLog::from_bytes(&bad_magic).expect_err("magic"),
        LogError::BadMagic
    );
    let end = bytes.len();
    let mut corrupt = bytes;
    corrupt[end - 4] ^= 0xFF;
    match vortex_chronon::ReplayLog::from_bytes(&corrupt) {
        Err(LogError::CorruptBlock { index, .. }) => assert_eq!(index, 0),
        other => panic!("expected corrupt block, got {other:?}"),
    }
}

/// An unknown event kind tag fails decoding with the typed error.
// CEP:WHAT Refuses unknown kind tags.
// CEP:WHY The taxonomy is enumerable (invariant 1); an unknown tag is a
//        version drift and must be loud.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-chronon
// CEP:ID: CHRONON-a22
#[test]
fn unknown_kind_tag_refused() {
    let err = decode_event(&[9, 0, 99, 1], 0, 0, 1).expect_err("bad tag");
    assert_eq!(err, DecodeError::UnknownKind(99));
}

/// A Semantic recorder failure marks the log truncated and the session
/// refuses it (design 6.2 failure behavior, invariant 5).
// CEP:WHAT Refuses a truncated log at session open.
// CEP:WHY Design 6.2: the prefix stays decodable but the marking must
//        stop replay from consuming an incomplete failure window.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(log).
// CEP:EVIDENCE cargo test -p vortex-chronon
// CEP:ID: CHRONON-a23
#[test]
fn truncated_log_refused_by_session() {
    let mut recorder = Recorder::new(RecordMode::Semantic, LogHeader::default());
    recorder.record_event(
        1,
        pos(0),
        vortex_chronon::EventKind::RngDraw {
            resource: 4,
            stream: 5,
            value: 41,
        },
    );
    recorder.note_failure(FailureKind::Semantic);
    let log = recorder.into_log();
    assert!(log.replayability() != vortex_chronon::Replayability::Replayable);
    let (heap, max) = fresh_heap();
    let err = ReplaySession::semantic(
        log,
        &LogHeader::default(),
        Vec::<RecordedSnapshot>::new(),
        program(),
        1,
        heap,
        max,
    )
    .expect_err("truncated refusal");
    assert!(matches!(err, ReplayError::NotReplayable(_)));
}

/// Replay consuming more than was recorded is loud unseen
/// nondeterminism, and a missing recorded grant is loud too (design
/// 6.7, 6.6).
// CEP:WHAT Stops replay on underrun and missing grants.
// CEP:WHY Design 6.7: an underrun means the replay diverged from the
//        recording; inventing values would hide the divergence.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES The divergent program draws the RNG twice against one
//        recorded draw and grants twice against one edge.
// CEP:COST O(program).
// CEP:EVIDENCE cargo test -p vortex-chronon
// CEP:ID: CHRONON-a24
#[test]
fn unseen_nondeterminism_stops_replay() {
    let mut recorder = Recorder::new(RecordMode::BitExact, LogHeader::default());
    recorder.record_event(
        1,
        pos(0),
        vortex_chronon::EventKind::RngDraw {
            resource: 4,
            stream: 5,
            value: 41,
        },
    );
    recorder.record_sync_edge(1, pos(1), 9, 2);
    let log = recorder.into_log();
    let mut divergent = program();
    divergent.truncate(3);
    divergent.push((
        Step::DrawRng {
            resource: 4,
            stream: 5,
        },
        pos(3),
    ));
    let (heap, max) = fresh_heap();
    let mut session = ReplaySession::bit_exact(
        log,
        &LogHeader::default(),
        Vec::new(),
        divergent,
        1,
        heap,
        max,
    )
    .expect("session");
    let err = session.run_forward().expect_err("unseen draw");
    assert!(matches!(
        err,
        ReplayError::Machine(vortex_chronon::MachineError::Unseen(_))
    ));

    let mut recorder = Recorder::new(RecordMode::BitExact, LogHeader::default());
    recorder.record_sync_edge(1, pos(1), 9, 2);
    let log = recorder.into_log();
    let grant_program = vec![
        (
            Step::SyncGrant {
                lock: 9,
                granted_to: 2,
            },
            pos(0),
        ),
        (
            Step::SyncGrant {
                lock: 9,
                granted_to: 3,
            },
            pos(1),
        ),
    ];
    let (heap, max) = fresh_heap();
    let mut session = ReplaySession::bit_exact(
        log,
        &LogHeader::default(),
        Vec::new(),
        grant_program,
        1,
        heap,
        max,
    )
    .expect("grant session");
    let err = session.run_forward().expect_err("missing second grant");
    assert_eq!(
        err,
        ReplayError::Machine(vortex_chronon::MachineError::NoGrantRecorded)
    );
    assert!(env_instance(1, 2) != 0);
}
