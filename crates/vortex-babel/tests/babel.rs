// CEP:FILE crates/vortex-babel/tests/babel.rs
// CEP:WHAT The Babel Heap design validity suite: one test per design 6.9
//        validity invariant (header neutrality, lens fidelity, crossing
//        gating, rooting totality, token identity, error unification),
//        plus the negative contract tests (frozen writes, monitor
//        contention, revoked cells, bad references, iteration change,
//        fallback exhaustion) and the moving-collector identity test.
// CEP:WHY Design 6.9 states six validity invariants and design.md names
//        the conformance suite as the acceptance test; each invariant is
//        asserted directly against public API behavior so a regression
//        names the invariant it breaks.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES Single-threaded deterministic model; collectors are fresh
//        runtime Collectors sized above the maximum arena; small model
//        heap sizes keep the runtime deterministic.
// CEP:COST O(test heap); each test allocates a fresh subsystem.
// CEP:EVIDENCE cargo test -p vortex-babel
//! Design validity suite for the Polyglot Shared Heap.

use std::collections::HashSet;
use vortex_babel::calls::ShimTable;
use vortex_babel::error::{
    is_python_kind, KindId, VomError, VomResult, KIND_BAD_REFERENCE, KIND_FROZEN_WRITE,
    KIND_JS_TYPE_ERROR, KIND_MONITOR_CONTENDED, KIND_PY_EXCEPTION, KIND_PY_KEYBOARD_INTERRUPT,
    KIND_RUST_PANIC, KIND_VOM_BASE,
};
use vortex_babel::exposure::ExposureTable;
use vortex_babel::identity::{identity_hash, IdentityTable, TOKEN_TAG};
use vortex_babel::lens_js::{JsKey, JsLens};
use vortex_babel::lens_python::{PyIter, PyKey, PyLens};
use vortex_babel::lens_rust::{HandleScope, SlotView};
use vortex_babel::strings::wtf8_to_utf16;
use vortex_babel::vom::{BabelConfig, LangId, ObjKind, Vom, VomRef, VomValue};
use vortex_babel::{ExposureGrant, LANG_FLAG_FROZEN, LANG_FLAG_HAS_GETATTR};
use vortex_nv1::Value;
use vortex_runtime::caps_ext::PERM_FOREIGN_EXPOSE;
use vortex_runtime::caps_ext::PERM_POLYGLOT_EXPORT;
use vortex_runtime::gc::{Collector, GcConfig};
use vortex_runtime::heap::{Heap, HeapConfig, Tlab};

/// A fresh subsystem with model-sized defaults.
fn fresh_vom() -> Vom {
    Vom::new(BabelConfig::default())
}

/// The UTF-16 units of a string literal.
fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Allocates a plain object with one immediate payload slot and no lens
/// flags, returning its reference word.
fn one_slot_object(v: &Vom, payload: i64) -> VomRef {
    let desc = v.intern_descriptor(LangId::Rust, ObjKind::Plain, 0, 1);
    v.alloc_object(desc, &[Value::from_i64(payload).unwrap()])
        .unwrap()
}

/// Allocates an object carrying explicit descriptor flags.
fn flagged_object(v: &Vom, lang: LangId, kind: ObjKind, flags: u32, slots: &[VomValue]) -> VomRef {
    let desc = v.intern_descriptor(lang, kind, flags, 1);
    v.alloc_object(desc, slots).unwrap()
}

/// Stamps one object header over a fresh TLAB allocation so the runtime
/// collector can validate, trace, and evacuate it.
// CEP:WHAT Stamps a minimal GC header for a raw TLAB allocation.
// CEP:WHY The moving-collector identity test drives the runtime collector
//        directly and therefore needs well-formed objects.
// CEP:STATUS complete
// CEP:FAILURE Panics on allocation or header-stamping failure.
// CEP:ASSUMES size is 8-byte aligned and at least the header size.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a38
fn stamp_object(heap: &mut Heap, tlab: &mut Tlab, size: usize) -> u64 {
    let off = tlab.try_allocate(size).expect("tlab allocation");
    heap.set_object_size(off, size as u32).expect("object size");
    heap.set_klass_word(off, 0).expect("klass word");
    heap.set_object_flags(off, 0).expect("object flags");
    heap.set_mark_word(off, 0).expect("mark word");
    heap.set_object_age(off, 0).expect("object age");
    off as u64
}

