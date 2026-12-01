// CEP:FILE crates/vortex-runtime/src/caps_ext.rs
// CEP:WHAT The capability token-format extension: 32-bit permission mask
//        with the foreign/polyglot flag set, a narrowed 16-bit index
//        Token32 layout, the extended-permission side table, and the
//        feature-set format gate (Kernelis 6.8; Babel Heap 6.5).
// CEP:WHY The 16-bit mask is fully allocated and cannot express
//        raw-pointer access or polyglot exposure; widening to 32 bits
//        keeps the token 64 bits wide and the O(1) check semantics.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed CapError values for gate violations and invalid
//        tokens; base-format behavior is unchanged.
// CEP:ASSUMES Token width stays 64 bits; extended and base formats never
//        coexist in one process (declared feature-set gate).
// CEP:COST check32 O(1): one entry load plus mask comparisons.
// CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
//! Capability token-format extension (Kernelis 6.8).

use crate::caps::{CapError, Gct, Token};

/// Extended permission bit: raw pointer values usable in accessors.
pub const PERM_FOREIGN_RAW: u32 = 0x0001_0000;
/// Extended permission bit: raw-pointer exposure cells (Babel Heap 6.5).
pub const PERM_FOREIGN_EXPOSE: u32 = 0x0002_0000;
/// Extended permission bit: registering foreign roots.
pub const PERM_FOREIGN_ROOT: u32 = 0x0004_0000;
/// Extended permission bit: polyglot export (Babel Heap reserved).
pub const PERM_POLYGLOT_EXPORT: u32 = 0x0008_0000;
/// The union of bits above the base 16-bit mask.
pub const EXTENDED_FLAG_MASK: u32 = 0xFFFF_0000;

/// The declared capability format of a process (Kernelis 6.8: feature-set
/// gating ensures old and new formats never coexist).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityFormat {
    /// The base 16-bit permission mask.
    Base,
    /// The extended 32-bit permission mask.
    Extended,
}

/// A 64-bit token in the extended format: flags 0-31 (32-bit mask),
/// index 32-47 (16-bit, narrowed by the added flag bits), generation
/// 48-63. Constructed only by the runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Token32(u64);

impl Token32 {
    /// Packs an extended-format token.
    // CEP:WHAT Packs fields into the extended token word.
    // CEP:WHY The widened mask is accommodated by narrowing the index
    //        field by the added flag bits (Kernelis 6.8).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES index fits 16 bits; generation fits 16 bits.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    #[inline]
    pub fn make(gct_index: u16, generation: u16, permission_flags: u32) -> Token32 {
        Token32(
            (permission_flags as u64) & 0xFFFF_FFFF
                | ((gct_index as u64) << 32)
                | ((generation as u64) << 48),
        )
    }

    /// The 32-bit permission flags.
    // CEP:WHAT Returns the 32-bit permission flags.
    // CEP:WHY Extended checks compare the widened mask.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    #[inline]
    pub fn flags(self) -> u32 {
        (self.0 & 0xFFFF_FFFF) as u32
    }

    /// The narrowed 16-bit GCT index.
    // CEP:WHAT Returns the 16-bit table index.
    // CEP:WHY Entry resolution stays one load.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    #[inline]
    pub fn index(self) -> u16 {
        ((self.0 >> 32) & 0xFFFF) as u16
    }

    /// The 16-bit generation stamp.
    // CEP:WHAT Returns the generation field.
    // CEP:WHY Generation mismatch is the revocation fast path.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    #[inline]
    pub fn generation(self) -> u16 {
        ((self.0 >> 48) & 0xFFFF) as u16
    }

    /// The raw word.
    // CEP:WHAT Returns the raw 64-bit word.
    // CEP:WHY Frames store tokens as opaque words.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    #[inline]
    pub fn bits(self) -> u64 {
        self.0
    }

    /// Whether a raw token word carries any extended-format flag.
    // CEP:WHAT Detects extended flags in a token word.
    // CEP:WHY Unit verification rejects extended tokens on runtimes
    //        without the extension (declared feature-set check).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    #[inline]
    pub fn carries_extended_flags(word: u64) -> bool {
        (word & EXTENDED_FLAG_MASK as u64) != 0
    }
}

/// The feature-set format gate (Kernelis 6.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatGate {
    format: CapabilityFormat,
}

impl FormatGate {
    /// A gate in the declared format.
    // CEP:WHAT Constructs the format gate.
    // CEP:WHY One gate object carries the process feature set.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn new(format: CapabilityFormat) -> FormatGate {
        FormatGate { format }
    }

    /// The declared format.
    // CEP:WHAT Reports the declared format.
    // CEP:WHY Unit verification consults it.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn format(&self) -> CapabilityFormat {
        self.format
    }

    /// Whether raw words with extended flags are acceptable.
    // CEP:WHAT Validates token words against the declared feature set.
    // CEP:WHY Tokens with extended flags are invalid on runtimes
    //        compiled without the extension.
    // CEP:STATUS complete
    // CEP:FAILURE CapError::InvalidToken for a rejected word.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn admit_word(&self, word: u64) -> Result<(), CapError> {
        if Token32::carries_extended_flags(word) && self.format != CapabilityFormat::Extended {
            return Err(CapError::InvalidToken);
        }
        Ok(())
    }
}

