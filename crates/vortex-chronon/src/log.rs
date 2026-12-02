// CEP:FILE crates/vortex-chronon/src/log.rs
// CEP:WHAT Replay log model: header pinning tool versions and world mode,
//        dictionary compression, per-thread checksummed block staging,
//        the sync-point edge log, the snapshot index, and loud integrity
//        markers (truncated-at-last-valid-block, non-replayable); the
//        wire container, checksum, and byte codec live in log_block.rs.
// CEP:WHY Design 6.4: the log is append-only, checksummed per block, and
//        self-describing; crash semantics keep the prefix valid up to the
//        last checksummed block and never replay divergent state silently.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed LogError for bad magic, bad versions, truncated
//        input, corrupt block checksums, and malformed events; the
//        markers are carried as data, never silently cleared.
// CEP:ASSUMES Event sequence numbers are non-decreasing per thread;
//        blocks of one thread appear in append order.
// CEP:COST O(log bytes) to encode or decode; append is O(event) amortized.
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Replay log format and integrity (design 6.4, invariant 5).

use crate::event::{DecodeError, Event, QuiescencePoint, SyncEdge};
use crate::log_block::decode_stream;
use core::fmt;
use std::collections::BTreeMap;

// The wire types and checksum keep their public paths on the log module
// so existing callers and the version-pinned format surface stay put.
pub use crate::log_block::{block_checksum, LogBlock};

/// Stable schema version of the log container format.
pub const LOG_FORMAT_VERSION: u32 = 1;

/// Container magic: "CHR1" little-endian in the byte stream.
pub const LOG_MAGIC: u32 = 0x31485243;

/// How much of the log a replay may consume (design 6.2 failure behavior,
/// invariant 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Replayability {
    /// Every sealed block passes its checksum and no failure was marked.
    #[default]
    Replayable,
    /// Recording failed in Semantic mode: the prefix up to the last sealed
    /// block stays replayable and the tail is marked truncated.
    Truncated {
        /// Number of sealed blocks that remain valid.
        valid_blocks: usize,
    },
    /// Recording failed in Bit-Exact mode: the log is marked non-replayable
    /// loudly; replay must refuse it.
    NonReplayable,
}

/// World mode pinned in the header (design 6.4): replay refuses mismatched
/// modes because tier decisions differ between AOT and JIT worlds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldMode {
    /// Ahead-of-time world.
    Aot,
    /// Just-in-time world.
    Jit,
}

impl WorldMode {
    pub(crate) fn tag(self) -> u8 {
        match self {
            WorldMode::Aot => 0,
            WorldMode::Jit => 1,
        }
    }

    pub(crate) fn from_tag(tag: u8) -> Result<WorldMode, LogError> {
        match tag {
            0 => Ok(WorldMode::Aot),
            1 => Ok(WorldMode::Jit),
            _ => Err(LogError::BadWorldMode(u64::from(tag))),
        }
    }
}

/// Dictionary compression for repeated payloads (design 6.4): fd paths,
/// environment keys, class and function names are interned once and carried
/// as stable 32-bit ids inside event payloads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dictionary {
    pub(crate) strings: Vec<String>,
    ids: BTreeMap<String, u32>,
}

impl Dictionary {
    /// Creates an empty dictionary.
    // CEP:WHAT Creates an empty dictionary.
    // CEP:WHY Interning starts before the header is written.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn new() -> Dictionary {
        Dictionary::default()
    }

    /// Returns the stable id of `text`, interning it on first use; repeated
    /// payloads share one entry (compaction).
    // CEP:WHAT Interns a string and returns its stable dictionary id.
    // CEP:WHY Design 6.4: dictionary compression keeps repeated payloads at
    //        one stored copy, holding event records at 2 to 8 bytes typical.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; ids are stable for the log's lifetime.
    // CEP:ASSUMES Ids are assigned in first-intern order and never reused.
    // CEP:COST O(string length) on first intern, O(log n) comparisons after.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a03
    pub fn intern(&mut self, text: &str) -> u32 {
        if let Some(id) = self.ids.get(text) {
            return *id;
        }
        let id = self.strings.len() as u32;
        self.strings.push(text.to_string());
        self.ids.insert(text.to_string(), id);
        id
    }

    /// The interned text of a dictionary id.
    // CEP:WHAT Resolves a dictionary id back to its text.
    // CEP:WHY Attribution and diagnostics need the payload text.
    // CEP:STATUS complete
    // CEP:FAILURE None for ids this dictionary never interned.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn lookup(&self, id: u32) -> Option<&str> {
        self.strings.get(id as usize).map(String::as_str)
    }

    /// Number of interned entries.
    // CEP:WHAT Reports the entry count.
    // CEP:WHY Tests assert that repeated payloads intern to one entry.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn len(&self) -> usize {
        self.strings.len()
    }

    /// Whether the dictionary holds no entries.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }
}

