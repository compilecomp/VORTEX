// CEP:FILE crates/vortex-babel/src/lens_rust.rs
// CEP:WHAT The Rust lens: scoped handle rooting (HandleScope, VomHandle),
//        shared-only reads under the reader-writer monitor, and RAII
//        exclusive mutation guards, enforced by the borrow checker.
// CEP:WHY Design 6.4 (round-2 fixes 2 and 10): VomHandle<'scope, T> is
//        issued only from a live HandleScope (invariant 4, rooting
//        totality, compile-time enforced); shared payload is read under a
//        shared monitor hold (or skipped on frozen descriptors) and
//        mutated only through VomGuard, which holds the monitor exclusive.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed VomError for bad references, frozen writes, and
//        monitor contention (the model refuses instead of parking).
// CEP:ASSUMES Single-threaded deterministic model: guard holds are the
//        specified protocol state, not parked scheduler waiters. Views are
//        copied in and out under the live hold; a pinned-arena build would
//        hand out the same protocol over raw references.
// CEP:COST Scope registration O(1); view read O(slots); store O(slots).
// CEP:EVIDENCE cargo test -p vortex-babel
//! Rust lens (design 6.4): scoped handles, shared reads, guarded writes.

use crate::error::{VomError, VomResult, KIND_FROZEN_WRITE};
use crate::vom::{Vom, VomRef, VomValue};
use core::marker::PhantomData;

/// A typed Rust view over the payload slots of one VOM object. Implement
/// this trait for a plain data type to read and write it through
/// `VomHandle` guards; `from_slots` validates the slot shape.
pub trait VomView: Clone + Sized {
    /// Rebuilds the view from the object's payload slots.
    fn from_slots(slots: &[VomValue]) -> VomResult<Self>;
    /// Encodes the view as the payload slot sequence to store.
    fn to_slots(&self) -> Vec<VomValue>;
}

/// A dynamic-length view equal to the object's whole payload.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotView {
    /// The payload slot words in slot order.
    pub slots: Vec<VomValue>,
}

impl VomView for SlotView {
    // CEP:WHAT Rebuilds a SlotView from the full payload.
    // CEP:WHY Dynamic lenses and tests need the untyped whole-object view.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; every slot count is accepted.
    // CEP:ASSUMES None.
    // CEP:COST O(slots).
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn from_slots(slots: &[VomValue]) -> VomResult<Self> {
        Ok(SlotView {
            slots: slots.to_vec(),
        })
    }

    // CEP:WHAT Encodes the view as the payload slots.
    // CEP:WHY Symmetric with from_slots for the store path.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(slots).
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn to_slots(&self) -> Vec<VomValue> {
        self.slots.clone()
    }
}

/// A scoped handle table over the VOM (the v8-rs discipline of design
/// 6.4). Every `VomHandle` is issued from a live scope and the scope's
/// exit unregisters its roots: a handle cannot outlive its scope by
/// construction, so rooting totality is a compile-time property.
pub struct HandleScope<'v> {
    vom: &'v Vom,
    id: u32,
}

impl<'v> HandleScope<'v> {
    /// Opens a scope and registers its (initially empty) root table.
    // CEP:WHAT Registers a fresh scope root table in the VOM.
    // CEP:WHY Invariant 4: handle scopes are part of the GC root set.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Scope ids are unique for the life of the VOM.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn new(vom: &'v Vom) -> HandleScope<'v> {
        let id = vom.next_scope.get();
        vom.next_scope.set(id + 1);
        vom.scope_roots.borrow_mut().insert(id, Vec::new());
        HandleScope { vom, id }
    }

    /// The scope id used as the root-table key.
    // CEP:WHAT Reports the scope id.
    // CEP:WHY Diagnostics and root-table assertions need the key.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn id(&self) -> u32 {
        self.id
    }

    /// Issues a typed handle for a VOM reference: validates the word and
    /// roots it in this scope. The handle borrows the scope, so the borrow
    /// checker forbids using it after the scope ends.
    // CEP:WHAT Roots a reference in the scope and returns a typed handle.
    // CEP:WHY Invariant 4: every live VOM reference is reachable from the
    //        root set; unrooted handles are unrepresentable.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for an invalid word.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn handle<T: VomView>(&mut self, r: VomRef) -> VomResult<VomHandle<'_, T>> {
        let off = self.vom.offset_of(r)?;
        self.vom
            .scope_roots
            .borrow_mut()
            .entry(self.id)
            .or_default()
            .push(r);
        Ok(VomHandle {
            vom: self.vom,
            off,
            marker: PhantomData,
        })
    }
}

impl Drop for HandleScope<'_> {
    // CEP:WHAT Unregisters the scope root table on exit.
    // CEP:WHY The scope exit is the rooting barrier of design 6.4.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The scope was registered in new().
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn drop(&mut self) {
        self.vom.scope_roots.borrow_mut().remove(&self.id);
    }
}

/// A typed handle to one VOM object, valid only inside its issuing
/// `HandleScope` (the `'s` lifetime is tied to the scope borrow). Reads go
/// through `get_ref` (shared monitor hold), mutation through `lock`
/// (exclusive hold).
pub struct VomHandle<'s, T> {
    vom: &'s Vom,
    off: u64,
    marker: PhantomData<fn() -> T>,
}

