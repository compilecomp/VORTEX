// CEP:FILE crates/vortex-chronon/src/event.rs
// CEP:WHAT Replay event taxonomy (E1 scheduler, E2 environment, E3 runtime
//        decisions, E4 monitor attribution) with stable kind tags,
//        per-event source positions, and quiescence coordinates; the wire
//        codec for these types lives in event_codec.rs.
// CEP:WHY Design 6.3/6.4: a stable tag per kind keeps the recorder
//        taxonomy enumerable (validity invariant 1), and the taxonomy is
//        closed: heap-reference writes are recorded in the barrier-fed
//        undo log (design 6.5), not in the event stream. Vector clocks
//        were rejected by design 6.2; ordering rests on per-thread
//        sequence numbers plus the sync-point edge log.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE The taxonomy carries no failure paths; encoding and
//        decoding failures are typed in DecodeError and raised by the
//        event_codec module.
// CEP:ASSUMES Sequence numbers are non-decreasing per thread; kind tags
//        are version-pinned and never reused.
// CEP:COST O(1) per taxonomy query; payload costs live in the codec.
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Replay event taxonomy (design 6.2 through 6.4); codec in event_codec.

use core::fmt;

// The wire codec keeps its public entry points on the event module path
// (vortex_chronon::event::encode_event and decode_event) so existing
// callers and the version-pinned format surface stay unchanged.
pub use crate::event_codec::{decode_event, encode_event};

/// Stable schema version of the event encoding.
pub const EVENT_SCHEMA_VERSION: u32 = 1;

/// Source position of the guest operation that produced an event.
///
/// Design 6.2, validity invariant 4: every event resolves to a source
/// position via deopt/DWARF metadata. The model carries the position as a
/// log-dictionary id plus an offset; the production engine resolves the id
/// through deopt metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SourcePos {
    /// Dictionary id of the function name that owns the position.
    pub function: u32,
    /// Bytecode or machine-code offset within the function.
    pub pc: u32,
}

/// Clock domain of a virtualized time read (design 6.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ClockDomain {
    /// Wall-clock domain.
    Wall,
    /// Monotonic domain.
    Monotonic,
}

impl ClockDomain {
    pub(crate) fn tag(self) -> u64 {
        match self {
            ClockDomain::Wall => 0,
            ClockDomain::Monotonic => 1,
        }
    }

    pub(crate) fn from_tag(tag: u64) -> Result<ClockDomain, DecodeError> {
        match tag {
            0 => Ok(ClockDomain::Wall),
            1 => Ok(ClockDomain::Monotonic),
            _ => Err(DecodeError::BadClockDomain(tag)),
        }
    }
}

/// Recorder family of an event kind (design 6.3 taxonomy).
///
/// The families make the observable nondeterminism classes enumerable:
/// every kind maps to exactly one family and every family owns a recorder
/// entry point in this crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// E1: scheduler events (sync-point edges, thread start and join).
    Scheduler,
    /// E2: environment events (time, RNG, fd, env, identity hash,
    /// capture-invalidate, FFI boundary returns).
    Environment,
    /// E3: runtime decisions (GC triggers and moves, tier promotions,
    /// deopts, code placements).
    RuntimeDecision,
    /// E4: monitor contention attribution; recorded for heuristic
    /// attribution only and never replayed as memory state (design 6.3).
    MonitorAttribution,
}

