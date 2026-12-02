// CEP:FILE crates/vortex-chronon/src/machine.rs
// CEP:WHAT The modeled chronon machine execution core: an accumulator
//        machine over NV-1 values whose nondeterministic steps
//        (environment loads, clock reads, RNG draws, fd reads and writes,
//        allocations, heap stores, sync grants, GC triggers) run against
//        the live host in record mode and against the virtual environment
//        in replay mode, keeping an observable-outcome trace and a
//        decision trace; the boundary types live in outcome.rs and the
//        replay-serving half (constructor, snapshots, rewind) lives in
//        machine_replay.rs.
// CEP:WHY Design 6.3/6.6/6.7: record mode queries the recorder plus the
//        virtualization layer (capture), replay consumes the recorded
//        values (serve) and re-enforces the recorded grant order; the
//        observable-outcome trace is the Semantic contract and the
//        decision trace is the Bit-Exact contract.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed MachineError: heap traps, unseen nondeterminism
//        (loud underrun), missing host values, missing recorded grants,
//        and invalid NV-1 words. Recorder failure is never an error:
//        recording stops and the guest continues (design 6.2).
// CEP:ASSUMES One machine drives one thread; sync grants are recorded and
//        re-enforced in global order; environment queues are consumed FIFO.
// CEP:COST O(1) amortized per step plus O(payload) per recorded event;
//        allocation is O(1) amortized through TLABs.
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Modeled machine: record and replay execution (design 6.6, 6.7).

use std::collections::{BTreeMap, VecDeque};

use vortex_nv1::Value;
use vortex_runtime::heap::{Heap, Tlab};

use crate::event::{ClockDomain, EventKind, SourcePos, SyncEdge};
use crate::log::{block_checksum, LogHeader};
use crate::recorder::{RecordMode, Recorder};
use crate::undo::UndoLog;
use crate::virtualize::{
    clock_instance, le_word, rng_instance, Observed, Resource, VirtualEnvironment,
};

// The boundary types live in outcome.rs; they keep their machine::* paths
// through this re-export so callers stay on the stable surface.
pub use crate::outcome::{
    env_instance, HostValues, MachineError, ObservableOutcome, RunPhase, Step,
};

/// The modeled chronon machine (design 6.6): registers over NV-1 values,
/// a modeled heap with the barrier-fed undo boundary, the virtual
/// environment, the recorder (record mode), and the observable and
/// decision traces. Fields are crate-visible so the replay-serving half
/// in machine_replay.rs can construct and rewind the same struct without
/// duplicating it.
pub struct Machine {
    pub(crate) thread: u32,
    pub(crate) phase: RunPhase,
    pub(crate) env: VirtualEnvironment,
    pub(crate) grants: VecDeque<SyncEdge>,
    pub(crate) recorder: Option<Recorder>,
    pub(crate) undo: UndoLog,
    pub(crate) heap: Heap,
    pub(crate) alloc_region: usize,
    pub(crate) max_regions: usize,
    pub(crate) region_size: usize,
    pub(crate) tlab: Option<Tlab>,
    pub(crate) alloc_count: u64,
    pub(crate) regs: BTreeMap<u32, Value>,
    pub(crate) pc: usize,
    pub(crate) outcomes: Vec<ObservableOutcome>,
    pub(crate) decisions: Vec<(u16, u64)>,
    pub(crate) checkpoints: Vec<(usize, usize)>,
    pub(crate) halted: bool,
}

