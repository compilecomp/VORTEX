// CEP:FILE crates/vortex-chronon/src/machine_replay.rs
// CEP:WHAT The replay-serving half of the modeled machine: the
//        replay-mode constructor over a prepared environment and edge
//        log, the undo rewind and heap inspection entry points, the
//        quiescence snapshot capture and restore paths, the trace rewind,
//        and the machine behavior tests.
// CEP:WHY Design 6.5/6.6/6.7: replay consumes the log (serve side), so
//        the machine is built from the rebuilt environment and the
//        recorded grant order; backward stepping restores the nearest
//        quiescence snapshot for control state and rewinds the undo log
//        for reference state, with the abandoned forward traces cleared.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed MachineError and RtResult values: heap traps from
//        inverse writes and snapshot restores propagate; the backward
//        refusals live in ReplaySession.
// CEP:ASSUMES The environment was rebuilt from the log's decoded events
//        so queues match the record-time capture order; snapshots were
//        captured while the model was parked.
// CEP:COST Snapshot capture and restore are O(resident words +
//        registers); a rewind applies inverses in O(entries).
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Replay-serving machine half and behavior tests (design 6.5, 6.6, 6.7).

use vortex_runtime::heap::Heap;
use vortex_runtime::trap::RtResult;

use crate::event::SyncEdge;
use crate::machine::Machine;
use crate::outcome::RunPhase;
use crate::snapshot::QuiescenceSnapshot;
use crate::undo::UndoLog;
use crate::virtualize::VirtualEnvironment;