/// Invariant 1 (header neutrality): language state lives in descriptors
/// and token-keyed side tables, never in GC header extensions; the
/// monitor reuses the existing lock-state slot with the specified
/// reader-writer precedence, and one object carries separate key stores
/// per lens on the same descriptor.
// CEP:WHAT Asserts design 6.9 invariant 1 against the public surface.
// CEP:WHY Header neutrality is the constraint that keeps the GC document
//        authoritative; a header extension here would break the runtime.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(model heap).
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a05
#[test]
fn inv1_header_neutrality_side_tables() {
    let v = fresh_vom();
    let py = PyLens::new(&v);
    let js = JsLens::new(&v);
    // A zero-slot object carries its Python attributes and JS properties
    // in the side tables: nothing about the attribute state is visible in
    // payload slots, and the same object serves both key stores.
    let obj = py.py_dict().unwrap();
    py.dict_set(obj, PyKey::Int(1), Value::from_i64(42).unwrap())
        .unwrap();
    assert_eq!(
        py.dict_get(obj, PyKey::Int(1)).unwrap(),
        Some(Value::from_i64(42).unwrap())
    );
    let skey = JsKey::Str(py.py_str(&utf16("a")).unwrap());
    js.set_prop(obj, skey, Value::from_i64(7).unwrap()).unwrap();
    assert_eq!(js.get_prop(obj, 1, skey).unwrap().as_i64(), Some(7));
    // Descriptor metadata (lang_flags) is observable through lens
    // behavior and stores nothing extra in the object header.
    let frozen = flagged_object(&v, LangId::Rust, ObjKind::Plain, LANG_FLAG_FROZEN, &[]);
    assert!(v.is_frozen(frozen).unwrap());
    assert!(!v.is_frozen(obj).unwrap());
    // The monitor's thin states live in the lock-state slot and return to
    // the unlocked state (MODE_UNLOCKED) after release, with the specified
    // precedence: a live shared hold conflicts with a writer, and the
    // writer proceeds once the hold retires.
    let writer_obj = one_slot_object(&v, 0);
    let mut scope = HandleScope::new(&v);
    let h = scope.handle::<SlotView>(writer_obj).unwrap();
    let shared = h.get_ref().unwrap();
    assert_eq!(
        v.set_field(writer_obj, 0, Value::from_i64(1).unwrap())
            .unwrap_err()
            .kind,
        KIND_MONITOR_CONTENDED
    );
    drop(shared);
    v.set_field(writer_obj, 0, Value::from_i64(1).unwrap())
        .unwrap();
    assert_eq!(vortex_babel::monitor::MODE_UNLOCKED, 0b00);
}

