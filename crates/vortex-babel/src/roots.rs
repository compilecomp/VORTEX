// CEP:FILE crates/vortex-babel/src/roots.rs
// CEP:WHAT The unified root set (design 6.2/6.9 invariant 4): registered
//        foreign roots with trace callbacks under PERM_FOREIGN_ROOT,
//        token-based weak entries, the epoch-ordered finalizer registry,
//        and the collection reconciliation that walks every Babel-held
//        reference as a root, rebinds identity tokens after evacuation,
//        and prunes the token-keyed side tables.
// CEP:WHY One heap, one collector: every language contributes roots
//        (JIT stack maps via handle scopes, interpreter frame maps via
//        caller roots, Rust scopes, foreign roots, and the GC-maintained
//        side tables). Identity observables survive evacuation by
//        construction because tokens rebind, never recompute.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed VomError: KIND_CAPABILITY_VIOLATION for foreign-root
//        registration without PERM_FOREIGN_ROOT, KIND_BAD_REFERENCE for
//        invalid references and unknown ids, KIND_OUT_OF_MEMORY mapped
//        from the runtime collector.
// CEP:ASSUMES Payload slots hold NV-1 value words; the runtime young
//        trace interprets slot words as raw offsets, so traced objects
//        keep such payloads out of the live-region window (reference,
//        integer, and special words all carry high prefixes and are
//        skipped by the trace). Weak entries and finalizer targets are
//        side-table state and do not root their objects; exposure cells
//        and property maps do root (design 6.10: cells and property maps
//        are roots, not barriers).
// CEP:COST Root enumeration O(|root set|); reconciliation O(|root set|);
//        prune O(|tokens| + |states|).
// CEP:EVIDENCE cargo test -p vortex-babel
//! Unified root set and collection reconciliation (invariants 4 and 5).

use crate::error::{
    VomError, VomResult, KIND_BAD_REFERENCE, KIND_CAPABILITY_VIOLATION, KIND_OUT_OF_MEMORY,
};
use crate::identity::IdentityToken;
use crate::lens_js::JsKey;
use crate::lens_python::PyKey;
use crate::vom::{LangId, Vom, VomRef};
use std::collections::{HashMap, HashSet};
use vortex_runtime::caps_ext::PERM_FOREIGN_ROOT;
use vortex_runtime::gc::Collector;
use vortex_runtime::trap::Trap;

/// The trace callback protocol for a registered native structure: the
/// structure reports its live child offsets for the root set and applies
/// the old-to-new move map after a collection.
pub trait ForeignTrace {
    /// Appends the structure's live child offsets to `out` (pre-collection
    /// roots; the structure keeps strong references, JNI-style).
    fn trace(&mut self, out: &mut Vec<u64>);
    /// Applies the old-to-new offset map produced by the reconciliation so
    /// the native structure's references stay current after evacuation.
    fn retrace(&mut self, moved: &HashMap<u64, u64>);
}

/// One registered native structure holding VOM references.
pub struct ForeignRootEntry {
    /// The registration id.
    pub id: u64,
    /// The trace callback pair for the structure.
    pub roots: Box<dyn ForeignTrace>,
}

/// The foreign-root table: the only path by which unregistered native
/// memory becomes reachable from the GC (design 6.9 invariant 3).
#[derive(Default)]
pub struct ForeignRootTable {
    entries: Vec<ForeignRootEntry>,
    next_id: u64,
}

impl ForeignRootTable {
    /// Registers a native structure under the ForeignRoot capability.
    // CEP:WHAT Registers a traced native root structure.
    // CEP:WHY Design 6.9 invariant 3: unregistered native memory is
    //        unreachable from the GC; registration is the only path and
    //        requires PERM_FOREIGN_ROOT.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_CAPABILITY_VIOLATION without the permission.
    // CEP:ASSUMES The structure keeps strong references to the offsets it
    //        reports and applies retrace faithfully.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a15
    pub fn register(&mut self, caps: u32, roots: Box<dyn ForeignTrace>) -> VomResult<u64> {
        if caps & PERM_FOREIGN_ROOT == 0 {
            return Err(VomError::core(KIND_CAPABILITY_VIOLATION));
        }
        let id = self.next_id;
        self.next_id += 1;
        self.entries.push(ForeignRootEntry { id, roots });
        Ok(id)
    }

