// CEP:FILE crates/vortex-chronon/src/recorder.rs
// CEP:WHAT The chronon recorder: stamps events with thread, per-thread
//        sequence numbers, and source positions, appends sync-point
//        edges, and applies the mode-qualified failure markings.
// CEP:WHY Design 6.2/6.3: recording is O(1) amortized per event with
//        per-thread sequence stamps and no vector clocks; recorder
//        failure never blocks the guest, and its replayability
//        consequences differ per mode: a Semantic failure truncates at
//        the last valid block, a Bit-Exact failure marks the log
//        non-replayable loudly.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Recording calls return false once a failure is noted; the
//        failure marking is applied to the log at the block boundary
//        through ReplayLog::finish.
// CEP:ASSUMES Event sequence numbers are stamped per thread in append
//        order; the log owns dictionary and stream state.
// CEP:COST O(payload) per event; O(1) stamps.
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Recorder: event stamping, sync edges, and failure semantics.

use crate::event::{Event, EventKind, QuiescencePoint, SourcePos, SyncEdge};
use crate::log::{LogHeader, ReplayLog};
use std::collections::BTreeMap;

/// Recorder and replay fidelity mode (design 6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordMode {
    /// Semantic replay: program-observable results identical for
    /// identity-independent guests.
    Semantic,
    /// Bit-exact replay: the runtime-internal decision trace is
    /// additionally identical; recording runs sealed.
    BitExact,
}

/// Mode-qualified recorder failure handed to the log (design 6.2
/// failure behavior).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    /// Semantic-mode failure: the prefix up to the last sealed block
    /// stays replayable and the tail is marked truncated.
    Semantic,
    /// Bit-Exact-mode failure: the log is marked non-replayable loudly;
    /// silent divergence is worse than loud failure.
    BitExact,
}

/// The recorder: one log plus per-thread sequence stamps and the
/// recorder-failure decision (design 6.3).
#[derive(Debug)]
pub struct Recorder {
    mode: RecordMode,
    log: ReplayLog,
    seqs: BTreeMap<u32, u64>,
    failed: Option<FailureKind>,
}

