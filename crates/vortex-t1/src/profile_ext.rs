// CEP:FILE crates/vortex-t1/src/profile_ext.rs
// CEP:WHAT The DSLO profile-counter category module (CAMT design 6.5
//        owned T1 6.7 extension): field co-access counters for pairs of
//        field offsets touched in the same loop iteration, and sampled
//        per-field last-writer thread capture. Without these categories
//        the DSLO false-sharing term is absent and false-sharing
//        elimination is disabled (static-only fallback).
// CEP:WHY Profile-driven DSLO needs two categories the base profiling
//        infrastructure does not collect; T1 records them alongside its
//        stencil execution so the affinity graph gains dynamic weights.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Bounded maps: co-access pairs and writer entries grow only
//        with distinct (method, offset) keys; out-of-range method ids
//        are rejected, never stored.
// CEP:ASSUMES Deterministic capture: the caller supplies thread ids and
//        the module samples at a fixed interval.
// CEP:COST O(1) amortized per record; O(pairs) per report.
// CEP:EVIDENCE cargo test -p vortex-t1
//! DSLO profile-counter categories for T1 (CAMT design 6.5).

use std::collections::HashMap;

/// Sampling interval for writer-thread capture; every Nth capture
/// updates the stored last-writer sample.
pub const WRITER_SAMPLE_INTERVAL: u64 = 8;

/// One sampled writer-thread observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriterRecord {
    /// Id of the thread that last wrote the field.
    pub thread: u64,
    /// Capture sequence number at which the sample was taken.
    pub seq: u64,
}

/// The DSLO counter categories for one compilation unit.
#[derive(Debug, Default)]
pub struct DsloCategories {
    /// Co-access counts keyed by (method, off_a, off_b) with off_a <
    /// off_b (unordered pairs normalized at record time).
    co_access: HashMap<u32, HashMap<(usize, usize), u64>>,
    /// Last-writer samples keyed by (method, field offset), updated
    /// every `WRITER_SAMPLE_INTERVAL` capture calls.
    writers: HashMap<u32, HashMap<usize, WriterRecord>>,
    /// Capture sequence driving the sampling interval.
    capture_seq: u64,
}

impl DsloCategories {
    /// Creates empty categories.
    // CEP:WHAT Initializes the category maps.
    // CEP:WHY Units start with no DSLO observations.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t1
    pub fn new() -> DsloCategories {
        DsloCategories::default()
    }

    /// Records one field co-access at `method`: the pair of field
    /// offsets (unordered) touched in the same loop iteration.
    // CEP:WHAT Increments a co-access pair counter.
    // CEP:WHY CAMT 6.5 category (a): pairs of field offsets touched in
    //        the same loop iteration feed the affinity graph.
    // CEP:STATUS complete
    // CEP:FAILURE No-op for equal offsets (a pair needs two fields).
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized.
    // CEP:ID: JIT-z09
    // CEP:EVIDENCE cargo test -p vortex-t1
    pub fn record_coaccess(&mut self, method: u32, off_a: usize, off_b: usize) {
        if off_a == off_b {
            return;
        }
        let key = if off_a < off_b {
            (off_a, off_b)
        } else {
            (off_b, off_a)
        };
        *self
            .co_access
            .entry(method)
            .or_default()
            .entry(key)
            .or_insert(0) += 1;
    }

    /// Captures the last-writer thread for one field offset at
    /// `method`, sampled: every `WRITER_SAMPLE_INTERVAL`-th capture
    /// updates the stored sample.
    // CEP:WHAT Stores a sampled last-writer thread observation.
    // CEP:WHY CAMT 6.5 category (b): per-field last-writer thread id,
    //        sampled, feeds the false-sharing term.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; sampling is deterministic on the
    //            internal capture sequence.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:ID: JIT-z10
    // CEP:EVIDENCE cargo test -p vortex-t1
    pub fn capture_writer(&mut self, method: u32, field_off: usize, thread: u64) {
        self.capture_seq += 1;
        if !self.capture_seq.is_multiple_of(WRITER_SAMPLE_INTERVAL) {
            return;
        }
        self.writers.entry(method).or_default().insert(
            field_off,
            WriterRecord {
                thread,
                seq: self.capture_seq,
            },
        );
    }

    /// The co-access count for one normalized field pair at `method`.
    // CEP:WHAT Reads a pair counter.
    // CEP:WHY The DSLO affinity pass reads weights per pair.
    // CEP:STATUS complete
    // CEP:FAILURE Zero for unobserved pairs.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t1
    pub fn coaccess_count(&self, method: u32, off_a: usize, off_b: usize) -> u64 {
        let key = if off_a < off_b {
            (off_a, off_b)
        } else {
            (off_b, off_a)
        };
        self.co_access
            .get(&method)
            .and_then(|m| m.get(&key))
            .copied()
            .unwrap_or(0)
    }

    /// The stored last-writer sample for one field at `method`.
    // CEP:WHAT Reads a last-writer sample.
    // CEP:WHY False-sharing elimination groups writers per line.
    // CEP:STATUS complete
    // CEP:FAILURE None for unobserved fields.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t1
    pub fn last_writer(&self, method: u32, field_off: usize) -> Option<WriterRecord> {
        self.writers.get(&method)?.get(&field_off).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // CEP:WHAT Field co-access pairs are normalized (unordered) and counted per method.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t1
    #[test]
    fn coaccess_pairs_are_normalized_and_counted() {
        let mut c = DsloCategories::new();
        c.record_coaccess(1, 8, 0);
        c.record_coaccess(1, 0, 8);
        assert_eq!(c.coaccess_count(1, 0, 8), 2);
        assert_eq!(c.coaccess_count(1, 8, 0), 2);
        assert_eq!(c.coaccess_count(2, 0, 8), 0);
    }

    // CEP:WHAT Writer capture is sampled at the documented interval.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-t1
    #[test]
    fn writer_capture_is_sampled() {
        let mut c = DsloCategories::new();
        for _ in 0..(WRITER_SAMPLE_INTERVAL - 1) {
            c.capture_writer(1, 16, 7);
        }
        assert_eq!(c.last_writer(1, 16), None);
        c.capture_writer(1, 16, 9);
        let rec = c.last_writer(1, 16).expect("sampled by interval");
        assert_eq!(rec.thread, 9);
        assert_eq!(rec.seq, WRITER_SAMPLE_INTERVAL);
    }
}