/// The event taxonomy (design 6.3).
///
/// Each kind names exactly one recorder class; payloads are the fields the
/// replay engine needs to reproduce the recorded effect. The set is closed
/// by design (design.md line 9764 and invariant 1 at line 9823):
/// heap-reference writes belong to the barrier-fed undo log of design 6.5,
/// not to this stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventKind {
    // E1 scheduler.
    /// A guest thread started.
    ThreadStart {
        /// Id of the thread that started.
        thread: u32,
    },
    /// A guest thread joined.
    ThreadJoin {
        /// Id of the thread that joined.
        thread: u32,
    },
    /// A lock grant was observed; the sync-point edge log re-enforces the
    /// recorded grant order at replay (design 6.6).
    SyncEdge {
        /// Lock the grant belongs to.
        lock: u32,
        /// Thread the grant went to.
        granted_to: u32,
    },
    // E2 environment.
    /// A virtualized time read; replay returns the recorded ticks and
    /// advances the virtual clock.
    TimeRead {
        /// Clock resource id.
        resource: u32,
        /// Domain of the read.
        domain: ClockDomain,
        /// Recorded tick value.
        ticks: u64,
    },
    /// A draw from a virtualized RNG stream.
    RngDraw {
        /// RNG resource id.
        resource: u32,
        /// Stream within the resource.
        stream: u32,
        /// Recorded draw value.
        value: u64,
    },
    /// A virtualized file read; replay serves the recorded bytes.
    FdRead {
        /// File resource id.
        resource: u32,
        /// Recorded bytes.
        data: Vec<u8>,
    },
    /// A guest-visible write to a file resource, recorded as an ordered
    /// external effect re-applied at replay (design 6.7).
    FdWrite {
        /// File resource id.
        resource: u32,
        /// Written bytes.
        data: Vec<u8>,
    },
    /// An environment query; keys are dictionary-compressed.
    EnvQuery {
        /// Environment resource id.
        resource: u32,
        /// Dictionary id of the queried key name.
        key: u32,
        /// Recorded value bytes.
        value: Vec<u8>,
    },
    /// An identity-hash materialization; the allocation sequence and the
    /// materialization order are recorded when guest behavior depends on
    /// identity (design 6.3 E2 identity, Bit-Exact prerequisite).
    IdentityHash {
        /// Identity-hash resource id.
        resource: u32,
        /// Allocated object id (allocation sequence entry).
        object: u64,
        /// Materialized hash value.
        hash: u64,
    },
    /// An operation outside the supported virtualization set:
    /// capture-invalidate records the result and replay serves it from the
    /// log, serialized (design 6.7).
    CaptureInvalidate {
        /// Resource the undefined operation targeted.
        resource: u32,
        /// Operation code.
        op: u32,
        /// Recorded result code.
        result_code: u64,
        /// Recorded result detail bytes.
        detail: Vec<u8>,
    },
    /// A foreign call returned at the FFI boundary: returns plus the
    /// declared side-effect summary (design 6.7 FFI boundary contract).
    FfiReturn {
        /// FFI resource id.
        resource: u32,
        /// Call site id.
        site: u32,
        /// Returned bytes.
        returns: Vec<u8>,
        /// Declared read object ids.
        reads: Vec<u64>,
        /// Declared writes as (slot, resulting word) pairs.
        writes: Vec<(u64, u64)>,
    },
    // E3 runtime decisions.
    /// The collector decided to collect at this trigger (design 6.6:
    /// Bit-Exact replay forces collections at recorded triggers).
    GcTrigger {
        /// Trigger cause code.
        cause: u32,
        /// Live words at the trigger.
        heap_used_words: u64,
    },
    /// One evacuation move with recorded placement (design revision note 3:
    /// forced-GC replay with recorded placements).
    GcMove {
        /// Source heap offset.
        from_offset: u64,
        /// Destination heap offset.
        to_offset: u64,
    },
    /// A tier promotion decision.
    TierPromote {
        /// Dictionary id of the promoted function name.
        function: u32,
        /// Tier the function left.
        from_tier: u8,
        /// Tier the function entered.
        to_tier: u8,
    },
    /// A deoptimization decision.
    Deopt {
        /// Dictionary id of the deoptimized function name.
        function: u32,
        /// Deopt reason code.
        reason: u32,
    },
    /// A code cache placement decision.
    CodePlace {
        /// Dictionary id of the placed function name.
        function: u32,
        /// Placed code address.
        address: u64,
    },
    // E4 monitor attribution.
    /// Monitor contention observed for heuristic attribution (design 6.3
    /// E4: not replayed as memory state).
    MonitorContend {
        /// Contended lock.
        lock: u32,
        /// Waiting thread.
        thread: u32,
        /// Waiters already queued behind this thread.
        waiters: u32,
    },
    /// CAS failure count for heuristic attribution only; never replayed as
    /// memory state (design revision note 6).
    CasCount {
        /// Lock the CAS attempts targeted.
        lock: u32,
        /// Recorded failure count.
        failures: u64,
    },
}

