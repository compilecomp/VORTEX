// CEP:FILE crates/vortex-runtime/src/side_tables.rs
// CEP:WHAT GC-maintained token side tables: the identity token table,
//        property-map, weak-reference, and finalizer registries keyed by
//        64-bit VM-unique identity tokens (Babel Heap 6.3, 6.9 fix 11).
// CEP:WHY Identity observables are defined over the token plane, never
//        over addresses; the tables are GC-rooted runtime structures the
//        collector enumerates in its root set and prunes after eviction.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed errors for unknown tokens; entries for collected
//        objects are removed by release_freed, never left stale.
// CEP:ASSUMES Object offsets are NV-1 arena offsets; tokens are assigned
//        lazily at first identity use and never recomputed.
// CEP:COST Token assignment O(1) amortized; lookup O(1) average.
// CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
//! Identity token side tables maintained by the GC (Babel Heap 6.3).

use std::collections::HashMap;

/// Side-table failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideTableError {
    /// The token does not name a live identity entry.
    UnknownToken,
    /// The token names an entry already released by the collector.
    StaleToken,
}

/// One identity entry: the object offset the token was minted for and
/// the per-lens registries attached to it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct IdentityEntry {
    object: usize,
    properties: Vec<(u64, u64)>,
    weak_ref: Option<usize>,
    finalizer_epoch: Option<u64>,
}

/// The GC-rooted side-table set: identity tokens, property maps,
/// weakref registrations, and finalizer epochs (Babel Heap 6.9 fix 11).
#[derive(Debug, Default)]
pub struct TokenTables {
    by_token: HashMap<u64, IdentityEntry>,
    by_object: HashMap<usize, u64>,
    next_token: u64,
}

