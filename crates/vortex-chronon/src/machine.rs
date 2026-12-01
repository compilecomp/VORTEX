// CEP:FILE crates/vortex-chronon/src/machine.rs
// CEP:WHAT The modeled chronon machine: an accumulator machine over NV-1
//        values whose nondeterministic steps (environment loads, clock
//        reads, RNG draws, fd reads and writes, allocations, heap stores,
//        sync grants, GC triggers) run against the live host in record
//        mode and against the virtual environment in replay mode, keeping
//        an observable-outcome trace and a decision trace.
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
use vortex_runtime::trap::RtResult;

use crate::event::{ClockDomain, EventKind, SourcePos, SyncEdge};
use crate::log::{block_checksum, LogHeader};
use crate::recorder::{RecordMode, Recorder};
use crate::snapshot::QuiescenceSnapshot;
use crate::undo::UndoLog;
use crate::virtualize::{
    clock_instance, le_word, rng_instance, Observed, Resource, UnseenNondeterminism,
    VirtualEnvironment,
};

/// Queue instance folding for environment queries: the key is folded into
/// the instance so one env resource keeps one queue per queried key.
// CEP:WHAT Folds (resource, env key) into one queue instance key.
// CEP:WHY Design 6.7 binds coverage per resource; the key is part of the
//        resource identity for queueing purposes, mirroring the clock,
//        RNG, and FFI folders in virtualize.rs.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Keys are 32-bit ids.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-chronon
pub fn env_instance(resource: u32, key: u32) -> u64 {
    (u64::from(resource) << 32) | u64::from(key)
}

/// One modeled machine step: the complete enumerated set of
/// nondeterministic and runtime-decision operations the machine can run
/// (design 6.3 recorder taxonomy, mapped one-to-one onto steps).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// An environment query (E2 EnvQuery).
    LoadEnv {
        /// Environment resource id.
        resource: u32,
        /// Dictionary id of the queried key.
        key: u32,
    },
    /// A virtualized clock read (E2 TimeRead).
    ReadClock {
        /// Clock resource id.
        resource: u32,
        /// Domain of the read.
        domain: ClockDomain,
    },
    /// A draw from an RNG stream (E2 RngDraw).
    DrawRng {
        /// RNG resource id.
        resource: u32,
        /// Stream within the resource.
        stream: u32,
    },
    /// A file read (E2 FdRead).
    ReadFd {
        /// File resource id.
        resource: u32,
    },
    /// A guest-visible write, an ordered external effect (E2 FdWrite).
    WriteFd {
        /// File resource id.
        resource: u32,
        /// Bytes the guest writes.
        data: Vec<u8>,
    },
    /// An allocation with identity-hash materialization (E2 identity).
    Alloc {
        /// Object size in words.
        words: u32,
    },
    /// A heap store through the barrier-fed undo boundary (design 6.5).
    Store {
        /// Heap slot offset.
        slot: usize,
        /// Word to store.
        word: u64,
    },
    /// A sync-point grant, re-enforced from the edge log at replay (E1).
    SyncGrant {
        /// Lock being granted.
        lock: u32,
        /// Thread the grant goes to (record side).
        granted_to: u32,
    },
    /// A collector trigger decision (E3 GcTrigger).
    GcTrigger {
        /// Trigger cause code.
        cause: u32,
    },
    /// End of the modeled program.
    Halt,
}

/// The guest-observable trace of a run (design 6.2 Semantic postcondition).
///
/// Semantic replay compares traces with the Decision entries filtered out;
/// Bit-Exact replay compares the full traces including them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObservableOutcome {
    /// A value the guest loaded: its word form and its byte form.
    Observed {
        /// Word form (little-endian fold of the bytes).
        word: u64,
        /// Byte form (environment value, fd content).
        bytes: Vec<u8>,
    },
    /// A guest-visible external write, re-applied at replay.
    GuestWrite {
        /// File resource written to.
        resource: u32,
        /// Written bytes.
        bytes: Vec<u8>,
    },
    /// A heap store observed at the undo boundary (design 6.5): the slot
    /// and the written word, reported in both modes.
    Stored {
        /// Heap slot that received the word.
        slot: usize,
        /// Word written into the slot.
        word: u64,
    },
    /// A sync grant taken; replay reports the recorded grant, not the
    /// program's (design 6.6 grant-order re-enforcement).
    Granted {
        /// Lock that was granted.
        lock: u32,
        /// Thread the grant went to.
        granted_to: u32,
    },
    /// A runtime-internal decision (Bit-Exact trace component): the event
    /// kind tag plus one detail word.
    Decision {
        /// Stable event kind tag (see event.rs).
        tag: u16,
        /// Detail word (cause, object id, granted thread).
        detail: u64,
    },
    /// The machine halted with the register-zero exit word.
    Halted {
        /// Exit word from register zero.
        exit: u64,
    },
}

