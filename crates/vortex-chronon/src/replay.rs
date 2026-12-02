// CEP:FILE crates/vortex-chronon/src/replay.rs
// CEP:WHAT The replay session: header and replayability validation,
//        environment rebuild from decoded events, forward replay in
//        Semantic and Bit-Exact modes, backward stepping (nearest
//        quiescence snapshot plus reverse undo), and the Bit-Exact
//        differential checker.
// CEP:WHY Design 6.6: forward replay serves recorded values under the
//        validated header (feature set and world mode enforced); backward
//        stepping restores the nearest snapshot at or before the target
//        and rewinds reference state through the undo log; the
//        differential checker re-derives decisions from the replay run
//        and compares them against the log, surfacing mismatches loudly
//        instead of trusting them.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed ReplayError for header mismatches, non-replayable
//        markers, decode failures, machine failures, and decision
//        mismatches; nothing diverges silently.
// CEP:ASSUMES Snapshots were captured by the recording run at quiescence
//        points and carry their log coordinate and undo length; the model
//        runs one thread per session.
// CEP:COST O(|log|) to decode, O(|program|) forward, backward is
//        O(snapshot control restore + undo inverses).
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Replay session: forward, backward, and differential (design 6.6).

use core::fmt;

use crate::event::{Event, EventKind, QuiescencePoint, SyncEdge};
use crate::log::{LogError, LogHeader, ReplayLog, Replayability, WorldMode};
use crate::machine::{env_instance, Machine, MachineError, ObservableOutcome, Step};
use crate::recorder::RecordMode;
use crate::snapshot::QuiescenceSnapshot;
use crate::virtualize::{clock_instance, rng_instance, Observed, Resource, VirtualEnvironment};

/// A snapshot captured by the recording run, tied to its log coordinate:
/// the quiescence point, the step coordinate, and the undo length at
/// capture (design 6.5 snapshot index plus state).
#[derive(Debug, Clone)]
pub struct RecordedSnapshot {
    /// Quiescence point stamped in the log's snapshot index.
    pub point: QuiescencePoint,
    /// Step coordinate at capture (steps executed before the park).
    pub step_index: usize,
    /// Undo-log length at capture; rewinding below this baseline is
    /// outside the undo cover of this snapshot.
    pub undo_len: usize,
    /// The captured state.
    pub state: QuiescenceSnapshot,
}

/// Replay failures (typed; loud by contract).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayError {
    /// A pinned header field differs from what replay requires.
    HeaderMismatch {
        /// Name of the differing field.
        field: &'static str,
        /// Value the replay requires.
        expected: u64,
        /// Value the log pins.
        found: u64,
    },
    /// The world mode differs; tier decisions differ between worlds.
    WorldModeMismatch {
        /// Mode the replay requires.
        expected: WorldMode,
        /// Mode the log pins.
        found: WorldMode,
    },
    /// The log is marked truncated or non-replayable (invariant 5).
    NotReplayable(Replayability),
    /// The log failed to decode.
    Log(LogError),
    /// A machine step failed during replay.
    Machine(MachineError),
    /// No snapshot exists at or before the requested target.
    NoSnapshotBefore {
        /// Requested step coordinate.
        target: usize,
    },
    /// The target lies below the nearest snapshot's undo baseline.
    BelowSnapshotBaseline {
        /// Requested undo length.
        target: usize,
        /// Undo baseline of the nearest snapshot.
        baseline: usize,
    },
    /// The differential checker found a decision the log and the replay
    /// run disagree on (design 6.6: surfaced loudly).
    DecisionMismatch {
        /// Zero-based decision index.
        index: usize,
        /// Decision from the log.
        expected: (u16, u64),
        /// Decision re-derived by the replay run.
        found: (u16, u64),
    },
}