impl TokenTables {
    /// Creates an empty table set.
    // CEP:WHAT Initializes the token side tables.
    // CEP:WHY Token assignment starts from a deterministic sequence.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn new() -> TokenTables {
        TokenTables {
            by_token: HashMap::new(),
            by_object: HashMap::new(),
            next_token: 1,
        }
    }

    /// Assigns the identity token of an object, creating the entry on
    /// first identity use; the token is stable across evacuation because
    /// it is keyed, never recomputed, and forwarding affects addresses
    /// only (Babel 6.2 invariant 5).
    // CEP:WHAT Mints or returns the 64-bit identity token of an object.
    // CEP:WHY Identity observables (is, ===, id(), WeakMap) resolve over
    //        the token plane with O(1) amortized assignment.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES Object offsets live in the arena; evacuation updates
    //        the address mapping through retarget.
    // CEP:ID: MEM-z05
    // CEP:COST O(1) amortized.
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn identity_token(&mut self, object: usize) -> u64 {
        if let Some(t) = self.by_object.get(&object) {
            return *t;
        }
        let token = self.next_token;
        self.next_token = self.next_token.wrapping_add(1).max(1);
        self.by_object.insert(object, token);
        self.by_token.insert(
            token,
            IdentityEntry {
                object,
                properties: Vec::new(),
                weak_ref: None,
                finalizer_epoch: None,
            },
        );
        token
    }

    /// Whether an object has an identity token.
    // CEP:WHAT Reports lazy token assignment state.
    // CEP:WHY Most objects never identity-hash; the GC prunes only
    //        tokenized entries.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn is_tokenized(&self, object: usize) -> bool {
        self.by_object.contains_key(&object)
    }

    /// Retargets a token to the post-evacuation address; the token and
    /// every attached registry survive unchanged.
    // CEP:WHAT Updates the address a token maps to after evacuation.
    // CEP:WHY Forwarding resolution affects addresses only, never tau.
    // CEP:STATUS complete
    // CEP:FAILURE SideTableError::UnknownToken for unminted tokens.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn retarget(&mut self, token: u64, new_object: usize) -> Result<(), SideTableError> {
        let entry = self
            .by_token
            .get_mut(&token)
            .ok_or(SideTableError::UnknownToken)?;
        self.by_object.remove(&entry.object);
        entry.object = new_object;
        self.by_object.insert(new_object, token);
        Ok(())
    }

    /// Records a property-map entry under a token (per-lens key stores
    /// stay separate; this is the shared VOM store).
    // CEP:WHAT Adds one property entry under an identity token.
    // CEP:WHY Property maps are token-keyed side tables, not header
    //        fields (header neutrality invariant 1).
    // CEP:STATUS complete
    // CEP:FAILURE SideTableError::UnknownToken.
    // CEP:ASSUMES None.
    // CEP:COST O(properties of the token).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn set_property(&mut self, token: u64, key: u64, value: u64) -> Result<(), SideTableError> {
        let entry = self
            .by_token
            .get_mut(&token)
            .ok_or(SideTableError::UnknownToken)?;
        match entry.properties.iter().position(|(k, _)| *k == key) {
            Some(i) => entry.properties[i].1 = value,
            None => entry.properties.push((key, value)),
        }
        Ok(())
    }

    /// Registers a weak reference slot under a token.
    // CEP:WHAT Attaches a weakref slot to an identity.
    // CEP:WHY Weakrefs are token-keyed and pruned by the collector.
    // CEP:STATUS complete
    // CEP:FAILURE SideTableError::UnknownToken.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn register_weak(&mut self, token: u64, slot: usize) -> Result<(), SideTableError> {
        let entry = self
            .by_token
            .get_mut(&token)
            .ok_or(SideTableError::UnknownToken)?;
        entry.weak_ref = Some(slot);
        Ok(())
    }

    /// Registers a finalizer epoch under a token.
    // CEP:WHAT Attaches a finalizer registration.
    // CEP:WHY One finalizer registry, epoch-ordered across languages.
    // CEP:STATUS complete
    // CEP:FAILURE SideTableError::UnknownToken.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn register_finalizer(&mut self, token: u64, epoch: u64) -> Result<(), SideTableError> {
        let entry = self
            .by_token
            .get_mut(&token)
            .ok_or(SideTableError::UnknownToken)?;
        entry.finalizer_epoch = Some(epoch);
        Ok(())
    }

    /// The address a token currently maps to.
    // CEP:WHAT Resolves a token to its object address.
    // CEP:WHY Identity probes and the GC root walk use it.
    // CEP:STATUS complete
    // CEP:FAILURE SideTableError::UnknownToken or StaleToken.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn object_of(&self, token: u64) -> Result<usize, SideTableError> {
        self.by_token
            .get(&token)
            .map(|e| e.object)
            .ok_or(SideTableError::UnknownToken)
    }

    /// The token of an object, if minted.
    // CEP:WHAT Looks up the token minted for an object.
    // CEP:WHY Evacuation retargets by token, not by scan.
    // CEP:STATUS complete
    // CEP:FAILURE None for never-tokenized objects.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn token_of(&self, object: usize) -> Option<u64> {
        self.by_object.get(&object).copied()
    }

    /// The weakref slot registered under a token.
    // CEP:WHAT Reads a token's weakref slot.
    // CEP:WHY Weak processing clears slots of dead identities.
    // CEP:STATUS complete
    // CEP:FAILURE SideTableError::UnknownToken or StaleToken.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn weak_slot_of(&self, token: u64) -> Result<Option<usize>, SideTableError> {
        self.by_token
            .get(&token)
            .map(|e| e.weak_ref)
            .ok_or(SideTableError::UnknownToken)
    }

    /// The finalizer epoch registered under a token.
    // CEP:WHAT Reads a token's finalizer epoch.
    // CEP:WHY Epoch-ordered finalization drains the registry in order.
    // CEP:STATUS complete
    // CEP:FAILURE SideTableError::UnknownToken or StaleToken.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn finalizer_epoch_of(&self, token: u64) -> Result<Option<u64>, SideTableError> {
        self.by_token
            .get(&token)
            .map(|e| e.finalizer_epoch)
            .ok_or(SideTableError::UnknownToken)
    }

    /// The GC root set contribution: every tokenized object address the
    /// collector must treat as rooted (identity, property, weakref, and
    /// finalizer state is live runtime structure).
    // CEP:WHAT Enumerates the side tables' rooted object addresses.
    // CEP:WHY Babel 6.9 fix 11 declares the side tables GC-rooted; the
    //        collector merges them into its root set.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(entries).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn rooted_objects(&self) -> Vec<usize> {
        self.by_token.values().map(|e| e.object).collect()
    }

    /// Removes every entry whose object address appears in `freed`; the
    /// collector calls this after reclamation so no stale token remains.
    // CEP:WHAT Prunes side-table entries for collected objects.
    // CEP:WHY Stale identity entries would alias reused addresses.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES freed holds the addresses of reclaimed objects.
    // CEP:ID: MEM-z06
    // CEP:COST O(entries + |freed|).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn release_freed(&mut self, freed: &[usize]) -> usize {
        let mut removed = 0usize;
        for obj in freed {
            if let Some(token) = self.by_object.remove(obj) {
                self.by_token.remove(&token);
                removed += 1;
            }
        }
        removed
    }

    /// Live identity entry count.
    // CEP:WHAT Reports live identity entries.
    // CEP:WHY Tests verify prune behavior.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn len(&self) -> usize {
        self.by_token.len()
    }

    /// Whether no identities are live.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn is_empty(&self) -> bool {
        self.by_token.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // CEP:WHAT Identity tokens are assigned lazily and stay stable per object.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    #[test]
    fn token_assignment_is_lazy_and_stable() {
        let mut t = TokenTables::new();
        assert!(!t.is_tokenized(0x1000));
        let tok = t.identity_token(0x1000);
        assert_eq!(t.identity_token(0x1000), tok);
        assert_ne!(t.identity_token(0x2000), tok);
    }

    // CEP:WHAT Retargeting preserves the registered side-table entries.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    #[test]
    fn retarget_preserves_registries() {
        let mut t = TokenTables::new();
        let tok = t.identity_token(0x10);
        let _ = t.register_weak(tok, 0x777);
        let _ = t.retarget(tok, 0x20);
        assert_eq!(t.object_of(tok), Ok(0x20));
        assert_eq!(t.weak_slot_of(tok), Ok(Some(0x777)));
    }

    // CEP:WHAT Releasing freed objects prunes every registry entry for them.
    // CEP:WHY The owned extension must fail loudly when its invariant breaks.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime
    #[test]
    fn release_freed_prunes_all_state() {
        let mut t = TokenTables::new();
        let tok = t.identity_token(0x30);
        let _ = t.register_finalizer(tok, 9);
        assert_eq!(t.release_freed(&[0x30]), 1);
        assert!(t.is_empty());
        assert_eq!(t.object_of(tok), Err(SideTableError::UnknownToken));
    }
}