    /// Collects every registered structure's child offsets (the
    /// foreign-root contribution to the root set).
    // CEP:WHAT Runs all trace callbacks into one offset list.
    // CEP:WHY The reconciliation passes the offsets as collector roots.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|reported offsets|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn collect_offsets(&mut self) -> Vec<u64> {
        let mut out = Vec::new();
        for e in self.entries.iter_mut() {
            e.roots.trace(&mut out);
        }
        out
    }

    /// Applies the move map to every registered structure.
    // CEP:WHAT Retraces all foreign roots with the move map.
    // CEP:WHY Native structures hold raw words; without retrace their
    //        references would dangle after evacuation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|entries| * |moves|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn retrace_all(&mut self, moved: &HashMap<u64, u64>) {
        for e in self.entries.iter_mut() {
            e.roots.retrace(moved);
        }
    }

    /// Unregisters a structure by id.
    // CEP:WHAT Removes one foreign-root registration.
    // CEP:WHY Native teardown must release its root registration.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for unknown ids.
    // CEP:ASSUMES None.
    // CEP:COST O(|entries|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn unregister(&mut self, id: u64) -> VomResult<()> {
        let pos = self
            .entries
            .iter()
            .position(|e| e.id == id)
            .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))?;
        self.entries.remove(pos);
        Ok(())
    }

    /// The number of registered structures.
    // CEP:WHAT Reports the registration count.
    // CEP:WHY Tests and diagnostics need the table size.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no structure is registered.
    // CEP:WHAT Reports table emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// One weak-reference entry (design 6.3: weakrefs are token-keyed side
/// table state). The referent is held by token, so a moved referent
/// resolves through the token plane and a dead referent resolves to a
/// cleared entry without any address bookkeeping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeakEntry {
    /// The weak reference id (also the index in the table).
    pub id: u64,
    /// The referent's identity token.
    pub token: IdentityToken,
    /// Whether the referent died and the entry cleared.
    pub cleared: bool,
}

/// One finalizer registration (design 6.8: one registry, epoch-ordered;
/// within an epoch, per-language ordering is unspecified).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinalizerRecord {
    /// The registration id.
    pub id: u64,
    /// The epoch the finalizer runs in.
    pub epoch: u64,
    /// The registration sequence (the model's deterministic stand-in for
    /// the unspecified within-epoch ordering).
    pub seq: u64,
    /// The language that registered the finalizer.
    pub lang: LangId,
    /// The target object's offset (reconciled across moves).
    pub target: u64,
}

/// The epoch-ordered finalizer registry (design 6.8).
#[derive(Debug, Default)]
pub struct FinalizerRegistry {
    entries: Vec<FinalizerRecord>,
    next_id: u64,
}

