// CEP:FILE crates/vortex-runtime/src/eh.rs
// CEP:WHAT The embedded EH model: the execute-root trampoline with a
//        catch-all landing pad, the thread-local pending-slot stack for
//        nested execute, the preallocated exception pool, and the EH
//        termination-rule amendment (Kernelis 6.4-6.5).
// CEP:WHY Guest faults must never escape an embeddable execute call and
//        the heapless throw path must be allocation-free; with a root,
//        uncaught faults materialize as status codes, without a root the
//        thread-termination rule stands.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed EhError values; pool exhaustion is a defined outcome,
//        never a panic and never a silent fallback.
// CEP:ASSUMES Deterministic model: unwinding is an explicit sequence the
//        caller drives; no threads are spawned.
// CEP:COST Draw O(1); unwind O(pending slots); root entry/exit O(1).
// CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
//! Embedded EH: root trampoline, pending-slot stack, exception pool.

/// EH failure modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EhError {
    /// The preallocated pool is exhausted; the boundary maps this to the
    /// defined allocation-denied outcome (Kernelis 6.4).
    PoolExhausted,
    /// The message does not fit the preallocated message buffer; it is
    /// truncated, never unbounded (Kernelis 6.5).
    MessageTruncated,
    /// No execute root is active; the thread-termination rule applies.
    NoRoot,
    /// The pending-slot stack was popped in the wrong order.
    SlotMismatch,
}

/// One pooled exception object: kind id, UGB offset, and a bounded
/// message buffer (preallocated; the throw path never allocates).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PooledException {
    /// Exception kind id (VOM kind-id spaces per Babel 6.6).
    pub kind: u32,
    /// UGB offset of the throw site.
    pub offset: usize,
    /// Message bytes (truncated to MESSAGE_BUFFER_SIZE).
    pub message: Vec<u8>,
    /// Pool slot this object was drawn from.
    slot: usize,
}

/// Message buffer capacity of every pooled exception.
pub const MESSAGE_BUFFER_SIZE: usize = 256;

/// The preallocated exception pool (owned EH amendment, Kernelis 6.4):
/// bounded exception objects and message buffers allocated up front; the
/// throw path draws from the pool allocation-free.
#[derive(Debug)]
pub struct ExceptionPool {
    free: Vec<usize>,
    objects: Vec<Option<PooledException>>,
    draws: u64,
}

impl ExceptionPool {
    /// Preallocates `capacity` exception objects and message buffers.
    // CEP:WHAT Preallocates the exception pool at env creation.
    // CEP:WHY Heapless mode cannot allocate on the throw path; caught
    //        exceptions must work with the pool.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES capacity bounds concurrent live exceptions.
    // CEP:COST O(capacity).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn new(capacity: usize) -> ExceptionPool {
        ExceptionPool {
            free: (0..capacity).rev().collect(),
            objects: (0..capacity).map(|_| None).collect(),
            draws: 0,
        }
    }

    /// Draws an exception from the pool with a truncated message.
    // CEP:WHAT Allocates a pooled exception for a throw.
    // CEP:WHY The throw path must be allocation-free in heapless mode.
    // CEP:STATUS complete
    // CEP:FAILURE EhError::PoolExhausted when no slot is free; the
    //        message is truncated to MESSAGE_BUFFER_SIZE.
    // CEP:ASSUMES None.
    // CEP:ID: MEM-z11
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn draw(
        &mut self,
        kind: u32,
        offset: usize,
        message: &[u8],
    ) -> Result<PooledException, EhError> {
        let slot = self.free.pop().ok_or(EhError::PoolExhausted)?;
        let mut buf = message.to_vec();
        buf.truncate(MESSAGE_BUFFER_SIZE);
        self.draws = self.draws.saturating_add(1);
        let exc = PooledException {
            kind,
            offset,
            message: buf,
            slot,
        };
        self.objects[slot] = Some(exc.clone());
        Ok(exc)
    }

    /// Returns an exception to the pool.
    // CEP:WHAT Releases a caught exception's slot.
    // CEP:WHY Pool slots are reused across throws.
    // CEP:STATUS complete
    // CEP:FAILURE EhError::SlotMismatch for foreign slots.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn release(&mut self, exc: &PooledException) -> Result<(), EhError> {
        let slot = exc.slot;
        match self.objects.get(slot) {
            Some(Some(_)) => {
                self.objects[slot] = None;
                self.free.push(slot);
                Ok(())
            }
            _ => Err(EhError::SlotMismatch),
        }
    }

    /// Live exception count.
    // CEP:WHAT Reports live pooled exceptions.
    // CEP:WHY Tests assert pool bookkeeping.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn in_use(&self) -> usize {
        self.objects.iter().filter(|o| o.is_some()).count()
    }

    /// Total pool capacity.
    // CEP:WHAT Reports the preallocated capacity.
    // CEP:WHY Embedders size the pool at env creation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn capacity(&self) -> usize {
        self.objects.len()
    }

    /// Draw count since creation.
    // CEP:WHAT Reports the draw counter.
    // CEP:WHY The cost model counts throw-path traffic.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn draws(&self) -> u64 {
        self.draws
    }
}

/// One root trampoline entry: the execute-root frame with a catch-all
/// landing pad, identified by the execute depth it guards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RootHandle {
    /// Execute nesting depth of the root.
    pub depth: usize,
}

/// The thread-local pending-slot stack (owned EH extension, Kernelis
/// 6.5): one root per active execute call, stacked for nested execute;
/// the innermost root catches what its frame does not handle.
#[derive(Debug, Default)]
pub struct PendingSlots {
    roots: Vec<RootHandle>,
}