impl Recorder {
    /// Creates a recorder over a fresh log with the given mode and a
    /// pinned header.
    // CEP:WHAT Creates a recorder over a fresh log with a pinned header.
    // CEP:WHY Every run starts from a self-describing header (design 6.4).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn new(mode: RecordMode, header: LogHeader) -> Recorder {
        Recorder {
            mode,
            log: ReplayLog::new(header),
            seqs: BTreeMap::new(),
            failed: None,
        }
    }

    /// The record mode.
    // CEP:WHAT Returns the record mode.
    // CEP:WHY The replay session validates the mode-qualified contract.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn mode(&self) -> RecordMode {
        self.mode
    }

    /// The noted recorder failure, if any.
    // CEP:WHAT Returns the noted failure decision.
    // CEP:WHY Tests and the facade verify that recording stopped after a
    //        failure and that the marking follows the mode.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn failed(&self) -> Option<FailureKind> {
        self.failed
    }

    /// The log the recorder appends to.
    // CEP:WHAT Returns the replay log reference.
    // CEP:WHY Diagnostics read blocks, edges, and the snapshot index.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn log(&self) -> &ReplayLog {
        &self.log
    }

    /// Stamps and returns the next per-thread sequence number (design
    /// 6.2: O(1) stamps, no vector clocks).
    fn next_seq(&mut self, thread: u32) -> u64 {
        let counter = self.seqs.entry(thread).or_insert(0);
        *counter += 1;
        *counter
    }

    /// Stamps the event with thread, per-thread sequence number, and
    /// source position, then appends it to the stream. Never panics:
    /// after a noted failure recording stops and the call returns false
    /// without touching the log (design 6.2: the guest is never blocked
    /// by recorder failure).
    // CEP:WHAT Stamps (thread, seq, pos) and appends one event.
    // CEP:WHY Design 6.4 fixes the per-thread stream shape; the stamp
    //        happens here so producers never see sequence bookkeeping.
    // CEP:STATUS complete
    // CEP:FAILURE Returns false after a noted failure; no other failure
    //        path exists and the call never panics.
    // CEP:ASSUMES Sequence numbers never decrease within a thread.
    // CEP:COST O(payload) amortized.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a08
    pub fn record_event(&mut self, thread: u32, pos: SourcePos, kind: EventKind) -> bool {
        if self.failed.is_some() {
            return false;
        }
        let seq = self.next_seq(thread);
        self.log.append_event(&Event {
            thread,
            seq,
            pos,
            kind,
        });
        true
    }

    /// Records one sync-point grant: the per-thread event and the
    /// global edge-log entry share the stamped sequence number so
    /// replay re-enforces the recorded grant order (design 6.6).
    // CEP:WHAT Appends a sync edge to the edge log and the thread stream.
    // CEP:WHY Design 6.3 E1: the grant order is carried by the edge log
    //        while the thread stream keeps its own stamped event.
    // CEP:STATUS complete
    // CEP:FAILURE Returns false after a noted failure.
    // CEP:ASSUMES Sequence numbers never decrease within a thread.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a09
    pub fn record_sync_edge(
        &mut self,
        thread: u32,
        pos: SourcePos,
        lock: u32,
        granted_to: u32,
    ) -> bool {
        if self.failed.is_some() {
            return false;
        }
        let seq = self.next_seq(thread);
        self.log.append_sync_edge(SyncEdge {
            thread,
            seq,
            lock,
            granted_to,
        });
        self.log.append_event(&Event {
            thread,
            seq,
            pos,
            kind: EventKind::SyncEdge { lock, granted_to },
        });
        true
    }

    /// Notes a recorder failure: recording stops immediately and the
    /// log receives the mode-qualified marking at this block boundary
    /// (design 6.2 failure behavior). The first failure wins; later
    /// notes keep the original decision.
    // CEP:WHAT Notes the failure and marks the log loudly at once.
    // CEP:WHY Design 6.2: a Semantic failure keeps the sealed prefix
    //        replayable while a Bit-Exact failure must never be replayed
    //        silently; delaying the marking would hide the window.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; repeated notes keep the first decision.
    // CEP:ASSUMES The caller passes the active mode's failure kind.
    // CEP:COST O(open block bytes) for the marking seal.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a10
    pub fn note_failure(&mut self, kind: FailureKind) {
        if self.failed.is_some() {
            return;
        }
        self.failed = Some(kind);
        self.log.finish(Some(kind));
    }

    /// Adds a quiescence point at the thread's next sequence position
    /// to the log's snapshot index; returns the stamped coordinate.
    // CEP:WHAT Stamps a snapshot coordinate into the snapshot index.
    // CEP:WHY Design 6.4 places the snapshot index in the container and
    //        design 6.5 restricts snapshots to quiescence points.
    // CEP:STATUS complete
    // CEP:FAILURE None after a noted failure.
    // CEP:ASSUMES The caller captures the snapshot state while parked.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn record_quiescence(&mut self, thread: u32) -> Option<QuiescencePoint> {
        if self.failed.is_some() {
            return None;
        }
        let seq = self.seqs.get(&thread).copied().unwrap_or(0) + 1;
        let point = QuiescencePoint { thread, seq };
        self.log.push_snapshot_point(point);
        Some(point)
    }

    /// Completes the log: seals open blocks and applies the failure
    /// marking of the noted failure, if any.
    // CEP:WHAT Finishes the log with the recorded failure decision.
    // CEP:WHY The serialized container must end at a valid boundary.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(open block bytes).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn finish(&mut self) {
        self.log.finish(self.failed);
    }

    /// Consumes the recorder and returns the completed log.
    // CEP:WHAT Moves the finished log out of the recorder.
    // CEP:WHY The recording run hands the log to the chronon artifact.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(open block bytes) for the seal.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn into_log(mut self) -> ReplayLog {
        self.finish();
        self.log
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::ClockDomain;

    fn time_kind() -> EventKind {
        EventKind::TimeRead {
            resource: 3,
            domain: ClockDomain::Wall,
            ticks: 42,
        }
    }

    /// Events stamp with increasing per-thread sequence numbers and the
    /// failure path stops recording without panicking.
    // CEP:WHAT Stamps events on two threads, notes a failure, and checks
    //        recording stops with the truncated marking applied.
    // CEP:WHY Design 6.2: per-thread sequence stamps must be exact and a
    //        recorder failure must stop recording without ever blocking
    //        or panicking on the guest path.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(events).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a33
    #[test]
    fn stamps_and_failure_semantics() {
        let mut rec = Recorder::new(RecordMode::Semantic, LogHeader::default());
        let pos = SourcePos { function: 1, pc: 2 };
        assert!(rec.record_event(7, pos, time_kind()));
        assert!(rec.record_event(7, pos, time_kind()));
        assert!(rec.record_event(9, pos, time_kind()));
        let events = rec.log().events().expect("decode");
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].seq, 1);
        assert_eq!(events[1].seq, 2);
        assert_eq!(events[2].thread, 9);
        rec.note_failure(FailureKind::Semantic);
        assert_eq!(rec.failed(), Some(FailureKind::Semantic));
        assert!(!rec.record_event(7, pos, time_kind()));
        assert_eq!(rec.log().event_count(), 3);
        assert_eq!(
            rec.log().replayability(),
            crate::log::Replayability::Truncated { valid_blocks: 0 }
        );
    }

    /// Sync edges land in both the thread stream and the edge log with
    /// one shared stamped sequence number.
    // CEP:WHAT Records two grants and checks both logs agree.
    // CEP:WHY Design 6.3 E1 and 6.6: replay re-enforces grant order from
    //        the edge log, so both records must carry the same stamped
    //        sequence per grant.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    #[test]
    fn sync_edges_are_double_recorded() {
        let mut rec = Recorder::new(RecordMode::BitExact, LogHeader::default());
        let pos = SourcePos::default();
        assert!(rec.record_sync_edge(1, pos, 5, 2));
        assert!(rec.record_sync_edge(1, pos, 6, 3));
        assert_eq!(rec.log().sync_edges().len(), 2);
        assert_eq!(rec.log().sync_edges()[0].seq, 1);
        assert_eq!(rec.log().sync_edges()[1].lock, 6);
        let events = rec.log().events().expect("decode");
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].seq, 2);
    }
}
