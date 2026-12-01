// CEP:FILE crates/vortex-babel/src/identity.rs
// CEP:WHAT The identity token plane: lazily assigned 64-bit VM-unique
//        tokens in a side table, with identity hashes, rebinding across
//        evacuation, and pruning of dead entries.
// CEP:WHY Design 6.2/6.9 invariant 5: all identity observables (is, ===,
//        id(), WeakMap, identity probes) are defined over the token plane,
//        never over addresses, so a moving collector is irrelevant to
//        identity. Address forwarding never affects identity comparisons.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed VomError for unknown tokens on reverse lookup;
//        assignment never fails before the table itself is exhausted.
// CEP:ASSUMES The table is maintained by the GC-facing reconciliation step
//        after each collection (design 6.2: the token table is a
//        GC-maintained runtime structure in the root set).
// CEP:COST Assignment O(1) amortized; rebind O(1); lookup O(1) average.
// CEP:EVIDENCE cargo test -p vortex-babel
//! Token-based identity (design 6.9 invariant 5).

use crate::error::{VomError, VomResult, KIND_BAD_REFERENCE};
use std::collections::{HashMap, HashSet};

/// High bit of every identity token. Tokens are never zero and never fall
/// inside the 48-bit heap-offset window, so a token can never be mistaken
/// for a reference word or a null.
pub const TOKEN_TAG: u64 = 0x8000_0000_0000_0000;

/// A 64-bit VM-unique identity token. Constructed only by `IdentityTable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IdentityToken(u64);

impl IdentityToken {
    /// The raw 64-bit token word.
    // CEP:WHAT Returns the raw token word.
    // CEP:WHY Snapshots and side tables store tokens as plain words.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn bits(self) -> u64 {
        self.0
    }
}

/// One object identity record for the pre-collection snapshot.
#[derive(Debug, Clone)]
pub struct SnapRecord {
    /// The object offset before the collection.
    pub offset: u64,
    /// The token already assigned to the object, if any.
    pub token: Option<IdentityToken>,
    /// The object's reference slots, in slot order.
    pub slots: Vec<u64>,
}

/// A snapshot of the tokened object graph taken before a collection.
#[derive(Debug, Clone, Default)]
pub struct IdentitySnapshot {
    /// Root words before the collection.
    pub roots: Vec<u64>,
    /// One record per object visited by the pre-collection walk.
    pub records: Vec<SnapRecord>,
}

/// The identity side table: token assignment, reverse lookup, rebinding.
#[derive(Debug, Default)]
pub struct IdentityTable {
    forward: HashMap<u64, u64>,
    reverse: HashMap<u64, u64>,
    next: u64,
}

impl IdentityTable {
    /// Assigns the token for an object lazily; existing tokens are returned
    /// unchanged (design 6.2: assigned at first identity use, never
    /// recomputed, stable across evacuation).
    // CEP:WHAT Lazily assigns and returns the identity token of an object.
    // CEP:WHY Most objects never use identity; lazy assignment keeps the
    //        table small (design 6.10 cost model).
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for the null or out-of-window offset.
    // CEP:ASSUMES The offset is a live object.
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a07
    pub fn identity_of(&mut self, offset: u64) -> VomResult<IdentityToken> {
        if offset == 0 || offset >= 1 << 48 {
            return Err(VomError::core(KIND_BAD_REFERENCE));
        }
        if let Some(&t) = self.forward.get(&offset) {
            return Ok(IdentityToken(t));
        }
        let token = TOKEN_TAG | self.next;
        self.next += 1;
        self.forward.insert(offset, token);
        self.reverse.insert(token, offset);
        Ok(IdentityToken(token))
    }