impl<'s, T: VomView> VomHandle<'s, T> {
    /// The raw arena offset of the handled object.
    // CEP:WHAT Reports the handled object's offset.
    // CEP:WHY Token assignment and GC roots need the offset.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn offset(&self) -> u64 {
        self.off
    }

    /// Opens the shared read view: takes the object monitor in shared mode
    /// for the guard's lifetime, or skips the hold entirely when the
    /// descriptor is frozen (design 6.4 zero-cost path).
    // CEP:WHAT Acquires the shared read guard.
    // CEP:WHY The LLVM noalias assumption on shared borrows requires that
    //        no exclusive writer exists while a reader is live, in any
    //        language; the shared hold is that guarantee made explicit.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_MONITOR_CONTENDED when an exclusive hold exists;
    //        KIND_BAD_REFERENCE for a descriptor lookup failure.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn get_ref(&self) -> VomResult<VomShared<'_, T>> {
        let frozen = self.vom.frozen_at(self.off)?;
        let held = if frozen {
            false
        } else {
            self.vom.lock_shared(self.off)?
        };
        Ok(VomShared {
            vom: self.vom,
            off: self.off,
            held,
            marker: PhantomData,
        })
    }

    /// Locks the object for mutation: refuses frozen descriptors at the
    /// lens boundary, then takes the monitor in exclusive mode for the
    /// guard's lifetime.
    // CEP:WHAT Acquires the exclusive mutation guard.
    // CEP:WHY Design 6.4: mutation is RAII-guarded and frozen types refuse
    //        writes at the lens boundary.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_FROZEN_WRITE on frozen descriptors;
    //        KIND_MONITOR_CONTENDED when any hold conflicts.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn lock(&self) -> VomResult<VomGuard<'_, T>> {
        if self.vom.frozen_at(self.off)? {
            return Err(VomError::core(KIND_FROZEN_WRITE));
        }
        self.vom.lock_exclusive(self.off)?;
        Ok(VomGuard {
            vom: self.vom,
            off: self.off,
            marker: PhantomData,
        })
    }
}

/// The shared read guard: the object monitor is held in shared mode until
/// the guard drops, so no writer can run while the view is live.
pub struct VomShared<'g, T> {
    vom: &'g Vom,
    off: u64,
    held: bool,
    marker: PhantomData<fn() -> T>,
}

impl<T: VomView> VomShared<'_, T> {
    /// Reads the typed view under the live shared hold.
    // CEP:WHAT Copies the typed view out of the payload slots.
    // CEP:WHY Shared reads observe a consistent payload under the hold.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for shape or word failures.
    // CEP:ASSUMES None.
    // CEP:COST O(slots).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn view(&self) -> VomResult<T> {
        let n = self.vom.payload_slots(self.off)?;
        let mut slots = Vec::with_capacity(n);
        for i in 0..n {
            slots.push(self.vom.read_slot_at(self.off, i)?);
        }
        T::from_slots(&slots)
    }
}

impl<T> Drop for VomShared<'_, T> {
    // CEP:WHAT Releases the shared monitor hold on drop.
    // CEP:WHY RAII release keeps the protocol balanced on every path.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; frozen reads took no hold.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn drop(&mut self) {
        if self.held {
            self.vom.unlock_shared(self.off);
        }
    }
}

/// The exclusive mutation guard: the object monitor is held in exclusive
/// mode until the guard drops; every other lens refuses to read or write
/// meanwhile.
pub struct VomGuard<'g, T> {
    vom: &'g Vom,
    off: u64,
    marker: PhantomData<fn() -> T>,
}

impl<T: VomView> VomGuard<'_, T> {
    /// Reads the typed view under the live exclusive hold.
    // CEP:WHAT Copies the typed view out of the payload slots.
    // CEP:WHY Mutation paths read-modify-write under one hold.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for shape or word failures.
    // CEP:ASSUMES None.
    // CEP:COST O(slots).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn view(&self) -> VomResult<T> {
        let n = self.vom.payload_slots(self.off)?;
        let mut slots = Vec::with_capacity(n);
        for i in 0..n {
            slots.push(self.vom.read_slot_at(self.off, i)?);
        }
        T::from_slots(&slots)
    }

    /// Stores the typed view into the payload slots under the exclusive
    /// hold.
    // CEP:WHAT Writes the typed view into the payload slots.
    // CEP:WHY This is the Rust mutation path; the exclusive hold excludes
    //        readers and writers of every language.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for shape or word failures.
    // CEP:ASSUMES The guard was acquired from a non-frozen descriptor.
    // CEP:COST O(slots).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn store(&mut self, view: &T) -> VomResult<()> {
        for (i, v) in view.to_slots().into_iter().enumerate() {
            self.vom.write_slot_at(self.off, i, v)?;
        }
        Ok(())
    }
}

impl<T> Drop for VomGuard<'_, T> {
    // CEP:WHAT Releases the exclusive monitor hold on drop.
    // CEP:WHY RAII release keeps the protocol balanced on every path.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The exclusive hold is outstanding.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn drop(&mut self) {
        self.vom.unlock_exclusive(self.off);
    }
}
