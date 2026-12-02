// CEP:FILE crates/vortex-babel/src/error.rs
// CEP:WHAT The unified VOM error model: one error record per exceptional
//        outcome, with a language tag, a kind id drawn from the reserved
//        kind-id partition, an optional payload reference, and a stack
//        chain; the Rust boundary wrapper and downcast protocol.
// CEP:WHY Design 6.6 (error unification, invariant 6): every language's
//        exceptional outcome maps onto one VOM error object; no boundary
//        invents a second representation. Kind-id spaces are partitioned so
//        Python BaseException-class kinds (KeyboardInterrupt) can never be
//        confusable with Exception-class catches.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Constructors never fail; the error type IS the failure path.
// CEP:ASSUMES Kind ids outside the reserved ranges are language-defined
//        (0x0010_0000 and above) and are passed through unvalidated by
//        contract, per design 6.6.
// CEP:COST Plain record; construction is a store plus one small vector.
// CEP:EVIDENCE cargo test -p vortex-babel
//! Unified VOM error model (design 6.6, invariant 6).

use crate::vom::{LangId, VomRef};
use core::fmt;

/// Kind-id range: VOM core kinds (Babel-owned, cross-language).
pub const KIND_VOM_BASE: u32 = 0x0000_0100;
/// Kind-id range start: Python reserved kinds (BaseException-class space).
pub const KIND_PY_BASE: u32 = 0x0001_0000;
/// The fixed KeyboardInterrupt-class kind id inside the Python range.
pub const KIND_PY_KEYBOARD_INTERRUPT: u32 = 0x0001_0001;
/// The fixed Exception-class kind id inside the Python range.
pub const KIND_PY_EXCEPTION: u32 = 0x0001_0002;
/// Start of the Python user-defined kind sub-range.
pub const KIND_PY_USER_BASE: u32 = 0x0001_8000;
/// Kind-id range start: JavaScript reserved kinds.
pub const KIND_JS_BASE: u32 = 0x0002_0000;
/// The fixed JavaScript TypeError-class kind id.
pub const KIND_JS_TYPE_ERROR: u32 = 0x0002_0001;
/// The fixed JavaScript RangeError-class kind id.
pub const KIND_JS_RANGE_ERROR: u32 = 0x0002_0002;
/// The fixed Rust panic kind id (opaque payload, attributed).
pub const KIND_RUST_PANIC: u32 = 0x0003_0001;
/// Kind-id range start: language-defined kinds beyond the reserved ranges.
pub const KIND_LANG_DEFINED_BASE: u32 = 0x0010_0000;

/// VOM core kind: a lens could not map the operation (fallback exhaustion).
pub const KIND_UNMAPPABLE: u32 = KIND_VOM_BASE + 1;
/// VOM core kind: a write was attempted on a frozen descriptor.
pub const KIND_FROZEN_WRITE: u32 = KIND_VOM_BASE + 2;
/// VOM core kind: the object monitor was held in a conflicting mode.
pub const KIND_MONITOR_CONTENDED: u32 = KIND_VOM_BASE + 3;
/// VOM core kind: a crossing lacked its capability (EH raise path).
pub const KIND_CAPABILITY_VIOLATION: u32 = KIND_VOM_BASE + 4;
/// VOM core kind: a crossing used a revoked exposure cell.
pub const KIND_REVOKED_EXPOSURE: u32 = KIND_VOM_BASE + 5;
/// VOM core kind: Python dict/list changed size during iteration.
pub const KIND_ITERATION_CHANGED: u32 = KIND_VOM_BASE + 6;
/// VOM core kind: a property key was missing and no lens fallback applied.
pub const KIND_KEY_MISSING: u32 = KIND_VOM_BASE + 7;
/// VOM core kind: a fixed-capacity model container was full.
pub const KIND_CAPACITY: u32 = KIND_VOM_BASE + 8;
/// VOM core kind: an invalid descriptor or object reference was used.
pub const KIND_BAD_REFERENCE: u32 = KIND_VOM_BASE + 9;
/// VOM core kind: heap or table allocation failed.
pub const KIND_OUT_OF_MEMORY: u32 = KIND_VOM_BASE + 10;

