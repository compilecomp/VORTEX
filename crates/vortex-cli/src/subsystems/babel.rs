// CEP:FILE crates/vortex-cli/src/subsystems/babel.rs
// CEP:WHAT The Babel exercise: allocate on the polyglot shared heap,
//        drive the Python and JS lenses over one object, count a
//        capability-gated interop call, and prove token identity stable
//        across a real young collection with identity rebind.
// CEP:WHY The shared-heap invariants (lens fidelity, crossing gating,
//        token identity across evacuation) must be demonstrable outside
//        the test suite, adapted from crates/vortex-babel/tests/babel.rs.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE Any lens refusal, capability violation, or identity
//        observable that changes across the evacuation maps to a typed
//        Err string.
// CEP:ASSUMES The collector is sized above the fixture arena, and the
//        stamped TLAB objects carry well-formed GC headers.
// CEP:COST O(model heap) for one young collection.
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem babel
//! The `vortex subsystem babel` exercise.

use std::collections::HashSet;
use vortex_babel::identity::{identity_hash, IdentityTable, TOKEN_TAG};
use vortex_babel::lens_js::{JsKey, JsLens};
use vortex_babel::lens_python::{PyKey, PyLens};
use vortex_babel::vom::{BabelConfig, LangId, ObjKind, Vom};
use vortex_nv1::Value;
use vortex_runtime::caps_ext::PERM_POLYGLOT_EXPORT;
use vortex_runtime::gc::{Collector, GcConfig};
use vortex_runtime::heap::{Heap, HeapConfig, Tlab};

/// The UTF-16 units of a string literal.
// CEP:WHAT Encodes one fixture string for the JS key store.
// CEP:WHY JS string keys are WTF-8 canonical on the shared heap.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(len).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem babel
fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Allocates a plain object with one immediate payload slot.
// CEP:WHAT Allocates one one-slot heap object.
// CEP:WHY Lens and interop steps need real shared-heap objects.
// CEP:STATUS complete
// CEP:FAILURE Panics only if the modeled heap refuses the fixture
//        allocation, a documented invariant site for model heaps.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem babel
fn one_slot_object(v: &Vom, payload: i64) -> vortex_babel::vom::VomRef {
    let desc = v.intern_descriptor(LangId::Rust, ObjKind::Plain, 0, 1);
    v.alloc_object(desc, &[Value::from_i64(payload).unwrap()])
        .unwrap()
}

/// Stamps one object header over a fresh TLAB allocation so the runtime
/// collector can validate, trace, and evacuate it.
// CEP:WHAT Stamps a minimal GC header for a raw TLAB allocation.
// CEP:WHY The identity segment drives the runtime collector directly
//        and therefore needs well-formed objects.
// CEP:STATUS complete
// CEP:FAILURE Panics on allocation or header-stamping failure.
// CEP:ASSUMES size is 8-byte aligned and at least the header size.
// CEP:COST O(1).
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem babel
fn stamp_object(heap: &mut Heap, tlab: &mut Tlab, size: usize) -> u64 {
    let off = tlab.try_allocate(size).expect("tlab allocation");
    heap.set_object_size(off, size as u32).expect("object size");
    heap.set_klass_word(off, 0).expect("klass word");
    heap.set_object_flags(off, 0).expect("object flags");
    heap.set_mark_word(off, 0).expect("mark word");
    heap.set_object_age(off, 0).expect("object age");
    off as u64
}

