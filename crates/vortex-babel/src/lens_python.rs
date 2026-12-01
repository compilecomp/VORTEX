// CEP:FILE crates/vortex-babel/src/lens_python.rs
// CEP:WHAT The Python lens: PyKey key space, boxed integers with the
//        small-int cache, dict and list views over the token-keyed
//        property map with version-counter iteration protection, the
//        getattr fallback gated by LANG_FLAG_HAS_GETATTR, and WTF-8 str
//        views over the canonical string objects.
// CEP:WHY Design 6.4 Python lens column: everything-is-object (ints boxed,
//        small-int cache), dict/list views, __getattr__ fallback through
//        the property-map protocol, and per-lens key stores (Python dict
//        keys are arbitrary objects, separate from JS keys).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed VomError: KIND_ITERATION_CHANGED when a container
//        changed size during iteration, KIND_KEY_MISSING without a
//        fallback, KIND_BAD_REFERENCE for invalid words, KIND_FROZEN_WRITE
//        for writes to frozen descriptors, KIND_OUT_OF_MEMORY for
//        allocation exhaustion.
// CEP:ASSUMES The __getattr__ user-code invocation is modeled by
//        pre-registered fallback results in ObjState.getattr_fallbacks
//        (the deterministic model cannot execute Python); list elements
//        are stored in the attribute store under Int keys; CPython
//        refcount observables are documented divergences (design 6.4).
// CEP:COST Fast paths O(1) (cache hit, store hit); attribute scans O(|attrs|).
// CEP:EVIDENCE cargo test -p vortex-babel
//! Python lens (design 6.4): boxed ints, container views, getattr.

use crate::error::{
    VomError, VomResult, KIND_BAD_REFERENCE, KIND_FROZEN_WRITE, KIND_ITERATION_CHANGED,
    KIND_KEY_MISSING, KIND_OUT_OF_MEMORY,
};
use crate::vom::{LangId, ObjKind, Vom, VomRef, VomValue, LANG_FLAG_HAS_GETATTR};
use vortex_nv1::Value;

/// The range of cached small integers: -5 through 256 (CPython's small-int
/// cache window; identity of these ints is stable by construction).
pub const SMALL_INT_MIN: i64 = -5;
/// Inclusive upper bound of the small-int cache window.
pub const SMALL_INT_MAX: i64 = 256;

/// A Python attribute key: arbitrary objects or integers (design 6.4 key
/// spaces: Python dict keys are arbitrary objects, JS keys are strings and
/// symbols; the stores are separate on the same object).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PyKey {
    /// An integer key compared by value.
    Int(i64),
    /// An object key compared by its reference word (identity observables
    /// resolve through the token plane; the word is re-encoded by the
    /// collection reconciliation, so word equality matches token identity
    /// between reconciliations).
    Ref(VomRef),
}

/// The Python lens over one VOM: attribute access, boxed integers,
/// container views, and iteration with change protection.
pub struct PyLens<'v> {
    vom: &'v Vom,
}