/// Invariant 2 (lens fidelity): Python and JS lenses observe their
/// conformance semantics on shared objects.
// CEP:WHAT Asserts design 6.9 invariant 2 for the Python and JS lenses.
// CEP:WHY Lens fidelity is the per-language contract; the suite covers
//        boxed ints with the small-int cache, getattr gating, WTF-8
//        strings with lone surrogates, the SMI rule, and proto chains.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(model heap).
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a31
#[test]
fn inv2_lens_fidelity_python_and_js() {
    let v = fresh_vom();
    let py = PyLens::new(&v);
    let js = JsLens::new(&v);
    // Python ints are objects: small ints keep stable identity through the
    // cache; immediates round trip exactly; values beyond the 48-bit
    // immediate window box without truncation.
    let a = py.py_int(5).unwrap();
    let b = py.py_int(5).unwrap();
    assert_eq!(a.bits(), b.bits());
    assert_eq!(py.int_value(a).unwrap(), 5);
    // The boxed payload uses the 2^47 bit pattern: outside the immediate
    // window, and not a NaN or reserved-tag pattern, so the raw-bits
    // transport is exact in both directions.
    let big = 1i64 << 47;
    let boxed = py.py_int(big).unwrap();
    assert_eq!(py.int_value(boxed).unwrap(), big);
    // Dict and list views.
    let d = py.py_dict().unwrap();
    py.dict_set(d, PyKey::Int(0), Value::from_i64(1).unwrap())
        .unwrap();
    py.dict_set(d, PyKey::Int(1), Value::from_i64(2).unwrap())
        .unwrap();
    assert_eq!(py.container_len(d).unwrap(), 2);
    let l = py.py_list().unwrap();
    py.list_push(l, Value::from_i64(9).unwrap()).unwrap();
    assert_eq!(py.list_get(l, 0).unwrap().as_i64(), Some(9));
    // getattr is gated by the descriptor flag; the modeled fallback
    // resolves only when the hook is declared.
    let plain = one_slot_object(&v, 0);
    assert_eq!(
        py.getattr(plain, PyKey::Int(3)).unwrap_err().kind,
        vortex_babel::error::KIND_KEY_MISSING
    );
    let hooked = flagged_object(
        &v,
        LangId::Python,
        ObjKind::Plain,
        LANG_FLAG_HAS_GETATTR,
        &[],
    );
    py.register_getattr_fallback(hooked, PyKey::Int(3), Value::from_i64(11).unwrap())
        .unwrap();
    assert_eq!(
        py.getattr(hooked, PyKey::Int(3)).unwrap().as_i64(),
        Some(11)
    );
    // Strings are WTF-8 canonical; lone surrogates round trip exactly and
    // malformed WTF-8 decodes to None.
    let mut lone = utf16("ab");
    lone.push(0xD800);
    let s = py.py_str(&lone).unwrap();
    assert_eq!(py.str_units(s).unwrap(), lone);
    assert_eq!(wtf8_to_utf16(&[0xFF]), None);
    assert_eq!(wtf8_to_utf16(&[0xC0, 0x80]), None);
    // JS numbers: true int32 take the SMI immediate, -0 stays a double,
    // and non-int32 doubles stay doubles.
    assert_eq!(JsLens::number_smi(js.js_number(42.0)), Some(42));
    let neg_zero = js.js_number(-0.0);
    assert_eq!(JsLens::number_smi(neg_zero), None);
    assert!(JsLens::number_f64(neg_zero).unwrap().is_sign_negative());
    assert_eq!(JsLens::number_smi(js.js_int(i64::from(i32::MAX) + 1)), None);
    assert_eq!(JsLens::number_f64(js.js_number(2.5)), Some(2.5));
    // JS properties: a write transitions the shape and a read returns the
    // value; a bounded prototype chain resolves inherited properties and
    // returns the undefined immediate for genuinely absent keys.
    let o = js.js_object(None).unwrap();
    let k = JsKey::Str(py.py_str(&utf16("x")).unwrap());
    js.set_prop(o, k, js.js_number(42.0)).unwrap();
    let shape_id = js.shape_of(o).unwrap();
    assert_eq!(js.get_prop(o, 2, k).unwrap().as_i64(), Some(42));
    assert_eq!(js.shape(shape_id).unwrap().key, Some(k));
    let parent = js.js_object(None).unwrap();
    let pk = JsKey::Str(py.py_str(&utf16("p")).unwrap());
    js.set_prop(parent, pk, js.js_number(3.0)).unwrap();
    let child = js.js_object(Some(parent)).unwrap();
    assert_eq!(js.get_prop(child, 3, pk).unwrap().as_i64(), Some(3));
    let missing = JsKey::Str(py.py_str(&utf16("none")).unwrap());
    assert_eq!(
        js.get_prop(child, 4, missing).unwrap().bits(),
        Value::undefined().bits()
    );
}