impl Machine {
    /// Creates a record-mode machine with a live host table (design 6.7
    /// capture side).
    // CEP:WHAT Builds a record machine with host, recorder, and heap.
    // CEP:WHY Record mode queries the host and captures what it observes.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; the first allocation fills the TLAB lazily.
    // CEP:ASSUMES The heap has at least one region to carve a TLAB from
    //        when the first Alloc step runs.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn new_record(
        mode: RecordMode,
        header: LogHeader,
        thread: u32,
        host: HostValues,
        heap: Heap,
        max_regions: usize,
    ) -> Machine {
        let region_size = Self::model_region_size(&heap);
        Machine {
            thread,
            phase: RunPhase::Record(host),
            env: VirtualEnvironment::new(),
            grants: VecDeque::new(),
            recorder: Some(Recorder::new(mode, header)),
            undo: UndoLog::new(),
            heap,
            alloc_region: 0,
            max_regions,
            region_size,
            tlab: None,
            alloc_count: 0,
            regs: BTreeMap::new(),
            pc: 0,
            outcomes: Vec::new(),
            decisions: Vec::new(),
            checkpoints: Vec::new(),
            halted: false,
        }
    }

    pub(crate) fn model_region_size(heap: &Heap) -> usize {
        heap.region_bounds(0).map(|(_, size)| size).unwrap_or(0)
    }

    /// Whether the machine runs on the record side.
    // CEP:WHAT Reports the phase.
    // CEP:WHY Step arms branch on capture versus serve.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn recording(&self) -> bool {
        matches!(self.phase, RunPhase::Record(_))
    }

    /// The thread the machine executes.
    // CEP:WHAT Returns the machine thread.
    // CEP:WHY Events and grants stamp it.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn thread(&self) -> u32 {
        self.thread
    }

    /// Steps executed so far (execution coordinate of the model).
    // CEP:WHAT Returns the executed step count.
    // CEP:WHY Snapshots and checkpoints pin this coordinate.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn pc(&self) -> usize {
        self.pc
    }

    /// Whether the machine halted.
    // CEP:WHAT Reports the halt flag.
    // CEP:WHY Drivers stop stepping after Halt.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn is_halted(&self) -> bool {
        self.halted
    }

    /// The observable-outcome trace so far.
    // CEP:WHAT Returns the outcome trace.
    // CEP:WHY The Semantic contract compares this trace across runs.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn outcomes(&self) -> &[ObservableOutcome] {
        &self.outcomes
    }

    /// The decision trace so far (Bit-Exact component).
    // CEP:WHAT Returns the decision trace.
    // CEP:WHY The differential checker compares this against the log.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn decisions(&self) -> &[(u16, u64)] {
        &self.decisions
    }

    /// The checkpoints stamped during the run: (step coordinate, undo
    /// length) after each executed step.
    // CEP:WHAT Returns the run checkpoints.
    // CEP:WHY Backward stepping resolves the undo length at a target
    //        coordinate from these checkpoints.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn checkpoints(&self) -> &[(usize, usize)] {
        &self.checkpoints
    }

    /// The mutable recorder, present in record mode only.
    // CEP:WHAT Returns the recorder for the record-side driver.
    // CEP:WHY The facade records quiescence points and notes failures
    //        through it.
    // CEP:STATUS complete
    // CEP:FAILURE None in replay mode.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn recorder_mut(&mut self) -> Option<&mut Recorder> {
        self.recorder.as_mut()
    }

    /// Consumes the machine and returns the finished recorder (record
    /// mode), sealing open blocks and applying the failure marking.
    // CEP:WHAT Finishes and returns the recorder.
    // CEP:WHY The recording run hands the log to the replay session.
    // CEP:STATUS complete
    // CEP:FAILURE None in replay mode.
    // CEP:ASSUMES None.
    // CEP:COST O(open block bytes).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn into_recorder(mut self) -> Option<Recorder> {
        if let Some(recorder) = self.recorder.as_mut() {
            recorder.finish();
        }
        self.recorder
    }

    /// Executes one step (design 6.6 step semantics): record mode queries
    /// the host and captures; replay mode serves recorded values and
    /// re-enforces the recorded grant order. Stamps a checkpoint after
    /// the step.
    // CEP:WHAT Executes one modeled step on the record or replay side.
    // CEP:WHY Design 6.6: forward replay serves recorded environment
    //        values; design 6.5 stores flow through the undo boundary;
    //        the outcome and decision traces accumulate per mode.
    // CEP:STATUS complete
    // CEP:FAILURE Typed MachineError; a recorder failure is not an error
    //        (recording stops, the guest continues).
    // CEP:ASSUMES Steps are driven in program order; after Halt further
    //        steps are accepted and ignored.
    // CEP:COST O(1) amortized plus O(payload) per recorded event.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a25
    pub fn step(&mut self, step: &Step, pos: SourcePos) -> Result<(), MachineError> {
        if !self.halted {
            match step {
                Step::LoadEnv { resource, key } => self.step_load_env(*resource, *key, pos)?,
                Step::ReadClock { resource, domain } => {
                    self.step_read_clock(*resource, *domain, pos)?
                }
                Step::DrawRng { resource, stream } => {
                    self.step_draw_rng(*resource, *stream, pos)?
                }
                Step::ReadFd { resource } => self.step_read_fd(*resource, pos)?,
                Step::WriteFd { resource, data } => self.step_write_fd(*resource, data, pos),
                Step::Alloc { words } => self.step_alloc(*words, pos)?,
                Step::Store { slot, word } => {
                    self.undo.record_write(&mut self.heap, *slot, *word)?;
                    self.outcomes.push(ObservableOutcome::Stored {
                        slot: *slot,
                        word: *word,
                    });
                }
                Step::SyncGrant { lock, granted_to } => {
                    self.step_sync_grant(*lock, *granted_to, pos)?
                }
                Step::GcTrigger { cause } => self.step_gc_trigger(*cause, pos),
                Step::Halt => self.step_halt(),
            }
            self.pc += 1;
            self.checkpoints.push((self.pc, self.undo.len()));
        }
        Ok(())
    }

    fn set_reg0(&mut self, word: u64) -> Result<(), MachineError> {
        let value = Value::from_word(word).map_err(|_| MachineError::InvalidValue(word))?;
        self.regs.insert(0, value);
        Ok(())
    }

    fn push_decision(&mut self, tag: u16, detail: u64) {
        self.decisions.push((tag, detail));
    }

    fn record_host_miss(resource: u32, slot: u32) -> MachineError {
        MachineError::MissingHost { resource, slot }
    }

    /// Loads one environment value: record captures from the host, replay
    /// serves the recorded bytes (design 6.7 environment coverage).
    // CEP:WHAT Queries host or virtual environment and folds the value
    //        into register zero plus the observable trace.
    // CEP:WHY Design 6.7: the env resource is served FIFO per (resource,
    //        key); capture mirrors serve with the same instance folding.
    // CEP:STATUS complete
    // CEP:FAILURE MachineError::MissingHost in record mode when the host
    //        queue is empty; Unseen underrun in replay; InvalidValue when
    //        the word fails NV-1 validation.
    // CEP:ASSUMES env_instance folds the key into the resource identity.
    // CEP:COST O(payload).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn step_load_env(
        &mut self,
        resource: u32,
        key: u32,
        pos: SourcePos,
    ) -> Result<(), MachineError> {
        let value = if self.recording() {
            let bytes = match self.host_env(resource, key) {
                Some(bytes) => bytes,
                None => return Err(Self::record_host_miss(resource, key)),
            };
            self.env.capture(
                Resource::Env,
                env_instance(resource, key),
                Observed::Bytes(bytes.clone()),
            );
            if let Some(recorder) = self.recorder.as_mut() {
                let _ = recorder.record_event(
                    self.thread,
                    pos,
                    EventKind::EnvQuery {
                        resource,
                        key,
                        value: bytes.clone(),
                    },
                );
            }
            bytes
        } else {
            match self.env.serve(Resource::Env, env_instance(resource, key))? {
                Observed::Bytes(bytes) => bytes,
                Observed::Word(word) => word.to_le_bytes().to_vec(),
            }
        };
        let word = le_word(&value);
        self.set_reg0(word)?;
        self.outcomes
            .push(ObservableOutcome::Observed { word, bytes: value });
        Ok(())
    }

    fn host_env(&mut self, resource: u32, key: u32) -> Option<Vec<u8>> {
        match &mut self.phase {
            RunPhase::Record(host) => host.take_env(resource, key),
            RunPhase::Replay => None,
        }
    }

    /// Reads one clock tick: record captures from the host, replay serves
    /// the recorded ticks (design 6.7 clock domain).
    // CEP:WHAT Queries host or virtual environment and stamps register
    //        zero with the tick word.
    // CEP:WHY Design 6.6: time reads return recorded values and advance
    //        the virtual clock; the domain folds into the instance key.
    // CEP:STATUS complete
    // CEP:FAILURE MissingHost in record mode; Unseen underrun in replay;
    //        InvalidValue at the register boundary.
    // CEP:ASSUMES clock_instance folds the domain into the instance.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn step_read_clock(
        &mut self,
        resource: u32,
        domain: ClockDomain,
        pos: SourcePos,
    ) -> Result<(), MachineError> {
        let ticks = if self.recording() {
            let ticks = match self.host_clock(resource, domain) {
                Some(ticks) => ticks,
                None => {
                    return Err(Self::record_host_miss(
                        resource,
                        match domain {
                            ClockDomain::Wall => 0,
                            ClockDomain::Monotonic => 1,
                        },
                    ))
                }
            };
            self.env.capture(
                Resource::Clock,
                clock_instance(resource, domain),
                Observed::Word(ticks),
            );
            if let Some(recorder) = self.recorder.as_mut() {
                let _ = recorder.record_event(
                    self.thread,
                    pos,
                    EventKind::TimeRead {
                        resource,
                        domain,
                        ticks,
                    },
                );
            }
            ticks
        } else {
            match self
                .env
                .serve(Resource::Clock, clock_instance(resource, domain))?
            {
                Observed::Word(ticks) => ticks,
                Observed::Bytes(bytes) => le_word(&bytes),
            }
        };
        self.set_reg0(ticks)?;
        self.outcomes.push(ObservableOutcome::Observed {
            word: ticks,
            bytes: Vec::new(),
        });
        Ok(())
    }

    fn host_clock(&mut self, resource: u32, domain: ClockDomain) -> Option<u64> {
        match &mut self.phase {
            RunPhase::Record(host) => host.take_clock(resource, domain),
            RunPhase::Replay => None,
        }
    }

    /// Draws one RNG value: record captures from the host, replay serves
    /// the recorded draw (design 6.7 per-stream state).
    // CEP:WHAT Queries host or virtual environment and stamps register
    //        zero with the drawn word.
    // CEP:WHY Design 6.7: RNG coverage is per stream state, served FIFO;
    //        an over-draw is loud unseen nondeterminism.
    // CEP:STATUS complete
    // CEP:FAILURE MissingHost in record mode; Unseen underrun in replay;
    //        InvalidValue at the register boundary.
    // CEP:ASSUMES rng_instance folds the stream into the instance.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn step_draw_rng(
        &mut self,
        resource: u32,
        stream: u32,
        pos: SourcePos,
    ) -> Result<(), MachineError> {
        let drawn = if self.recording() {
            let drawn = match self.host_rng(resource, stream) {
                Some(drawn) => drawn,
                None => return Err(Self::record_host_miss(resource, stream)),
            };
            self.env.capture(
                Resource::Rng,
                rng_instance(resource, stream),
                Observed::Word(drawn),
            );
            if let Some(recorder) = self.recorder.as_mut() {
                let _ = recorder.record_event(
                    self.thread,
                    pos,
                    EventKind::RngDraw {
                        resource,
                        stream,
                        value: drawn,
                    },
                );
            }
            drawn
        } else {
            match self
                .env
                .serve(Resource::Rng, rng_instance(resource, stream))?
            {
                Observed::Word(drawn) => drawn,
                Observed::Bytes(bytes) => le_word(&bytes),
            }
        };
        self.set_reg0(drawn)?;
        self.outcomes.push(ObservableOutcome::Observed {
            word: drawn,
            bytes: Vec::new(),
        });
        Ok(())
    }

    fn host_rng(&mut self, resource: u32, stream: u32) -> Option<u64> {
        match &mut self.phase {
            RunPhase::Record(host) => host.take_rng(resource, stream),
            RunPhase::Replay => None,
        }
    }

    /// Reads one file blob: record captures from the host, replay serves
    /// the recorded bytes (design 6.7 per-resource shadow).
    // CEP:WHAT Queries host or virtual environment and folds the blob
    //        into register zero plus the observable trace.
    // CEP:WHY Design 6.7: each fd object carries a recorded-state shadow
    //        with a read cursor served FIFO.
    // CEP:STATUS complete
    // CEP:FAILURE MissingHost in record mode; Unseen underrun in replay;
    //        InvalidValue at the register boundary.
    // CEP:ASSUMES The fd instance key is the bare resource id.
    // CEP:COST O(payload).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn step_read_fd(&mut self, resource: u32, pos: SourcePos) -> Result<(), MachineError> {
        let data = if self.recording() {
            let data = match self.host_fd(resource) {
                Some(data) => data,
                None => return Err(Self::record_host_miss(resource, 0)),
            };
            self.env.capture(
                Resource::Fd,
                u64::from(resource),
                Observed::Bytes(data.clone()),
            );
            if let Some(recorder) = self.recorder.as_mut() {
                let _ = recorder.record_event(
                    self.thread,
                    pos,
                    EventKind::FdRead {
                        resource,
                        data: data.clone(),
                    },
                );
            }
            data
        } else {
            match self.env.serve(Resource::Fd, u64::from(resource))? {
                Observed::Bytes(bytes) => bytes,
                Observed::Word(word) => word.to_le_bytes().to_vec(),
            }
        };
        let word = le_word(&data);
        self.set_reg0(word)?;
        self.outcomes
            .push(ObservableOutcome::Observed { word, bytes: data });
        Ok(())
    }

    fn host_fd(&mut self, resource: u32) -> Option<Vec<u8>> {
        match &mut self.phase {
            RunPhase::Record(host) => host.take_fd(resource),
            RunPhase::Replay => None,
        }
    }

    fn step_write_fd(&mut self, resource: u32, data: &[u8], pos: SourcePos) {
        if self.recording() {
            if let Some(recorder) = self.recorder.as_mut() {
                let _ = recorder.record_event(
                    self.thread,
                    pos,
                    EventKind::FdWrite {
                        resource,
                        data: data.to_vec(),
                    },
                );
            }
        }
        self.outcomes.push(ObservableOutcome::GuestWrite {
            resource,
            bytes: data.to_vec(),
        });
    }

    /// Allocates through the TLAB path and materializes the identity
    /// hash: record computes and captures it, replay serves the recorded
    /// hash for the same allocation sequence number (design 6.3 E2
    /// identity).
    // CEP:WHAT Carves the allocation, derives or serves the hash, and
    //        stamps the decision trace with the object id.
    // CEP:WHY Design 6.3: the allocation sequence and identity-hash
    //        materialization order are Bit-Exact prerequisites, so the
    //        hash must match across modes for the same object id.
    // CEP:STATUS complete
    // CEP:FAILURE MachineError::Heap or OutOfWords from the allocation
    //        path; Unseen underrun in replay when the recorded sequence
    //        is exhausted.
    // CEP:ASSUMES Allocation order is deterministic per run, so object
    //        sequence numbers match across record and replay.
    // CEP:COST O(1) amortized allocation plus O(payload) stamp.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn step_alloc(&mut self, words: u32, pos: SourcePos) -> Result<(), MachineError> {
        self.alloc_words(words)?;
        self.alloc_count += 1;
        let object = self.alloc_count;
        let hash = if self.recording() {
            let hash = block_checksum(&object.to_le_bytes());
            self.env
                .capture(Resource::Identity, object, Observed::Word(hash));
            if let Some(recorder) = self.recorder.as_mut() {
                let _ = recorder.record_event(
                    self.thread,
                    pos,
                    EventKind::IdentityHash {
                        resource: 0,
                        object,
                        hash,
                    },
                );
            }
            hash
        } else {
            match self.env.serve(Resource::Identity, object)? {
                Observed::Word(hash) => hash,
                Observed::Bytes(bytes) => le_word(&bytes),
            }
        };
        let tag = EventKind::IdentityHash {
            resource: 0,
            object,
            hash,
        }
        .tag();
        self.push_decision(tag, object);
        self.outcomes.push(ObservableOutcome::Decision {
            tag,
            detail: object,
        });
        Ok(())
    }

    /// Takes a sync-point grant: record stamps the edge, replay re-enforces
    /// the recorded grant over the program's own (design 6.6).
    // CEP:WHAT Records the edge or pops the next recorded grant and
    //        stamps the Granted outcome plus the decision entry.
    // CEP:WHY Design 6.6: a thread whose next recorded grant is not its
    //        own blocks on a replay semaphore; the model reports the
    //        recorded grant so the traces stay comparable.
    // CEP:STATUS complete
    // CEP:FAILURE MachineError::NoGrantRecorded when replay needs a
    //        recorded grant and the edge queue is empty (loud).
    // CEP:ASSUMES Edges were recorded in global grant order.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn step_sync_grant(
        &mut self,
        lock: u32,
        granted_to: u32,
        pos: SourcePos,
    ) -> Result<(), MachineError> {
        let (lock, granted_to) = if self.recording() {
            if let Some(recorder) = self.recorder.as_mut() {
                let _ = recorder.record_sync_edge(self.thread, pos, lock, granted_to);
            }
            (lock, granted_to)
        } else {
            match self.grants.pop_front() {
                Some(edge) => (edge.lock, edge.granted_to),
                // Re-enforcement needs the recorded grant; an empty queue
                // is a loud divergence, never a silent fallback.
                None => return Err(MachineError::NoGrantRecorded),
            }
        };
        let tag = EventKind::SyncEdge { lock, granted_to }.tag();
        self.push_decision(tag, u64::from(granted_to));
        self.outcomes
            .push(ObservableOutcome::Granted { lock, granted_to });
        Ok(())
    }

    /// Stamps a collector trigger decision with the live-word count
    /// (design 6.6 Bit-Exact decision recording).
    // CEP:WHAT Records the trigger event and stamps the decision trace
    //        with the cause.
    // CEP:WHY Design 6.6: Bit-Exact replay forces collections at the
    //        recorded triggers, so the trigger decision is logged.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; a recorder failure is absorbed here by
    //        contract (recording stops, the guest continues).
    // CEP:ASSUMES Region bounds are readable through the modeled heap.
    // CEP:COST O(regions) for the live-word payload.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn step_gc_trigger(&mut self, cause: u32, pos: SourcePos) {
        let heap_used_words = self.heap_used_words();
        if self.recording() {
            if let Some(recorder) = self.recorder.as_mut() {
                let _ = recorder.record_event(
                    self.thread,
                    pos,
                    EventKind::GcTrigger {
                        cause,
                        heap_used_words,
                    },
                );
            }
        }
        let tag = EventKind::GcTrigger {
            cause,
            heap_used_words,
        }
        .tag();
        self.push_decision(tag, u64::from(cause));
        self.outcomes.push(ObservableOutcome::Decision {
            tag,
            detail: u64::from(cause),
        });
    }

    fn step_halt(&mut self) {
        let exit = self.regs.get(&0).map(|value| value.bits()).unwrap_or(0);
        self.outcomes.push(ObservableOutcome::Halted { exit });
        self.halted = true;
    }

    /// Total used words over all committed regions (the GcTrigger payload).
    // CEP:WHAT Sums region used bytes in words.
    // CEP:WHY GcTrigger carries the live-word count at the trigger.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(regions).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn heap_used_words(&self) -> u64 {
        let mut words = 0u64;
        let mut index = 0usize;
        while let Some((_, size)) = self.heap.region_bounds(index) {
            let used = self.heap.region_used(index).unwrap_or(0).min(size);
            words += (used / 8) as u64;
            index += 1;
        }
        words
    }

    /// Allocates `words` words through the TLAB path, refilling from the
    /// modeled heap when the buffer is exhausted (design 6.5 TLAB state).
    // CEP:WHAT Carves an allocation from the TLAB, refilling on exhaustion.
    // CEP:WHY Allocation must hit the real modeled heap so snapshots and
    //        undo entries observe the same offsets as the runtime.
    // CEP:STATUS complete
    // CEP:FAILURE MachineError::Heap on heap growth failure, OutOfWords
    //        when even a fresh TLAB cannot satisfy the request.
    // CEP:ASSUMES Sizes are multiples of the 8-byte slot width.
    // CEP:COST O(1) amortized; a refill is O(region cards) in the runtime.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn alloc_words(&mut self, words: u32) -> Result<usize, MachineError> {
        let size = words as usize * 8;
        if size == 0 {
            return Err(MachineError::OutOfWords);
        }
        if self.tlab.is_none() {
            self.refill_tlab()?;
        }
        let first = self.tlab.as_mut().and_then(|t| t.try_allocate(size));
        let offset = match first {
            Some(offset) => Some(offset),
            None => {
                self.refill_tlab()?;
                self.tlab.as_mut().and_then(|t| t.try_allocate(size))
            }
        };
        offset.ok_or(MachineError::OutOfWords)
    }

    fn refill_tlab(&mut self) -> Result<(), MachineError> {
        match self.heap.take_tlab(self.alloc_region, self.region_size) {
            Ok(tlab) => {
                self.tlab = Some(tlab);
                Ok(())
            }
            Err(vortex_runtime::trap::Trap::OutOfMemory) => {
                self.alloc_region = self.heap.take_young_region(self.max_regions)?;
                match self.heap.take_tlab(self.alloc_region, self.region_size) {
                    Ok(tlab) => {
                        self.tlab = Some(tlab);
                        Ok(())
                    }
                    Err(err) => Err(MachineError::Heap(err)),
                }
            }
            Err(err) => Err(MachineError::Heap(err)),
        }
    }
}
