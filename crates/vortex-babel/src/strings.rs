// CEP:FILE crates/vortex-babel/src/strings.rs
// CEP:WHAT WTF-8 canonical string encoding for the shared heap: UTF-16 to
//        WTF-8 conversion, lone-surrogate detection, WTF-8 to UTF-16
//        decoding, and the per-string flag bits stored in string objects.
// CEP:WHY Design 6.3: canonical string storage is WTF-8 with per-string
//        flags (ASCII / UTF-16-representable / contains-lone-surrogates);
//        JS lone surrogates are preserved exactly (revision note 6). A
//        UTF-8-only canonicalization cannot round-trip JS strings and is
//        rejected by the design.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Decoding returns None for malformed WTF-8; encoding is total
//        over every u16 sequence.
// CEP:ASSUMES Input units are u16 as in JS strings; the WTF-8 surrogate
//        range 0xD800..0xE000 is encoded in three bytes like the WTF-8
//        specification requires.
// CEP:COST Encoding O(units); decoding O(bytes).
// CEP:EVIDENCE cargo test -p vortex-babel
//! WTF-8 canonical strings (design 6.3).

/// Flag: canonical bytes are pure ASCII.
pub const STR_FLAG_ASCII: u32 = 0x1;
/// Flag: at least one non-ASCII byte; the UTF-16 view is non-trivial.
pub const STR_FLAG_UTF16_REPRESENTABLE: u32 = 0x2;
/// Flag: contains lone surrogates preserved exactly (JS binary-as-string
/// channel).
pub const STR_FLAG_LONE_SURROGATES: u32 = 0x4;

/// True when `u` is a high surrogate unit.
fn is_high(u: u16) -> bool {
    (0xD800..0xDC00).contains(&u)
}

/// True when `u` is a low surrogate unit.
fn is_low(u: u16) -> bool {
    (0xDC00..0xE000).contains(&u)
}

/// Appends the UTF-8/WTF-8 encoding of one code point. Surrogate code
/// points take the three-byte WTF-8 form; astral scalars take four bytes.
// CEP:WHAT Encodes one code point as WTF-8 bytes.
// CEP:WHY WTF-8 extends UTF-8 with the surrogate range so lone surrogates
//        survive canonicalization.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the input is any u32 below 0x8000_0000.
// CEP:ASSUMES cp is a Unicode scalar value or a surrogate code point.
// CEP:COST O(1): at most four pushes.
// CEP:EVIDENCE cargo test -p vortex-babel
fn push_scalar(bytes: &mut Vec<u8>, cp: u32) {
    if cp < 0x80 {
        bytes.push(cp as u8);
    } else if cp < 0x800 {
        bytes.push(0xC0 | (cp >> 6) as u8);
        bytes.push(0x80 | (cp & 0x3F) as u8);
    } else if cp < 0x1_0000 {
        bytes.push(0xE0 | (cp >> 12) as u8);
        bytes.push(0x80 | ((cp >> 6) & 0x3F) as u8);
        bytes.push(0x80 | (cp & 0x3F) as u8);
    } else {
        bytes.push(0xF0 | (cp >> 18) as u8);
        bytes.push(0x80 | ((cp >> 12) & 0x3F) as u8);
        bytes.push(0x80 | ((cp >> 6) & 0x3F) as u8);
        bytes.push(0x80 | (cp & 0x3F) as u8);
    }
}

/// Whether the UTF-16 sequence contains a lone surrogate: a high surrogate
/// not followed by a low surrogate, or a low surrogate at all.
// CEP:WHAT Detects lone surrogates in a UTF-16 sequence.
// CEP:WHY The string flag word records their presence (design 6.3) and
//        alloc_string conditions the flag on it.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(units).
// CEP:EVIDENCE cargo test -p vortex-babel
pub fn has_lone_surrogates(units: &[u16]) -> bool {
    let mut i = 0usize;
    while i < units.len() {
        let u = units[i];
        if is_high(u) {
            let paired = i + 1 < units.len() && is_low(units[i + 1]);
            if !paired {
                return true;
            }
            i += 2;
        } else if is_low(u) {
            return true;
        } else {
            i += 1;
        }
    }
    false
}