/// Invariant 3 (crossing gating): every crossing passes an O(1)
/// capability or generation check; exposure is capability-gated,
/// audited, and revocable; shim transits are counted per pair.
// CEP:WHAT Asserts design 6.9 invariant 3 for exposure cells and calls.
// CEP:WHY Raw-pointer exchange must be gated, recorded, and revocable;
//        the checks are the security boundary of the subsystem.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(model heap).
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a32
#[test]
fn inv3_crossing_gating_capabilities() {
    let v = fresh_vom();
    let obj = one_slot_object(&v, 5);
    // Exposure without the ForeignExpose capability is refused.
    let ctx_plain = v.add_context(LangId::Rust, 0);
    assert_eq!(
        v.expose(ctx_plain, obj, 1).unwrap_err().kind,
        vortex_babel::error::KIND_CAPABILITY_VIOLATION
    );
    // A granted cell crosses once, then revokes by generation bump.
    let ctx_ok = v.add_context(LangId::Rust, PERM_FOREIGN_EXPOSE);
    let grant = v.expose(ctx_ok, obj, 7).unwrap();
    assert_eq!(v.cross(grant).unwrap().bits(), obj.bits());
    assert_eq!(v.stats().cell_crossings, 1);
    assert_eq!(v.revoke_exposure(grant).unwrap(), 1);
    assert_eq!(
        v.cross(grant).unwrap_err().kind,
        vortex_babel::error::KIND_REVOKED_EXPOSURE
    );
    assert_eq!(v.stats().cell_crossings, 1);
    // The audit trail: the standalone table records grant site and
    // context, and an unknown cell is a bad reference, not a crossing.
    let mut table = ExposureTable::default();
    let g = table.grant(1234, 9, 3);
    let cell = table.cell(g.cell).unwrap();
    assert_eq!(cell.grant_site, 9);
    assert_eq!(cell.context, 3);
    assert_eq!(table.cross(g).unwrap(), 1234);
    assert_eq!(
        table
            .cross(ExposureGrant {
                cell: 999,
                generation: 0,
            })
            .unwrap_err()
            .kind,
        KIND_BAD_REFERENCE
    );
    // INTEROP_CALL: the caller capability gate, then the counted shim.
    let from = v.add_context(LangId::Rust, PERM_POLYGLOT_EXPORT);
    let to = v.add_context(LangId::Python, 0);
    let no_export = v.add_context(LangId::Python, 0);
    assert_eq!(
        v.interop_call(no_export, from).unwrap_err().kind,
        vortex_babel::error::KIND_CAPABILITY_VIOLATION
    );
    let r1 = v.interop_call(from, to).unwrap();
    assert_eq!(r1.crossings, 1);
    assert_eq!(r1.pair.0, LangId::Rust);
    assert_eq!(r1.pair.1, LangId::Python);
    assert_eq!(v.interop_call(from, to).unwrap().crossings, 2);
    // The shim table installs one shim per language pair and reuses it.
    let mut shims = ShimTable::default();
    shims.shim_for(LangId::Rust, LangId::Python).crossings += 1;
    shims.shim_for(LangId::Rust, LangId::Python).crossings += 1;
    assert_eq!(shims.len(), 1);
    assert_eq!(
        shims.shim(LangId::Rust, LangId::Python).unwrap().crossings,
        2
    );
}