/// Extended permission masks keyed by GCT index (parallel side table;
/// the base GctEntry mask field is unchanged for compatibility).
#[derive(Debug, Default)]
pub struct ExtendedPermTable {
    masks: std::collections::HashMap<u32, u32>,
}

impl ExtendedPermTable {
    /// Sets the extended mask of an entry index.
    // CEP:WHAT Records the 32-bit mask of one entry.
    // CEP:WHY The extended flags have no base-entry field to live in.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn set(&mut self, index: u32, mask: u32) {
        self.masks.insert(index, mask);
    }

    /// The extended mask of an entry (0 when absent).
    // CEP:WHAT Reads the 32-bit mask of one entry.
    // CEP:WHY check32 intersects against this mask.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
    pub fn get(&self, index: u32) -> u32 {
        self.masks.get(&index).copied().unwrap_or(0)
    }
}

/// Mints a root token in the extended format: the base entry carries the
/// low 16 bits, the side table carries the full 32-bit mask, and the gate
/// must declare the extended format.
// CEP:WHAT Creates an extended-format root capability.
// CEP:WHY Kernelis owns the token-format extension; minting is the only
//        construction path (unforgeability P1).
// CEP:STATUS complete
// CEP:FAILURE CapError::InvalidToken when the gate is not Extended;
//        base Gct allocation failures propagate.
// CEP:ASSUMES mask32 low bits match the base permission vocabulary.
// CEP:ID: MEM-z08
// CEP:COST O(1) amortized.
// CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
pub fn make_root32(
    gct: &mut Gct,
    ext: &mut ExtendedPermTable,
    gate: &FormatGate,
    resource: u64,
    mask32: u32,
) -> Result<Token32, CapError> {
    if gate.format() != CapabilityFormat::Extended {
        return Err(CapError::InvalidToken);
    }
    let base_mask = mask32 as u16;
    let token = gct.make_root(resource, base_mask)?;
    let idx = token.index();
    ext.set(idx, mask32);
    Ok(Token32::make(idx as u16, token.generation(), mask32))
}

/// The O(1) check over an extended token: generation and status resolve
/// through the base table, the low 16 permission bits through the base
/// check, and the extended bits through the side table.
// CEP:WHAT Validates an extended token against a required permission set.
// CEP:WHY Check semantics are unchanged: one entry load plus mask
//        comparisons (Kernelis 6.8).
// CEP:STATUS complete
// CEP:FAILURE Typed CapError for every rejection shape.
// CEP:ASSUMES The token was minted by make_root32.
// CEP:ID: MEM-z09
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
pub fn check32(
    gct: &Gct,
    ext: &ExtendedPermTable,
    token: Token32,
    required: u32,
) -> Result<(), CapError> {
    let base = Token::make(
        token.index() as u32,
        token.generation(),
        (required & 0xFFFF) as u16,
    );
    // A base check with the required low bits validates generation,
    // status, and the base mask intersection in one call.
    let base_mask_only = Token::make(token.index() as u32, token.generation(), 0);
    gct.check(base_mask_only, 0)?;
    gct.check(base, (required & 0xFFFF) as u16)?;
    let mask = ext.get(token.index() as u32);
    if (required & EXTENDED_FLAG_MASK) & !mask != 0 {
        return Err(CapError::InsufficientPermission);
    }
    if token.flags() & required != required {
        return Err(CapError::InsufficientPermission);
    }
    Ok(())
}

/// Attenuates an extended token to a subset permission set; the child
/// mask must stay within the parent's 32-bit mask.
// CEP:WHAT Derives an extended child token with subset permissions.
// CEP:WHY P3 attenuation monotonicity must hold over the widened mask.
// CEP:STATUS complete
// CEP:FAILURE CapError::InvalidAttenuation for non-subsets; base errors
//        propagate.
// CEP:ASSUMES None.
// CEP:ID: MEM-z10
// CEP:COST O(depth) for the base depth walk, bounded by 256.
// CEP:EVIDENCE cargo test -p vortex-runtime --test extensions
pub fn attenuate32(
    gct: &mut Gct,
    ext: &ExtendedPermTable,
    parent: Token32,
    new_permissions: u32,
) -> Result<Token32, CapError> {
    let pidx = parent.index() as u32;
    if new_permissions & !parent.flags() != 0 {
        return Err(CapError::InvalidAttenuation);
    }
    if new_permissions & !ext.get(pidx) != 0 {
        return Err(CapError::InvalidAttenuation);
    }
    let base_parent = Token::make(pidx, parent.generation(), parent.flags() as u16);
    let child = gct.attenuate(base_parent, (new_permissions & 0xFFFF) as u16)?;
    let child_idx = child.index();
    let parent_mask = ext.get(pidx);
    let _ = ext.get(child_idx);
    Ok(Token32::make(
        child_idx as u16,
        child.generation(),
        new_permissions & parent_mask,
    ))
}
