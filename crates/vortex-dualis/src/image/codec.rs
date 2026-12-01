// CEP:FILE crates/vortex-dualis/src/image/codec.rs
// CEP:WHAT The deterministic local image encoding: plan serialization,
//        typed decoding of the loaded bytes, and the state-byte mapping
//        that carries entry lifecycle across the round trip (design 6.3).
// CEP:WHY The shipped image must round-trip bit-exactly so a decoded boot
//        equals the built one (duality transparency at the model level);
//        corrupt or truncated input must be refused, never guessed through.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed `ImageDecodeError` for bad magic, bad version,
//        truncation, trailing bytes, or out-of-domain bytes.
// CEP:ASSUMES The byte encoding is the local deterministic model of the
//        real image format (AOT Native Image Subsystem 6.3-6.11).
// CEP:COST Encode/decode O(|image model|).
// CEP:EVIDENCE cargo test -p vortex-dualis
//! Deterministic encode/decode of the image plan model.

use crate::image::{
    ImageDecodeError, ImageFunction, ImagePlan, JitConfig, ProtectionState, Sections,
};
use crate::ledger::{CodeRange, EntryState, FiredCause, KindRegistry, LedgerEntry, WorldMode};

impl ImagePlan {
    /// Encodes the plan into the deterministic local image bytes.
    // CEP:WHAT Serializes the full plan model, little-endian, tagged.
    // CEP:WHY The shipped image must round-trip bit-exactly so a decoded
    //        boot equals the built one (duality transparency at the model
    //        level); the real format is the AOT subsystem's.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; allocation growth is the only effect.
    // CEP:ASSUMES None.
    // CEP:COST O(|image model|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a08
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"VDX1");
        out.extend_from_slice(&1u16.to_le_bytes());
        put_u32(&mut out, self.functions.len() as u32);
        for f in &self.functions {
            put_u32(&mut out, f.method);
            put_u32(&mut out, f.entry_pc);
            put_u32(&mut out, f.code_bytes);
            put_u32(&mut out, f.loop_headers.len() as u32);
            for h in &f.loop_headers {
                put_u32(&mut out, *h);
            }
        }
        for v in [
            self.sections.image_bytes,
            self.sections.code_bytes,
            self.sections.patch_bytes,
            self.sections.ledger_bytes,
            self.sections.jitcfg_bytes,
        ] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.push(u8::from(self.jit.stripped));
        out.push(self.jit.tiers_enabled);
        out.extend_from_slice(&self.jit.budget_per_node_ns.to_le_bytes());
        out.push(match self.world_pinned {
            None => 0,
            Some(WorldMode::Closed) => 1,
            Some(WorldMode::Open) => 2,
        });
        put_u32(&mut out, self.patch_targets.len() as u32);
        for t in &self.patch_targets {
            put_u32(&mut out, *t);
        }
        put_u32(&mut out, self.ledger_template.len() as u32);
        for e in &self.ledger_template {
            put_u16(&mut out, e.kind.kind_key());
            put_u32(&mut out, e.subject);
            out.push(u8::from(e.profile_biased));
            match e.payload {
                None => out.push(0),
                Some(v) => {
                    out.push(1);
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
            put_u32(&mut out, e.ranges.len() as u32);
            for r in &e.ranges {
                put_u32(&mut out, r.start);
                put_u32(&mut out, r.end);
            }
            out.push(state_byte(e.state));
        }
        out
    }

    /// Decodes plan bytes produced by `encode`.
    // CEP:WHAT Parses the local image model back into a plan.
    // CEP:WHY Boot consumes the loaded image; corrupt or truncated input
    //        must be refused with a typed error, never guessed through.
    // CEP:STATUS complete
    // CEP:FAILURE Typed `ImageDecodeError` for bad magic, bad version,
    //        truncation, trailing bytes, or out-of-domain bytes.
    // CEP:ASSUMES Input bytes come from `encode` or an equivalent writer.
    // CEP:COST O(|image model|).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    // CEP:ID: DUALIS-a09
    pub fn decode(bytes: &[u8]) -> Result<ImagePlan, ImageDecodeError> {
        if bytes.len() < 6 || &bytes[..4] != b"VDX1" {
            return Err(ImageDecodeError::BadMagic);
        }
        if u16::from_le_bytes([bytes[4], bytes[5]]) != 1 {
            return Err(ImageDecodeError::BadVersion);
        }
        let mut r = Reader {
            bytes,
            pos: 6usize,
        };
        let fn_count = r.u32()?;
        let mut functions = Vec::new();
        for _ in 0..fn_count {
            let method = r.u32()?;
            let entry_pc = r.u32()?;
            let code_bytes = r.u32()?;
            let headers = r.u32()?;
            let mut loop_headers = Vec::new();
            for _ in 0..headers {
                loop_headers.push(r.u32()?);
            }
            functions.push(ImageFunction {
                method,
                entry_pc,
                code_bytes,
                loop_headers,
            });
        }
        let sections = Sections {
            image_bytes: r.u64()?,
            code_bytes: r.u64()?,
            patch_bytes: r.u64()?,
            ledger_bytes: r.u64()?,
            jitcfg_bytes: r.u64()?,
        };
        let stripped = r.byte()? == 1;
        let tiers_enabled = r.byte()?;
        let budget_per_node_ns = r.u64()?;
        let jit = JitConfig {
            stripped,
            tiers_enabled,
            budget_per_node_ns,
        };
        let world_pinned = match r.byte()? {
            0 => None,
            1 => Some(WorldMode::Closed),
            2 => Some(WorldMode::Open),
            _ => return Err(ImageDecodeError::BadEncoding),
        };
        let target_count = r.u32()?;
        let mut patch_targets = Vec::new();
        for _ in 0..target_count {
            patch_targets.push(r.u32()?);
        }
        let entry_count = r.u32()?;
        let mut ledger_template = Vec::new();
        for id in 0..entry_count {
            let key = r.u16()?;
            let Some(kind) = KindRegistry::complete().kind_of(key) else {
                return Err(ImageDecodeError::BadEncoding);
            };
            let subject = r.u32()?;
            let profile_biased = r.byte()? == 1;
            let payload = match r.byte()? {
                0 => None,
                1 => Some(r.u64()?),
                _ => return Err(ImageDecodeError::BadEncoding),
            };
            let range_count = r.u32()?;
            let mut ranges = Vec::new();
            for _ in 0..range_count {
                let start = r.u32()?;
                let end = r.u32()?;
                ranges.push(CodeRange { start, end });
            }
            let state = state_from_byte(r.byte()?)?;
            ledger_template.push(LedgerEntry {
                id,
                kind,
                subject,
                profile_biased,
                payload,
                ranges,
                state,
            });
        }
        if r.pos != bytes.len() {
            return Err(ImageDecodeError::TrailingBytes);
        }
        Ok(ImagePlan {
            functions,
            sections,
            jit,
            world_pinned,
            ledger_template,
            patch_targets,
            protection: ProtectionState::RelocationWritable,
        })
    }
}