impl ObservableOutcome {
    /// The decision component of the outcome, if any (Bit-Exact trace).
    // CEP:WHAT Extracts (tag, detail) from a Decision outcome.
    // CEP:WHY The differential checker compares decision traces without
    //        touching the observable rest of the trace.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn decision(&self) -> Option<(u16, u64)> {
        match self {
            ObservableOutcome::Decision { tag, detail } => Some((*tag, *detail)),
            _ => None,
        }
    }
}

/// The live environment a recording run observes (design 6.7 capture
/// side): the host provides values the virtualization layer records.
#[derive(Debug, Clone, Default)]
pub struct HostValues {
    env: BTreeMap<(u32, u32), VecDeque<Vec<u8>>>,
    clocks: BTreeMap<(u32, ClockDomain), VecDeque<u64>>,
    rng: BTreeMap<(u32, u32), VecDeque<u64>>,
    fd: BTreeMap<u32, VecDeque<Vec<u8>>>,
}

impl HostValues {
    /// Creates an empty host table.
    // CEP:WHAT Creates an empty host value table.
    // CEP:WHY Recording runs start from a clean host.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn new() -> HostValues {
        HostValues::default()
    }

    /// Queues one environment value for (resource, key).
    // CEP:WHAT Appends one env value to the host table.
    // CEP:WHY The modeled host serves env queries FIFO like a real
    //        environment serves successive queries.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn push_env(&mut self, resource: u32, key: u32, value: Vec<u8>) {
        self.env
            .entry((resource, key))
            .or_default()
            .push_back(value);
    }

    /// Queues one clock tick for (resource, domain).
    // CEP:WHAT Appends one tick to the host table.
    // CEP:WHY Each modeled read consumes one recorded tick.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn push_clock(&mut self, resource: u32, domain: ClockDomain, ticks: u64) {
        self.clocks
            .entry((resource, domain))
            .or_default()
            .push_back(ticks);
    }

    /// Queues RNG draws for (resource, stream) in draw order.
    // CEP:WHAT Appends draws to the host table.
    // CEP:WHY The modeled host serves draws in stream order.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized per draw.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn push_rng(&mut self, resource: u32, stream: u32, values: &[u64]) {
        let queue = self.rng.entry((resource, stream)).or_default();
        queue.extend(values.iter().copied());
    }

    /// Queues one fd read result for the resource.
    // CEP:WHAT Appends one read blob to the host table.
    // CEP:WHY Each modeled read consumes one recorded blob.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn push_fd(&mut self, resource: u32, data: Vec<u8>) {
        self.fd.entry(resource).or_default().push_back(data);
    }

    fn take_env(&mut self, resource: u32, key: u32) -> Option<Vec<u8>> {
        self.env
            .get_mut(&(resource, key))
            .and_then(VecDeque::pop_front)
    }

    fn take_clock(&mut self, resource: u32, domain: ClockDomain) -> Option<u64> {
        self.clocks
            .get_mut(&(resource, domain))
            .and_then(VecDeque::pop_front)
    }

    fn take_rng(&mut self, resource: u32, stream: u32) -> Option<u64> {
        self.rng
            .get_mut(&(resource, stream))
            .and_then(VecDeque::pop_front)
    }

    fn take_fd(&mut self, resource: u32) -> Option<Vec<u8>> {
        self.fd.get_mut(&resource).and_then(VecDeque::pop_front)
    }
}