impl Machine {
    /// Creates a replay-mode machine (design 6.7 serve side): environment
    /// values come from the virtual environment, grants from the recorded
    /// edge log in order.
    // CEP:WHAT Builds a replay machine over a prepared environment.
    // CEP:WHY Replay consumes the log: the session rebuilds the
    //        environment from decoded events and hands the edge log over.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The environment was rebuilt from the log's decoded
    //        events so queues match the record-time capture order.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn new_replay(
        thread: u32,
        env: VirtualEnvironment,
        grants: Vec<SyncEdge>,
        heap: Heap,
        max_regions: usize,
    ) -> Machine {
        let region_size = Self::model_region_size(&heap);
        Machine {
            thread,
            phase: RunPhase::Replay,
            env,
            grants: grants.into(),
            recorder: None,
            undo: UndoLog::new(),
            heap,
            alloc_region: 0,
            max_regions,
            region_size,
            tlab: None,
            alloc_count: 0,
            regs: Default::default(),
            pc: 0,
            outcomes: Vec::new(),
            decisions: Vec::new(),
            checkpoints: Vec::new(),
            halted: false,
        }
    }

    /// Current undo-log length.
    // CEP:WHAT Reports the undo entry count.
    // CEP:WHY Snapshots pin their undo length at capture.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Rewinds the undo log to `keep` entries, applying inverses in
    /// reverse order (design 6.5 backward stepping).
    // CEP:WHAT Applies undo inverses down to the requested length.
    // CEP:WHY Backward stepping restores reference state without heap
    //        re-execution.
    // CEP:STATUS complete
    // CEP:FAILURE Heap traps from inverse writes propagate.
    // CEP:ASSUMES keep is at or below the current length.
    // CEP:COST O(entries past keep).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn rewind_undo(&mut self, keep: usize) -> RtResult<usize> {
        self.undo.rewind_to(&mut self.heap, keep)
    }

    /// Reads a heap slot through the modeled heap (diagnostics and tests).
    // CEP:WHAT Reads one heap slot.
    // CEP:WHY Replay checks and tests verify restored heap words.
    // CEP:STATUS complete
    // CEP:FAILURE Heap trap for slots outside the arena.
    // CEP:ASSUMES slot + 8 lies inside the arena.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn read_heap_slot(&self, slot: usize) -> RtResult<u64> {
        self.heap.read_slot(slot)
    }

    /// Captures a quiescence snapshot of the machine: heap image and
    /// region cursors from the heap, register file under the machine
    /// thread (design 6.5 enumerated state; the caller may enrich the
    /// snapshot with tier, IC, profile, monitor, and deopt state).
    // CEP:WHAT Captures heap, cursors, and registers into a snapshot.
    // CEP:WHY Design 6.5: snapshots only at quiescence points; the model
    //        captures its live state when the driver parks it.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Called between steps (all modeled threads parked).
    // CEP:COST O(resident words + registers).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn capture_snapshot(&self) -> QuiescenceSnapshot {
        let mut snapshot = QuiescenceSnapshot::capture(&self.heap);
        // The model carves the whole region into the TLAB at refill, so
        // the region cursor covers buffer slack; the image keeps the
        // words below the allocation bump pointer (the resident span).
        if let Some(tlab) = self.tlab {
            snapshot.heap_image.retain(|(slot, _)| *slot < tlab.top);
        }
        snapshot
            .registers
            .insert(self.thread, self.regs.values().copied().collect());
        snapshot
    }

    /// Restores the full snapshot: heap image, allocation cursors, and the
    /// register file (design 6.5 snapshot restore path).
    // CEP:WHAT Restores heap image, cursors, and registers.
    // CEP:WHY The coarse restore lands the machine exactly on the
    //        snapshot state; backward stepping uses the finer undo path
    //        for the heap and this restore for control state.
    // CEP:STATUS complete
    // CEP:FAILURE Heap write failures propagate.
    // CEP:ASSUMES Region indices match the capture-time heap.
    // CEP:COST O(image words + regions + registers).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn restore_snapshot(&mut self, snapshot: &QuiescenceSnapshot) -> RtResult<()> {
        snapshot.restore(&mut self.heap)?;
        self.restore_control_from(snapshot);
        Ok(())
    }

    /// Restores control state from a snapshot at quiescence granularity:
    /// the register file and the region allocation cursors; the TLAB is
    /// reset so the next allocation re-carves from the restored cursor.
    // CEP:WHAT Restores registers, cursors, and resets the TLAB.
    // CEP:WHY Design 6.5: execution state rewinds at snapshot granularity
    //        while reference state rewinds through the undo log.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The snapshot carries the machine thread's registers.
    // CEP:COST O(registers + regions).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn restore_control_from(&mut self, snapshot: &QuiescenceSnapshot) {
        if let Some(words) = snapshot.registers.get(&self.thread) {
            self.regs = words
                .iter()
                .enumerate()
                .map(|(index, value)| (index as u32, *value))
                .collect();
        }
        for (index, top) in &snapshot.region_tops {
            self.heap.set_region_top(*index, *top);
        }
        self.tlab = None;
    }

    /// Discards the forward-run traces after a backward step: outcomes,
    /// decisions, and the halt flag describe the abandoned forward path
    /// (checkpoints are kept for further backward steps).
    // CEP:WHAT Clears outcomes, decisions, and the halt flag.
    // CEP:WHY Backward stepping rewinds for inspection; a later forward
    //        re-run rebuilds the traces from the rewound state.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Called by the backward-stepping path.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn rewind_traces(&mut self) {
        self.outcomes.clear();
        self.decisions.clear();
        self.halted = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{ClockDomain, EventKind, SourcePos};
    use crate::log::LogHeader;
    use crate::outcome::{env_instance, HostValues, MachineError, ObservableOutcome, Step};
    use crate::recorder::RecordMode;
    use crate::virtualize::{
        clock_instance, rng_instance, Observed, Resource, UnseenNondeterminism,
    };
    use vortex_runtime::heap::{Heap, HeapConfig};

    fn machine_heap() -> (Heap, usize) {
        let config = HeapConfig::default();
        let max = config.max_regions;
        (Heap::new(config), max)
    }

    /// Builds a record-mode machine over a host table carrying one value
    /// per modeled resource.
    // CEP:WHAT Builds the record machine used by the behavior tests.
    // CEP:WHY The step tests need a host whose queues match the modeled
    //        program's consumption, mirroring the harness host table.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The default heap has at least one region.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn record_machine() -> Machine {
        let (heap, max) = machine_heap();
        let mut host = HostValues::new();
        host.push_env(1, 2, 7u64.to_le_bytes().to_vec());
        host.push_clock(3, ClockDomain::Wall, 1_000);
        host.push_rng(4, 5, &[41, 42]);
        Machine::new_record(
            RecordMode::Semantic,
            LogHeader::default(),
            1,
            host,
            heap,
            max,
        )
    }

    /// Record-mode steps query the host, stamp events, capture into the
    /// environment, and accumulate the observable trace.
    // CEP:WHAT Drives three record steps and checks events and traces.
    // CEP:WHY Design 6.7: capture must fill both the virtual environment
    //        and the log with the observed host values, stamped with
    //        per-thread sequence numbers.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES The host table carries the three consumed values.
    // CEP:COST O(payload).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a30
    #[test]
    fn record_steps_produce_events_and_outcomes() {
        let mut machine = record_machine();
        let pos = SourcePos { function: 1, pc: 0 };
        machine
            .step(
                &Step::LoadEnv {
                    resource: 1,
                    key: 2,
                },
                pos,
            )
            .expect("env step");
        machine
            .step(
                &Step::ReadClock {
                    resource: 3,
                    domain: ClockDomain::Wall,
                },
                pos,
            )
            .expect("clock step");
        machine
            .step(
                &Step::DrawRng {
                    resource: 4,
                    stream: 5,
                },
                pos,
            )
            .expect("rng step");
        machine.step(&Step::Halt, pos).expect("halt");
        assert!(machine.is_halted());
        assert_eq!(machine.pc(), 4);
        let recorder = machine.into_recorder().expect("recorder");
        let events = recorder.log().events().expect("events");
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].seq, 1);
        assert_eq!(
            events[0].kind,
            EventKind::EnvQuery {
                resource: 1,
                key: 2,
                value: 7u64.to_le_bytes().to_vec()
            }
        );
    }

    /// Replay-mode steps serve recorded values and re-enforce the
    /// recorded grant order instead of the program's grant.
    // CEP:WHAT Serves env, RNG, fd, and grant steps from recorded state.
    // CEP:WHY Design 6.6/6.7: replay reports the recorded grant rather
    //        than the program's own and fails loudly on an over-draw.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES The prepared queues carry exactly the served values.
    // CEP:COST O(payload).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a31
    #[test]
    fn replay_steps_serve_recorded_values() {
        let (heap, max) = machine_heap();
        let mut env = VirtualEnvironment::new();
        env.capture(
            Resource::Env,
            env_instance(1, 2),
            Observed::Bytes(7u64.to_le_bytes().to_vec()),
        );
        env.capture(
            Resource::Clock,
            clock_instance(3, ClockDomain::Wall),
            Observed::Word(1_000),
        );
        env.capture(Resource::Rng, rng_instance(4, 5), Observed::Word(41));
        env.capture(Resource::Fd, 6, Observed::Bytes(b"abc".to_vec()));
        let grants = vec![SyncEdge {
            thread: 1,
            seq: 1,
            lock: 9,
            granted_to: 2,
        }];
        let mut machine = Machine::new_replay(1, env, grants, heap, max);
        let pos = SourcePos { function: 1, pc: 0 };
        machine
            .step(
                &Step::LoadEnv {
                    resource: 1,
                    key: 2,
                },
                pos,
            )
            .expect("env");
        machine
            .step(
                &Step::DrawRng {
                    resource: 4,
                    stream: 5,
                },
                pos,
            )
            .expect("rng");
        machine
            .step(&Step::ReadFd { resource: 6 }, pos)
            .expect("fd");
        machine
            .step(
                &Step::SyncGrant {
                    lock: 9,
                    granted_to: 8,
                },
                pos,
            )
            .expect("grant");
        assert_eq!(
            machine.outcomes()[0],
            ObservableOutcome::Observed {
                word: 7,
                bytes: 7u64.to_le_bytes().to_vec()
            }
        );
        assert_eq!(
            machine.outcomes()[3],
            ObservableOutcome::Granted {
                lock: 9,
                granted_to: 2
            }
        );
        let err = machine
            .step(
                &Step::DrawRng {
                    resource: 4,
                    stream: 5,
                },
                pos,
            )
            .expect_err("the single recorded draw was consumed");
        assert_eq!(
            err,
            MachineError::Unseen(UnseenNondeterminism {
                resource: Resource::Rng
            })
        );
    }

    /// Heap stores flow through the undo boundary, allocations
    /// materialize recorded identity hashes, and a rewind restores the
    /// pre-write word.
    // CEP:WHAT Stores twice, rewinds to one entry, and checks the heap.
    // CEP:WHY Design 6.5: stores land through the barrier-fed undo log
    //        (no event kind exists for them), so the inverse must restore
    //        the exact pre-write word.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES The arena base slot is aligned and inside region 0.
    // CEP:COST O(undo inverses).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a32
    #[test]
    fn store_alloc_and_undo_boundary() {
        let mut machine = record_machine();
        let pos = SourcePos { function: 1, pc: 0 };
        let slot = vortex_runtime::heap::ARENA_BASE_RESERVE;
        machine.step(&Step::Alloc { words: 4 }, pos).expect("alloc");
        machine
            .step(&Step::Store { slot, word: 1_234 }, pos)
            .expect("store");
        assert_eq!(machine.undo_len(), 1);
        assert_eq!(machine.decisions().len(), 1);
        machine
            .step(&Step::Store { slot, word: 5_678 }, pos)
            .expect("store 2");
        assert_eq!(machine.read_heap_slot(slot).expect("read"), 5_678);
        let applied = machine.rewind_undo(1).expect("rewind");
        assert_eq!(applied, 1);
        assert_eq!(machine.undo_len(), 1);
        assert_eq!(machine.read_heap_slot(slot).expect("read"), 1_234);
        let snapshot = machine.capture_snapshot();
        assert!(snapshot.registers.contains_key(&1));
        assert_eq!(snapshot.heap_words(), 4);
    }
}
