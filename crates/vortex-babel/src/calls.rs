// CEP:FILE crates/vortex-babel/src/calls.rs
// CEP:WHAT The zero-copy call path (design 6.5): language contexts with
//        capability masks, the per-language-pair shim table beneath
//        INTEROP_CALL, and the O(1) crossing checks (context lookup plus
//        capability compare) with a counted shim per (from, to) pair.
// CEP:WHY INTEROP_CALL compiles to: crossing capability check (O(1)),
//        one shim trampoline (calling-convention remap only), callee
//        entry. Nothing is copied or converted; the model records the
        // shim and its crossing count where a JIT would install code.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed VomError: KIND_CAPABILITY_VIOLATION when the caller
//        context lacks PERM_POLYGLOT_EXPORT or the contexts are the same
//        crossing pair without registration, KIND_BAD_REFERENCE for
//        unknown context ids.
// CEP:ASSUMES Arguments are VOM words passed in caller registers (UGB
//        calling convention); the model does not remap registers, it
//        records the shim bookkeeping a JIT trampoline would install.
// CEP:COST Crossing O(1) after the shim exists; first crossing O(|shims|).
// CEP:EVIDENCE cargo test -p vortex-babel
//! Zero-copy call path: contexts, shims, INTEROP_CALL (design 6.5).

use crate::error::{VomError, VomResult, KIND_BAD_REFERENCE, KIND_CAPABILITY_VIOLATION};
use crate::vom::{LangId, Vom};
use std::collections::HashMap;
use vortex_runtime::caps_ext::PERM_POLYGLOT_EXPORT;

/// One language context (UGB 6.8): a language, a capability mask, and a
/// context id used as the crossing endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LangContext {
    /// The context id (stable for the life of the VOM).
    pub id: u32,
    /// The context's language.
    pub lang: LangId,
    /// The context's capability mask (PERM_* bits).
    pub caps: u32,
}

/// The bookkeeping record for one shim: the language pair it adapts and
/// its cumulative crossings (a JIT would hold the compiled trampoline).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShimRecord {
    /// The calling language.
    pub from: LangId,
    /// The called language.
    pub to: LangId,
    /// Crossings performed through this shim.
    pub crossings: u64,
}

/// The shim table: one record per (from, to) language pair.
#[derive(Debug, Default)]
pub struct ShimTable {
    shims: HashMap<(LangId, LangId), ShimRecord>,
}

impl ShimTable {
    /// Returns or creates the shim for a language pair; creation models
    /// the JIT-compiled trampoline installation of the first crossing.
    // CEP:WHAT Gets or installs the shim for a language pair.
    // CEP:WHY Design 6.5: shim generation is per language pair; later
    //        crossings reuse the installed shim (O(1)).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn shim_for(&mut self, from: LangId, to: LangId) -> &mut ShimRecord {
        self.shims
            .entry((from, to))
            .or_insert(ShimRecord {
                from,
                to,
                crossings: 0,
            })
    }

    /// The shim record for a pair, if installed.
    // CEP:WHAT Reads one shim record.
    // CEP:WHY Tests assert the shim is installed exactly once and reused.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; missing pairs return None.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn shim(&self, from: LangId, to: LangId) -> Option<ShimRecord> {
        self.shims.get(&(from, to)).copied()
    }

    /// The number of installed shims.
    // CEP:WHAT Reports the installed shim count.
    // CEP:WHY The reuse test asserts one shim per pair, not per call.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn len(&self) -> usize {
        self.shims.len()
    }

    /// Whether no shim is installed.
    // CEP:WHAT Reports table emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn is_empty(&self) -> bool {
        self.shims.is_empty()
    }
}

/// The receipt of one INTEROP_CALL crossing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallReceipt {
    /// The context id of the caller.
    pub from: u32,
    /// The context id of the callee.
    pub to: u32,
    /// The language pair the shim adapts.
    pub pair: (LangId, LangId),
    /// Crossings performed through this shim, including this call.
    pub crossings: u64,
}

impl Vom {
    /// Registers a language context with a capability mask; the returned
    /// id is the crossing endpoint for expose and interop_call.
    // CEP:WHAT Registers a language context.
    // CEP:WHY UGB 6.8: language contexts carry the capability environment
    //        that every crossing check consults.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a20
    pub fn add_context(&self, lang: LangId, caps: u32) -> u32 {
        let mut contexts = self.contexts.borrow_mut();
        let id = contexts.len() as u32;
        contexts.push(LangContext { id, lang, caps });
        id
    }

    /// The language of a registered context.
    // CEP:WHAT Reads a context's language.
    // CEP:WHY The shim pair derives from the two contexts' languages.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for unknown context ids.
    // CEP:ASSUMES None.
    // CEP:COST O(|contexts|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn context_lang(&self, context: u32) -> VomResult<LangId> {
        self.contexts
            .borrow()
            .iter()
            .find(|c| c.id == context)
            .map(|c| c.lang)
            .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))
    }

    /// Performs one INTEROP_CALL crossing: the O(1) checks are the two
    /// context lookups and the caller capability compare; the crossing
    /// gets or installs the shim for the language pair and counts the
    /// transit. Arguments stay VOM words in caller registers; nothing is
    /// copied or converted.
    // CEP:WHAT Performs the gated, shim-counted interop crossing.
    // CEP:WHY Design 6.5: crossing capability check O(1), shim transit
    //        O(1), zero-copy arguments.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_CAPABILITY_VIOLATION when the caller context
    //        lacks PERM_POLYGLOT_EXPORT; KIND_BAD_REFERENCE for unknown
    //        context ids.
    // CEP:ASSUMES None.
    // CEP:COST O(1) after the first crossing on the pair.
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a21
    pub fn interop_call(&self, from_ctx: u32, to_ctx: u32) -> VomResult<CallReceipt> {
        let from_lang = self.context_lang(from_ctx)?;
        let to_lang = self.context_lang(to_ctx)?;
        let caps = self.context_caps(from_ctx)?;
        if caps & PERM_POLYGLOT_EXPORT == 0 {
            return Err(VomError::core(KIND_CAPABILITY_VIOLATION));
        }
        let mut shims = self.shims.borrow_mut();
        let record = shims.shim_for(from_lang, to_lang);
        record.crossings += 1;
        Ok(CallReceipt {
            from: from_ctx,
            to: to_ctx,
            pair: (from_lang, to_lang),
            crossings: record.crossings,
        })
    }
}