/// The kind id of a VOM error. Values are drawn from the partition defined
/// by the `KIND_*` constants in this module.
pub type KindId = u32;

/// One unified VOM error record (design 6.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VomError {
    /// Language that raised the error.
    pub language: LangId,
    /// Kind id from the reserved partition.
    pub kind: KindId,
    /// Payload reference: an arbitrary VOM value carried for the handler.
    pub payload: Option<VomRef>,
    /// Stack chain: site ids of the raise path, innermost first.
    pub chain: Vec<u64>,
}

/// Result alias for every Babel Heap operation.
pub type VomResult<T> = Result<T, VomError>;

impl VomError {
    /// Builds an error from its fields; the canonical raise path.
    // CEP:WHAT Constructs a VOM error with language, kind, payload, chain.
    // CEP:WHY One constructor keeps the unified shape (invariant 6).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(chain).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn raise(
        language: LangId,
        kind: KindId,
        payload: Option<VomRef>,
        chain: Vec<u64>,
    ) -> VomError {
        VomError {
            language,
            kind,
            payload,
            chain,
        }
    }

    /// Builds a VOM core error with an empty stack chain.
    // CEP:WHAT Short constructor for Babel-owned core kinds.
    // CEP:WHY Core kinds need no language attribution payload in tests.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn core(kind: KindId) -> VomError {
        VomError::raise(LangId::Vom, kind, None, Vec::new())
    }

    /// Builds a Python-reserved error for the given BaseException class kind.
    // CEP:WHAT Constructs an error inside the Python kind-id range.
    // CEP:WHY Invariant 6: Python kinds live in their reserved range so
    //        KeyboardInterrupt-class errors are never confusable with
    //        Exception-class catches.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES kind is inside the Python reserved range.
    // CEP:COST O(chain).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn python(kind: KindId, payload: Option<VomRef>, chain: Vec<u64>) -> VomError {
        debug_assert!((KIND_PY_BASE..KIND_JS_BASE).contains(&kind));
        VomError::raise(LangId::Python, kind, payload, chain)
    }

    /// Maps an opaque Rust panic onto the error model (attributed, payload
    /// boxed as an opaque VOM value; abort policy is a build configuration).
    // CEP:WHAT Wraps a Rust panic site into an opaque VOM error.
    // CEP:WHY Design 6.6: Rust panics map to opaque VOM error objects.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) plus the chain.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn from_rust_panic(payload: Option<VomRef>, chain: Vec<u64>) -> VomError {
        VomError::raise(LangId::Rust, KIND_RUST_PANIC, payload, chain)
    }

    /// The Rust boundary wrapper protocol: unwraps the wrapper over the
    /// boxed VOM payload (`throw 42` arrives boxed; downcast reads it).
    // CEP:WHAT Downcasts the payload of a unified error at the Rust boundary.
    // CEP:WHY Design 6.6 admits the translation layer: a plain Result::Err
    //        cannot carry an arbitrary VOM ref, so the boundary wraps and
    //        this method downcasts.
    // CEP:STATUS complete
    // CEP:FAILURE Returns the error unchanged when no payload is present.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn downcast_payload(&self) -> Option<VomRef> {
        self.payload
    }
}

impl fmt::Display for VomError {
    // CEP:WHAT Renders the error with language, kind, and chain length.
    // CEP:WHY Operators need the attribution without a debugger.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(chain).
    // CEP:EVIDENCE cargo test -p vortex-babel
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "vom error lang={:?} kind={:#x} chain={}",
            self.language,
            self.kind,
            self.chain.len()
        )
    }
}

impl std::error::Error for VomError {}

/// True when the kind id sits in the Python BaseException-class reserved
/// range; catches keyed on Exception-class kinds must exclude the
/// KeyboardInterrupt-class id by comparing kind ids explicitly.
// CEP:WHAT Reports whether a kind id is Python-reserved.
// CEP:WHY Invariant 6 relies on the partition being checkable, not implicit.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-babel
pub fn is_python_kind(kind: KindId) -> bool {
    (KIND_PY_BASE..KIND_JS_BASE).contains(&kind)
}
