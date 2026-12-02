// CEP:FILE crates/vortex-chronon/src/log_block.rs
// CEP:WHAT Wire container of the replay log: checksummed per-thread
//        blocks, the FNV-1a block checksum, the container cursor and
//        varint writer, the per-thread stream decoder, and the
//        serialize/parse pair that moves a ReplayLog to and from bytes.
// CEP:WHY Design 6.4: the log is append-only, checksummed per block, and
//        self-describing; crash semantics keep the prefix valid up to the
//        last checksummed block and corruption fails loudly (invariant 5)
//        instead of replaying divergent state silently.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Parsing returns typed LogError values for bad magic, bad
//        versions, unknown tags, truncated input, corrupt block checksums,
//        and malformed events; serialization cannot fail.
// CEP:ASSUMES Blocks of one thread appear in append order; the byte form
//        was produced by to_bytes of a compatible format version.
// CEP:COST O(log bytes) per serialization or parse.
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Log container wire format and checksums (design 6.4, invariant 5).

use crate::event::{decode_event, Event, QuiescencePoint, SyncEdge};
use crate::log::{
    Dictionary, LogError, LogHeader, ReplayLog, Replayability, WorldMode, LOG_FORMAT_VERSION,
    LOG_MAGIC,
};
use std::collections::BTreeMap;

/// One checksummed block of a per-thread event stream (design 6.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogBlock {
    /// Thread whose stream the block belongs to.
    pub thread: u32,
    /// Encoded events (position, kind, seq delta, payload concatenation).
    pub bytes: Vec<u8>,
    /// FNV-1a checksum of `bytes`, verified at decode.
    pub checksum: u64,
}

