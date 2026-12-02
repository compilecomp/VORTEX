// CEP:FILE crates/vortex-babel/src/lens_js.rs
// CEP:WHAT The JavaScript lens: JsKey key space, shape descriptors with
//        transitions and prototype links, inline caches keyed by access
//        site, the SMI numeric rule (true int32 only, -0 stays double),
//        and the bounded prototype-chain fallback.
// CEP:WHY Design 6.4 JS lens column: numbers are f64 with an int32 SMI
//        fast path (-0 excluded, per the numeric boundary policy),
//        prototype chains run through shape descriptors with IC-served
//        fast paths, and fallback exhaustion raises the language's
//        TypeError-class VOM error.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed VomError: KIND_JS_TYPE_ERROR on prototype-chain
//        exhaustion beyond proto_depth_bound, KIND_FROZEN_WRITE for
//        writes to frozen descriptors, KIND_BAD_REFERENCE for invalid
//        words, KIND_OUT_OF_MEMORY for allocation exhaustion.
// CEP:ASSUMES Property values live in the token-keyed property map
//        (design 6.3: JS expando properties are property-map state);
//        shape slots index the property map order; the canonical-NaN
//        boundary policy is delegated to the NV-1 value layer.
// CEP:COST IC hits O(1); shape-chain walk O(depth); proto walk bounded by
//        config.proto_depth_bound; shape interning O(|shapes|).
// CEP:EVIDENCE cargo test -p vortex-babel
//! JavaScript lens (design 6.4): shapes, ICs, SMI rule, proto chains.

use crate::error::{
    VomError, VomResult, KIND_BAD_REFERENCE, KIND_FROZEN_WRITE, KIND_JS_TYPE_ERROR,
};
use crate::vom::{BabelConfig, LangId, ObjKind, Vom, VomRef, VomValue};
use vortex_nv1::Value;

/// A JS property key: a string object reference or a symbol id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JsKey {
    /// A string key (reference to a string object).
    Str(VomRef),
    /// A symbol key.
    Sym(u32),
}

/// A JS shape id. Ids are dense indices into the VOM shape table; id 0 is
/// the empty root shape. Constructed only by the shape table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ShapeId(u32);

impl ShapeId {
    /// The raw shape id word.
    // CEP:WHAT Returns the raw shape id.
    // CEP:WHY Side tables and caches store shape ids as plain words.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn bits(self) -> u32 {
        self.0
    }
}

/// One interned shape descriptor: the transition that produced it, the
/// property-map slot the key occupies, and the prototype link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    /// The shape's own id.
    pub id: ShapeId,
    /// The transition parent (None for the root shape).
    pub parent: Option<ShapeId>,
    /// The property key added by this transition (None for the root shape
    /// and for pure prototype-carrying derivations).
    pub key: Option<JsKey>,
    /// The property-map slot the key occupies (property insertion order).
    pub slot: usize,
    /// The prototype object link for the prototype chain walk.
    pub proto_obj: Option<VomRef>,
    /// Transition depth from the root shape.
    pub depth: usize,
}

/// One inline cache entry for a property-access site: the shape and slot
/// pair the site last resolved, with hit and miss counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineCache {
    /// The object shape the cache is valid for.
    pub shape: ShapeId,
    /// The cached key.
    pub key: JsKey,
    /// The property-map slot for the key under that shape.
    pub slot: usize,
    /// Fast-path hits observed at the site.
    pub hits: u64,
    /// Slow-path resolutions observed at the site.
    pub misses: u64,
}

/// The JavaScript lens over one VOM: shape transitions, inline caches,
/// prototype chains, and the numeric tag rules.
pub struct JsLens<'v> {
    vom: &'v Vom,
}

