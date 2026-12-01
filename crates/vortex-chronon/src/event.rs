// CEP:FILE crates/vortex-chronon/src/event.rs
// CEP:WHAT Replay event taxonomy (E1 scheduler, E2 environment, E3 runtime
//        decisions, E4 monitor attribution) with varint stream encoding,
//        per-event source positions, and quiescence coordinates.
// CEP:WHY Design 6.3/6.4: per-thread append-only streams are
//        (varint kind, varint seq_delta, payload) with O(1) amortized
//        stamps; a stable tag per kind keeps the recorder taxonomy
//        enumerable (validity invariant 1). Vector clocks were rejected by
//        design 6.2; ordering rests on per-thread sequence numbers plus the
//        sync-point edge log.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Decoding returns typed errors for truncated input, overflow,
//        and unknown kind tags; encoding cannot fail.
// CEP:ASSUMES Sequence numbers are non-decreasing per thread and deltas are
//        encoded against the previous event of the same stream.
// CEP:COST O(payload) per event; varints are 1-10 bytes.
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Replay event taxonomy and encoding (design 6.2 through 6.4).

use core::fmt;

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
    fn tag(self) -> u64 {
        match self {
            ClockDomain::Wall => 0,
            ClockDomain::Monotonic => 1,
        }
    }

    fn from_tag(tag: u64) -> Result<ClockDomain, DecodeError> {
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
/// replay engine needs to reproduce the recorded effect.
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

fn encode_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7F) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// Reads varints and byte blobs from an event payload.
struct DecodeCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> DecodeCursor<'a> {
    fn read_u8(&mut self) -> Result<u8, DecodeError> {
        let b = *self.bytes.get(self.pos).ok_or(DecodeError::UnexpectedEnd)?;
        self.pos += 1;
        Ok(b)
    }

    fn read_varint(&mut self) -> Result<u64, DecodeError> {
        let mut result = 0u64;
        let mut shift = 0u32;
        loop {
            let b = self.read_u8()?;
            result |= u64::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                return Ok(result);
            }
            shift += 7;
            if shift >= 64 {
                return Err(DecodeError::VarintOverflow);
            }
        }
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], DecodeError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or(DecodeError::UnexpectedEnd)?;
        if end > self.bytes.len() {
            return Err(DecodeError::UnexpectedEnd);
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
}

