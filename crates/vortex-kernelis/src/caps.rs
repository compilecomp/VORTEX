// CEP:FILE crates/vortex-kernelis/src/caps.rs
// CEP:WHAT The per-environment capability surface and the owned 32-bit
//        token-format extension (design 6.8).
// CEP:WHY Per-environment isolation (invariant 3) needs one permission
//        representation for compile-time grant checks and runtime gates;
//        the extension flags are allocated here as the design owns them.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE check_grants returns the missing permission bits.
// CEP:ASSUMES Token width stays 64-bit: mask in the high half, index
//        narrowed into the low half (the design's owned repacking).
// CEP:COST O(1) mask algebra; O(methods) for required_mask.
// CEP:EVIDENCE cargo test -p vortex-kernelis
//! Capability surface and the 32-bit token-format extension.

use vortex_ugb::{CapReq, Program};

/// A 32-bit permission mask (the Kernelis-owned widened format).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PermMask(pub u32);

/// Extension flag: raw pointer values usable in value accessors.
pub const PERM_FOREIGN_RAW: u32 = 1 << 28;
/// Extension flag reserved for Babel Heap.
pub const PERM_FOREIGN_EXPOSE: u32 = 1 << 29;
/// Extension flag reserved for Babel Heap.
pub const PERM_FOREIGN_ROOT: u32 = 1 << 30;
/// Extension flag reserved for Babel Heap.
pub const PERM_POLYGLOT_EXPORT: u32 = 1 << 31;
/// The four extension bits, valid only with the extension enabled.
pub const EXTENDED_FLAGS: u32 =
    PERM_FOREIGN_RAW | PERM_FOREIGN_EXPOSE | PERM_FOREIGN_ROOT | PERM_POLYGLOT_EXPORT;

/// The UGB permission bit for a capability kind.
///
/// Bit positions are `ordinal - 1`, so the 17 UGB kinds occupy bits
/// 0..=16 of the low half; the four extension flags occupy the top nibble
/// of the high half. Tokens with extension flags are invalid on runtimes
/// without the extension (feature-set gate in `check_grants`).
// CEP:WHAT Maps a UGB capability kind to its permission bit.
// CEP:WHY One bit allocation drives grants, requirements, and diagnostics.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; ordinal space is closed (17 kinds).
// CEP:ASSUMES ordinals are 1..=17 (vortex-ugb).
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
pub fn perm_bit(c: CapReq) -> u32 {
    1u32 << (c.ordinal() - 1)
}

/// The union of every capability a unit requires: each method's entry
/// capabilities plus the unit-level extended requirement carried by the
/// token-format extension.
// CEP:WHAT Computes a unit's required permission mask.
// CEP:WHY The compile-time precondition (design 6.2) checks grants
//        against requirements before any planning work happens.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES Method env_caps were verified against instruction caps.
// CEP:COST O(methods).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a03
pub fn required_mask(program: &Program, unit_extra: PermMask) -> PermMask {
    let mut m = unit_extra.0;
    for method in &program.methods {
        for cap in &method.env_caps {
            m |= perm_bit(*cap);
        }
        for fd in program.ffi_table.iter() {
            for cap in &fd.caps_required {
                m |= perm_bit(*cap);
            }
        }
    }
    PermMask(m)
}

/// Grants check: returns the missing permission bits (empty = granted).
///
/// Extension flags required while the extension is disabled count as
/// missing (the declared feature-set gate of design 6.8).
// CEP:WHAT Checks a required mask against the environment grants.
// CEP:WHY Missing bits become the diagnostic aux payload for
//        VORTEX_ERR_CAPABILITY (one bit position per missing grant).
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; missing bits are data, not errors here.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a04
pub fn check_grants(required: PermMask, granted: PermMask, extension_enabled: bool) -> u32 {
    let mut missing = required.0 & !granted.0;
    if !extension_enabled {
        missing &= !EXTENDED_FLAGS;
        missing |= required.0 & EXTENDED_FLAGS;
    }
    missing
}

/// Packs a capability token: mask in the high 32 bits, index narrowed
/// into the low 32 bits (the owned repacking of design 6.8).
// CEP:WHAT Packs a 64-bit capability token from mask and index.
// CEP:WHY Token width stays 64-bit; the widened mask is accommodated by
//        narrowing the index field, per the owned format change.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; fields are exact-width integers.
// CEP:ASSUMES None.
// CEP:COST O(1): one shift, one or.
// CEP:EVIDENCE cargo test -p vortex-kernelis
pub fn pack_token(mask: PermMask, index: u32) -> u64 {
    ((mask.0 as u64) << 32) | index as u64
}

/// Unpacks a capability token into (mask, index).
// CEP:WHAT Unpacks a 64-bit capability token.
// CEP:WHY Inverse of pack_token for hosts holding tokens.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
pub fn unpack_token(t: u64) -> (PermMask, u32) {
    (PermMask((t >> 32) as u32), t as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Grant checks: missing bits, extension gating, token round trip.
    // CEP:WHAT Tests the capability algebra.
    // CEP:WHY The extension gate must reject foreign flags when disabled
    //        (design 6.8 feature-set check).
    // CEP:STATUS complete
    // CEP:FAILURE Assertion failure only.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    #[test]
    fn grants_and_tokens() {
        let req = PermMask(perm_bit(CapReq::MemAlloc) | perm_bit(CapReq::MemRead));
        let got = PermMask(perm_bit(CapReq::MemAlloc));
        assert_eq!(check_grants(req, got, false), perm_bit(CapReq::MemRead));
        assert_eq!(check_grants(req, req, false), 0);
        let ext = PermMask(PERM_FOREIGN_RAW);
        assert_eq!(
            check_grants(ext, PermMask(PERM_FOREIGN_RAW), false),
            PERM_FOREIGN_RAW
        );
        assert_eq!(check_grants(ext, PermMask(PERM_FOREIGN_RAW), true), 0);
        let t = pack_token(ext, 7);
        assert_eq!(unpack_token(t), (ext, 7));
    }
}
