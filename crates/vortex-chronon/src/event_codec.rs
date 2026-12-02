// CEP:FILE crates/vortex-chronon/src/event_codec.rs
// CEP:WHAT Wire codec of the event streams: varint primitives, the decode
//        cursor, and the encode/decode pair that maps Event values to and
//        from the (position, kind tag, seq delta, payload) stream shape of
//        design 6.4.
// CEP:WHY Design 6.4: per-thread append-only streams carry varint fields
//        and per-event source positions so attribution (invariant 4)
//        survives decoding; the codec is the only place the wire shape is
//        interpreted, which keeps the taxonomy in event.rs closed and
//        stable behind its stable kind tags.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Decoding returns typed DecodeError values for truncated
//        input, varint overflow, and unknown kind tags; encoding cannot
//        fail.
// CEP:ASSUMES Sequence numbers are non-decreasing per thread and deltas
//        are encoded against the previous event of the same stream.
// CEP:COST O(payload) per event; varints are 1-10 bytes.
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Event stream codec: varints, encode, and decode (design 6.4).

use crate::event::{ClockDomain, DecodeError, Event, EventKind, SourcePos};

/// Appends one little-endian base-128 varint for the value.
// CEP:WHAT Writes one base-128 varint into the output buffer.
// CEP:WHY Design 6.4: every stream field is a varint, holding event
//        records at 2-8 bytes typical; the writer is the single encoding
//        point matched by the cursor's reader.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the buffer grows as needed.
// CEP:ASSUMES None; any u64 value has a 1-10 byte form.
// CEP:COST O(varint length).
// CEP:EVIDENCE cargo test -p vortex-chronon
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

    /// Reads one base-128 varint and rejects values beyond 64 bits.
    // CEP:WHAT Reads one little-endian base-128 varint from the cursor.
    // CEP:WHY Design 6.4: every stream field is a varint, so the cursor
    //        centralizes the read with its overflow guard.
    // CEP:STATUS complete
    // CEP:FAILURE DecodeError::UnexpectedEnd for truncated input,
    //        DecodeError::VarintOverflow past the 64-bit range.
    // CEP:ASSUMES The producer used the matching varint writer.
    // CEP:COST O(varint length), 1-10 bytes.
    // CEP:EVIDENCE cargo test -p vortex-chronon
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

/// Decodes one kind payload of the given stable tag from the cursor; the
/// tag-to-variant mapping is the closed taxonomy of event.rs (design 6.3)
/// and every tag outside it is a loud version-drift failure.
// CEP:WHAT Decodes one kind payload for a stable tag from the cursor.
// CEP:WHY Design 6.3: the taxonomy is enumerable over its stable tags;
//        this function is the single tag-to-payload interpretation point.
// CEP:STATUS complete
// CEP:FAILURE DecodeError::UnknownKind for tags outside the taxonomy and
//        the payload-level DecodeError variants for truncated input.
// CEP:ASSUMES The tag was already read from the stream and the cursor
//        sits at the payload start.
// CEP:COST O(payload).
// CEP:EVIDENCE cargo test -p vortex-chronon
// CEP:ID: CHRONON-a26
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
    // CEP:WHAT Encodes and reads back boundary varint values.
    // CEP:WHY Every stream field rides on the varint writer and reader,
    //        so the pair must agree at the 1-byte and 10-byte boundaries.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(values).
    // CEP:EVIDENCE cargo test -p vortex-chronon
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
    // CEP:WHAT Round-trips one event of every taxonomy kind.
    // CEP:WHY Design 6.3: the taxonomy is enumerable, so the codec must
    //        hold every kind exactly across its wire form, and the family
    //        mapping must survive the round trip.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES The list covers every EventKind variant; adding a
    //        variant without extending this list keeps the test green, so
    //        family coverage is additionally asserted per kind.
    // CEP:COST O(kinds times payloads).
    // CEP:EVIDENCE cargo test -p vortex-chronon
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
    // CEP:WHAT Refuses a truncated payload and an unknown tag loudly.
    // CEP:WHY Invariant 5: decoding failures must be typed and loud so a
    //        corrupt stream never yields a plausible-looking event.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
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