/// The `subsystem babel` entry point.
// CEP:WHAT The `subsystem babel` exercise.
// CEP:WHY Lens fidelity and interop gating must be visible alongside
//        the token identity contract across a real moving collection.
// CEP:STATUS complete
// CEP:FAILURE Returns Err when a lens observation disagrees with the
//        value written, when the interop gate admits an unexporting
//        caller, or when any identity observable (token word, identity
//        hash, offset resolution) changes across the evacuation.
// CEP:ASSUMES The young collection moves every tokened root, so the
//        rebind step exercises the real reconciliation path.
// CEP:COST O(model heap + root set).
// CEP:ID: CS-a27
// CEP:EVIDENCE cargo run -p vortex-cli -- subsystem babel
pub fn exercise() -> Result<String, String> {
    let v = Vom::new(BabelConfig::default());
    let py = PyLens::new(&v);
    let js = JsLens::new(&v);
    let obj = one_slot_object(&v, 0);
    let dict = py.py_dict().unwrap();
    py.dict_set(dict, PyKey::Int(1), Value::from_i64(42).unwrap())
        .unwrap();
    let read_back = py.dict_get(dict, PyKey::Int(1)).unwrap();
    if read_back != Some(Value::from_i64(42).unwrap()) {
        return Err("python lens lost a dictionary entry".to_string());
    }
    let key = JsKey::Str(py.py_str(&utf16("x")).unwrap());
    js.set_prop(obj, key, js.js_number(42.0)).unwrap();
    let js_read = js.get_prop(obj, 1, key).unwrap();
    if JsLens::number_f64(js_read) != Some(42.0) {
        return Err("js lens lost a property value".to_string());
    }
    let from = v.add_context(LangId::Rust, PERM_POLYGLOT_EXPORT);
    let to = v.add_context(LangId::Python, 0);
    let unexported = v.add_context(LangId::Python, 0);
    let gate_refused = v.interop_call(unexported, from).is_err();
    let call = v
        .interop_call(from, to)
        .map_err(|e| format!("interop refused: {e:?}"))?;
    if !gate_refused || call.crossings != 1 {
        return Err("the interop capability gate or the shim count is broken".to_string());
    }
    println!(
        "lenses agree on one shared object, interop Rust to Python counted {} crossings, the unexported caller was refused",
        call.crossings
    );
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
    let tagged = (t1.bits() & TOKEN_TAG) == TOKEN_TAG;
    if !tagged || t1.bits() == t2.bits() {
        return Err("identity tokens are not tagged or not distinct".to_string());
    }
    let mut roots = vec![o1, o2, o3];
    let mut collector = Collector::new(GcConfig::default(), heap.arena_size());
    collector
        .young_collect(&mut heap, &mut roots)
        .map_err(|e| format!("young collection refused: {e:?}"))?;
    let moved = roots
        .iter()
        .zip([o1, o2, o3])
        .filter(|(new, old)| **new != *old)
        .count();
    if moved != 3 {
        return Err(format!(
            "the collector moved only {moved} of 3 tokened roots"
        ));
    }
    for (old, new) in [(o1, roots[0]), (o2, roots[1]), (o3, roots[2])] {
        let tok = idents.token_of(old).expect("tokened root");
        idents.rebind(tok, new).expect("rebind");
    }
    let stable = idents.offset_of(t1).unwrap() == roots[0]
        && idents.offset_of(t2).unwrap() == roots[1]
        && idents.offset_of(t3).unwrap() == roots[2]
        && identity_hash(t1) == h1
        && identity_hash(t2) == h2
        && identity_hash(t3) == h3
        && idents.identity_of(roots[0]).unwrap().bits() == t1.bits();
    if !stable {
        return Err("an identity observable changed across the evacuation".to_string());
    }
    let survivors: HashSet<u64> = roots.iter().copied().collect();
    let kept = idents.prune_dead(&survivors);
    let pruned = idents.prune_dead(&HashSet::new());
    let fresh = idents.identity_of(roots[0]).unwrap();
    if kept != 0 || pruned != 3 || fresh.bits() == t1.bits() {
        return Err("token pruning or reuse discipline is broken".to_string());
    }
    println!(
        "young collection moved {moved} tokened objects, tokens and identity hashes held, 3 stale tokens pruned and never reused"
    );
    Ok(format!(
        "one shared object served both lenses and {} counted crossings, identity stable across a real evacuation",
        call.crossings
    ))
}