impl FinalizerRegistry {
    /// Registers a finalizer for a target offset in an epoch.
    // CEP:WHAT Appends one finalizer registration.
    // CEP:WHY Finalizers of all languages share one epoch-ordered
    //        registry (design 6.8).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn register(&mut self, epoch: u64, lang: LangId, target: u64) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let seq = id;
        self.entries.push(FinalizerRecord {
            id,
            epoch,
            seq,
            lang,
            target,
        });
        id
    }

    /// Removes and returns the finalizers whose targets did not survive,
    /// in epoch order (within an epoch, by registration sequence, the
    /// documented deterministic stand-in).
    // CEP:WHAT Runs the dead-target finalizer set in epoch order.
    // CEP:WHY Design 6.8: finalizers run in epoch order; targets held
    //        alive elsewhere keep their finalizers pending.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES survivors holds every reconciled live offset.
    // CEP:COST O(|entries| log |entries|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a18
    pub fn run_dead(&mut self, survivors: &HashSet<u64>) -> Vec<FinalizerRecord> {
        let mut dead: Vec<FinalizerRecord> = self
            .entries
            .iter()
            .filter(|r| !survivors.contains(&r.target))
            .cloned()
            .collect();
        dead.sort_by_key(|r| (r.epoch, r.seq));
        let dead_ids: HashSet<u64> = dead.iter().map(|r| r.id).collect();
        self.entries.retain(|r| !dead_ids.contains(&r.id));
        dead
    }

    /// Reconciles finalizer targets across a collection's moves.
    // CEP:WHAT Updates finalizer targets from the move map.
    // CEP:WHY Targets that survived elsewhere were evacuated; the
    //        registry must follow them or finalizers fire spuriously.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES moved maps every moved old offset to its new offset.
    // CEP:COST O(|entries|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn reconcile(&mut self, moved: &HashMap<u64, u64>) {
        for r in self.entries.iter_mut() {
            if let Some(new) = moved.get(&r.target) {
                r.target = *new;
            }
        }
    }

    /// The number of pending finalizer registrations.
    // CEP:WHAT Reports the pending registration count.
    // CEP:WHY Tests assert the registry drains exactly once.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no finalizer is pending.
    // CEP:WHAT Reports registry emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// The reconciliation result for one collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionReceipt {
    /// Objects relocated by the collector.
    pub moved: usize,
    /// Identity tokens rebound to new offsets.
    pub tokens_rebound: usize,
    /// Token entries pruned for dead objects.
    pub tokens_pruned: usize,
    /// Weak entries cleared for dead referents.
    pub weak_cleared: usize,
    /// Finalizer registration ids run, in epoch order.
    pub finalizers_run: Vec<u64>,
    /// Whether the cycle was a young collection.
    pub young: bool,
}

/// Where a root word lives, so the reconciliation can write the
/// collector's updated offset back to the exact holding structure.
#[derive(Debug, Clone, Copy)]
enum RootSlot {
    /// A caller-supplied reference (interpreter frame map contribution).
    Caller(usize),
    /// A Rust handle-scope root.
    ScopeRoot { scope: u32, idx: usize },
    /// The Python None singleton cache.
    NoneObj,
    /// A cached small-int box.
    SmallInt(usize),
    /// An exposure cell (cells are roots, design 6.10).
    ExposureCell(u64),
    /// A foreign-root trace contribution (updated via retrace, not
    /// directly; the index within the trace batch is not needed).
    Foreign,
    /// A shape's prototype link.
    ShapeProto(usize),
    /// A Python attribute key held by reference.
    PyAttrKey { token: u64, idx: usize },
    /// A Python attribute value.
    PyAttrVal { token: u64, idx: usize },
    /// A JS string key.
    JsPropKey { token: u64, idx: usize },
    /// A JS property value.
    JsPropVal { token: u64, idx: usize },
    /// A getattr fallback result key held by reference.
    PyFallbackKey { token: u64, idx: usize },
    /// A getattr fallback result value.
    PyFallbackVal { token: u64, idx: usize },
}

/// Maps a runtime trap onto the unified VOM error model.
// CEP:WHAT Maps runtime traps onto VOM error kinds.
// CEP:WHY Invariant 6: every exceptional outcome is a VOM error object;
//        collector traps cross the boundary through this mapping.
// CEP:STATUS complete
// CEP:FAILURE The returned VomError IS the failure path.
// CEP:ASSUMES Babel operations only trigger OutOfMemory and
//        BadReference runtime paths; every other trap maps to
//        bad-reference for the deterministic model.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-babel
fn map_trap(t: Trap) -> VomError {
    match t {
        Trap::OutOfMemory => VomError::core(KIND_OUT_OF_MEMORY),
        // Every remaining runtime trap indicates a reference the Babel
        // layer validated incorrectly; the unified kind is bad-reference.
        _ => VomError::core(KIND_BAD_REFERENCE),
    }
}

