// CEP:FILE crates/vortex-chronon/src/lib.rs
// CEP:WHAT Deterministic Execution Replay (Chronon): the event taxonomy
//        and per-thread varint streams, the checksummed replay log with
//        dictionary compression and loud integrity markers, the recorder
//        with mode-qualified failure semantics, the virtualization layer
//        with per-resource capture and serve queues, the barrier-fed
//        undo log, quiescence snapshots, the modeled machine, and the
//        replay session with forward, backward, and differential replay.
// CEP:WHY Design 6: heisenbugs reproduce when the nondeterminism is
//        recorded and replayed — Semantic mode holds program-observable
//        results identical for identity-independent guests, Bit-Exact
//        mode additionally holds the runtime decision trace identical;
//        backward stepping rests on true quiescence snapshots plus the
//        undo log, and every refusal is loud (validity invariants 1-5).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed errors at every boundary: DecodeError and LogError
//        for the event and container formats, UnseenNondeterminism for
//        virtualization underruns, MachineError and ReplayError for
//        execution; recorder failure never blocks the guest and its
//        replayability marking follows the mode.
// CEP:ASSUMES Event sequence numbers are non-decreasing per thread;
//        snapshots are captured only at quiescence points; replay
//        requires the header's feature set and world mode.
// CEP:COST Recording O(1) amortized per event; replay O(|log|) forward;
//        backward O(snapshot restore + undo inverses).
// CEP:EVIDENCE cargo test -p vortex-chronon
//! VORTEX chronon: deterministic execution replay (design 6).
//!
//! The modules map onto the design sections: event and event_codec carry
//! the taxonomy and wire codec, log and log_block carry the record
//! format and its container (6.3, 6.4), recorder and virtualize carry the
//! capture path (6.3, 6.7), undo and snapshot carry time travel (6.5),
//! outcome carries the machine boundary types, and machine plus
//! machine_replay carry the replay engine with its two mode contracts
//! (6.2, 6.6). The facade below runs the record side of the
//! replay-differential harness (6.9).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod event;
pub mod event_codec;
pub mod log;
pub mod log_block;
pub mod machine;
pub mod machine_replay;
pub mod outcome;
pub mod recorder;
pub mod replay;
pub mod snapshot;
pub mod undo;
pub mod virtualize;

pub use event::{ClockDomain, DecodeError, Event, EventKind, QuiescencePoint, SourcePos, SyncEdge};
pub use log::{LogBlock, LogError, LogHeader, ReplayLog, Replayability, WorldMode};
pub use machine::{HostValues, Machine, MachineError, ObservableOutcome, RunPhase, Step};
pub use recorder::{FailureKind, RecordMode, Recorder};
pub use replay::{RecordedSnapshot, ReplayError, ReplaySession};
pub use snapshot::QuiescenceSnapshot;
pub use undo::{BarrierEvent, UndoEntry, UndoLog};
pub use virtualize::{Observed, Resource, UnseenNondeterminism, VirtualEnvironment};

use vortex_runtime::heap::Heap;

/// Result of a recorded run: the finished log, the observable trace, and
/// the recorded snapshots (the harness inputs of design 6.9).
#[derive(Debug)]
pub struct RecordingRun {
    /// The completed replay log.
    pub log: ReplayLog,
    /// The observable trace of the recorded run.
    pub outcomes: Vec<ObservableOutcome>,
    /// Snapshots captured at the requested step coordinates.
    pub snapshots: Vec<RecordedSnapshot>,
}

/// Records one modeled run (design 6.9 harness, record side): drives the
/// machine over the program in record mode, capturing environment values
/// into the log, and parks a quiescence snapshot after each step listed
/// in `snapshot_at_steps` (coordinates are step counts, so 1 means after
/// the first step).
// CEP:WHAT Drives a record-mode run and captures snapshots.
// CEP:WHY Design 6.9: the harness records run A once; the snapshots plus
//        the log are everything a replay session needs for forward and
//        backward replay in both modes.
// CEP:STATUS complete
// CEP:FAILURE Machine failures propagate; a recorder failure is not an
//        error (the log carries its marking). The recorder is present by
//        construction in record mode, so consuming it cannot fail; that
//        invariant is documented rather than error-coded.
// CEP:ASSUMES Heap has at least one region for the first allocation;
//        snapshot coordinates are step counts within the program.
// CEP:COST O(|program|) steps plus O(resident words) per snapshot.
// CEP:EVIDENCE cargo test -p vortex-chronon
// CEP:ID: CHRONON-a18
#[allow(clippy::too_many_arguments)]
pub fn record_run(
    program: &[(Step, SourcePos)],
    host: HostValues,
    mode: RecordMode,
    header: LogHeader,
    snapshot_at_steps: &[usize],
    thread: u32,
    heap: Heap,
    max_regions: usize,
) -> Result<RecordingRun, MachineError> {
    let mut machine = Machine::new_record(mode, header, thread, host, heap, max_regions);
    let mut snapshots = Vec::new();
    for (index, (step, pos)) in program.iter().enumerate() {
        machine.step(step, *pos)?;
        let executed = index + 1;
        if snapshot_at_steps.contains(&executed) {
            let point = machine
                .recorder_mut()
                .and_then(|recorder| recorder.record_quiescence(thread));
            if let Some(point) = point {
                let state = machine.capture_snapshot();
                snapshots.push(RecordedSnapshot {
                    point,
                    step_index: executed,
                    undo_len: machine.undo_len(),
                    state,
                });
            }
        }
        if machine.is_halted() {
            break;
        }
    }
    let outcomes = machine.outcomes().to_vec();
    let recorder = machine
        .into_recorder()
        .expect("record_run always runs in record mode, so the recorder exists");
    Ok(RecordingRun {
        log: recorder.into_log(),
        outcomes,
        snapshots,
    })
}