/// Serializes a u32 little-endian into the buffer.
// CEP:WHAT Appends a LE u32.
// CEP:WHY Shared by every encoded numeric field.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Serializes a u16 little-endian into the buffer.
// CEP:WHAT Appends a LE u16.
// CEP:WHY Kind keys encode as 16-bit values.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Byte tag of an entry state for the image encoding.
// CEP:WHAT Maps a state to its wire byte.
// CEP:WHY Fired causes must survive the round trip.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn state_byte(state: EntryState) -> u8 {
    match state {
        EntryState::Active => 0,
        EntryState::Sealed => 1,
        EntryState::Unsealed => 2,
        EntryState::Fired(FiredCause::RuntimeEvent) => 3,
        EntryState::Fired(FiredCause::BootPredicate) => 4,
        EntryState::Fired(FiredCause::Requalification) => 5,
    }
}

/// Inverse of `state_byte`.
// CEP:WHAT Maps a wire byte back to a state.
// CEP:WHY Decode must restore the exact lifecycle state.
// CEP:STATUS complete
// CEP:FAILURE Out-of-domain bytes are refused.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-dualis
fn state_from_byte(b: u8) -> Result<EntryState, ImageDecodeError> {
    match b {
        0 => Ok(EntryState::Active),
        1 => Ok(EntryState::Sealed),
        2 => Ok(EntryState::Unsealed),
        3 => Ok(EntryState::Fired(FiredCause::RuntimeEvent)),
        4 => Ok(EntryState::Fired(FiredCause::BootPredicate)),
        5 => Ok(EntryState::Fired(FiredCause::Requalification)),
        _ => Err(ImageDecodeError::BadEncoding),
    }
}