impl EventKind {
    /// Stable encoding tag of the kind.
    pub fn tag(&self) -> u16 {
        match self {
            EventKind::ThreadStart { .. } => 1,
            EventKind::ThreadJoin { .. } => 2,
            EventKind::SyncEdge { .. } => 3,
            EventKind::TimeRead { .. } => 4,
            EventKind::RngDraw { .. } => 5,
            EventKind::FdRead { .. } => 6,
            EventKind::FdWrite { .. } => 7,
            EventKind::EnvQuery { .. } => 8,
            EventKind::IdentityHash { .. } => 9,
            EventKind::CaptureInvalidate { .. } => 10,
            EventKind::FfiReturn { .. } => 11,
            EventKind::GcTrigger { .. } => 12,
            EventKind::GcMove { .. } => 13,
            EventKind::TierPromote { .. } => 14,
            EventKind::Deopt { .. } => 15,
            EventKind::CodePlace { .. } => 16,
            EventKind::MonitorContend { .. } => 17,
            EventKind::CasCount { .. } => 18,
        }
    }

    /// The recorder family of the kind (validity invariant 1: the taxonomy
    /// makes observable classes enumerable).
    pub fn family(&self) -> Family {
        match self.tag() {
            1..=3 => Family::Scheduler,
            4..=11 => Family::Environment,
            12..=16 => Family::RuntimeDecision,
            _ => Family::MonitorAttribution,
        }
    }
}

/// One recorded event: thread, per-thread sequence number, source position,
/// and kind with payload (design 6.2 definition of an event).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// Thread whose stream carries the event.
    pub thread: u32,
    /// Per-thread sequence number (O(1) stamp; no vector clocks).
    pub seq: u64,
    /// Source position for attribution (validity invariant 4).
    pub pos: SourcePos,
    /// Kind and payload.
    pub kind: EventKind,
}

/// A sync-point edge as stored in the edge log (design 6.4): the global
/// grant order, separate from the per-thread streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncEdge {
    /// Thread whose decision produced the grant.
    pub thread: u32,
    /// Sequence number in that thread's stream.
    pub seq: u64,
    /// Lock that was granted.
    pub lock: u32,
    /// Thread the lock was granted to.
    pub granted_to: u32,
}

/// A stop-the-world coordinate (design 6.5): snapshots are taken only at
/// true quiescence points and the point is stamped in the coordinating
/// thread's stream while all threads are parked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct QuiescencePoint {
    /// Coordinating thread.
    pub thread: u32,
    /// Sequence number in the coordinating thread's stream.
    pub seq: u64,
}

/// Encoding and decoding failures for the event stream format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// Input ended before a complete field was read.
    UnexpectedEnd,
    /// A varint exceeded its 64-bit range.
    VarintOverflow,
    /// Unknown kind tag.
    UnknownKind(u16),
    /// Unknown clock-domain tag.
    BadClockDomain(u64),
}

impl fmt::Display for DecodeError {
    // CEP:WHAT Renders a decode failure for logs and error chains.
    // CEP:WHY Operators need the failing field without a debugger.
    // CEP:STATUS complete
    // CEP:FAILURE Writes to the formatter; cannot fail beyond it.
    // CEP:ASSUMES Formatter accepts UTF-8 (Rust contract).
    // CEP:COST O(field count).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::UnexpectedEnd => write!(f, "unexpected end of event stream"),
            DecodeError::VarintOverflow => write!(f, "varint exceeds 64-bit range"),
            DecodeError::UnknownKind(t) => write!(f, "unknown event kind tag {t}"),
            DecodeError::BadClockDomain(t) => write!(f, "unknown clock domain tag {t}"),
        }
    }
}

impl std::error::Error for DecodeError {}