/// Encodes one event into its stream form: position, kind tag, sequence
/// delta, then the kind payload (design 6.4).
// CEP:WHAT Encodes an event as (position, varint kind, varint seq_delta,
//        payload) for a per-thread append-only stream.
// CEP:WHY Design 6.4 fixes the stream shape; the source position rides in
//        the payload header so attribution (invariant 4) survives decoding.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the output buffer grows as needed.
// CEP:ASSUMES seq >= prev_seq; the delta is exact for the stream chain.
// CEP:COST O(payload); typical record is 2-8 bytes plus position fields.
// CEP:EVIDENCE cargo test -p vortex-chronon
// CEP:ID: CHRONON-a01
pub fn encode_event(event: &Event, prev_seq: u64, out: &mut Vec<u8>) {
    encode_varint(out, u64::from(event.pos.function));
    encode_varint(out, u64::from(event.pos.pc));
    encode_varint(out, u64::from(event.kind.tag()));
    encode_varint(out, event.seq - prev_seq);
    match &event.kind {
        EventKind::ThreadStart { thread } | EventKind::ThreadJoin { thread } => {
            encode_varint(out, u64::from(*thread));
        }
        EventKind::SyncEdge { lock, granted_to } => {
            encode_varint(out, u64::from(*lock));
            encode_varint(out, u64::from(*granted_to));
        }
        EventKind::TimeRead {
            resource,
            domain,
            ticks,
        } => {
            encode_varint(out, u64::from(*resource));
            encode_varint(out, domain.tag());
            encode_varint(out, *ticks);
        }
        EventKind::RngDraw {
            resource,
            stream,
            value,
        } => {
            encode_varint(out, u64::from(*resource));
            encode_varint(out, u64::from(*stream));
            encode_varint(out, *value);
        }
        EventKind::FdRead { resource, data } | EventKind::FdWrite { resource, data } => {
            encode_varint(out, u64::from(*resource));
            encode_varint(out, data.len() as u64);
            out.extend_from_slice(data);
        }
        EventKind::EnvQuery {
            resource,
            key,
            value,
        } => {
            encode_varint(out, u64::from(*resource));
            encode_varint(out, u64::from(*key));
            encode_varint(out, value.len() as u64);
            out.extend_from_slice(value);
        }
        EventKind::IdentityHash {
            resource,
            object,
            hash,
        } => {
            encode_varint(out, u64::from(*resource));
            encode_varint(out, *object);
            encode_varint(out, *hash);
        }
        EventKind::CaptureInvalidate {
            resource,
            op,
            result_code,
            detail,
        } => {
            encode_varint(out, u64::from(*resource));
            encode_varint(out, u64::from(*op));
            encode_varint(out, *result_code);
            encode_varint(out, detail.len() as u64);
            out.extend_from_slice(detail);
        }
        EventKind::FfiReturn {
            resource,
            site,
            returns,
            reads,
            writes,
        } => {
            encode_varint(out, u64::from(*resource));
            encode_varint(out, u64::from(*site));
            encode_varint(out, returns.len() as u64);
            out.extend_from_slice(returns);
            encode_varint(out, reads.len() as u64);
            for r in reads {
                encode_varint(out, *r);
            }
            encode_varint(out, writes.len() as u64);
            for (slot, word) in writes {
                encode_varint(out, *slot);
                encode_varint(out, *word);
            }
        }
        EventKind::GcTrigger {
            cause,
            heap_used_words,
        } => {
            encode_varint(out, u64::from(*cause));
            encode_varint(out, *heap_used_words);
        }
        EventKind::GcMove {
            from_offset,
            to_offset,
        } => {
            encode_varint(out, *from_offset);
            encode_varint(out, *to_offset);
        }
        EventKind::TierPromote {
            function,
            from_tier,
            to_tier,
        } => {
            encode_varint(out, u64::from(*function));
            encode_varint(out, u64::from(*from_tier));
            encode_varint(out, u64::from(*to_tier));
        }
        EventKind::Deopt { function, reason } => {
            encode_varint(out, u64::from(*function));
            encode_varint(out, u64::from(*reason));
        }
        EventKind::CodePlace { function, address } => {
            encode_varint(out, u64::from(*function));
            encode_varint(out, *address);
        }
        EventKind::MonitorContend {
            lock,
            thread,
            waiters,
        } => {
            encode_varint(out, u64::from(*lock));
            encode_varint(out, u64::from(*thread));
            encode_varint(out, u64::from(*waiters));
        }
        EventKind::CasCount { lock, failures } => {
            encode_varint(out, u64::from(*lock));
            encode_varint(out, *failures);
        }
    }
}