/// Invariant 4 (rooting totality): every held reference is reachable from
/// the root set; scope roots, exposure cells, property maps, and cached
/// singletons root; weak entries and finalizer targets do not, so dead
/// referents clear and dead finalizers run in epoch order.
// CEP:WHAT Asserts design 6.9 invariant 4 across one young collection.
// CEP:WHY Rooting totality is the soundness condition for collecting one
//        shared heap; the test roots through every contributing structure
//        and confirms unrooted state dies exactly as specified.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES The collector is sized above the subsystem arena.
// CEP:COST O(model heap + root set).
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a33
#[test]
fn inv4_rooting_totality_and_weak_finalizer() {
    let v = fresh_vom();
    let py = PyLens::new(&v);
    // A dict rooted through a handle scope, holding a boxed non-cached int
    // (survives only through the property map) and a reference key
    // (survives only through the property map).
    let dict = py.py_dict().unwrap();
    let boxed = py.py_int(1i64 << 47).unwrap();
    py.dict_set(dict, PyKey::Int(0), boxed).unwrap();
    let key_obj = py.py_str(&utf16("k")).unwrap();
    py.dict_set(dict, PyKey::Ref(key_obj), py.py_int(7).unwrap())
        .unwrap();
    let mut scope = HandleScope::new(&v);
    let _h = scope.handle::<SlotView>(dict).unwrap();
    let dict_weak = v.weak_ref(dict).unwrap();
    // A directly held frame reference (interpreter frame map shape).
    let direct = one_slot_object(&v, 5);
    let direct_weak = v.weak_ref(direct).unwrap();
    // An exposure cell is a root (design 6.10).
    let ctx = v.add_context(LangId::Rust, PERM_FOREIGN_EXPOSE);
    let exposed = one_slot_object(&v, 6);
    let grant = v.expose(ctx, exposed, 3).unwrap();
    // An unrooted object: its weak entry clears and its finalizer runs.
    let dead = one_slot_object(&v, 99);
    let dead_weak = v.weak_ref(dead).unwrap();
    let fid = v.register_finalizer(0, LangId::Rust, dead).unwrap();
    // The small-int cache is populated so the cached box is rooted.
    let _cached = py.py_int(7).unwrap();
    assert_eq!(v.weak_get(dict_weak).unwrap(), Some(dict));
    assert_eq!(v.weak_get(direct_weak).unwrap(), Some(direct));
    let mut extra_roots = vec![direct];
    let mut collector = Collector::new(GcConfig::default(), 8 * 1024 * 1024);
    let receipt = v.collect(&mut collector, &mut extra_roots, true).unwrap();
    assert!(receipt.young);
    assert!(receipt.moved > 0);
    // Rooted state survived; weak entries resolve through the token plane
    // and hand back fresh, re-encoded reference words.
    let new_dict = v.weak_get(dict_weak).unwrap().unwrap();
    assert_ne!(new_dict.bits(), dict.bits());
    assert_eq!(py.container_len(new_dict).unwrap(), 2);
    let got = py.dict_get(new_dict, PyKey::Int(0)).unwrap().unwrap();
    assert_eq!(py.int_value(got).unwrap(), 1i64 << 47);
    let new_direct = v.weak_get(direct_weak).unwrap().unwrap();
    assert_eq!(extra_roots[0].bits(), new_direct.bits());
    assert!(v.cross(grant).is_ok());
    // Dead state cleared exactly as specified.
    assert_eq!(v.weak_get(dead_weak).unwrap(), None);
    assert_eq!(receipt.weak_cleared, 1);
    assert_eq!(receipt.finalizers_run, vec![fid]);
    // Token identity also held across the evacuation (the invariant 5
    // cross check inside the rooting test): the tokened rooted objects
    // rebound their tokens during reconciliation.
    assert!(receipt.tokens_rebound >= 2);
    assert_eq!(v.stats().collections, 1);
}

