// CEP:FILE crates/vortex-babel/src/keystore.rs
// CEP:WHAT The per-object key-store internals split out of the VOM core:
//        one dynamic state record per identity token (Python attribute
//        store, JS property store, getattr fallback results, JS shape id,
//        version counter) and the token-keyed table that owns them.
// CEP:WHY Design 6.3/6.4: per-object dynamic state lives in side tables
//        keyed by identity token, never in the GC header (invariant 1).
//        The table is a GC-maintained runtime structure in the root set
//        (design revision note 11); the collection reconciliation in
//        roots.rs walks and prunes it.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed VomError is not raised here: the table operations are
//        total over tokens; callers validate references before storing.
// CEP:ASSUMES Keys stored here are either immediates or re-encodable
//        reference words; reference keys and values are re-encoded by the
//        reconciliation after evacuation.
// CEP:COST Entry get/create O(1) average; token enumeration
//        O(|entries| log |entries|) for the deterministic sort; prune
//        O(|entries|).
// CEP:EVIDENCE cargo test -p vortex-babel
//! Token-keyed per-object state (design 6.3 key stores, 6.4 lens state).

use crate::lens_js::{JsKey, ShapeId};
use crate::lens_python::PyKey;
use crate::vom::VomValue;
use std::collections::HashMap;

/// Per-object dynamic state, keyed by identity token (design 6.3).
#[derive(Debug, Clone, Default)]
pub struct ObjState {
    /// Python attribute store (arbitrary-object keys).
    pub py_attrs: Vec<(PyKey, VomValue)>,
    /// JS property store (string/symbol keys).
    pub js_props: Vec<(JsKey, VomValue)>,
    /// Descriptor version counter for dict/list iteration protection.
    pub version: u64,
    /// Current JS shape id.
    pub js_shape: ShapeId,
    /// Modeled results of the Python `__getattr__` user-code fallback,
    /// keyed like `py_attrs` (design 6.4 Python fallback column).
    pub getattr_fallbacks: Vec<(PyKey, VomValue)>,
}

/// Per-object state table keyed by identity token.
#[derive(Debug, Default)]
pub struct PropertyTable {
    entries: HashMap<u64, ObjState>,
}

impl PropertyTable {
    /// Returns or creates the state entry for a token.
    // CEP:WHAT Gets or creates the side-table entry for an identity token.
    // CEP:WHY Property maps are allocated on demand (design 6.10).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn entry_mut(&mut self, token: u64) -> &mut ObjState {
        self.entries.entry(token).or_default()
    }

    /// The state entry for a token, if any.
    // CEP:WHAT Reads a side-table entry without creating one.
    // CEP:WHY Readers must not force allocation of empty state.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn entry(&self, token: u64) -> Option<&ObjState> {
        self.entries.get(&token)
    }

    /// All tokens with live state entries, in ascending order (the
    /// deterministic walk order for the collection reconciliation).
    // CEP:WHAT Enumerates the tokens with state entries.
    // CEP:WHY The reconciliation walks property-map entries as root
    //        contributions; sorted order keeps collections deterministic.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|entries| log |entries|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn tokens(&self) -> Vec<u64> {
        let mut t: Vec<u64> = self.entries.keys().copied().collect();
        t.sort_unstable();
        t
    }

    /// Prunes entries whose object did not survive a collection.
    // CEP:WHAT Removes state entries of dead objects.
    // CEP:WHY The property map is a GC-maintained structure; dead entries
    //        are pruned with the token table after each collection.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES survivors holds every live offset; lookup resolves a
    //        token to its object's current offset.
    // CEP:COST O(|entries|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn prune(
        &mut self,
        survivors: &HashMap<u64, u64>,
        lookup: &dyn Fn(u64) -> Option<u64>,
    ) {
        let dead: Vec<u64> = self
            .entries
            .keys()
            .copied()
            .filter(|t| lookup(*t).is_none_or(|off| !survivors.contains_key(&off)))
            .collect();
        for t in dead {
            self.entries.remove(&t);
        }
    }
}