fn decode_kind(tag: u16, c: &mut DecodeCursor<'_>) -> Result<EventKind, DecodeError> {
    let kind = match tag {
        1 => EventKind::ThreadStart {
            thread: c.read_varint()? as u32,
        },
        2 => EventKind::ThreadJoin {
            thread: c.read_varint()? as u32,
        },
        3 => EventKind::SyncEdge {
            lock: c.read_varint()? as u32,
            granted_to: c.read_varint()? as u32,
        },
        4 => EventKind::TimeRead {
            resource: c.read_varint()? as u32,
            domain: ClockDomain::from_tag(c.read_varint()?)?,
            ticks: c.read_varint()?,
        },
        5 => EventKind::RngDraw {
            resource: c.read_varint()? as u32,
            stream: c.read_varint()? as u32,
            value: c.read_varint()?,
        },
        6 => {
            let resource = c.read_varint()? as u32;
            let len = c.read_varint()? as usize;
            EventKind::FdRead {
                resource,
                data: c.read_bytes(len)?.to_vec(),
            }
        }
        7 => {
            let resource = c.read_varint()? as u32;
            let len = c.read_varint()? as usize;
            EventKind::FdWrite {
                resource,
                data: c.read_bytes(len)?.to_vec(),
            }
        }
        8 => {
            let resource = c.read_varint()? as u32;
            let key = c.read_varint()? as u32;
            let len = c.read_varint()? as usize;
            EventKind::EnvQuery {
                resource,
                key,
                value: c.read_bytes(len)?.to_vec(),
            }
        }
        9 => EventKind::IdentityHash {
            resource: c.read_varint()? as u32,
            object: c.read_varint()?,
            hash: c.read_varint()?,
        },
        10 => {
            let resource = c.read_varint()? as u32;
            let op = c.read_varint()? as u32;
            let result_code = c.read_varint()?;
            let len = c.read_varint()? as usize;
            EventKind::CaptureInvalidate {
                resource,
                op,
                result_code,
                detail: c.read_bytes(len)?.to_vec(),
            }
        }
        11 => {
            let resource = c.read_varint()? as u32;
            let site = c.read_varint()? as u32;
            let len = c.read_varint()? as usize;
            let returns = c.read_bytes(len)?.to_vec();
            let reads_len = c.read_varint()? as usize;
            let mut reads = Vec::with_capacity(reads_len);
            for _ in 0..reads_len {
                reads.push(c.read_varint()?);
            }
            let writes_len = c.read_varint()? as usize;
            let mut writes = Vec::with_capacity(writes_len);
            for _ in 0..writes_len {
                let slot = c.read_varint()?;
                let word = c.read_varint()?;
                writes.push((slot, word));
            }
            EventKind::FfiReturn {
                resource,
                site,
                returns,
                reads,
                writes,
            }
        }
        12 => EventKind::GcTrigger {
            cause: c.read_varint()? as u32,
            heap_used_words: c.read_varint()?,
        },
        13 => EventKind::GcMove {
            from_offset: c.read_varint()?,
            to_offset: c.read_varint()?,
        },
        14 => EventKind::TierPromote {
            function: c.read_varint()? as u32,
            from_tier: c.read_varint()? as u8,
            to_tier: c.read_varint()? as u8,
        },
        15 => EventKind::Deopt {
            function: c.read_varint()? as u32,
            reason: c.read_varint()? as u32,
        },
        16 => EventKind::CodePlace {
            function: c.read_varint()? as u32,
            address: c.read_varint()?,
        },
        17 => EventKind::MonitorContend {
            lock: c.read_varint()? as u32,
            thread: c.read_varint()? as u32,
            waiters: c.read_varint()? as u32,
        },
        18 => EventKind::CasCount {
            lock: c.read_varint()? as u32,
            failures: c.read_varint()?,
        },
        _ => return Err(DecodeError::UnknownKind(tag)),
    };
    Ok(kind)
}