impl fmt::Display for ReplayError {
    // CEP:WHAT Renders a replay failure for logs and error chains.
    // CEP:WHY Operators need the failing contract without a debugger.
    // CEP:STATUS complete
    // CEP:FAILURE Writes to the formatter; cannot fail beyond it.
    // CEP:ASSUMES Formatter accepts UTF-8 (Rust contract).
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplayError::HeaderMismatch {
                field,
                expected,
                found,
            } => write!(
                f,
                "header {field} mismatch: replay needs {expected}, log pins {found}"
            ),
            ReplayError::WorldModeMismatch { expected, found } => {
                write!(
                    f,
                    "world mode mismatch: replay needs {expected:?}, log pins {found:?}"
                )
            }
            ReplayError::NotReplayable(r) => write!(f, "log is not replayable: {r:?}"),
            ReplayError::Log(e) => write!(f, "log decode failed: {e}"),
            ReplayError::Machine(e) => write!(f, "replay step failed: {e}"),
            ReplayError::NoSnapshotBefore { target } => {
                write!(f, "no quiescence snapshot at or before step {target}")
            }
            ReplayError::BelowSnapshotBaseline { target, baseline } => write!(
                f,
                "undo target {target} is below the snapshot baseline {baseline}"
            ),
            ReplayError::DecisionMismatch {
                index,
                expected,
                found,
            } => write!(
                f,
                "decision {index} mismatch: log {expected:?}, replay {found:?}"
            ),
        }
    }
}

impl fmt::Debug for ReplaySession {
    // CEP:WHAT Renders session diagnostics without machine internals.
    // CEP:WHY Tests and logs show mode, event count, and snapshot count.
    // CEP:STATUS complete
    // CEP:FAILURE Writes to the formatter; cannot fail beyond it.
    // CEP:ASSUMES Formatter accepts UTF-8 (Rust contract).
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReplaySession")
            .field("mode", &self.mode)
            .field("events", &self.events.len())
            .field("snapshots", &self.snapshots.len())
            .finish()
    }
}

impl std::error::Error for ReplayError {}

impl From<LogError> for ReplayError {
    // CEP:WHAT Converts a log failure into a replay failure.
    // CEP:WHY Decode failures surface through one error type.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn from(e: LogError) -> ReplayError {
        ReplayError::Log(e)
    }
}

impl From<MachineError> for ReplayError {
    // CEP:WHAT Converts a machine failure into a replay failure.
    // CEP:WHY Step failures, including loud underruns, surface through
    //        one error type.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn from(e: MachineError) -> ReplayError {
        ReplayError::Machine(e)
    }
}

impl From<vortex_runtime::trap::Trap> for ReplayError {
    // CEP:WHAT Converts a heap trap into a replay failure.
    // CEP:WHY Undo inverses and snapshot restores surface heap traps.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn from(t: vortex_runtime::trap::Trap) -> ReplayError {
        ReplayError::Machine(MachineError::Heap(t))
    }
}

/// Rebuilds the virtual environment from decoded log events: every
/// recorded environment observation is captured back into its resource
/// queue in record order, so replay serves exactly what was recorded
/// (design 6.7 serve side).
// CEP:WHAT Rebuilds resource queues from decoded events.
// CEP:WHY Design 6.6: replay executes under the virtualization layer and
//        consumes recorded values; the rebuild inverts the record-time
//        capture including the instance folding.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; families the modeled machine does not serve
//        stay unconsumed in no queue at all.
// CEP:ASSUMES Events decode in record order (per-thread streams chained).
// CEP:COST O(events).
// CEP:EVIDENCE cargo test -p vortex-chronon
// CEP:ID: CHRONON-a13
pub fn build_environment(events: &[Event]) -> VirtualEnvironment {
    let mut env = VirtualEnvironment::new();
    for event in events {
        match &event.kind {
            EventKind::TimeRead {
                resource,
                domain,
                ticks,
            } => {
                env.capture(
                    Resource::Clock,
                    clock_instance(*resource, *domain),
                    Observed::Word(*ticks),
                );
            }
            EventKind::RngDraw {
                resource,
                stream,
                value,
            } => {
                env.capture(
                    Resource::Rng,
                    rng_instance(*resource, *stream),
                    Observed::Word(*value),
                );
            }
            EventKind::FdRead { resource, data } => {
                env.capture(
                    Resource::Fd,
                    u64::from(*resource),
                    Observed::Bytes(data.clone()),
                );
            }
            EventKind::EnvQuery {
                resource,
                key,
                value,
            } => {
                env.capture(
                    Resource::Env,
                    env_instance(*resource, *key),
                    Observed::Bytes(value.clone()),
                );
            }
            EventKind::IdentityHash { object, hash, .. } => {
                env.capture(Resource::Identity, *object, Observed::Word(*hash));
            }
            _ => {
                // Intentional no-op: the scheduler, external-effect,
                // capture-invalidate, FFI boundary, and decision families
                // build no serve queue because the modeled machine
                // consumes only the five queued resource classes captured
                // above; nothing else is replayed from the environment.
            }
        }
    }
    env
}