impl Vom {
    /// Registers a native structure as a foreign root (gated by
    /// PERM_FOREIGN_ROOT inside the table).
    // CEP:WHAT Registers a traced foreign root on the VOM.
    // CEP:WHY Design 6.9 invariant 3: the ForeignRoot capability and a
    //        trace callback are the only path from native memory into
    //        the GC root set.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_CAPABILITY_VIOLATION without the permission.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn register_foreign_root(&self, caps: u32, roots: Box<dyn ForeignTrace>) -> VomResult<u64> {
        self.foreign.borrow_mut().register(caps, roots)
    }

    /// Creates a weak reference to an object; the referent's identity
    /// token is assigned eagerly (weak refs are identity observables).
    // CEP:WHAT Creates a token-based weak reference.
    // CEP:WHY Design 6.3: weakrefs are token-keyed side-table state, so
    //        referent moves are absorbed by the token plane.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized (token assignment).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a16
    pub fn weak_ref(&self, obj: VomRef) -> VomResult<u64> {
        let off = self.offset_of(obj)?;
        let token = self.idents.borrow_mut().identity_of(off)?;
        let mut weak = self.weak.borrow_mut();
        let id = weak.len() as u64;
        weak.push(WeakEntry {
            id,
            token,
            cleared: false,
        });
        Ok(id)
    }

    /// Reads a weak reference: Some for a live referent (re-encoded from
    /// the token's current offset), None once cleared.
    // CEP:WHAT Resolves a weak reference through the token plane.
    // CEP:WHY Weak semantics: None exactly when the referent is dead,
    //        independent of evacuation.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for unknown ids.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a17
    pub fn weak_get(&self, id: u64) -> VomResult<Option<VomRef>> {
        let entry = self
            .weak
            .borrow()
            .iter()
            .find(|e| e.id == id)
            .cloned()
            .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))?;
        if entry.cleared {
            return Ok(None);
        }
        match self.idents.borrow().offset_of_word(entry.token.bits()) {
            Some(off) => Ok(Some(self.ref_from_offset(off)?)),
            None => Ok(None),
        }
    }

    /// Registers a finalizer for a target object in an epoch.
    // CEP:WHAT Appends a finalizer registration to the shared registry.
    // CEP:WHY Design 6.8: one registry, epoch-ordered across languages.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES The registration does not root the target (side-table
    //        state; targets die when unrooted elsewhere).
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn register_finalizer(&self, epoch: u64, lang: LangId, target: VomRef) -> VomResult<u64> {
        let off = self.offset_of(target)?;
        Ok(self.finalizers.borrow_mut().register(epoch, lang, off))
    }

    /// Runs one collection cycle over the whole Babel root set: handle
    /// scopes, caller-supplied frame references, cached singletons,
    /// exposure cells, traced foreign roots, shape prototype links, and
    /// the property-map entries (weak entries and finalizer targets are
    /// deliberately not roots). After the collector returns, the
    /// reconciliation rebinds identity tokens, re-encodes every held
    /// reference word, retraces foreign roots, prunes dead token and
    /// property entries, clears dead weak entries, and runs dead-target
    /// finalizers in epoch order.
    // CEP:WHAT Collects with full root-set contribution and reconciliation.
    // CEP:WHY Invariants 4 and 5: rooting totality across every holding
    //        structure, and token identity stable across evacuation.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid held references;
    //        KIND_OUT_OF_MEMORY mapped from the collector.
    // CEP:ASSUMES The caller passes its live frame references in
    //        extra_roots (interpreter frame maps); the collector is a
    //        fresh vortex_runtime Collector sized for the arena.
    // CEP:COST O(|root set| + |tokens| + |states|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a19
    pub fn collect(
        &self,
        collector: &mut Collector,
        extra_roots: &mut [VomRef],
        young: bool,
    ) -> VomResult<CollectionReceipt> {
        let mut slots: Vec<RootSlot> = Vec::new();
        let mut raws: Vec<u64> = Vec::new();
        let push_root = |slots: &mut Vec<RootSlot>,
                         raws: &mut Vec<u64>,
                         slot: RootSlot,
                         r: VomRef|
         -> VomResult<()> {
            let off = self.offset_of(r)?;
            slots.push(slot);
            raws.push(off);
            Ok(())
        };
        for (i, r) in extra_roots.iter().enumerate() {
            push_root(&mut slots, &mut raws, RootSlot::Caller(i), *r)?;
        }
        let mut scopes: Vec<(u32, Vec<VomRef>)> = self
            .scope_roots
            .borrow()
            .iter()
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        scopes.sort_by_key(|(k, _)| *k);
        for (scope, refs) in scopes {
            for (i, r) in refs.iter().enumerate() {
                push_root(
                    &mut slots,
                    &mut raws,
                    RootSlot::ScopeRoot { scope, idx: i },
                    *r,
                )?;
            }
        }
        if let Some(n) = *self.none_obj.borrow() {
            push_root(&mut slots, &mut raws, RootSlot::NoneObj, n)?;
        }
        let small: Vec<Option<VomRef>> = self.small_ints.borrow().clone();
        for (i, s) in small.iter().enumerate() {
            if let Some(r) = s {
                push_root(&mut slots, &mut raws, RootSlot::SmallInt(i), *r)?;
            }
        }
        let cell_ids = self.exposure.borrow().cell_ids();
        for cell in cell_ids {
            let off = self
                .exposure
                .borrow()
                .cell(cell)
                .map(|c| c.offset)
                .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))?;
            slots.push(RootSlot::ExposureCell(cell));
            raws.push(off);
        }
        let foreign_offsets = self.foreign.borrow_mut().collect_offsets();
        for off in foreign_offsets {
            slots.push(RootSlot::Foreign);
            raws.push(off);
        }
        let protos: Vec<(usize, VomRef)> = self
            .shapes
            .borrow()
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.proto_obj.map(|r| (i, r)))
            .collect();
        for (i, r) in protos {
            push_root(&mut slots, &mut raws, RootSlot::ShapeProto(i), r)?;
        }
        let tokens = self.props.borrow().tokens();
        for token in tokens {
            let state = self.props.borrow().entry(token).cloned();
            let Some(state) = state else { continue };
            for (i, (k, v)) in state.py_attrs.iter().enumerate() {
                if let PyKey::Ref(r) = k {
                    push_root(
                        &mut slots,
                        &mut raws,
                        RootSlot::PyAttrKey { token, idx: i },
                        *r,
                    )?;
                }
                if v.as_heap_ref().is_some() {
                    push_root(
                        &mut slots,
                        &mut raws,
                        RootSlot::PyAttrVal { token, idx: i },
                        *v,
                    )?;
                }
            }
            for (i, (k, v)) in state.js_props.iter().enumerate() {
                if let JsKey::Str(r) = k {
                    push_root(
                        &mut slots,
                        &mut raws,
                        RootSlot::JsPropKey { token, idx: i },
                        *r,
                    )?;
                }
                if v.as_heap_ref().is_some() {
                    push_root(
                        &mut slots,
                        &mut raws,
                        RootSlot::JsPropVal { token, idx: i },
                        *v,
                    )?;
                }
            }
            for (i, (k, v)) in state.getattr_fallbacks.iter().enumerate() {
                if let PyKey::Ref(r) = k {
                    push_root(
                        &mut slots,
                        &mut raws,
                        RootSlot::PyFallbackKey { token, idx: i },
                        *r,
                    )?;
                }
                if v.as_heap_ref().is_some() {
                    push_root(
                        &mut slots,
                        &mut raws,
                        RootSlot::PyFallbackVal { token, idx: i },
                        *v,
                    )?;
                }
            }
        }
        let old_raws = raws.clone();
        let result = if young {
            collector.young_collect(&mut self.heap.borrow_mut(), &mut raws)
        } else {
            collector.old_collect(&mut self.heap.borrow_mut(), &mut raws)
        };
        result.map_err(map_trap)?;
        let mut moved_map: HashMap<u64, u64> = HashMap::new();
        let mut moved = 0usize;
        for (i, new) in raws.iter().enumerate() {
            let old = old_raws[i];
            if old != *new {
                moved += 1;
            }
            moved_map.insert(old, *new);
            let new_ref = self.ref_from_offset(*new)?;
            match slots[i] {
                RootSlot::Caller(idx) => extra_roots[idx] = new_ref,
                RootSlot::ScopeRoot { scope, idx } => {
                    if let Some(vec) = self.scope_roots.borrow_mut().get_mut(&scope) {
                        if let Some(slot) = vec.get_mut(idx) {
                            *slot = new_ref;
                        }
                    }
                }
                RootSlot::NoneObj => *self.none_obj.borrow_mut() = Some(new_ref),
                RootSlot::SmallInt(idx) => self.small_ints.borrow_mut()[idx] = Some(new_ref),
                RootSlot::ExposureCell(cell) => {
                    self.exposure.borrow_mut().update_offset(cell, *new)?;
                }
                RootSlot::ShapeProto(idx) => {
                    if let Some(shape) = self.shapes.borrow_mut().get_mut(idx) {
                        shape.proto_obj = Some(new_ref);
                    }
                }
                RootSlot::PyAttrKey { token, idx } => {
                    if let Some(state) = self
                        .props
                        .borrow_mut()
                        .entry_mut(token)
                        .py_attrs
                        .get_mut(idx)
                    {
                        state.0 = PyKey::Ref(new_ref);
                    }
                }
                RootSlot::PyAttrVal { token, idx } => {
                    if let Some(state) = self
                        .props
                        .borrow_mut()
                        .entry_mut(token)
                        .py_attrs
                        .get_mut(idx)
                    {
                        state.1 = new_ref;
                    }
                }
                RootSlot::JsPropKey { token, idx } => {
                    if let Some(state) = self
                        .props
                        .borrow_mut()
                        .entry_mut(token)
                        .js_props
                        .get_mut(idx)
                    {
                        state.0 = JsKey::Str(new_ref);
                    }
                }
                RootSlot::JsPropVal { token, idx } => {
                    if let Some(state) = self
                        .props
                        .borrow_mut()
                        .entry_mut(token)
                        .js_props
                        .get_mut(idx)
                    {
                        state.1 = new_ref;
                    }
                }
                RootSlot::PyFallbackKey { token, idx } => {
                    if let Some(state) = self
                        .props
                        .borrow_mut()
                        .entry_mut(token)
                        .getattr_fallbacks
                        .get_mut(idx)
                    {
                        state.0 = PyKey::Ref(new_ref);
                    }
                }
                RootSlot::PyFallbackVal { token, idx } => {
                    if let Some(state) = self
                        .props
                        .borrow_mut()
                        .entry_mut(token)
                        .getattr_fallbacks
                        .get_mut(idx)
                    {
                        state.1 = new_ref;
                    }
                }
                // Foreign slots update through the trace callback's retrace
                // pass below; the reconciliation hands it the move map.
                RootSlot::Foreign => {
                    // Handed to the retrace pass below.
                }
            }
        }
        self.foreign.borrow_mut().retrace_all(&moved_map);
        let mut rebound = 0usize;
        for (i, old) in old_raws.iter().enumerate() {
            let new = raws[i];
            if old != &new {
                let mut idents = self.idents.borrow_mut();
                if let Some(tok) = idents.token_of(*old) {
                    idents.rebind(tok, new)?;
                    rebound += 1;
                }
            }
        }
        let survivors: HashSet<u64> = raws.iter().copied().collect();
        let pruned = self.idents.borrow_mut().prune_dead(&survivors);
        let survivor_map: HashMap<u64, u64> = survivors.iter().map(|o| (*o, *o)).collect();
        let lookup = |t: u64| -> Option<u64> { self.idents.borrow().offset_of_word(t) };
        self.props.borrow_mut().prune(&survivor_map, &lookup);
        let mut weak_cleared = 0usize;
        for entry in self.weak.borrow_mut().iter_mut() {
            if !entry.cleared
                && self
                    .idents
                    .borrow()
                    .offset_of_word(entry.token.bits())
                    .is_none()
            {
                entry.cleared = true;
                weak_cleared += 1;
            }
        }
        self.finalizers.borrow_mut().reconcile(&moved_map);
        let run = self.finalizers.borrow_mut().run_dead(&survivors);
        // The old TLAB points into a released region; the next allocation
        // refills from live space.
        *self.tlab.borrow_mut() = None;
        self.stats.borrow_mut().collections += 1;
        Ok(CollectionReceipt {
            moved,
            tokens_rebound: rebound,
            tokens_pruned: pruned,
            weak_cleared,
            finalizers_run: run.iter().map(|r| r.id).collect(),
            young,
        })
    }
}