/// Encodes a UTF-16 sequence as canonical WTF-8 bytes with the flag word.
/// Paired surrogates become the astral scalar; lone surrogates keep their
/// exact code point in the WTF-8 surrogate form.
// CEP:WHAT Converts UTF-16 units to WTF-8 bytes and flags.
// CEP:WHY One canonical byte string serves every lens view (design 6.3);
//        JS lone surrogates must survive unchanged.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; every u16 sequence has a WTF-8 image.
// CEP:ASSUMES None.
// CEP:COST O(units).
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a11
pub fn wtf8_from_utf16(units: &[u16]) -> (Vec<u8>, u32) {
    let mut bytes = Vec::with_capacity(units.len());
    let mut i = 0usize;
    while i < units.len() {
        let u = units[i];
        if is_high(u) && i + 1 < units.len() && is_low(units[i + 1]) {
            let cp = 0x1_0000 + (((u - 0xD800) as u32) << 10) + (units[i + 1] - 0xDC00) as u32;
            push_scalar(&mut bytes, cp);
            i += 2;
        } else {
            push_scalar(&mut bytes, u as u32);
            i += 1;
        }
    }
    let mut flags = 0u32;
    if bytes.iter().any(|b| *b >= 0x80) {
        flags |= STR_FLAG_UTF16_REPRESENTABLE;
    }
    if has_lone_surrogates(units) {
        flags |= STR_FLAG_LONE_SURROGATES;
    }
    (bytes, flags)
}

/// Decodes WTF-8 bytes back to UTF-16 units; astral scalars become
/// surrogate pairs and WTF-8 surrogate bytes become lone surrogate units,
/// so the result round-trips through `wtf8_from_utf16`. Returns None for
/// a malformed sequence (truncated or overlong continuation bytes).
// CEP:WHAT Decodes WTF-8 bytes to UTF-16 units.
// CEP:WHY Python str and JS string views read the same canonical bytes and
//        must observe identical UTF-16 content.
// CEP:STATUS complete
// CEP:FAILURE None for malformed WTF-8.
// CEP:ASSUMES None.
// CEP:COST O(bytes).
// CEP:EVIDENCE cargo test -p vortex-babel
// CEP:ID: BABEL-a39
pub fn wtf8_to_utf16(bytes: &[u8]) -> Option<Vec<u16>> {
    let mut units = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        let (cp, len) = if b < 0x80 {
            (b as u32, 1usize)
        } else if b < 0xE0 {
            let cont = bytes.get(i + 1).copied()?;
            if cont & 0xC0 != 0x80 {
                return None;
            }
            if b < 0xC2 {
                return None;
            }
            (((b as u32 & 0x1F) << 6) | (cont as u32 & 0x3F), 2)
        } else if b < 0xF0 {
            let c1 = bytes.get(i + 1).copied()?;
            let c2 = bytes.get(i + 2).copied()?;
            if c1 & 0xC0 != 0x80 || c2 & 0xC0 != 0x80 {
                return None;
            }
            (
                ((b as u32 & 0x0F) << 12) | ((c1 as u32 & 0x3F) << 6) | (c2 as u32 & 0x3F),
                3,
            )
        } else if b < 0xF5 {
            let c1 = bytes.get(i + 1).copied()?;
            let c2 = bytes.get(i + 2).copied()?;
            let c3 = bytes.get(i + 3).copied()?;
            if c1 & 0xC0 != 0x80 || c2 & 0xC0 != 0x80 || c3 & 0xC0 != 0x80 {
                return None;
            }
            (
                ((b as u32 & 0x07) << 18)
                    | ((c1 as u32 & 0x3F) << 12)
                    | ((c2 as u32 & 0x3F) << 6)
                    | (c3 as u32 & 0x3F),
                4,
            )
        } else {
            return None;
        };
        i += len;
        if cp >= 0x1_0000 {
            let v = cp - 0x1_0000;
            units.push(0xD800 + (v >> 10) as u16);
            units.push(0xDC00 + (v & 0x3FF) as u16);
        } else {
            units.push(cp as u16);
        }
    }
    Some(units)
}