/// The replay session: a decoded log, the rebuilt replay machine, and the
/// recorded snapshots (design 6.6).
pub struct ReplaySession {
    mode: RecordMode,
    log: ReplayLog,
    events: Vec<Event>,
    program: Vec<(Step, crate::event::SourcePos)>,
    snapshots: Vec<RecordedSnapshot>,
    machine: Machine,
}

impl ReplaySession {
    /// Opens a session: validates the pinned header and the replayability
    /// marker, decodes the events, rebuilds the environment, and builds
    /// the replay machine (design 6.6 forward replay entry).
    // CEP:WHAT Validates header and marker, then builds the session.
    // CEP:WHY Design 6.4/6.6: replay refuses mismatched feature sets and
    //        world modes and never replays a marked log; the environment
    //        is rebuilt before the first step.
    // CEP:STATUS complete
    // CEP:FAILURE Typed ReplayError for marker, header, and decode
    //        failures; the session is not constructed on refusal.
    // CEP:ASSUMES Snapshots come from the recording run of this log.
    // CEP:COST O(|log|) decode plus O(events) rebuild.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a14
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        mode: RecordMode,
        log: ReplayLog,
        expected: &LogHeader,
        snapshots: Vec<RecordedSnapshot>,
        program: Vec<(Step, crate::event::SourcePos)>,
        thread: u32,
        heap: vortex_runtime::heap::Heap,
        max_regions: usize,
    ) -> Result<ReplaySession, ReplayError> {
        Self::check_replayability(&log)?;
        Self::check_header(log.header(), expected)?;
        let events = log.events()?;
        let env = build_environment(&events);
        let grants: Vec<SyncEdge> = log.sync_edges().to_vec();
        let machine = Machine::new_replay(thread, env, grants, heap, max_regions);
        Ok(ReplaySession {
            mode,
            log,
            events,
            program,
            snapshots,
            machine,
        })
    }

    /// Opens a Semantic-mode session (program-observable results
    /// identical for identity-independent guests).
    // CEP:WHAT Opens a session in Semantic mode.
    // CEP:WHY Design 6.2: the two modes carry distinct contracts; the
    //        session records which one it serves.
    // CEP:STATUS complete
    // CEP:FAILURE Same refusals as new.
    // CEP:ASSUMES The guest is identity-independent.
    // CEP:COST O(|log|).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn semantic(
        log: ReplayLog,
        expected: &LogHeader,
        snapshots: Vec<RecordedSnapshot>,
        program: Vec<(Step, crate::event::SourcePos)>,
        thread: u32,
        heap: vortex_runtime::heap::Heap,
        max_regions: usize,
    ) -> Result<ReplaySession, ReplayError> {
        ReplaySession::new(
            RecordMode::Semantic,
            log,
            expected,
            snapshots,
            program,
            thread,
            heap,
            max_regions,
        )
    }

    /// Opens a Bit-Exact session: the decision trace is additionally
    /// compared by the differential checker.
    // CEP:WHAT Opens a session in Bit-Exact mode.
    // CEP:WHY Design 6.6: Bit-Exact is decision-forcing with a
    //        differential checker, not silent heuristic re-derivation.
    // CEP:STATUS complete
    // CEP:FAILURE Same refusals as new.
    // CEP:ASSUMES The recording ran sealed.
    // CEP:COST O(|log|).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn bit_exact(
        log: ReplayLog,
        expected: &LogHeader,
        snapshots: Vec<RecordedSnapshot>,
        program: Vec<(Step, crate::event::SourcePos)>,
        thread: u32,
        heap: vortex_runtime::heap::Heap,
        max_regions: usize,
    ) -> Result<ReplaySession, ReplayError> {
        ReplaySession::new(
            RecordMode::BitExact,
            log,
            expected,
            snapshots,
            program,
            thread,
            heap,
            max_regions,
        )
    }

    fn check_replayability(log: &ReplayLog) -> Result<(), ReplayError> {
        match log.replayability() {
            Replayability::Replayable => Ok(()),
            marked => Err(ReplayError::NotReplayable(marked)),
        }
    }

    /// Validates the pinned header fields replay depends on (design 6.4).
    // CEP:WHAT Compares format version, event schema, TMD feature set,
    //        guest hash, and world mode against the replay expectations.
    // CEP:WHY Design 6.7: replay refuses mismatched feature sets and
    //        world modes because tier decisions differ between them, so
    //        every pinned field is checked before the first step.
    // CEP:STATUS complete
    // CEP:FAILURE ReplayError::HeaderMismatch for the first differing
    //        scalar field, ReplayError::WorldModeMismatch for the mode.
    // CEP:ASSUMES Both headers describe the same log format version.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn check_header(found: &LogHeader, expected: &LogHeader) -> Result<(), ReplayError> {
        if found.format_version != expected.format_version {
            return Err(ReplayError::HeaderMismatch {
                field: "format_version",
                expected: u64::from(expected.format_version),
                found: u64::from(found.format_version),
            });
        }
        if found.event_schema != expected.event_schema {
            return Err(ReplayError::HeaderMismatch {
                field: "event_schema",
                expected: u64::from(expected.event_schema),
                found: u64::from(found.event_schema),
            });
        }
        if found.tmd_features != expected.tmd_features {
            return Err(ReplayError::HeaderMismatch {
                field: "tmd_features",
                expected: expected.tmd_features,
                found: found.tmd_features,
            });
        }
        if found.guest_hash != expected.guest_hash {
            return Err(ReplayError::HeaderMismatch {
                field: "guest_hash",
                expected: expected.guest_hash,
                found: found.guest_hash,
            });
        }
        if found.world_mode != expected.world_mode {
            return Err(ReplayError::WorldModeMismatch {
                expected: expected.world_mode,
                found: found.world_mode,
            });
        }
        Ok(())
    }

    /// The session mode.
    // CEP:WHAT Returns the session mode.
    // CEP:WHY The harness asserts mode-qualified contracts.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn mode(&self) -> RecordMode {
        self.mode
    }

    /// The decoded log the session replays.
    // CEP:WHAT Returns the log reference.
    // CEP:WHY Diagnostics read the header, blocks, and marker.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn log(&self) -> &ReplayLog {
        &self.log
    }

    /// The recorded snapshots handed to the session.
    // CEP:WHAT Returns the snapshot list.
    // CEP:WHY Backward stepping resolves targets from it.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn snapshots(&self) -> &[RecordedSnapshot] {
        &self.snapshots
    }

    /// The replay machine (state inspection after runs and rewinds).
    // CEP:WHAT Returns the machine reference.
    // CEP:WHY Tests inspect heap words, traces, and checkpoints.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn machine(&self) -> &Machine {
        &self.machine
    }

    /// Runs the recorded program forward under the rebuilt environment
    /// and returns the replayed observable trace (design 6.6 forward
    /// replay). Re-checks the replayability marker before stepping.
    // CEP:WHAT Replays the program forward and returns the trace.
    // CEP:WHY Design 6.6: replay serves recorded values; the trace is the
    //        Semantic comparison input and feeds Bit-Exact equality.
    // CEP:STATUS complete
    // CEP:FAILURE Typed ReplayError for a re-marked log or any machine
    //        failure, including loud unseen-nondeterminism underruns.
    // CEP:ASSUMES The program matches the recorded run's program.
    // CEP:COST O(|program|) plus O(payload) per served value.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a15
    pub fn run_forward(&mut self) -> Result<Vec<ObservableOutcome>, ReplayError> {
        Self::check_replayability(&self.log)?;
        let program = self.program.clone();
        for (step, pos) in &program {
            self.machine.step(step, *pos)?;
            if self.machine.is_halted() {
                break;
            }
        }
        Ok(self.machine.outcomes().to_vec())
    }

    /// Steps backward to a target step coordinate: resolves the nearest
    /// quiescence snapshot at or before the target, rewinds reference
    /// state through the undo log down to the target checkpoint, and
    /// restores control state from the snapshot (design 6.5 backward
    /// stepping; control granularity is quiescence spacing).
    // CEP:WHAT Restores the nearest snapshot and rewinds the undo log.
    // CEP:WHY Design 6.5: reference state rewinds by applying undo
    //        inverses in reverse order with no heap re-execution;
    //        execution state rewinds at snapshot granularity.
    // CEP:STATUS complete
    // CEP:FAILURE Typed ReplayError when no snapshot covers the target
    //        or the target is below the snapshot's undo baseline.
    // CEP:ASSUMES The forward run produced checkpoints matching the
    //        recorded step coordinates.
    // CEP:COST O(undo inverses) plus O(registers + regions).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a16
    pub fn step_backward(&mut self, target: usize) -> Result<QuiescencePoint, ReplayError> {
        let snapshot = self
            .snapshots
            .iter()
            .rfind(|snap| snap.step_index <= target)
            .ok_or(ReplayError::NoSnapshotBefore { target })?
            .clone();
        let undo_target = match target {
            0 => 0,
            _ => self
                .machine
                .checkpoints()
                .get(target - 1)
                .map(|(_, undo_len)| *undo_len)
                .ok_or(ReplayError::NoSnapshotBefore { target })?,
        };
        if undo_target < snapshot.undo_len {
            return Err(ReplayError::BelowSnapshotBaseline {
                target: undo_target,
                baseline: snapshot.undo_len,
            });
        }
        self.machine.rewind_undo(undo_target)?;
        self.machine.restore_control_from(&snapshot.state);
        self.machine.rewind_traces();
        Ok(snapshot.point)
    }

    /// The Bit-Exact differential checker (design 6.6): the decisions the
    /// replay run re-derived are compared pairwise against the decision
    /// events of the log; a mismatch is surfaced loudly.
    // CEP:WHAT Compares re-derived decisions against the log's decisions.
    // CEP:WHY Design 6.6: heuristic re-derivation is demoted to a
    //        differential checker; mismatches are harness bugs or version
    //        drift, never silently trusted.
    // CEP:STATUS complete
    // CEP:FAILURE ReplayError::DecisionMismatch carrying the first
    //        differing pair, including length drift.
    // CEP:ASSUMES run_forward executed the full recorded program.
    // CEP:COST O(decisions).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a17
    pub fn differential_check(&self) -> Result<(), ReplayError> {
        let mut logged = Vec::new();
        for event in &self.events {
            let detail = match &event.kind {
                EventKind::SyncEdge { granted_to, .. } => u64::from(*granted_to),
                EventKind::IdentityHash { object, .. } => *object,
                EventKind::GcTrigger { cause, .. } => u64::from(*cause),
                // Attribution and environment families carry no decisions.
                _ => continue,
            };
            logged.push((event.kind.tag(), detail));
        }
        let replayed = self.machine.decisions();
        let shared = logged.len().min(replayed.len());
        for index in 0..shared {
            if logged[index] != replayed[index] {
                return Err(ReplayError::DecisionMismatch {
                    index,
                    expected: logged[index],
                    found: replayed[index],
                });
            }
        }
        if logged.len() != replayed.len() {
            let (expected, found) = if logged.len() > replayed.len() {
                (logged[shared], (0, 0))
            } else {
                ((0, 0), replayed[shared])
            };
            return Err(ReplayError::DecisionMismatch {
                index: shared,
                expected,
                found,
            });
        }
        Ok(())
    }

    /// Semantic trace equality (design 6.2 Semantic postcondition): the
    /// two traces are equal once the runtime-internal Decision entries
    /// are filtered out.
    // CEP:WHAT Compares traces with decisions filtered.
    // CEP:WHY Design 6.2: Semantic replay holds for identity-independent
    //        guests, whose observable trace excludes runtime decisions.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; returns the equality verdict.
    // CEP:ASSUMES None.
    // CEP:COST O(trace lengths).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn semantic_trace_equal(
        recorded: &[ObservableOutcome],
        replayed: &[ObservableOutcome],
    ) -> bool {
        let strip = |trace: &[ObservableOutcome]| -> Vec<ObservableOutcome> {
            trace
                .iter()
                .filter(|outcome| outcome.decision().is_none())
                .cloned()
                .collect()
        };
        strip(recorded) == strip(replayed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{ClockDomain, SourcePos};

    /// The environment rebuild inverts the record-time capture with the
    /// same instance folding, in record order.
    // CEP:WHAT Rebuilds an environment from events and serves them back.
    // CEP:WHY The rebuild must invert the record-time capture in record
    //        order with the same instance folding, or replay would serve
    //        divergent values.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(events).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    #[test]
    fn environment_rebuild_matches_capture_order() {
        let events = vec![
            Event {
                thread: 1,
                seq: 1,
                pos: SourcePos::default(),
                kind: EventKind::RngDraw {
                    resource: 4,
                    stream: 5,
                    value: 41,
                },
            },
            Event {
                thread: 1,
                seq: 2,
                pos: SourcePos::default(),
                kind: EventKind::TimeRead {
                    resource: 3,
                    domain: ClockDomain::Wall,
                    ticks: 1_000,
                },
            },
            Event {
                thread: 1,
                seq: 3,
                pos: SourcePos::default(),
                kind: EventKind::FdRead {
                    resource: 6,
                    data: b"abc".to_vec(),
                },
            },
        ];
        let mut env = build_environment(&events);
        assert_eq!(
            env.serve(Resource::Rng, rng_instance(4, 5)).expect("rng"),
            Observed::Word(41)
        );
        assert_eq!(
            env.serve(Resource::Clock, clock_instance(3, ClockDomain::Wall))
                .expect("clock"),
            Observed::Word(1_000)
        );
        assert_eq!(
            env.serve(Resource::Fd, 6).expect("fd"),
            Observed::Bytes(b"abc".to_vec())
        );
        assert_eq!(env.total_pending(), 0);
    }

    /// Semantic trace equality ignores runtime decisions and nothing
    /// else.
    #[test]
    fn semantic_equality_filters_decisions_only() {
        let recorded = vec![
            ObservableOutcome::Decision { tag: 12, detail: 5 },
            ObservableOutcome::Observed {
                word: 7,
                bytes: Vec::new(),
            },
        ];
        let replayed = vec![
            ObservableOutcome::Decision { tag: 12, detail: 9 },
            ObservableOutcome::Observed {
                word: 7,
                bytes: Vec::new(),
            },
        ];
        assert!(ReplaySession::semantic_trace_equal(&recorded, &replayed));
        assert_ne!(recorded, replayed);
    }
}