impl<'v> JsLens<'v> {
    /// Binds the JS lens to a VOM.
    // CEP:WHAT Creates the lens handle over the shared VOM.
    // CEP:WHY Lenses are stateless views; shape and IC state live in the
    //        VOM side tables (invariant 1).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn new(vom: &'v Vom) -> JsLens<'v> {
        JsLens { vom }
    }

    /// The identity token of an object reference.
    // CEP:WHAT Resolves the identity token of a reference word.
    // CEP:WHY The property map and shape state are keyed by token.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES None.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn token_of(&self, obj: VomRef) -> VomResult<u64> {
        let off = self.vom.offset_of(obj)?;
        Ok(self.vom.idents.borrow_mut().identity_of(off)?.bits())
    }

    /// The current shape of an object (root shape default).
    // CEP:WHAT Reads the object's current shape id.
    // CEP:WHY IC validation and transitions start from the live shape.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn shape_of(&self, obj: VomRef) -> VomResult<ShapeId> {
        let token = self.token_of(obj)?;
        Ok(self
            .vom
            .props
            .borrow()
            .entry(token)
            .map(|s| s.js_shape)
            .unwrap_or_default())
    }

    /// Interns a shape transition: reuses an existing sibling transition
    /// with the same parent and key; pure prototype derivations always
    /// allocate a fresh shape carrying the prototype link.
    // CEP:WHAT Interns or reuses a shape transition.
    // CEP:WHY Standard IC machinery: shape reuse keeps monomorphic sites
    //        monomorphic across structurally identical objects.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE when the parent id is unknown.
    // CEP:ASSUMES None.
    // CEP:COST O(|shapes|) per lookup of the sibling set.
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a27
    pub fn define_shape(
        &self,
        parent: ShapeId,
        key: Option<JsKey>,
        proto: Option<VomRef>,
    ) -> VomResult<ShapeId> {
        let mut shapes = self.vom.shapes.borrow_mut();
        if parent.bits() as usize >= shapes.len() {
            return Err(VomError::core(KIND_BAD_REFERENCE));
        }
        if let Some(k) = key {
            if let Some(existing) = shapes
                .iter()
                .find(|s| s.parent == Some(parent) && s.key == Some(k) && s.proto_obj.is_none())
            {
                return Ok(existing.id);
            }
        }
        let pdepth = shapes[parent.bits() as usize].depth;
        let id = ShapeId(shapes.len() as u32);
        // The key occupies the next property-map position after the
        // parent's accumulated keyed depth; keyless prototype derivations
        // reserve the same position without consuming it.
        let slot = pdepth;
        shapes.push(Shape {
            id,
            parent: Some(parent),
            key,
            slot,
            proto_obj: proto,
            depth: pdepth + 1,
        });
        Ok(id)
    }

    /// The shape record for an id (read-only lookup).
    // CEP:WHAT Returns the shape record for an id.
    // CEP:WHY Lens callers and tests inspect transition metadata.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for unknown ids.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn shape(&self, id: ShapeId) -> VomResult<Shape> {
        let shapes = self.vom.shapes.borrow();
        shapes
            .get(id.bits() as usize)
            .copied()
            .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))
    }

    /// Allocates a JS object, optionally with a prototype object; the
    /// object's initial shape carries the prototype link.
    // CEP:WHAT Allocates a JS object with an optional prototype.
    // CEP:WHY Prototype chains are shape-carried (design 6.4 JS row).
    // CEP:STATUS complete
    // CEP:FAILURE KIND_OUT_OF_MEMORY; KIND_BAD_REFERENCE on shape or
    //        reference failures.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn js_object(&self, proto: Option<VomRef>) -> VomResult<VomRef> {
        let desc = self
            .vom
            .intern_descriptor(LangId::JavaScript, ObjKind::Plain, 0, 1);
        let obj = self.vom.alloc_object(desc, &[])?;
        let mut shapes = self.vom.shapes.borrow_mut();
        if shapes.is_empty() {
            shapes.push(Shape {
                id: ShapeId(0),
                parent: None,
                key: None,
                slot: 0,
                proto_obj: None,
                depth: 0,
            });
        }
        let parent = ShapeId(0);
        let id = ShapeId(shapes.len() as u32);
        let depth = shapes[parent.bits() as usize].depth;
        shapes.push(Shape {
            id,
            parent: Some(parent),
            key: None,
            slot: depth,
            proto_obj: proto,
            depth: depth + 1,
        });
        let token = self.token_of(obj)?;
        self.vom.props.borrow_mut().entry_mut(token).js_shape = id;
        Ok(obj)
    }

    /// The SMI-tagged NV-1 number for a JS double (design 6.4 numeric
    /// boundary policy): true int32 values take the immediate path,
    /// negative zero always stays a double so `Object.is(v, -0)` and
    /// `1/v` hold across round trips, and everything else is a float
    /// word.
    // CEP:WHAT Tags a JS number under the SMI rule.
    // CEP:WHY -0 collapsing to SMI would break Object.is and 1/v;
    //        non-int32 values must stay doubles.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; every f64 has an encoding.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a30
    pub fn js_number(&self, x: f64) -> VomValue {
        if x == 0.0 {
            if x.is_sign_negative() {
                return Value::from_f64(x);
            }
            return Value::from_i64(0).unwrap_or_else(Value::undefined);
        }
        if x.fract() == 0.0 && (i32::MIN as f64..=i32::MAX as f64).contains(&x) {
            if let Some(v) = Value::from_i64(x as i64) {
                return v;
            }
        }
        Value::from_f64(x)
    }

    /// The i64-to-JS-number conversion: int32-range values take the SMI
    /// immediate; larger integral values become doubles (explicit
    /// conversions above 2^53 are UGB InteropRules functions, never
    /// silent boundary coercion).
    // CEP:WHAT Converts an i64 to a JS number value.
    // CEP:WHY JS numbers are f64 with the int32 SMI fast path only.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn js_int(&self, n: i64) -> VomValue {
        if (i32::MIN as i64..=i32::MAX as i64).contains(&n) {
            return Value::from_i64(n).unwrap_or_else(Value::undefined);
        }
        Value::from_f64(n as f64)
    }

    /// The SMI value of a number word: Some(n) only for true int32
    /// immediates; doubles (including -0 encoded as a double) return None.
    // CEP:WHAT Decodes the SMI tag of a number word.
    // CEP:WHY The tag decision is observable (Object.is, 1/v); the lens
    //        must expose which path a value took.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; non-numbers return None.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn number_smi(v: VomValue) -> Option<i64> {
        let n = v.as_i64()?;
        if (i32::MIN as i64..=i32::MAX as i64).contains(&n) {
            Some(n)
        } else {
            None
        }
    }

    /// The f64 value of a number word: doubles decode from bits, SMI
    /// immediates widen exactly.
    // CEP:WHAT Decodes a number word as f64.
    // CEP:WHY Round-trip checks compare numeric values across the tag.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; non-numbers return None.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn number_f64(v: VomValue) -> Option<f64> {
        if let Some(bits) = v.as_f64_bits() {
            return Some(f64::from_bits(bits));
        }
        v.as_i64().map(|n| n as f64)
    }

    /// Property read: IC fast path, then the shape transition chain, then
    /// the property-map scan, then the prototype chain bounded by
    /// `proto_depth_bound`; exhaustion raises KIND_JS_TYPE_ERROR, a
    /// genuinely absent key returns the JS undefined immediate.
    // CEP:WHAT Reads a property through IC, shape chain, and prototypes.
    // CEP:WHY Design 6.4 JS row: fast paths are IC-served; the fallback
    //        is correct and slower; exhaustion is a language TypeError.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_JS_TYPE_ERROR when the prototype chain exceeds the
    //        configured depth bound; KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES None.
    // CEP:COST IC hit O(1); otherwise O(depth * |props|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a28
    pub fn get_prop(&self, obj: VomRef, site: u32, key: JsKey) -> VomResult<VomValue> {
        let bound = self.vom.config.proto_depth_bound;
        let mut cur = obj;
        let mut hops = 0usize;
        loop {
            let token = self.token_of(cur)?;
            let shape_id = self
                .vom
                .props
                .borrow()
                .entry(token)
                .map(|s| s.js_shape)
                .unwrap_or_default();
            // IC fast path: valid only when the shape matches and the
            // cached slot still holds the key.
            let cached = self.vom.ics.borrow().get(&site).copied();
            if let Some(ic) = cached {
                if ic.shape == shape_id && ic.key == key {
                    let hit = self.read_slot_keyed(token, ic.slot, key)?;
                    if let Some(v) = hit {
                        self.vom
                            .ics
                            .borrow_mut()
                            .entry(site)
                            .and_modify(|c| c.hits += 1);
                        return Ok(v);
                    }
                }
            }
            // Shape transition chain: the key's slot follows from the
            // shape ancestry without scanning the store.
            if let Some(v) = self.lookup_shape_chain(shape_id, token, key)? {
                let mut ics = self.vom.ics.borrow_mut();
                let ic = ics.entry(site).or_insert(InlineCache {
                    shape: shape_id,
                    key,
                    slot: usize::MAX,
                    hits: 0,
                    misses: 0,
                });
                ic.misses += 1;
                ic.shape = shape_id;
                ic.key = key;
                ic.slot = self
                    .slot_of_shape_chain(shape_id, key)?
                    .unwrap_or(usize::MAX);
                return Ok(v);
            }
            // Property-map scan fallback.
            if let Some(v) = self.scan_props(token, key)? {
                let mut ics = self.vom.ics.borrow_mut();
                let ic = ics.entry(site).or_insert(InlineCache {
                    shape: shape_id,
                    key,
                    slot: usize::MAX,
                    hits: 0,
                    misses: 0,
                });
                ic.misses += 1;
                ic.shape = shape_id;
                ic.key = key;
                ic.slot = usize::MAX;
                return Ok(v);
            }
            // Prototype chain walk, bounded by configuration.
            let proto = self.shape(shape_id)?.proto_obj;
            match proto {
                Some(next) => {
                    hops += 1;
                    if hops > bound {
                        return Err(VomError::core(KIND_JS_TYPE_ERROR));
                    }
                    cur = next;
                }
                None => return Ok(Value::undefined()),
            }
        }
    }

    /// Property write: frozen descriptors refuse at the lens boundary; an
    /// existing key overwrites in place; a new key performs the shape
    /// transition (which invalidates matching ICs by shape change) and
    /// appends to the property map.
    // CEP:WHAT Writes a property with shape transition on growth.
    // CEP:WHY Design 6.4 JS row: prototype mutation and property growth
    //        take IC invalidation plus shape transition.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_FROZEN_WRITE on frozen descriptors;
    //        KIND_BAD_REFERENCE for invalid words.
    // CEP:ASSUMES None.
    // CEP:COST O(|props|) scan; transition O(|shapes|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a29
    pub fn set_prop(&self, obj: VomRef, key: JsKey, val: VomValue) -> VomResult<()> {
        let desc = self.vom.descriptor_of(obj)?;
        if desc.lang_flags & crate::vom::LANG_FLAG_FROZEN != 0 {
            return Err(VomError::core(KIND_FROZEN_WRITE));
        }
        let token = self.token_of(obj)?;
        {
            let mut props = self.vom.props.borrow_mut();
            let state = props.entry_mut(token);
            if let Some(slot) = state.js_props.iter_mut().find(|(k, _)| *k == key) {
                slot.1 = val;
                return Ok(());
            }
        }
        let cur = self
            .vom
            .props
            .borrow()
            .entry(token)
            .map(|s| s.js_shape)
            .unwrap_or_default();
        {
            let mut shapes = self.vom.shapes.borrow_mut();
            if shapes.is_empty() {
                shapes.push(Shape {
                    id: ShapeId(0),
                    parent: None,
                    key: None,
                    slot: 0,
                    proto_obj: None,
                    depth: 0,
                });
            }
        }
        let next_id = cur;
        let id = self.define_shape(next_id, Some(key), None)?;
        let mut props = self.vom.props.borrow_mut();
        let state = props.entry_mut(token);
        state.js_shape = id;
        state.js_props.push((key, val));
        Ok(())
    }

    /// Reads the property-map slot `idx` and verifies it still holds
    /// `key`; returns None for a stale cache entry.
    // CEP:WHAT Reads one keyed property slot with verification.
    // CEP:WHY IC entries must never return a value for the wrong key
    //        after store mutations.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid tokens.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn read_slot_keyed(&self, token: u64, idx: usize, key: JsKey) -> VomResult<Option<VomValue>> {
        let props = self.vom.props.borrow();
        Ok(props
            .entry(token)
            .and_then(|s| s.js_props.get(idx))
            .filter(|(k, _)| *k == key)
            .map(|(_, v)| *v))
    }

    /// Walks the shape transition chain from `shape` looking for `key`,
    /// reading the verified slot when found.
    // CEP:WHAT Resolves a key through the shape ancestry.
    // CEP:WHY The shape chain is the structural fast path before the
    //        property-map scan fallback.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for unknown shape ids.
    // CEP:ASSUMES None.
    // CEP:COST O(depth).
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn lookup_shape_chain(
        &self,
        shape: ShapeId,
        token: u64,
        key: JsKey,
    ) -> VomResult<Option<VomValue>> {
        let mut cur = Some(shape);
        while let Some(id) = cur {
            let s = self.shape(id)?;
            if s.key == Some(key) {
                return self.read_slot_keyed(token, s.slot, key);
            }
            cur = s.parent;
        }
        Ok(None)
    }

    /// The slot a key occupies in a shape chain, if any.
    // CEP:WHAT Resolves the slot index for a key under a shape.
    // CEP:WHY IC entries record the slot for O(1) later hits.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for unknown shape ids.
    // CEP:ASSUMES None.
    // CEP:COST O(depth).
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn slot_of_shape_chain(&self, shape: ShapeId, key: JsKey) -> VomResult<Option<usize>> {
        let mut cur = Some(shape);
        while let Some(id) = cur {
            let s = self.shape(id)?;
            if s.key == Some(key) {
                return Ok(Some(s.slot));
            }
            cur = s.parent;
        }
        Ok(None)
    }

    /// Linear scan of the object's property map for the key.
    // CEP:WHAT Scans the property map for a key.
    // CEP:WHY Correct-slower fallback for shapes that do not carry the
    //        key (design 6.4 fallback column).
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for invalid tokens.
    // CEP:ASSUMES None.
    // CEP:COST O(|props|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn scan_props(&self, token: u64, key: JsKey) -> VomResult<Option<VomValue>> {
        let props = self.vom.props.borrow();
        Ok(props
            .entry(token)
            .and_then(|s| s.js_props.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)))
    }

    /// The configured prototype depth bound (exposed for tests and
    /// diagnostics).
    // CEP:WHAT Reports the configured proto depth bound.
    // CEP:WHY Tests need the bound to construct exhaustion cases.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn proto_bound(&self) -> usize {
        self.vom.config.proto_depth_bound
    }

    /// The default Babel configuration this lens assumes for bounds.
    // CEP:WHAT Returns the model default configuration.
    // CEP:WHY Callers that build a VOM from defaults share one source.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn default_config() -> BabelConfig {
        BabelConfig::default()
    }
}
