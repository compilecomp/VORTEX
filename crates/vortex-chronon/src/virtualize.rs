// CEP:FILE crates/vortex-chronon/src/virtualize.rs
// CEP:WHAT The virtualization layer: per-resource queues of observed
//        values, captured at record time and served at replay time,
//        with a typed underrun failure.
// CEP:WHY Design 6.7: coverage binds to resources, not syscall names;
//        replay serves recorded values from the log and an underrun is
//        loud (unseen nondeterminism) instead of a silent fallback.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE serve returns the typed UnseenNondeterminism error when a
//        replay consumes more values than were recorded for a resource.
// CEP:ASSUMES Queues are keyed by (resource, instance); instance
//        folding for clock domains, RNG streams, and FFI sites uses the
//        published helper functions of this module.
// CEP:COST O(1) amortized per capture or serve.
// CEP:EVIDENCE cargo test -p vortex-chronon
//! Virtual environment: capture and serve per resource.

use core::fmt;
use std::collections::{BTreeMap, VecDeque};

use crate::event::ClockDomain;

/// A virtualized resource class (design 6.7 defined coverage plus the
/// capture-invalidate and FFI boundary families).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Resource {
    /// Clock domain reads (wall and monotonic).
    Clock,
    /// RNG draws per stream.
    Rng,
    /// File reads and guest-visible writes.
    Fd,
    /// Environment queries.
    Env,
    /// Identity-hash materializations per object.
    Identity,
    /// FFI boundary returns per call site.
    Ffi,
}

/// One observed value as captured from the environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observed {
    /// A 64-bit word (ticks, draws, env words, hash values).
    Word(u64),
    /// A byte blob (fd reads and writes, FFI returns).
    Bytes(Vec<u8>),
}

/// Replay tried to consume an environment value that was never
/// recorded for the resource (design 6.7: loud underrun).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnseenNondeterminism {
    /// The resource whose queue ran dry.
    pub resource: Resource,
}

impl fmt::Display for UnseenNondeterminism {
    // CEP:WHAT Renders the underrun failure for logs and error chains.
    // CEP:WHY Operators need the resource class without a debugger.
    // CEP:STATUS complete
    // CEP:FAILURE Writes to the formatter; cannot fail beyond it.
    // CEP:ASSUMES Formatter accepts UTF-8 (Rust contract).
    // CEP:COST O(name length).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unseen nondeterminism for resource {:?}", self.resource)
    }
}

impl std::error::Error for UnseenNondeterminism {}

/// Queue key folding for clock reads: the domain is folded into the
/// instance so wall and monotonic reads of one resource id keep
/// separate queues.
// CEP:WHAT Folds (resource, clock domain) into one queue instance key.
// CEP:WHY Design 6.7 binds coverage per resource; the domain is part of
//        the resource identity for queueing purposes.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-chronon
pub fn clock_instance(resource: u32, domain: ClockDomain) -> u64 {
    let domain_bit = match domain {
        ClockDomain::Wall => 0u64,
        ClockDomain::Monotonic => 1u64,
    };
    (u64::from(resource) << 1) | domain_bit
}

/// Queue key folding for RNG draws: the stream is folded into the
/// instance so per-stream state stays separated.
// CEP:WHAT Folds (resource, stream) into one queue instance key.
// CEP:WHY Design 6.7: RNG coverage is per stream state.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-chronon
pub fn rng_instance(resource: u32, stream: u32) -> u64 {
    (u64::from(resource) << 32) | u64::from(stream)
}

/// Queue key folding for FFI boundary returns: the call site is folded
/// into the instance.
// CEP:WHAT Folds (resource, call site) into one queue instance key.
// CEP:WHY Design 6.7: FFI coverage is boundary-granular per call site.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-chronon
pub fn ffi_instance(resource: u32, site: u32) -> u64 {
    (u64::from(resource) << 32) | u64::from(site)
}

/// Decodes up to the first 8 bytes of a blob as a little-endian word;
/// shorter blobs are zero-padded on the high side.
// CEP:WHAT Decodes an environment value blob into a 64-bit word.
// CEP:WHY The modeled machine carries env values in registers; the
//        record path encodes words little-endian, this inverts it.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; short inputs are zero-padded.
// CEP:ASSUMES The blob was produced by u64::to_le_bytes or is shorter.
// CEP:COST O(8).
// CEP:EVIDENCE cargo test -p vortex-chronon
pub fn le_word(bytes: &[u8]) -> u64 {
    let mut word = 0u64;
    for (index, byte) in bytes.iter().take(8).enumerate() {
        word |= u64::from(*byte) << (8 * index);
    }
    word
}