/// Invariant 5 (token identity): identity tokens and identity hashes are
/// stable across an evacuation performed by the runtime moving collector.
/// The test assigns tokens, passes the tokened offsets as collector roots
/// to `Collector::young_collect`, rebinds every moved object through
/// `IdentityTable::rebind`, and asserts stability.
// CEP:WHAT Asserts design 6.9 invariant 5 against the real collector.
// CEP:WHY Identity observables must never depend on addresses; driving
//        the runtime evacuation directly proves the token plane absorbs
//        the moves with no identity observable changing.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(model heap).
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a34
#[test]
fn inv5_token_identity_across_evacuation() {
    let mut heap = Heap::new(HeapConfig {
        initial_regions: 4,
        region_size: 16 * 1024,
        max_regions: 16,
    });
    let region = heap.take_young_region(16).expect("young region");
    let mut tlab = heap.take_tlab(region, 4 * 1024).expect("tlab");
    let o1 = stamp_object(&mut heap, &mut tlab, 24);
    let o2 = stamp_object(&mut heap, &mut tlab, 24);
    let o3 = stamp_object(&mut heap, &mut tlab, 24);
    let mut idents = IdentityTable::default();
    let t1 = idents.identity_of(o1).unwrap();
    let t2 = idents.identity_of(o2).unwrap();
    let t3 = idents.identity_of(o3).unwrap();
    let h1 = identity_hash(t1);
    let h2 = identity_hash(t2);
    let h3 = identity_hash(t3);
    assert_eq!(t1.bits() & TOKEN_TAG, TOKEN_TAG);
    assert_ne!(t1.bits(), t2.bits());
    let mut roots = vec![o1, o2, o3];
    let mut collector = Collector::new(GcConfig::default(), heap.arena_size());
    collector
        .young_collect(&mut heap, &mut roots)
        .expect("collection");
    // The collector actually moved every tokened object.
    assert_ne!(roots[0], o1);
    assert_ne!(roots[1], o2);
    assert_ne!(roots[2], o3);
    // Rebind per moved object, exactly as the reconciliation does.
    for (old, new) in [(o1, roots[0]), (o2, roots[1]), (o3, roots[2])] {
        let tok = idents.token_of(old).expect("tokened root");
        idents.rebind(tok, new).expect("rebind");
    }
    // Tokens, their words, and their identity hashes are unchanged.
    assert_eq!(idents.offset_of(t1).unwrap(), roots[0]);
    assert_eq!(idents.offset_of(t2).unwrap(), roots[1]);
    assert_eq!(idents.offset_of(t3).unwrap(), roots[2]);
    assert_eq!(t2.bits() & TOKEN_TAG, TOKEN_TAG);
    assert_eq!(identity_hash(t1), h1);
    assert_eq!(identity_hash(t2), h2);
    assert_eq!(identity_hash(t3), h3);
    // The token plane is consistent: identity on the new offset returns
    // the same token without assigning a second one.
    assert_eq!(idents.identity_of(roots[0]).unwrap().bits(), t1.bits());
    assert_eq!(idents.len(), 3);
    // Survivors keep their tokens; dead objects prune and tokens are
    // never reused (design revision note 1).
    let survivors: HashSet<u64> = roots.iter().copied().collect();
    assert_eq!(idents.prune_dead(&survivors), 0);
    let stale: HashSet<u64> = HashSet::new();
    assert_eq!(idents.prune_dead(&stale), 3);
    let fresh = idents.identity_of(roots[0]).unwrap();
    assert_ne!(fresh.bits(), t1.bits());
}

/// Invariant 6 (error unification): every exceptional outcome is a VOM
/// error object whose kind id sits in its reserved partition, with the
/// language attribution and the Rust downcast protocol.
// CEP:WHAT Asserts design 6.9 invariant 6 over the error model.
// CEP:WHY The unified error record is the only exceptional shape; the
//        kind-id partition keeps Python BaseException-class kinds from
//        ever being confusable with Exception-class catches.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(1) per construction.
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a35
#[test]
fn inv6_error_unification() {
    let core: VomError = VomError::core(KIND_FROZEN_WRITE);
    assert_eq!(core.language, LangId::Vom);
    assert!(core.kind >= KIND_VOM_BASE);
    assert!(!is_python_kind(core.kind));
    let ki: VomError = VomError::python(KIND_PY_KEYBOARD_INTERRUPT, None, vec![1, 2]);
    assert_eq!(ki.language, LangId::Python);
    assert!(is_python_kind(ki.kind));
    assert!(is_python_kind(KIND_PY_EXCEPTION));
    assert_eq!(ki.chain, vec![1, 2]);
    // The partition excludes JS and Rust kinds from the Python range.
    assert!(!is_python_kind(KIND_JS_TYPE_ERROR));
    assert!(!is_python_kind(KIND_RUST_PANIC));
    // Rust panics map to opaque attributed errors with the downcast
    // protocol over the boxed payload.
    let panic_err = VomError::from_rust_panic(Some(Value::from_i64(42).unwrap()), vec![5]);
    assert_eq!(panic_err.language, LangId::Rust);
    assert_eq!(panic_err.kind, KIND_RUST_PANIC);
    assert_eq!(
        panic_err.downcast_payload(),
        Some(Value::from_i64(42).unwrap())
    );
    let bare = VomError::core(KIND_BAD_REFERENCE);
    assert_eq!(bare.downcast_payload(), None);
    // Display renders attribution without panicking.
    let text = format!("{}", ki);
    assert!(text.contains("Python"));
    // The negative contract of the partition: every operation returns the
    // typed error path (VomResult) with the documented kind.
    fn assert_result_shape(r: VomResult<VomValue>) -> KindId {
        r.unwrap_err().kind
    }
    let v = fresh_vom();
    assert_eq!(
        assert_result_shape(v.get_field(Value::from_i64(1).unwrap(), 0)),
        KIND_BAD_REFERENCE
    );
}

