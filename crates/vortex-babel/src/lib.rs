// CEP:FILE crates/vortex-babel/src/lib.rs
// CEP:WHAT The Polyglot Shared Heap subsystem facade: the Vortex Object
//        Model (VOM) over the runtime heap, the per-language lenses
//        (Rust scoped handles, Python dict/list/int, JS shapes/ICs),
//        WTF-8 canonical strings, token-based identity, the reader-writer
//        object monitor, the unified root set with collection
//        reconciliation, revocable exposure cells, and the zero-copy
//        call path.
// CEP:WHY Design Part IV (Babel Heap): one process, one heap, many
//        languages, zero copying at boundaries. The six validity
//        invariants (design 6.9) are header neutrality, lens fidelity,
//        crossing gating, rooting totality, token identity, and error
//        unification; each module implements one slice and the test
//        suite asserts each invariant directly.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed VomError for every exceptional outcome (invariant 6);
//        the model refuses instead of parking (deterministic
//        single-threaded semantics).
// CEP:ASSUMES Single-threaded deterministic model; object offsets are
//        NV-1 heap-relative references; the collector is the runtime
//        young/old collector driven through Vom::collect.
// CEP:COST See per-module CEP:COST lines; allocation O(1) amortized,
//        crossing checks O(1), reconciliation O(|root set|).
// CEP:EVIDENCE cargo build -p vortex-babel && cargo test -p vortex-babel
//! VORTEX babel: the Polyglot Shared Heap (design Part IV).
//!
//! Modules: [`vom`] is the object model and subsystem facade; [`keystore`]
//! holds the token-keyed per-object state split out of it; [`identity`] is
//! the token plane; [`monitor`] is the reader-writer monitor protocol;
//! [`strings`] is WTF-8 canonical storage; [`lens_rust`], [`lens_python`],
//! and [`lens_js`] are the per-language mappings; [`exposure`] holds the
//! revocable exposure cells; [`roots`] holds the unified root set and the
//! collection reconciliation; [`calls`] is the zero-copy call path.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod calls;
pub mod error;
pub mod exposure;
pub mod identity;
pub mod keystore;
pub mod lens_js;
pub mod lens_python;
pub mod lens_rust;
pub mod monitor;
pub mod roots;
pub mod strings;
pub mod vom;

// Re-exports: the main surface of the subsystem, one flat namespace.
pub use calls::{CallReceipt, LangContext, ShimRecord, ShimTable};
pub use error::{KindId, VomError, VomResult};
pub use exposure::{ExposureCell, ExposureGrant, ExposureTable};
pub use identity::{IdentitySnapshot, IdentityTable, IdentityToken, SnapRecord};
pub use keystore::{ObjState, PropertyTable};
pub use lens_js::{InlineCache, JsKey, Shape, ShapeId};
pub use lens_python::{PyIter, PyKey, PyLens};
pub use lens_rust::{HandleScope, SlotView, VomGuard, VomHandle, VomShared, VomView};
pub use roots::{
    CollectionReceipt, FinalizerRecord, FinalizerRegistry, ForeignRootEntry, ForeignRootTable,
    ForeignTrace, WeakEntry,
};
pub use vom::{
    BabelConfig, BabelStats, DescriptorId, LangId, ObjKind, TypeDescriptor, Vom, VomRef, VomValue,
    LANG_FLAG_FROZEN, LANG_FLAG_HAS_GETATTR,
};
pub use strings::{
    STR_FLAG_ASCII, STR_FLAG_LONE_SURROGATES, STR_FLAG_UTF16_REPRESENTABLE,
};
