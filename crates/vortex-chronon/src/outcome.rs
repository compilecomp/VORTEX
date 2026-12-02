// CEP:FILE crates/vortex-chronon/src/outcome.rs
// CEP:WHAT The machine boundary types: the modeled Step set, the
//        guest-observable and decision outcome trace (ObservableOutcome),
//        the record/replay run phase, the record-side host value table,
//        the environment queue instance folding, and the typed
//        MachineError set.
// CEP:WHY Design 6.2/6.3/6.7: the Step set maps one-to-one onto the
//        recorder taxonomy, the observable trace is the Semantic mode
//        contract, the decision entries are the Bit-Exact contract, and
//        the host table plus instance folding bind capture and serve per
//        resource; keeping them in one boundary module holds the record
//        and replay sides to the same vocabulary.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE MachineError carries every execution failure: heap traps,
//        loud unseen nondeterminism, missing host values, missing
//        recorded grants, invalid NV-1 words, and allocation exhaustion.
// CEP:ASSUMES One machine drives one thread; environment queues are
//        consumed FIFO per folded (resource, instance) key.
// CEP:COST O(1) per type construction; trace vectors grow per step.
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Machine boundary types: steps, outcomes, phases, host, errors.

use std::collections::{BTreeMap, VecDeque};

use crate::event::ClockDomain;
use crate::virtualize::UnseenNondeterminism;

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
    /// The write is recorded in the undo log, not the event stream: the
    /// event taxonomy (design 6.2/6.3) is closed at E1-E4 and carries no
    /// heap-write kind.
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

    pub(crate) fn take_env(&mut self, resource: u32, key: u32) -> Option<Vec<u8>> {
        self.env
            .get_mut(&(resource, key))
            .and_then(VecDeque::pop_front)
    }

    pub(crate) fn take_clock(&mut self, resource: u32, domain: ClockDomain) -> Option<u64> {
        self.clocks
            .get_mut(&(resource, domain))
            .and_then(VecDeque::pop_front)
    }

    pub(crate) fn take_rng(&mut self, resource: u32, stream: u32) -> Option<u64> {
        self.rng
            .get_mut(&(resource, stream))
            .and_then(VecDeque::pop_front)
    }

    pub(crate) fn take_fd(&mut self, resource: u32) -> Option<Vec<u8>> {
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