/// The virtual environment: one FIFO queue of observed values per
/// (resource, instance). Record time captures; replay time serves.
#[derive(Debug, Clone, Default)]
pub struct VirtualEnvironment {
    queues: BTreeMap<(Resource, u64), VecDeque<Observed>>,
}

impl VirtualEnvironment {
    /// Creates an empty virtual environment.
    // CEP:WHAT Creates an empty queue table.
    // CEP:WHY Recording and replay start from a clean table.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn new() -> VirtualEnvironment {
        VirtualEnvironment::default()
    }

    /// Stores one observed value at the tail of the resource's queue
    /// (record side, design 6.7 capture).
    // CEP:WHAT Appends one observed value to a resource queue.
    // CEP:WHY Design 6.7: capture stores what the environment produced
    //        so replay can serve exactly that value.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; queues grow as needed.
    // CEP:ASSUMES Instances fold through the published helper functions.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a11
    pub fn capture(&mut self, resource: Resource, instance: u64, observed: Observed) {
        self.queues
            .entry((resource, instance))
            .or_default()
            .push_back(observed);
    }

    /// Pops the next recorded value for the resource (replay side,
    /// design 6.7 serve); an empty or missing queue is a loud
    /// UnseenNondeterminism failure, never a silent fallback.
    // CEP:WHAT Pops one recorded value or fails loudly on underrun.
    // CEP:WHY Design 6.7: replay serves recorded values; consuming more
    //        than was recorded means unseen nondeterminism and must stop
    //        the replay instead of inventing values.
    // CEP:STATUS complete
    // CEP:FAILURE Typed UnseenNondeterminism carrying the resource.
    // CEP:ASSUMES Instances fold through the published helper functions.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a12
    pub fn serve(
        &mut self,
        resource: Resource,
        instance: u64,
    ) -> Result<Observed, UnseenNondeterminism> {
        match self.queues.get_mut(&(resource, instance)) {
            Some(queue) => match queue.pop_front() {
                Some(observed) => Ok(observed),
                None => Err(UnseenNondeterminism { resource }),
            },
            None => Err(UnseenNondeterminism { resource }),
        }
    }

    /// Number of values still queued for one (resource, instance).
    // CEP:WHAT Reports the pending value count of one queue.
    // CEP:WHY Tests and diagnostics verify capture and serve balance.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn pending(&self, resource: Resource, instance: u64) -> usize {
        self.queues
            .get(&(resource, instance))
            .map(VecDeque::len)
            .unwrap_or(0)
    }

    /// Total values queued over all resources.
    // CEP:WHAT Reports the pending value count over all queues.
    // CEP:WHY The replay session verifies full consumption.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(queue count).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    pub fn total_pending(&self) -> usize {
        self.queues.values().map(VecDeque::len).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values round-trip FIFO per (resource, instance) and an underrun
    /// fails loudly with the resource attached.
    // CEP:WHAT Captures six values across five resources, serves two, and
    //        checks the underrun failure names the resource.
    // CEP:WHY Design 6.7: capture and serve must be FIFO per (resource,
    //        instance) and underruns must be loud unseen nondeterminism.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(values).
    // CEP:EVIDENCE cargo test -p vortex-chronon
    // CEP:ID: CHRONON-a37
    #[test]
    fn capture_serve_round_trip_and_underrun() {
        let mut env = VirtualEnvironment::new();
        env.capture(Resource::Rng, rng_instance(2, 1), Observed::Word(42));
        env.capture(Resource::Rng, rng_instance(2, 1), Observed::Word(43));
        env.capture(
            Resource::Clock,
            clock_instance(3, ClockDomain::Wall),
            Observed::Word(1000),
        );
        env.capture(Resource::Fd, 4, Observed::Bytes(b"abc".to_vec()));
        env.capture(Resource::Identity, 9, Observed::Word(0xBEEF));
        env.capture(
            Resource::Ffi,
            ffi_instance(5, 1),
            Observed::Bytes(vec![7, 8]),
        );
        assert_eq!(env.pending(Resource::Rng, rng_instance(2, 1)), 2);
        assert_eq!(env.total_pending(), 6);
        assert_eq!(
            env.serve(Resource::Rng, rng_instance(2, 1)).expect("serve"),
            Observed::Word(42)
        );
        assert_eq!(
            env.serve(Resource::Fd, 4).expect("serve"),
            Observed::Bytes(b"abc".to_vec())
        );
        let err = env
            .serve(Resource::Env, 1)
            .expect_err("missing queue underruns");
        assert_eq!(
            err,
            UnseenNondeterminism {
                resource: Resource::Env
            }
        );
    }
}