/// Sequential reader over encoded bytes.
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    /// Reads count bytes or fails with `Truncated`.
    // CEP:WHAT Bounded byte-slice read.
    // CEP:WHY Every field read goes through this bounds check.
    // CEP:STATUS complete
    // CEP:FAILURE `Truncated` past the end of the stream.
    // CEP:ASSUMES None.
    // CEP:COST O(count).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn take(&mut self, count: usize) -> Result<&[u8], ImageDecodeError> {
        if self.pos + count > self.bytes.len() {
            return Err(ImageDecodeError::Truncated);
        }
        let out = &self.bytes[self.pos..self.pos + count];
        self.pos += count;
        Ok(out)
    }

    /// Reads a LE u32.
    // CEP:WHAT Reads a LE u32 field.
    // CEP:WHY Encoded counts and ids are 32-bit.
    // CEP:STATUS complete
    // CEP:FAILURE Propagates `Truncated`.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn u32(&mut self) -> Result<u32, ImageDecodeError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Reads a LE u16.
    // CEP:WHAT Reads a LE u16 field.
    // CEP:WHY Kind keys read as 16-bit.
    // CEP:STATUS complete
    // CEP:FAILURE Propagates `Truncated`.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn u16(&mut self) -> Result<u16, ImageDecodeError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    /// Reads a LE u64.
    // CEP:WHAT Reads a LE u64 field.
    // CEP:WHY Section sizes and budgets are 64-bit.
    // CEP:STATUS complete
    // CEP:FAILURE Propagates `Truncated`.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn u64(&mut self) -> Result<u64, ImageDecodeError> {
        let mut buf = [0u8; 8];
        buf.copy_from_slice(self.take(8)?);
        Ok(u64::from_le_bytes(buf))
    }

    /// Reads one byte.
    // CEP:WHAT Reads a byte field.
    // CEP:WHY Flags and tags are bytes.
    // CEP:STATUS complete
    // CEP:FAILURE Propagates `Truncated`.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    fn byte(&mut self) -> Result<u8, ImageDecodeError> {
        let b = self.take(1)?;
        Ok(b[0])
    }
}

#[cfg(test)]
mod tests {
    use super::{state_byte, state_from_byte};
    use crate::image::{ImageDecodeError, ImagePlan};
    use crate::ledger::{EntryState, FiredCause};

    /// Round-trips every lifecycle state byte.
    // CEP:WHAT Checks state byte bijection.
    // CEP:WHY A lost fired cause would silently weaken invalidation.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    #[test]
    fn state_bytes_round_trip() {
        let states = [
            EntryState::Active,
            EntryState::Sealed,
            EntryState::Unsealed,
            EntryState::Fired(FiredCause::RuntimeEvent),
            EntryState::Fired(FiredCause::BootPredicate),
            EntryState::Fired(FiredCause::Requalification),
        ];
        for s in states {
            assert_eq!(state_from_byte(state_byte(s)), Ok(s));
        }
        assert_eq!(state_from_byte(6), Err(ImageDecodeError::BadEncoding));
    }

    /// Decoding rejects a bad magic prefix.
    // CEP:WHAT Negative decode test.
    // CEP:WHY Corrupt images must be refused, not guessed through.
    // CEP:STATUS complete
    // CEP:FAILURE A failed assert aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-dualis
    #[test]
    fn decode_rejects_bad_magic() {
        let bytes = [b'X', b'D', b'X', b'1', 1, 0, 0, 0];
        assert_eq!(ImagePlan::decode(&bytes), Err(ImageDecodeError::BadMagic));
    }
}