/// Which side of the record/replay boundary the machine runs on.
#[derive(Debug)]
pub enum RunPhase {
    /// Record: environment values come from the live host table and are
    /// captured into the virtual environment and the log.
    Record(HostValues),
    /// Replay: environment values are served from the virtual environment
    /// and grants from the recorded edge log.
    Replay,
}

/// Machine failures (typed; recorder failure is deliberately absent).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachineError {
    /// A heap trap from the runtime heap (bad reference, out of memory).
    Heap(vortex_runtime::trap::Trap),
    /// Replay consumed more of a resource than was recorded.
    Unseen(UnseenNondeterminism),
    /// Record mode queried the host for a value it does not carry.
    MissingHost {
        /// Resource the query targeted.
        resource: u32,
        /// Key, stream, or site folded slot within the resource.
        slot: u32,
    },
    /// Replay needed a recorded grant and the edge queue was empty.
    NoGrantRecorded,
    /// A word failed NV-1 validation at the register boundary.
    InvalidValue(u64),
    /// Allocation could not be satisfied from the modeled heap.
    OutOfWords,
}

impl core::fmt::Display for MachineError {
    // CEP:WHAT Renders a machine failure for logs and error chains.
    // CEP:WHY Operators need the failing step class without a debugger.
    // CEP:STATUS complete
    // CEP:FAILURE Writes to the formatter; cannot fail beyond it.
    // CEP:ASSUMES Formatter accepts UTF-8 (Rust contract).
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            MachineError::Heap(t) => write!(f, "heap trap: {t}"),
            MachineError::Unseen(u) => write!(f, "unseen nondeterminism: {u}"),
            MachineError::MissingHost { resource, slot } => {
                write!(
                    f,
                    "host carries no value for resource {resource} slot {slot}"
                )
            }
            MachineError::NoGrantRecorded => write!(f, "no recorded grant left to re-enforce"),
            MachineError::InvalidValue(w) => write!(f, "word {w:#x} is not a valid NV-1 value"),
            MachineError::OutOfWords => write!(f, "allocation exhausted the modeled heap"),
        }
    }
}

impl std::error::Error for MachineError {}

impl From<vortex_runtime::trap::Trap> for MachineError {
    // CEP:WHAT Converts a runtime Trap into MachineError.
    // CEP:WHY Heap failures surface through one error type.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn from(t: vortex_runtime::trap::Trap) -> MachineError {
        MachineError::Heap(t)
    }
}

impl From<UnseenNondeterminism> for MachineError {
    // CEP:WHAT Converts an underrun into MachineError.
    // CEP:WHY Loud underrun (design 6.7) surfaces through one error type.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn from(u: UnseenNondeterminism) -> MachineError {
        MachineError::Unseen(u)
    }
}

/// The modeled chronon machine (design 6.6): registers over NV-1 values,
/// a modeled heap with the barrier-fed undo boundary, the virtual
/// environment, the recorder (record mode), and the observable and
/// decision traces.
pub struct Machine {
    thread: u32,
    phase: RunPhase,
    env: VirtualEnvironment,
    grants: VecDeque<SyncEdge>,
    recorder: Option<Recorder>,
    undo: UndoLog,
    heap: Heap,
    alloc_region: usize,
    max_regions: usize,
    region_size: usize,
    tlab: Option<Tlab>,
    alloc_count: u64,
    regs: BTreeMap<u32, Value>,
    pc: usize,
    outcomes: Vec<ObservableOutcome>,
    decisions: Vec<(u16, u64)>,
    checkpoints: Vec<(usize, usize)>,
    halted: bool,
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
            regs: BTreeMap::new(),
            pc: 0,
            outcomes: Vec::new(),
            decisions: Vec::new(),
            checkpoints: Vec::new(),
            halted: false,
        }
    }

    fn model_region_size(heap: &Heap) -> usize {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::LogHeader;
    use vortex_runtime::heap::{Heap, HeapConfig};

    fn machine_heap() -> (Heap, usize) {
        let config = HeapConfig::default();
        let max = config.max_regions;
        (Heap::new(config), max)
    }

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