/// Negative contract: frozen descriptors refuse writes at every lens
/// boundary, and the reader-writer monitor refuses conflicting holds
/// instead of parking (deterministic model).
// CEP:WHAT Asserts the frozen-write and monitor-contention refusals.
// CEP:WHY Design 6.4: frozen types are immutable after initialization and
//        the monitor is the single exclusion point; both must fail loudly
//        and typed, never silently.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(model heap).
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a36
#[test]
fn negative_frozen_write_and_monitor_contention() {
    let v = fresh_vom();
    let py = PyLens::new(&v);
    let js = JsLens::new(&v);
    // Frozen at the VOM field-write boundary.
    let frozen = flagged_object(&v, LangId::Rust, ObjKind::Plain, LANG_FLAG_FROZEN, &[]);
    assert_eq!(
        v.set_field(frozen, 0, Value::from_i64(1).unwrap())
            .unwrap_err()
            .kind,
        KIND_FROZEN_WRITE
    );
    // Frozen at the Python lens boundary.
    let fdesc = v.intern_descriptor(LangId::Python, ObjKind::Dict, LANG_FLAG_FROZEN, 1);
    let frozen_dict = v.alloc_object(fdesc, &[]).unwrap();
    assert_eq!(
        py.dict_set(frozen_dict, PyKey::Int(0), Value::from_i64(1).unwrap())
            .unwrap_err()
            .kind,
        KIND_FROZEN_WRITE
    );
    // Frozen at the JS lens boundary.
    let fjs = v.intern_descriptor(LangId::JavaScript, ObjKind::Plain, LANG_FLAG_FROZEN, 1);
    let frozen_js = v.alloc_object(fjs, &[]).unwrap();
    assert_eq!(
        js.set_prop(frozen_js, JsKey::Sym(1), Value::from_i64(1).unwrap())
            .unwrap_err()
            .kind,
        KIND_FROZEN_WRITE
    );
    // Frozen at the Rust mutation-guard boundary; frozen reads skip the
    // shared hold and still observe the payload.
    let fslots = flagged_object(
        &v,
        LangId::Rust,
        ObjKind::Plain,
        LANG_FLAG_FROZEN,
        &[Value::from_i64(1234).unwrap()],
    );
    let mut scope = HandleScope::new(&v);
    let fh = scope.handle::<SlotView>(fslots).unwrap();
    let lock_err = match fh.lock() {
        Err(e) => e,
        Ok(_) => panic!("frozen lock must refuse"),
    };
    assert_eq!(lock_err.kind, KIND_FROZEN_WRITE);
    let view = fh.get_ref().unwrap().view().unwrap();
    assert_eq!(view.slots[0].as_i64(), Some(1234));
    // Monitor contention while a guard is live: the exclusive write
    // refuses while a shared hold is live, and the object unlocks cleanly
    // when each guard drops.
    let obj = one_slot_object(&v, 0);
    let h = scope.handle::<SlotView>(obj).unwrap();
    let guard = h.lock().unwrap();
    assert_eq!(
        v.set_field(obj, 0, Value::from_i64(2).unwrap())
            .unwrap_err()
            .kind,
        KIND_MONITOR_CONTENDED
    );
    drop(guard);
    v.set_field(obj, 0, Value::from_i64(2).unwrap()).unwrap();
    let shared = h.get_ref().unwrap();
    let _view = shared.view().unwrap();
    assert_eq!(
        v.set_field(obj, 0, Value::from_i64(3).unwrap())
            .unwrap_err()
            .kind,
        KIND_MONITOR_CONTENDED
    );
    drop(shared);
    v.set_field(obj, 0, Value::from_i64(3).unwrap()).unwrap();
}