impl<'v> PyLens<'v> {
    /// Binds the Python lens to a VOM.
    // CEP:WHAT Creates the lens handle over the shared VOM.
    // CEP:WHY Lenses are stateless views; all state lives in the VOM side
    //        tables (invariant 1: no header extensions).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn new(vom: &'v Vom) -> PyLens<'v> {
        PyLens { vom }
    }

    /// The identity token of an object reference.
    // CEP:WHAT Resolves the identity token of a reference word.
    // CEP:WHY The property map is keyed by token (design 6.3); every
    //        attribute operation starts from the token plane.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized (lazy token assignment).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn token_of(&self, obj: VomRef) -> VomResult<u64> {
        let off = self.vom.offset_of(obj)?;
        Ok(self.vom.idents.borrow_mut().identity_of(off)?.bits())
    }

    /// The Python integer for `n` (design 6.4: ints are objects). Small
    /// integers (-5..=256) come from the boxed small-int cache, so their
    /// identity is stable across calls; in-range immediates take the NV-1
    /// fast path; values outside the 48-bit window box into an `IntBox`
    /// object (the `Value::from_i64` None path).
    // CEP:WHAT Returns the Python int object or immediate for a value.
    // CEP:WHY Python int is an object; small ints must keep stable
    //        identity, and NV-1 immediates cannot hold 48-bit-exceeding
    //        values, which must box instead of silently truncating.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_OUT_OF_MEMORY on allocation exhaustion;
    //        KIND_BAD_REFERENCE on encode failures.
    // CEP:ASSUMES None.
    // CEP:COST O(1) after the first small-int allocation.
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a22
    pub fn py_int(&self, n: i64) -> VomResult<VomValue> {
        if (SMALL_INT_MIN..=SMALL_INT_MAX).contains(&n) {
            let idx = (n - SMALL_INT_MIN) as usize;
            if let Some(cached) = self.vom.small_ints.borrow()[idx] {
                return Ok(cached);
            }
            let boxed = self.alloc_int_box(n)?;
            self.vom.small_ints.borrow_mut()[idx] = Some(boxed);
            return Ok(boxed);
        }
        if let Some(v) = Value::from_i64(n) {
            return Ok(v);
        }
        self.alloc_int_box(n)
    }

    /// Allocates a boxed Python integer (ObjKind::IntBox) holding `n` in
    /// one payload slot transported as raw bits.
    // CEP:WHAT Boxes an integer into an IntBox object.
    // CEP:WHY Values outside the 48-bit immediate window must not truncate;
    //        boxing preserves the exact i64.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_OUT_OF_MEMORY; KIND_BAD_REFERENCE on encode failure.
    // CEP:ASSUMES The raw payload bits never collide with the NV-1
    //        reserved prefix for any representable i64.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn alloc_int_box(&self, n: i64) -> VomResult<VomRef> {
        let desc = self
            .vom
            .intern_descriptor(LangId::Python, ObjKind::IntBox, 0, 1);
        let payload = Value::transport_f64_bits(n as u64);
        self.vom.alloc_object(desc, &[payload])
    }

    /// The i64 value of a Python int word: immediates decode directly;
    /// references decode through the IntBox payload slot.
    // CEP:WHAT Decodes a Python int word to its exact i64 value.
    // CEP:WHY Round-trip fidelity for the numeric boundary (design 6.4
    //        numeric policy): no silent truncation in either direction.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for non-int words or broken boxes.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn int_value(&self, v: VomValue) -> VomResult<i64> {
        if let Some(n) = v.as_i64() {
            return Ok(n);
        }
        let desc = self.vom.descriptor_of(v)?;
        if desc.kind != ObjKind::IntBox {
            return Err(VomError::core(KIND_BAD_REFERENCE));
        }
        let slot = self.vom.get_field(v, 0)?;
        let bits = slot
            .as_f64_bits()
            .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))?;
        Ok(bits as i64)
    }

    /// Allocates an empty Python dict object (ObjKind::Dict; attributes
    /// live in the token-keyed property map, not in the header).
    // CEP:WHAT Allocates a dict object with an empty attribute store.
    // CEP:WHY Property maps are allocated on demand (design 6.10).
    // CEP:STATUS complete
    // CEP:FAILURE KIND_OUT_OF_MEMORY.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn py_dict(&self) -> VomResult<VomRef> {
        let desc = self
            .vom
            .intern_descriptor(LangId::Python, ObjKind::Dict, 0, 1);
        self.vom.alloc_object(desc, &[])
    }

    /// Allocates an empty Python list object (ObjKind::List; elements are
    /// stored under Int keys in the attribute store).
    // CEP:WHAT Allocates a list object with an empty element store.
    // CEP:WHY The model keeps one token-keyed store per object; list
    //        elements are integer-keyed attributes.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_OUT_OF_MEMORY.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn py_list(&self) -> VomResult<VomRef> {
        let desc = self
            .vom
            .intern_descriptor(LangId::Python, ObjKind::List, 0, 1);
        self.vom.alloc_object(desc, &[])
    }

    /// Stores one attribute or dict entry; a new key bumps the descriptor
    /// version counter (design 6.4: iteration protection through version
    /// counters). Frozen descriptors refuse writes at the lens boundary.
    // CEP:WHAT Writes one attribute entry and bumps the version on growth.
    // CEP:WHY Iterators compare the version counter to detect concurrent
    //        size changes ("dictionary changed size during iteration").
    // CEP:STATUS complete
    // CEP:FAILURE KIND_FROZEN_WRITE on frozen descriptors;
    //        KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES None.
    // CEP:COST O(|attrs|) per scan.
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a23
    pub fn dict_set(&self, d: VomRef, key: PyKey, val: VomValue) -> VomResult<()> {
        let desc = self.vom.descriptor_of(d)?;
        if desc.lang_flags & crate::vom::LANG_FLAG_FROZEN != 0 {
            return Err(VomError::core(KIND_FROZEN_WRITE));
        }
        let token = self.token_of(d)?;
        let mut props = self.vom.props.borrow_mut();
        let state = props.entry_mut(token);
        if let Some(slot) = state.py_attrs.iter_mut().find(|(k, _)| *k == key) {
            slot.1 = val;
        } else {
            state.py_attrs.push((key, val));
            state.version += 1;
        }
        Ok(())
    }

    /// Reads one attribute or dict entry without bumping the version.
    // CEP:WHAT Reads one attribute entry.
    // CEP:WHY Reads must not force allocation of empty state nor disturb
    //        iteration protection.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES None.
    // CEP:COST O(|attrs|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn dict_get(&self, d: VomRef, key: PyKey) -> VomResult<Option<VomValue>> {
        let token = self.token_of(d)?;
        let props = self.vom.props.borrow();
        Ok(props
            .entry(token)
            .and_then(|s| {
                s.py_attrs
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| *v)
            }))
    }

    /// The number of entries in the attribute store (for lists: the number
    /// of Int-keyed elements).
    // CEP:WHAT Reports the store entry count of a container.
    // CEP:WHY len() semantics per container kind.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES None.
    // CEP:COST O(|attrs|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn container_len(&self, d: VomRef) -> VomResult<usize> {
        let desc = self.vom.descriptor_of(d)?;
        let token = self.token_of(d)?;
        let props = self.vom.props.borrow();
        Ok(props
            .entry(token)
            .map(|s| {
                if desc.kind == ObjKind::List {
                    s.py_attrs.iter().filter(|(k, _)| matches!(k, PyKey::Int(_))).count()
                } else {
                    s.py_attrs.len()
                }
            })
            .unwrap_or(0))
    }

    /// Appends one list element under the next Int key; bumps the version.
    // CEP:WHAT Appends a list element.
    // CEP:WHY List growth must be visible to live iterators through the
    //        version counter.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_FROZEN_WRITE on frozen descriptors;
    //        KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES Elements are appended, never spliced; the next index is
    //        the count of existing Int keys.
    // CEP:COST O(|elements|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn list_push(&self, l: VomRef, val: VomValue) -> VomResult<()> {
        let idx = self.container_len(l)? as i64;
        self.dict_set(l, PyKey::Int(idx), val)
    }

    /// Reads one list element by index.
    // CEP:WHAT Reads a list element by integer index.
    // CEP:WHY Lens fidelity: list indexing observes the stored order.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid words;
    //        KIND_KEY_MISSING for out-of-range indexes.
    // CEP:ASSUMES None.
    // CEP:COST O(|elements|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn list_get(&self, l: VomRef, idx: i64) -> VomResult<VomValue> {
        self.dict_get(l, PyKey::Int(idx))?
            .ok_or_else(|| VomError::core(KIND_KEY_MISSING))
    }

    /// Opens an iteration over the attribute store: snapshots the entries
    /// and the current version counter; `next` raises
    /// KIND_ITERATION_CHANGED when a later write grew the container.
    // CEP:WHAT Opens a version-guarded container iteration.
    // CEP:WHY Design 6.4: dict iteration protection uses descriptor
    //        version counters against cross-language concurrent mutation.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES None.
    // CEP:COST O(|attrs|) snapshot.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn iter_open(&self, d: VomRef) -> VomResult<PyIter> {
        let token = self.token_of(d)?;
        let props = self.vom.props.borrow();
        let (snapshot, version) = props
            .entry(token)
            .map(|s| (s.py_attrs.clone(), s.version))
            .unwrap_or((Vec::new(), 0));
        Ok(PyIter {
            token,
            snapshot,
            version,
            pos: 0,
        })
    }

    /// Registers the modeled result of the `__getattr__` fallback for one
    /// key (the deterministic stand-in for user-code invocation).
    // CEP:WHAT Registers a getattr fallback result.
    // CEP:WHY Design 6.4: the fallback column is property-map protocol
    //        plus user code; the model records the user-code outcome.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES The registration replaces any prior result for the key.
    // CEP:COST O(|fallbacks|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn register_getattr_fallback(&self, obj: VomRef, key: PyKey, val: VomValue) -> VomResult<()> {
        let token = self.token_of(obj)?;
        let mut props = self.vom.props.borrow_mut();
        let state = props.entry_mut(token);
        if let Some(slot) = state
            .getattr_fallbacks
            .iter_mut()
            .find(|(k, _)| *k == key)
        {
            slot.1 = val;
        } else {
            state.getattr_fallbacks.push((key, val));
        }
        Ok(())
    }

    /// Python attribute read: the fast path scans `py_attrs`; a miss on a
    /// descriptor carrying LANG_FLAG_HAS_GETATTR consults the modeled
    /// fallback results; anything else raises KIND_KEY_MISSING.
    // CEP:WHAT Reads an attribute with the getattr fallback path.
    // CEP:WHY Design 6.4: the getattr fallback is gated by the descriptor
    //        flag so objects without the hook never pay for it.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_KEY_MISSING when the fast path misses and no
    //        gated fallback applies; KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES None.
    // CEP:COST O(|attrs| + |fallbacks|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a25
    pub fn getattr(&self, obj: VomRef, key: PyKey) -> VomResult<VomValue> {
        let token = self.token_of(obj)?;
        if let Some(v) = self
            .vom
            .props
            .borrow()
            .entry(token)
            .and_then(|s| s.py_attrs.iter().find(|(k, _)| *k == key).map(|(_, v)| *v))
        {
            return Ok(v);
        }
        let desc = self.vom.descriptor_of(obj)?;
        if desc.lang_flags & LANG_FLAG_HAS_GETATTR != 0 {
            if let Some(v) = self
                .vom
                .props
                .borrow()
                .entry(token)
                .and_then(|s| {
                    s.getattr_fallbacks
                        .iter()
                        .find(|(k, _)| *k == key)
                        .map(|(_, v)| *v)
                })
            {
                return Ok(v);
            }
        }
        Err(VomError::core(KIND_KEY_MISSING))
    }

    /// Allocates a Python str object from UTF-16 units (WTF-8 canonical
    /// storage shared with the JS lens).
    // CEP:WHAT Allocates a canonical string object.
    // CEP:WHY Python str and JS string read the same canonical bytes
    //        (design 6.3 strings section).
    // CEP:STATUS complete
    // CEP:FAILURE KIND_OUT_OF_MEMORY.
    // CEP:ASSUMES None.
    // CEP:COST O(units).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn py_str(&self, units: &[u16]) -> VomResult<VomRef> {
        self.vom.alloc_string(units)
    }

    /// Decodes a str object back to UTF-16 units through the canonical
    /// WTF-8 bytes.
    // CEP:WHAT Decodes a str object to UTF-16 units.
    // CEP:WHY Round-trip fidelity including lone surrogates (revision
    //        note 6: UTF-8-only canonicalization was rejected).
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for non-string words.
    // CEP:ASSUMES None.
    // CEP:COST O(bytes).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn str_units(&self, s: VomRef) -> VomResult<Vec<u16>> {
        let (bytes, _) = self.vom.string_bytes(s)?;
        crate::strings::wtf8_to_utf16(&bytes).ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))
    }
}