/// Self-describing log header (design 6.4): tool versions, TMD feature set,
/// world mode, and the guest program hash pin what a replay requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogHeader {
    /// Container format version.
    pub format_version: u32,
    /// Event encoding schema version (see event.rs).
    pub event_schema: u32,
    /// Compiler version stamp recorded with the run.
    pub compiler_version: u32,
    /// UGB version stamp recorded with the run.
    pub ugb_version: u32,
    /// TMD feature-set bitmask recorded with the run; replay requires the
    /// same feature set (known limitation of cross-hardware replay).
    pub tmd_features: u64,
    /// Duality world mode; replay refuses a mismatched mode.
    pub world_mode: WorldMode,
    /// Hash of the guest program the log was recorded for.
    pub guest_hash: u64,
}

impl Default for LogHeader {
    // CEP:WHAT Provides header defaults for model runs.
    // CEP:WHY Tests and the facade start from one consistent header shape.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn default() -> LogHeader {
        LogHeader {
            format_version: LOG_FORMAT_VERSION,
            event_schema: crate::event::EVENT_SCHEMA_VERSION,
            compiler_version: 1,
            ugb_version: 1,
            tmd_features: 0,
            world_mode: WorldMode::Jit,
            guest_hash: 0,
        }
    }
}

/// Log container failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogError {
    /// The byte stream does not start with the container magic.
    BadMagic,
    /// The container version differs from this build's format version.
    BadVersion(u32),
    /// The world-mode tag is outside the defined range.
    BadWorldMode(u64),
    /// The replayability tag is outside the defined range.
    BadReplayability(u64),
    /// Input ended before a complete container field was read.
    UnexpectedEnd,
    /// A block's checksum did not match its bytes (invariant 5: loud).
    CorruptBlock {
        /// Zero-based index of the failing block.
        index: usize,
        /// Checksum stored in the container.
        expected: u64,
        /// Checksum computed over the stored bytes.
        found: u64,
    },
    /// An event payload failed to decode.
    Event(DecodeError),
}

impl fmt::Display for LogError {
    // CEP:WHAT Renders a log failure for logs and error chains.
    // CEP:WHY Operators need the failing field or block without a debugger.
    // CEP:STATUS complete
    // CEP:FAILURE Writes to the formatter; cannot fail beyond it.
    // CEP:ASSUMES Formatter accepts UTF-8 (Rust contract).
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LogError::BadMagic => write!(f, "log container magic mismatch"),
            LogError::BadVersion(v) => write!(f, "log format version {v} unsupported"),
            LogError::BadWorldMode(t) => write!(f, "unknown world mode tag {t}"),
            LogError::BadReplayability(t) => write!(f, "unknown replayability tag {t}"),
            LogError::UnexpectedEnd => write!(f, "unexpected end of log container"),
            LogError::CorruptBlock {
                index,
                expected,
                found,
            } => write!(
                f,
                "block {index} checksum mismatch: stored {expected:#x} computed {found:#x}"
            ),
            LogError::Event(e) => write!(f, "event decode failed: {e}"),
        }
    }
}

impl std::error::Error for LogError {}

impl From<DecodeError> for LogError {
    // CEP:WHAT Converts an event DecodeError into LogError.
    // CEP:WHY Block decoding surfaces event failures through one error type.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn from(e: DecodeError) -> LogError {
        LogError::Event(e)
    }
}