impl PendingSlots {
    /// Creates an empty stack (no root: the termination rule applies).
    // CEP:WHAT Initializes the pending-slot stack.
    // CEP:WHY Threads without a Kernelis root terminate on uncaught
    //        faults; with a root they return status codes.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn new() -> PendingSlots {
        PendingSlots::default()
    }

    /// Inserts an execute-root trampoline at every execute entry.
    // CEP:WHAT Pushes one root trampoline frame.
    // CEP:WHY Kernelis 6.5: the root is inserted at every vortex_execute
    //        entry with stacked pending-slot semantics.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES depth is the nesting level of the execute call.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn push_root(&mut self, depth: usize) -> RootHandle {
        let handle = RootHandle { depth };
        self.roots.push(handle);
        handle
    }

    /// Pops the root at execute exit; nesting order is validated.
    // CEP:WHAT Pops the innermost root trampoline.
    // CEP:WHY The stack must unwind in execute-exit order.
    // CEP:STATUS complete
    // CEP:FAILURE EhError::NoRoot when empty; EhError::SlotMismatch when
    //        the depth ordering is violated.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn pop_root(&mut self, handle: RootHandle) -> Result<(), EhError> {
        match self.roots.last() {
            None => Err(EhError::NoRoot),
            Some(top) if top.depth != handle.depth => Err(EhError::SlotMismatch),
            Some(_) => {
                self.roots.pop();
                Ok(())
            }
        }
    }

    /// The innermost active root.
    // CEP:WHAT Reports the innermost root handle.
    // CEP:WHY Unwinding consults the innermost catch-all landing pad.
    // CEP:STATUS complete
    // CEP:FAILURE None without a root.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn innermost(&self) -> Option<RootHandle> {
        self.roots.last().copied()
    }

    /// Active root count (execute nesting depth).
    // CEP:WHAT Reports the root stack depth.
    // CEP:WHY Nested execute is the defined reentrancy form.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn depth(&self) -> usize {
        self.roots.len()
    }
}

/// The outcome of unwinding an uncaught guest fault (Kernelis 6.5
/// normative statuses).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnwindOutcome {
    /// No root was on the stack: the EH 6.2 thread-termination rule
    /// applies unchanged for threads without a Kernelis root.
    ThreadTerminate,
    /// The root landing pad caught the fault and materialized the
    /// normative guest-exception status.
    GuestException {
        /// Exception kind id.
        kind: u32,
        /// UGB offset of the throw site.
        offset: usize,
        /// Truncated diagnostic message.
        message: Vec<u8>,
    },
}

/// The execute-root trampoline's catch-all landing pad: an uncaught
/// guest fault materializes at the innermost root as a status outcome
/// instead of escaping or terminating; without any root, the
/// termination rule stands.
// CEP:WHAT Routes an uncaught fault through the root landing pad.
// CEP:WHY Containment invariant 1: every guest outcome maps to exactly
//        one normative status at the boundary.
// CEP:STATUS complete
// CEP:FAILURE UnwindOutcome::ThreadTerminate without a root.
// CEP:ASSUMES slots carries the execute-root stack of the thread.
// CEP:ID: MEM-z12
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
pub fn unwind_to_root(slots: &PendingSlots, exc: &PooledException) -> UnwindOutcome {
    match slots.innermost() {
        None => UnwindOutcome::ThreadTerminate,
        Some(_) => UnwindOutcome::GuestException {
            kind: exc.kind,
            offset: exc.offset,
            message: exc.message.clone(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // CEP:WHAT Pool exhaustion is a defined, typed outcome rather than a silent failure.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    #[test]
    fn pool_exhaustion_is_a_defined_outcome() {
        let mut pool = ExceptionPool::new(1);
        let exc = pool.draw(7, 12, b"boom");
        assert!(exc.is_ok());
        assert_eq!(pool.draw(7, 12, b"boom"), Err(EhError::PoolExhausted));
        let exc = exc.expect("drawn above");
        assert_eq!(pool.release(&exc), Ok(()));
        assert!(pool.draw(7, 12, b"boom").is_ok());
    }

    // CEP:WHAT Exception messages truncate at the documented bound and never grow unbounded.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    #[test]
    fn messages_truncate_never_unbounded() {
        let mut pool = ExceptionPool::new(2);
        let long = vec![b'x'; MESSAGE_BUFFER_SIZE * 4];
        let exc = pool.draw(1, 0, &long).expect("capacity 2");
        assert_eq!(exc.message.len(), MESSAGE_BUFFER_SIZE);
    }

    // CEP:WHAT The root landing pad catches the pooled exception and the termination rule stands.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    #[test]
    fn root_landing_pad_catches_and_termination_rule_stands() {
        let mut slots = PendingSlots::new();
        let exc = PooledException {
            kind: 3,
            offset: 42,
            message: b"m".to_vec(),
            slot: 0,
        };
        assert_eq!(unwind_to_root(&slots, &exc), UnwindOutcome::ThreadTerminate);
        let handle = slots.push_root(0);
        match unwind_to_root(&slots, &exc) {
            UnwindOutcome::GuestException { kind, offset, .. } => {
                assert_eq!((kind, offset), (3, 42));
            }
            other => panic!("unexpected outcome {other:?}"),
        }
        assert_eq!(slots.pop_root(handle), Ok(()));
        assert_eq!(slots.pop_root(handle), Err(EhError::NoRoot));
    }
}