/// FNV-1a 64-bit checksum over a block's bytes.
// CEP:WHAT Computes the FNV-1a 64 checksum of a byte slice.
// CEP:WHY Invariant 5: per-block checksums make corruption loud.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(bytes).
// CEP:EVIDENCE cargo test -p vortex-chronon
pub fn block_checksum(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

/// Reads varints and byte blobs from the container byte stream.
pub(crate) struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    /// Reads one base-128 varint from the container bytes.
    // CEP:WHAT Reads one little-endian base-128 varint from the cursor.
    // CEP:WHY Every container field is a varint (design 6.4), so the
    //        cursor centralizes the read with its range guard.
    // CEP:STATUS complete
    // CEP:FAILURE LogError::UnexpectedEnd for truncated input or a shift
    //        past the 64-bit range.
    // CEP:ASSUMES The producer used the matching push_varint writer.
    // CEP:COST O(varint length), 1-10 bytes.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn read_varint(&mut self) -> Result<u64, LogError> {
        let mut result = 0u64;
        let mut shift = 0u32;
        loop {
            let b = *self.bytes.get(self.pos).ok_or(LogError::UnexpectedEnd)?;
            self.pos += 1;
            result |= u64::from(b & 0x7F) << shift;
            if b & 0x80 == 0 {
                return Ok(result);
            }
            shift += 7;
            if shift >= 64 {
                return Err(LogError::UnexpectedEnd);
            }
        }
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], LogError> {
        let end = self.pos.checked_add(len).ok_or(LogError::UnexpectedEnd)?;
        if end > self.bytes.len() {
            return Err(LogError::UnexpectedEnd);
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
}

/// Appends one little-endian base-128 varint for the value.
// CEP:WHAT Writes one base-128 varint into the output buffer.
// CEP:WHY Design 6.4: every container field is a varint; the writer is
//        the single encoding point matched by the cursor's reader.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the buffer grows as needed.
// CEP:ASSUMES None; any u64 value has a 1-10 byte form.
// CEP:COST O(varint length).
// CEP:EVIDENCE cargo test -p vortex-chronon
pub(crate) fn push_varint(out: &mut Vec<u8>, mut value: u64) {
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

/// Decodes one thread's encoded stream into `out`, chaining the
/// per-thread sequence deltas from `last_seq`.
// CEP:WHAT Decodes one thread's block or staging bytes into events.
// CEP:WHY The replay engine consumes recorded streams as events with
//        exact per-thread sequence chains (design 6.4); chaining here
//        keeps the delta semantics in one place.
// CEP:STATUS complete
// CEP:FAILURE Propagates the decode failure of the first malformed event
//        in the stream.
// CEP:ASSUMES The bytes are a contiguous run of encoded events of one
//        thread in append order.
// CEP:COST O(bytes).
// CEP:EVIDENCE cargo test -p vortex-chronon
pub(crate) fn decode_stream(
    bytes: &[u8],
    thread: u32,
    last_seq: &mut BTreeMap<u32, u64>,
    out: &mut Vec<Event>,
) -> Result<(), LogError> {
    let mut prev = last_seq.get(&thread).copied().unwrap_or(0);
    let mut pos = 0usize;
    while pos < bytes.len() {
        let (event, used) = decode_event(bytes, pos, prev, thread)?;
        out.push(event);
        prev = out.last().expect("just pushed").seq;
        pos = used;
    }
    last_seq.insert(thread, prev);
    Ok(())
}

impl ReplayLog {
    /// Serializes the container: magic, header, dictionary, sealed blocks,
    /// edge log, snapshot index, and the replayability marker. Open blocks
    /// are sealed first so the byte form always ends at a valid boundary.
    // CEP:WHAT Serializes the log container with all sections.
    // CEP:WHY Design 6.4: the format is append-only and self-describing;
    //        consumers read the header before any payload.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; the output buffer grows as needed.
    // CEP:ASSUMES None.
    // CEP:COST O(log bytes).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a27
    pub fn to_bytes(&mut self) -> Vec<u8> {
        self.finish(None);
        let mut out = Vec::new();
        push_varint(&mut out, u64::from(LOG_MAGIC));
        let h = &self.header;
        push_varint(&mut out, u64::from(h.format_version));
        push_varint(&mut out, u64::from(h.event_schema));
        push_varint(&mut out, u64::from(h.compiler_version));
        push_varint(&mut out, u64::from(h.ugb_version));
        push_varint(&mut out, h.tmd_features);
        push_varint(&mut out, u64::from(h.world_mode.tag()));
        push_varint(&mut out, h.guest_hash);
        push_varint(&mut out, self.dictionary.strings.len() as u64);
        for s in &self.dictionary.strings {
            push_varint(&mut out, s.len() as u64);
            out.extend_from_slice(s.as_bytes());
        }
        push_varint(&mut out, self.blocks.len() as u64);
        for b in &self.blocks {
            push_varint(&mut out, u64::from(b.thread));
            push_varint(&mut out, b.bytes.len() as u64);
            push_varint(&mut out, b.checksum);
            out.extend_from_slice(&b.bytes);
        }
        push_varint(&mut out, self.sync_edges.len() as u64);
        for e in &self.sync_edges {
            push_varint(&mut out, u64::from(e.thread));
            push_varint(&mut out, e.seq);
            push_varint(&mut out, u64::from(e.lock));
            push_varint(&mut out, u64::from(e.granted_to));
        }
        push_varint(&mut out, self.snapshot_points.len() as u64);
        for p in &self.snapshot_points {
            push_varint(&mut out, u64::from(p.thread));
            push_varint(&mut out, p.seq);
        }
        let tag: u8 = match self.replayability {
            Replayability::Replayable => 0,
            Replayability::Truncated { .. } => 1,
            Replayability::NonReplayable => 2,
        };
        push_varint(&mut out, u64::from(tag));
        if let Replayability::Truncated { valid_blocks } = self.replayability {
            push_varint(&mut out, valid_blocks as u64);
        }
        out
    }

    /// Decodes a container: verifies magic, version, and every block
    /// checksum, and reconstructs the dictionary, edge log, and snapshot
    /// index. Corruption fails loudly (invariant 5).
    // CEP:WHAT Decodes and validates a log container.
    // CEP:WHY Invariant 5: a corrupted block fails the log loudly and never
    //        replays divergent state.
    // CEP:STATUS complete
    // CEP:FAILURE Typed LogError for magic, version, truncation, checksum,
    //        and event-shape failures.
    // CEP:ASSUMES The bytes were produced by to_bytes of a compatible
    //        format version.
    // CEP:COST O(log bytes).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a06
    pub fn from_bytes(bytes: &[u8]) -> Result<ReplayLog, LogError> {
        let mut c = Cursor { bytes, pos: 0 };
        let magic = c.read_varint()? as u32;
        if magic != LOG_MAGIC {
            return Err(LogError::BadMagic);
        }
        let format_version = c.read_varint()? as u32;
        if format_version != LOG_FORMAT_VERSION {
            return Err(LogError::BadVersion(format_version));
        }
        let header = LogHeader {
            format_version,
            event_schema: c.read_varint()? as u32,
            compiler_version: c.read_varint()? as u32,
            ugb_version: c.read_varint()? as u32,
            tmd_features: c.read_varint()?,
            world_mode: WorldMode::from_tag(c.read_varint()? as u8)?,
            guest_hash: c.read_varint()?,
        };
        let mut dictionary = Dictionary::new();
        let dict_len = c.read_varint()? as usize;
        for _ in 0..dict_len {
            let len = c.read_varint()? as usize;
            let text = c.read_bytes(len)?;
            dictionary.intern(&String::from_utf8_lossy(text));
        }
        let mut log = ReplayLog::new(header);
        log.dictionary = dictionary;
        let block_count = c.read_varint()? as usize;
        for index in 0..block_count {
            let thread = c.read_varint()? as u32;
            let len = c.read_varint()? as usize;
            let checksum = c.read_varint()?;
            let payload = c.read_bytes(len)?;
            let found = block_checksum(payload);
            if found != checksum {
                return Err(LogError::CorruptBlock {
                    index,
                    expected: checksum,
                    found,
                });
            }
            log.blocks.push(LogBlock {
                thread,
                bytes: payload.to_vec(),
                checksum,
            });
        }
        let edge_count = c.read_varint()? as usize;
        for _ in 0..edge_count {
            log.sync_edges.push(SyncEdge {
                thread: c.read_varint()? as u32,
                seq: c.read_varint()?,
                lock: c.read_varint()? as u32,
                granted_to: c.read_varint()? as u32,
            });
        }
        let point_count = c.read_varint()? as usize;
        for _ in 0..point_count {
            log.snapshot_points.push(QuiescencePoint {
                thread: c.read_varint()? as u32,
                seq: c.read_varint()?,
            });
        }
        log.replayability = match c.read_varint()? {
            0 => Replayability::Replayable,
            1 => Replayability::Truncated {
                valid_blocks: c.read_varint()? as usize,
            },
            2 => Replayability::NonReplayable,
            other => return Err(LogError::BadReplayability(other)),
        };
        Ok(log)
    }
}