/// Decodes one event from its stream form; `prev_seq` is the sequence of
/// the previous event in the same stream so the delta resolves exactly.
// CEP:WHAT Decodes (position, kind, seq_delta, payload) back into an Event.
// CEP:WHY The inverse of encode_event; per-thread streams decode with a
//        running sequence chain (design 6.4).
// CEP:STATUS complete
// CEP:FAILURE Typed DecodeError for truncated payloads and unknown tags.
// CEP:ASSUMES The stream prefix up to `pos` was decoded with the same chain.
// CEP:COST O(payload).
// CEP:EVIDENCE cargo test -p vortex-chronon
// CEP:ID: CHRONON-a02
pub fn decode_event(
    bytes: &[u8],
    pos: usize,
    prev_seq: u64,
    thread: u32,
) -> Result<(Event, usize), DecodeError> {
    let mut c = DecodeCursor { bytes, pos };
    let function = c.read_varint()? as u32;
    let pc = c.read_varint()? as u32;
    let tag = c.read_varint()? as u16;
    let delta = c.read_varint()?;
    let kind = decode_kind(tag, &mut c)?;
    Ok((
        Event {
            thread,
            seq: prev_seq + delta,
            pos: SourcePos { function, pc },
            kind,
        },
        c.pos,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Varints round-trip across the full 64-bit range.
    #[test]
    fn varint_round_trip() {
        let values = [0u64, 1, 127, 128, 300, u32::MAX as u64, u64::MAX];
        for v in values {
            let mut out = Vec::new();
            encode_varint(&mut out, v);
            let mut c = DecodeCursor {
                bytes: &out,
                pos: 0,
            };
            assert_eq!(c.read_varint().expect("varint"), v);
        }
    }

    /// Every event kind encodes and decodes to an equal event with exact
    /// sequence deltas.
    #[test]
    fn event_round_trip_all_kinds() {
        let kinds = vec![
            EventKind::ThreadStart { thread: 3 },
            EventKind::ThreadJoin { thread: 3 },
            EventKind::SyncEdge {
                lock: 5,
                granted_to: 2,
            },
            EventKind::TimeRead {
                resource: 10,
                domain: ClockDomain::Monotonic,
                ticks: 0x1234,
            },
            EventKind::RngDraw {
                resource: 11,
                stream: 11,
                value: 99,
            },
            EventKind::FdRead {
                resource: 12,
                data: vec![1, 2, 3],
            },
            EventKind::FdWrite {
                resource: 13,
                data: vec![9, 8],
            },
            EventKind::EnvQuery {
                resource: 14,
                key: 1,
                value: b"v".to_vec(),
            },
            EventKind::IdentityHash {
                resource: 16,
                object: 4,
                hash: 777,
            },
            EventKind::CaptureInvalidate {
                resource: 15,
                op: 7,
                result_code: 2,
                detail: b"d".to_vec(),
            },
            EventKind::FfiReturn {
                resource: 20,
                site: 5,
                returns: vec![0x2A],
                reads: vec![97],
                writes: vec![(16, 0x5A5A)],
            },
            EventKind::GcTrigger {
                cause: 0,
                heap_used_words: 6,
            },
            EventKind::GcMove {
                from_offset: 32,
                to_offset: 96,
            },
            EventKind::TierPromote {
                function: 2,
                from_tier: 2,
                to_tier: 3,
            },
            EventKind::Deopt {
                function: 2,
                reason: 3,
            },
            EventKind::CodePlace {
                function: 2,
                address: 0x1700,
            },
            EventKind::MonitorContend {
                lock: 5,
                thread: 2,
                waiters: 1,
            },
            EventKind::CasCount {
                lock: 5,
                failures: 3,
            },
        ];
        for (i, kind) in kinds.into_iter().enumerate() {
            let event = Event {
                thread: 1,
                seq: 40 + i as u64,
                pos: SourcePos {
                    function: 2,
                    pc: i as u32,
                },
                kind: kind.clone(),
            };
            let mut out = Vec::new();
            encode_event(&event, 40, &mut out);
            let (decoded, used) = decode_event(&out, 0, 40, 1).expect("decode");
            assert_eq!(decoded, event);
            assert_eq!(used, out.len());
            assert_eq!(decoded.kind.family(), kind.family());
        }
    }

    /// Truncated payloads and unknown tags fail with typed errors.
    #[test]
    fn decode_failures_are_typed() {
        let event = Event {
            thread: 1,
            seq: 1,
            pos: SourcePos::default(),
            kind: EventKind::FdRead {
                resource: 12,
                data: vec![1, 2, 3],
            },
        };
        let mut out = Vec::new();
        encode_event(&event, 0, &mut out);
        let truncated = &out[..out.len() - 1];
        assert_eq!(
            decode_event(truncated, 0, 0, 1).expect_err("truncated"),
            DecodeError::UnexpectedEnd
        );
        assert_eq!(
            decode_event(&[9, 0, 99, 1], 0, 0, 1).expect_err("bad tag"),
            DecodeError::UnknownKind(99)
        );
    }
}