/// The replay log: header, dictionary, sealed per-thread blocks, the
/// sync-point edge log, the snapshot index, and the replayability marker.
///
/// Events append into the thread's open block; `seal_block` closes it with
/// a checksum. `finish` seals everything and applies the recorder-failure
/// semantics of the active mode. The wire container lives in log_block.rs.
#[derive(Debug, Clone, Default)]
pub struct ReplayLog {
    pub(crate) header: LogHeader,
    pub(crate) dictionary: Dictionary,
    pub(crate) blocks: Vec<LogBlock>,
    open: BTreeMap<u32, Vec<u8>>,
    last_seq: BTreeMap<u32, u64>,
    pub(crate) sync_edges: Vec<SyncEdge>,
    pub(crate) snapshot_points: Vec<QuiescencePoint>,
    pub(crate) replayability: Replayability,
    event_count: u64,
}

impl ReplayLog {
    /// Creates a log with the given header.
    // CEP:WHAT Creates a replay log with a pinned header.
    // CEP:WHY Every run starts from a self-describing header (design 6.4).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn new(header: LogHeader) -> ReplayLog {
        ReplayLog {
            header,
            ..ReplayLog::default()
        }
    }

    /// The log header.
    // CEP:WHAT Returns the pinned header.
    // CEP:WHY Replay validates feature set and world mode against it.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn header(&self) -> &LogHeader {
        &self.header
    }

    /// The payload dictionary.
    // CEP:WHAT Returns the dictionary.
    // CEP:WHY Attribution resolves dictionary ids through it.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn dictionary(&self) -> &Dictionary {
        &self.dictionary
    }

    /// The mutable payload dictionary.
    // CEP:WHAT Returns the dictionary for interning at record time.
    // CEP:WHY The recorder interns names and keys as payloads are recorded.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn dictionary_mut(&mut self) -> &mut Dictionary {
        &mut self.dictionary
    }

    /// The replayability marker.
    // CEP:WHAT Returns the replayability state.
    // CEP:WHY Invariant 5: consumers must see truncation and
    //        non-replayability markings instead of silent divergence.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn replayability(&self) -> Replayability {
        self.replayability
    }

    /// Sealed blocks in append order.
    // CEP:WHAT Returns the sealed blocks.
    // CEP:WHY Decoding and diagnostics iterate the sealed blocks.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn blocks(&self) -> &[LogBlock] {
        &self.blocks
    }

    /// The sync-point edge log in grant order (design 6.4).
    // CEP:WHAT Returns the sync-point edge log.
    // CEP:WHY Replay re-enforces the recorded grant order from it (6.6).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn sync_edges(&self) -> &[SyncEdge] {
        &self.sync_edges
    }

    /// The snapshot index: quiescence points in capture order (design 6.4).
    // CEP:WHAT Returns the snapshot index.
    // CEP:WHY Backward stepping resolves the nearest point at or before a
    //        target from this index.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn snapshot_points(&self) -> &[QuiescencePoint] {
        &self.snapshot_points
    }

    /// Total events appended (sealed or open).
    // CEP:WHAT Reports the appended event count.
    // CEP:WHY Tests and the differential harness size the streams.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn event_count(&self) -> u64 {
        self.event_count
    }

    /// Appends one event into its thread's open block, stamping the
    /// per-thread sequence chain (design 6.4 stream shape, O(1) amortized).
    // CEP:WHAT Encodes an event into its thread stream with a seq delta.
    // CEP:WHY Design 6.4 fixes (varint kind, varint seq_delta, payload) on
    //        per-thread append-only streams; deltas chain per thread.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; encoding and staging grow buffers as needed.
    // CEP:ASSUMES Event sequence numbers never decrease within a thread.
    // CEP:COST O(payload); amortized O(1) with buffer growth.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a04
    pub fn append_event(&mut self, event: &Event) {
        let prev = self.last_seq.get(&event.thread).copied().unwrap_or(0);
        let open = self.open.entry(event.thread).or_default();
        crate::event::encode_event(event, prev, open);
        self.last_seq.insert(event.thread, event.seq);
        self.event_count += 1;
    }

    /// Appends a sync-point edge to the edge log.
    // CEP:WHAT Records one grant-order edge.
    // CEP:WHY Design 6.3: the edge log carries the grant order separately
    //        from the per-thread streams, O(1) per stamp.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn append_sync_edge(&mut self, edge: SyncEdge) {
        self.sync_edges.push(edge);
    }

    /// Adds a quiescence point to the snapshot index.
    // CEP:WHAT Records a snapshot coordinate in the index.
    // CEP:WHY Design 6.4 places the snapshot index in the log container.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Points are appended in capture order.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn push_snapshot_point(&mut self, point: QuiescencePoint) {
        self.snapshot_points.push(point);
    }

    /// Seals the thread's open block with a checksum; sealed bytes leave the
    /// open staging area and become part of the valid prefix.
    // CEP:WHAT Seals one thread's open block with an FNV-1a checksum.
    // CEP:WHY Invariant 5: only checksummed blocks count as valid on crash.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(block bytes).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn seal_block(&mut self, thread: u32) {
        let bytes = self.open.remove(&thread).unwrap_or_default();
        if bytes.is_empty() {
            return;
        }
        let checksum = block_checksum(&bytes);
        self.blocks.push(LogBlock {
            thread,
            bytes,
            checksum,
        });
    }

    /// Completes the log: seals every open block and applies the
    /// recorder-failure semantics of the active mode (design 6.2).
    ///
    /// `failed` carries the mode-qualified failure decision taken by the
    /// recorder: no failure keeps the log replayable; a Semantic failure
    /// marks the tail truncated at the last valid block; a Bit-Exact failure
    /// marks the whole log non-replayable loudly.
    // CEP:WHAT Seals all open blocks and applies failure markings.
    // CEP:WHY Design 6.2: Semantic failure keeps a replayable prefix while
    //        Bit-Exact failure must never be replayed silently.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; marking is a state update.
    // CEP:ASSUMES The caller passes the recorder's failure decision.
    // CEP:COST O(open block bytes).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a05
    pub fn finish(&mut self, failed: Option<crate::recorder::FailureKind>) {
        // Only blocks sealed before the marking form the valid prefix;
        // blocks sealed at this boundary belong to the truncated tail.
        let sealed_before = self.blocks.len();
        let threads: Vec<u32> = self.open.keys().copied().collect();
        for t in threads {
            self.seal_block(t);
        }
        // The first marking wins: an already marked log keeps its
        // marker, and a finish without a failure never clears one.
        if !matches!(self.replayability, Replayability::Replayable) {
            return;
        }
        self.replayability = match failed {
            None => Replayability::Replayable,
            Some(crate::recorder::FailureKind::Semantic) => Replayability::Truncated {
                valid_blocks: sealed_before,
            },
            Some(crate::recorder::FailureKind::BitExact) => Replayability::NonReplayable,
        };
    }

    /// Decodes the valid sealed prefix and then the open staging into
    /// events, chaining each thread's sequence deltas in append order,
    /// so diagnostics observe events that have not reached a block
    /// boundary yet.
    // CEP:WHAT Decodes sealed blocks and the open staging into events.
    // CEP:WHY The replay engine and the differential harness consume the
    //        recorded streams as events, not raw bytes; the recorder
    //        diagnostics additionally read the live staging.
    // CEP:STATUS complete
    // CEP:FAILURE Propagates LogError for checksum and payload failures.
    // CEP:ASSUMES Blocks of one thread appear in append order.
    // CEP:COST O(log bytes).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a07
    pub fn events(&self) -> Result<Vec<Event>, LogError> {
        let mut last_seq: BTreeMap<u32, u64> = BTreeMap::new();
        let mut out = Vec::new();
        for (index, block) in self.blocks.iter().enumerate() {
            if index >= self.valid_prefix_len() {
                break;
            }
            decode_stream(&block.bytes, block.thread, &mut last_seq, &mut out)?;
        }
        for (thread, bytes) in &self.open {
            decode_stream(bytes, *thread, &mut last_seq, &mut out)?;
        }
        Ok(out)
    }

    /// Length of the valid sealed-block prefix under the replayability
    /// marker (design 6.4 crash semantics).
    // CEP:WHAT Reports the valid block prefix length.
    // CEP:WHY Truncated logs decode only up to the last valid block.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn valid_prefix_len(&self) -> usize {
        match self.replayability {
            Replayability::Replayable => self.blocks.len(),
            Replayability::Truncated { valid_blocks } => valid_blocks.min(self.blocks.len()),
            Replayability::NonReplayable => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{ClockDomain, EventKind, SourcePos};

    fn time_event(thread: u32, seq: u64, ticks: u64) -> Event {
        Event {
            thread,
            seq,
            pos: SourcePos { function: 1, pc: 2 },
            kind: EventKind::TimeRead {
                resource: 10,
                domain: ClockDomain::Wall,
                ticks,
            },
        }
    }

    /// Events append with chained deltas and decode back exactly.
    // CEP:WHAT Appends three events on two threads and round-trips them.
    // CEP:WHY Design 6.4: per-thread delta chains must decode to the
    //        exact recorded sequences, including the open staging path.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(events).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a28
    #[test]
    fn append_and_decode_round_trip() {
        let mut log = ReplayLog::new(LogHeader::default());
        log.append_event(&time_event(1, 5, 100));
        log.append_event(&time_event(1, 7, 200));
        log.append_event(&time_event(2, 3, 300));
        log.seal_block(1);
        log.seal_block(2);
        log.finish(None);
        assert_eq!(log.replayability(), Replayability::Replayable);
        let bytes = log.to_bytes();
        let decoded = ReplayLog::from_bytes(&bytes).expect("decode");
        let events = decoded.events().expect("events");
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].seq, 5);
        assert_eq!(events[1].seq, 7);
        assert_eq!(events[2].thread, 2);
        assert_eq!(events[2].seq, 3);
    }

    /// Dictionary interning deduplicates repeated payloads.
    // CEP:WHAT Interns a repeated key and checks one shared entry.
    // CEP:WHY Design 6.4: dictionary compression must collapse repeated
    //        payloads to one stable id, or records grow without bound.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    #[test]
    fn dictionary_compacts_repeats() {
        let mut d = Dictionary::new();
        let a = d.intern("PATH");
        let b = d.intern("HOME");
        let c = d.intern("PATH");
        assert_eq!(a, c);
        assert_ne!(a, b);
        assert_eq!(d.len(), 2);
        assert_eq!(d.lookup(a), Some("PATH"));
        assert_eq!(d.lookup(b), Some("HOME"));
        assert_eq!(d.lookup(9), None);
    }

    /// A flipped block byte fails the checksum loudly, not silently.
    // CEP:WHAT Corrupts one payload byte and expects the typed error.
    // CEP:WHY Invariant 5: corruption must fail the log loudly and never
    //        decode into plausible-looking events.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES The container has one block and no edges or points, so
    //        the last payload byte sits four bytes from the end.
    // CEP:COST O(log bytes).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    #[test]
    fn corrupt_block_fails_loudly() {
        let mut log = ReplayLog::new(LogHeader::default());
        log.append_event(&time_event(1, 1, 7));
        log.seal_block(1);
        log.finish(None);
        let mut bytes = log.to_bytes();
        // The container ends with three trailer bytes (edge count, point
        // count, replayability tag), so the last payload byte sits four
        // bytes from the end.
        let last_payload = bytes.len() - 4;
        bytes[last_payload] ^= 0xFF;
        match ReplayLog::from_bytes(&bytes) {
            Err(LogError::CorruptBlock { index, .. }) => assert_eq!(index, 0),
            other => panic!("expected corrupt block, got {other:?}"),
        }
    }

    /// Semantic failure truncates at the last valid block and keeps the
    /// prefix decodable; Bit-Exact failure marks the log non-replayable.
    // CEP:WHAT Checks both failure markings against the mode contract.
    // CEP:WHY Design 6.2: a Semantic failure keeps the sealed prefix
    //        replayable while a Bit-Exact failure must never be replayed.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(log bytes).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a29
    #[test]
    fn failure_markings_follow_mode() {
        let mut semantic = ReplayLog::new(LogHeader::default());
        semantic.append_event(&time_event(1, 1, 1));
        semantic.seal_block(1);
        semantic.append_event(&time_event(1, 2, 2));
        semantic.finish(Some(crate::recorder::FailureKind::Semantic));
        assert_eq!(
            semantic.replayability(),
            Replayability::Truncated { valid_blocks: 1 }
        );
        let decoded = ReplayLog::from_bytes(&semantic.to_bytes()).expect("decode");
        assert_eq!(decoded.events().expect("prefix").len(), 1);

        let mut bitexact = ReplayLog::new(LogHeader::default());
        bitexact.append_event(&time_event(1, 1, 1));
        bitexact.finish(Some(crate::recorder::FailureKind::BitExact));
        assert_eq!(bitexact.replayability(), Replayability::NonReplayable);
        assert_eq!(bitexact.valid_prefix_len(), 0);
    }
}