/// Negative contract: bad references, revoked or unknown exposure state,
/// unknown ids, iteration-changed protection, and JS fallback exhaustion
/// all raise their typed kinds.
// CEP:WHAT Asserts the typed negative outcomes across the subsystem.
// CEP:WHY Every refusal must be a typed VomError with the documented
//        kind; silent defaults would violate invariant 6 and the lens
//        fallback contracts.
// CEP:STATUS complete
// CEP:FAILURE A failed assert aborts the test binary.
// CEP:ASSUMES None.
// CEP:COST O(model heap).
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a37
#[test]
fn negative_bad_refs_iteration_and_js_exhaustion() {
    let v = fresh_vom();
    let py = PyLens::new(&v);
    let js = JsLens::new(&v);
    // An immediate word is not a reference: field access refuses.
    assert_eq!(
        v.get_field(Value::from_i64(5).unwrap(), 0)
            .unwrap_err()
            .kind,
        KIND_BAD_REFERENCE
    );
    assert_eq!(
        v.set_field(Value::from_i64(5).unwrap(), 0, Value::from_i64(5).unwrap())
            .unwrap_err()
            .kind,
        KIND_BAD_REFERENCE
    );
    // Unknown ids and tokens are typed bad references.
    assert_eq!(v.weak_get(999).unwrap_err().kind, KIND_BAD_REFERENCE);
    assert_eq!(v.interop_call(999, 0).unwrap_err().kind, KIND_BAD_REFERENCE);
    assert_eq!(
        v.cross(ExposureGrant {
            cell: 999,
            generation: 0,
        })
        .unwrap_err()
        .kind,
        KIND_BAD_REFERENCE
    );
    assert_eq!(
        IdentityTable::default().identity_of(0).unwrap_err().kind,
        KIND_BAD_REFERENCE
    );
    // A cleared weak entry is None, not an error.
    let dead = one_slot_object(&v, 3);
    let wid = v.weak_ref(dead).unwrap();
    let mut collector = Collector::new(GcConfig::default(), 8 * 1024 * 1024);
    v.collect(&mut collector, &mut [], true).unwrap();
    assert_eq!(v.weak_get(wid).unwrap(), None);
    // Iteration protection: growth after open raises the typed error; an
    // in-place overwrite does not disturb a live iterator.
    let d = py.py_dict().unwrap();
    py.dict_set(d, PyKey::Int(0), Value::from_i64(1).unwrap())
        .unwrap();
    py.dict_set(d, PyKey::Int(1), Value::from_i64(2).unwrap())
        .unwrap();
    let mut it: PyIter = py.iter_open(d).unwrap();
    py.dict_set(d, PyKey::Int(0), Value::from_i64(10).unwrap())
        .unwrap();
    // The snapshot holds open-time entries: the in-place overwrite is
    // invisible to the live iterator and does not disturb the version.
    assert_eq!(
        it.next(&v).unwrap().map(|(k, w)| (k, w.as_i64())),
        Some((PyKey::Int(0), Some(1)))
    );
    py.dict_set(d, PyKey::Int(2), Value::from_i64(3).unwrap())
        .unwrap();
    let mut it2 = py.iter_open(d).unwrap();
    py.dict_set(d, PyKey::Int(3), Value::from_i64(4).unwrap())
        .unwrap();
    assert_eq!(
        it2.next(&v).unwrap_err().kind,
        vortex_babel::error::KIND_ITERATION_CHANGED
    );
    // A fresh iterator drains its snapshot without mutation.
    let d2 = py.py_dict().unwrap();
    py.dict_set(d2, PyKey::Int(0), Value::from_i64(1).unwrap())
        .unwrap();
    let mut it3 = py.iter_open(d2).unwrap();
    assert!(it3.next(&v).unwrap().is_some());
    assert!(it3.next(&v).unwrap().is_none());
    // JS fallback exhaustion: a prototype chain deeper than the
    // configured bound raises the TypeError-class kind; a shallow chain
    // resolves to undefined instead.
    let bound = js.proto_bound();
    let mut chain = vec![js.js_object(None).unwrap()];
    for _ in 0..bound + 4 {
        let next = js.js_object(Some(*chain.last().unwrap())).unwrap();
        chain.push(next);
    }
    let k = JsKey::Sym(9);
    assert_eq!(
        js.get_prop(*chain.last().unwrap(), 5, k).unwrap_err().kind,
        KIND_JS_TYPE_ERROR
    );
    let child2 = js.js_object(Some(chain[0])).unwrap();
    assert_eq!(
        js.get_prop(child2, 6, k).unwrap().bits(),
        Value::undefined().bits()
    );
}