    /// The current offset of a token, or an error for an unknown token.
    // CEP:WHAT Resolves a token to the object's current offset.
    // CEP:WHY Every identity observable resolves through the token plane.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for unknown tokens.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn offset_of(&self, token: IdentityToken) -> VomResult<u64> {
        self.reverse
            .get(&token.bits())
            .copied()
            .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))
    }

    /// The token assigned to an offset, if any (query only, no
    /// assignment; the reconciliation uses it to rebind moved objects).
    // CEP:WHAT Looks up an existing token by offset.
    // CEP:WHY The collection reconciliation rebinds tokens per moved
    //        object and must not force token assignment for unmoved or
    //        untokened offsets.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; untokened offsets return None.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn token_of(&self, offset: u64) -> Option<IdentityToken> {
        self.forward.get(&offset).map(|t| IdentityToken(*t))
    }

    /// The current offset of a raw token word, if the token is live
    /// (table query used by the weak and property reconciliation).
    // CEP:WHAT Looks up an offset by raw token word.
    // CEP:WHY Side tables store tokens as plain words; this query avoids
    //        reconstructing typed tokens at every reconciliation step.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; unknown words return None.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn offset_of_word(&self, token_word: u64) -> Option<u64> {
        self.reverse.get(&token_word).copied()
    }

    /// Whether the object already carries a token (no assignment).
    // CEP:WHAT Tests for an existing token without assigning one.
    // CEP:WHY The reconciliation walk must not force token assignment.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn has_token(&self, offset: u64) -> bool {
        self.forward.contains_key(&offset)
    }

    /// Rebinds a token to the object's new offset after evacuation. Called
    /// once per moved, tokened object by the reconciliation step; tokens
    /// are never recomputed, only re-pointed (invariant 5).
    // CEP:WHAT Rebinds one token to a new offset after a move.
    // CEP:WHY Evacuation changes addresses only; the token plane absorbs
    //        the change so identity comparisons stay stable.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE when the token is unknown.
    // CEP:ASSUMES The token belongs to exactly one live object.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn rebind(&mut self, token: IdentityToken, new_offset: u64) -> VomResult<()> {
        let old = self
            .reverse
            .get(&token.bits())
            .copied()
            .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))?;
        if old != new_offset {
            self.forward.remove(&old);
            self.reverse.insert(token.bits(), new_offset);
            self.forward.insert(new_offset, token.bits());
        }
        Ok(())
    }

    /// Drops the token entries of objects that did not survive a
    /// collection. Tokens are never reused, so uniqueness is preserved
    /// after pruning (design revision note 1).
    // CEP:WHAT Prunes token entries of dead objects.
    // CEP:WHY The token table is a GC-maintained structure; dead entries
    //        must not accumulate.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES survivors holds every live offset after the collection.
    // CEP:COST O(|tokens|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn prune_dead(&mut self, survivors: &HashSet<u64>) -> usize {
        let dead: Vec<u64> = self
            .reverse
            .keys()
            .copied()
            .collect::<Vec<u64>>()
            .into_iter()
            .filter(|t| {
                self.reverse
                    .get(t)
                    .is_some_and(|off| !survivors.contains(off))
            })
            .collect();
        let mut dropped: Vec<u64> = Vec::new();
        for t in &dead {
            if let Some(off) = self.reverse.remove(t) {
                self.forward.remove(&off);
                dropped.push(*t);
            }
        }
        dropped.len()
    }

    /// Number of live token entries.
    // CEP:WHAT Reports the live entry count.
    // CEP:WHY Tests and cost checks need the table size.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn len(&self) -> usize {
        self.reverse.len()
    }

    /// Whether the table holds no tokens.
    // CEP:WHAT Reports table emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn is_empty(&self) -> bool {
        self.reverse.is_empty()
    }
}

/// The identity hash of a token (splitmix64); deterministic and stable for
/// the token's lifetime, unlike address-derived hashes.
// CEP:WHAT Derives a stable identity hash from a token.
// CEP:WHY Hash containers keyed by identity need a stable hash that does
//        not depend on the object's address.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1): two mixes.
// CEP:EVIDENCE cargo test -p vortex-babel
pub fn identity_hash(token: IdentityToken) -> u64 {
    let mut z = token.bits().wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