/// A version-guarded iterator over a container's attribute store. The
/// snapshot is taken at open; `next` refuses to yield once the container's
/// version counter moved past the snapshot version.
pub struct PyIter {
    token: u64,
    snapshot: Vec<(PyKey, VomValue)>,
    version: u64,
    pos: usize,
}

impl PyIter {
    /// Yields the next snapshot entry, or None at the end; raises
    /// KIND_ITERATION_CHANGED when the container changed size after open.
    // CEP:WHAT Yields one iterator step with change protection.
    // CEP:WHY Design 6.4: cross-language concurrent mutation must raise
    //        instead of skipping or repeating entries silently.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_ITERATION_CHANGED when the live version counter
    //        differs from the snapshot version.
    // CEP:ASSUMES Single-threaded deterministic model; the version check
    //        models the concurrent-mutation detection point.
    // CEP:COST O(1) per step.
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a24
    pub fn next(&mut self, vom: &Vom) -> VomResult<Option<(PyKey, VomValue)>> {
        let live = vom
            .props
            .borrow()
            .entry(self.token)
            .map(|s| s.version)
            .ok_or_else(|| VomError::core(KIND_ITERATION_CHANGED))?;
        if live != self.version {
            return Err(VomError::core(KIND_ITERATION_CHANGED));
        }
        let item = self.snapshot.get(self.pos).copied();
        if item.is_some() {
            self.pos += 1;
        }
        Ok(item)
    }

    /// The snapshot size (iteration length at open).
    // CEP:WHAT Reports the snapshot length.
    // CEP:WHY Tests assert the iteration length against the open size.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn len(&self) -> usize {
        self.snapshot.len()
    }

    /// Whether the snapshot is empty.
    // CEP:WHAT Reports snapshot emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn is_empty(&self) -> bool {
        self.snapshot.is_empty()
    }
}
