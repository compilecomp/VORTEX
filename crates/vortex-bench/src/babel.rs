// CEP:FILE crates/vortex-bench/src/babel.rs
// CEP:WHAT Babel bench: VOM heap allocations with one Python-lens and
//        one JS-lens crossing per workload execution.
// CEP:WHY The polyglot object model's allocation rate and the lens
//        crossing cost are what every language crossing pays.
// CEP:CLASS CEP-2
// CEP:STATUS complete
// CEP:FAILURE A failed allocation, lens write, or lens read contributes
//        zero to the row checksum, which the archive exposes.
// CEP:ASSUMES The VOM model heap is sized so the workload's allocation
//        volume fits without a collection.
// CEP:COST O(allocs) per workload execution.
// CEP:EVIDENCE cargo run -q -p vortex-bench

//! BABEL bench module.

use crate::{measure, Row};
use vortex_babel::lens_js::{JsKey, JsLens};
use vortex_babel::lens_python::{PyKey, PyLens};
use vortex_babel::vom::{BabelConfig, LangId, ObjKind, Vom};
use vortex_nv1::Value;

/// Objects allocated per lens workload execution.
const ALLOCS_PER_ITER: i64 = 16;
/// WTF-16 units of the JS property name (ASCII 'a').
const PROP_NAME: [u16; 1] = [97];

/// Runs the BABEL bench: VOM allocation with both lens crossings.
// CEP:WHAT Measures VOM allocation plus the python-lens and js-lens
//        crossings.
// CEP:WHY The checksum accumulates the values read back through the
//        lenses and the allocated payloads, so the row pins real work.
// CEP:STATUS complete
// CEP:FAILURE Any allocation or lens failure panics and the harness
//        records a skip row.
// CEP:ASSUMES The model heap grows within its region budget across the
//        bench's iterations.
// CEP:COST O(samples x iters x allocs).
// CEP:EVIDENCE cargo run -q -p vortex-bench
// CEP:ID: BENCH-a06
pub fn run(rows: &mut Vec<Row>) {
    let v = Vom::new(BabelConfig {
        max_regions: 128,
        tlab_chunk: 64 * 1024,
        ..BabelConfig::default()
    });
    let desc = v.intern_descriptor(LangId::Rust, ObjKind::Plain, 0, 1);
    let row = measure(
        "babel/lens_crossing",
        "16 VOM allocations plus one python-lens and one js-lens crossing",
        5,
        15,
        200,
        move || {
            let py = PyLens::new(&v);
            let js = JsLens::new(&v);
            let skey = JsKey::Str(py.py_str(&PROP_NAME).expect("py_str"));
            let mut acc = 0u64;
            for i in 0..ALLOCS_PER_ITER {
                let payload = Value::from_i64(i).expect("immediate");
                let obj = v.alloc_object(desc, &[payload]).expect("alloc");
                let back = v.get_field(obj, 0).expect("get_field");
                acc = acc.wrapping_add(u64::try_from(back.as_i64().unwrap_or(0)).unwrap_or(0));
            }
            let dict = py.py_dict().expect("py_dict");
            py.dict_set(dict, PyKey::Int(1), Value::from_i64(42).expect("immediate"))
                .expect("dict_set");
            if let Some(got) = py.dict_get(dict, PyKey::Int(1)).expect("dict_get") {
                acc = acc.wrapping_add(u64::try_from(got.as_i64().unwrap_or(0)).unwrap_or(0));
            }
            js.set_prop(dict, skey, Value::from_i64(7).expect("immediate"))
                .expect("set_prop");
            let seen = js.get_prop(dict, 1, skey).expect("get_prop");
            acc.wrapping_add(u64::try_from(seen.as_i64().unwrap_or(0)).unwrap_or(0))
        },
    );
    rows.push(row);
}
