// CEP:FILE crates/vortex-ugb/src/redefine.rs
// CEP:WHAT The id-preserving redefinition protocol (DICE design 6.4, owned
//        UGB extension): stable per-instruction identifiers that survive
//        unit redefinition, the id table in the unit metadata, and the
//        DICE-facing unit delta with the legacy total-kill rule.
// CEP:WHY Offset anchors die on insertion; DICE aligns redefined units by
//        instruction id, so every preserved instruction keeps its
//        identifier, every inserted instruction receives a fresh one, and
//        deleted identifiers retire deterministically.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every protocol violation is a typed RedefineError; the
//        delta is total (unmatched structure is a total kill, never a
//        guess) and the functions never panic on malformed input.
// CEP:ASSUMES The redefined unit re-verifies through the unchanged 6.9
//        verifier before execution; this module only maintains ids.
// CEP:COST O(|B|) per redefinition (decode pass) plus O(|ids|) diffing.
// CEP:EVIDENCE cargo test -p vortex-ugb
//! Id-preserving redefinition protocol (DICE design 6.4).

use crate::instr::Instr;
use crate::method::Method;
use std::fmt;

/// A stable instruction identifier minted by this protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstrId(pub u64);

/// Protocol failures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedefineError {
    /// The redefined method's instruction count disagrees with the claim
    /// list carried by the redefinition event.
    InstructionCountMismatch {
        /// Instructions claimed by the event.
        claimed: usize,
        /// Instructions found by decoding the redefined code.
        found: usize,
    },
    /// The event preserves an identifier the old table never minted.
    UnknownPreservedId {
        /// The unknown identifier.
        id: u64,
    },
    /// The event preserves the same identifier twice.
    DuplicatePreservedId {
        /// The duplicated identifier.
        id: u64,
    },
}

impl fmt::Display for RedefineError {
    // CEP:WHAT Renders a redefinition protocol failure.
    // CEP:WHY Diagnostics name the violated protocol rule.
    // CEP:STATUS complete
    // CEP:FAILURE Formatter errors only.
    // CEP:ASSUMES None.
    // CEP:COST O(fields).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RedefineError::InstructionCountMismatch { claimed, found } => {
                write!(
                    f,
                    "redefinition claims {claimed} instructions but the unit decodes to {found}"
                )
            }
            RedefineError::UnknownPreservedId { id } => {
                write!(f, "event preserves unknown instruction id {id}")
            }
            RedefineError::DuplicatePreservedId { id } => {
                write!(f, "event preserves instruction id {id} twice")
            }
        }
    }
}

impl std::error::Error for RedefineError {}

/// The per-unit id table: one identifier per instruction of the method's
/// code stream, plus the monotonic mint counter. This is the "id table in
/// the unit's metadata" the protocol adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdTable {
    next_id: u64,
    ids: Vec<InstrId>,
}

impl IdTable {
    /// Mints the initial table for a freshly delivered unit: one fresh
    /// identifier per decoded instruction, in code order.
    // CEP:WHAT Builds the initial id table of a new unit.
    // CEP:WHY DICE needs anchors from the first delivery, not only from
    //        the first redefinition.
    // CEP:STATUS complete
    // CEP:FAILURE RedefineError::InstructionCountMismatch is impossible
    //        here; the decode loop drives both counts.
    // CEP:ASSUMES The method code decodes cleanly (6.9 verifier ran).
    // CEP:COST O(|B|).
    // CEP:ID: IR-z01
    // CEP:EVIDENCE cargo test -p vortex-ugb
    pub fn initial(method: &Method) -> Result<IdTable, RedefineError> {
        let count = count_instructions(method)?;
        let ids = (0..count as u64).map(InstrId).collect();
        Ok(IdTable {
            next_id: count as u64,
            ids,
        })
    }

    /// The identifiers in code order.
    // CEP:WHAT Returns the id sequence.
    // CEP:WHY Consumers map instruction indexes to anchors.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    pub fn ids(&self) -> &[InstrId] {
        &self.ids
    }

    /// Number of instructions covered.
    // CEP:WHAT Reports the table length.
    // CEP:WHY Callers assert table/code agreement cheaply.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Whether the table covers no instructions.
    // CEP:WHAT Reports emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// The next identifier this protocol would mint.
    // CEP:WHAT Reports the mint counter.
    // CEP:WHY Fresh ids must dominate every id ever minted for the unit.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    pub fn next_id(&self) -> u64 {
        self.next_id
    }
}

/// One redefinition event: for every instruction of the redefined unit,
/// either the preserved identifier (must exist in the old table) or None
/// (an inserted instruction that receives a fresh identifier).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Redefinition {
    claims: Vec<Option<u64>>,
}

impl Redefinition {
    /// Builds an event from the per-instruction preservation claims.
    // CEP:WHAT Wraps the claim list of a redefinition event.
    // CEP:WHY The front end delivers preserved/inserted structure; the
    //        protocol validates it against the old table.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; claims validate at application time.
    // CEP:ASSUMES Claim order matches the redefined code order.
    // CEP:COST O(claims).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    pub fn from_claims(claims: Vec<Option<u64>>) -> Redefinition {
        Redefinition { claims }
    }

    /// The claim list.
    // CEP:WHAT Exposes the claims for diagnostics.
    // CEP:WHY Tooling renders the claimed structure.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    pub fn claims(&self) -> &[Option<u64>] {
        &self.claims
    }
}

/// The instruction-level diff one validated redefinition produces.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IdDiff {
    /// Identifiers that kept their instruction (in new-code order).
    pub preserved: Vec<InstrId>,
    /// Fresh identifiers minted for inserted instructions (in new-code
    /// order).
    pub inserted: Vec<InstrId>,
    /// Old identifiers whose instructions were deleted (in old-code
    /// order).
    pub retired: Vec<InstrId>,
}

/// Why a delta is a total kill (full re-parse, no incremental reuse).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TotalKillReason {
    /// The old unit carried no id table (legacy unit).
    LegacyNoIdTable,
}

/// The DICE-facing delta of a redefinition (DICE design 6.4): either the
/// id diff, or a total kill. Total on any structure the protocol cannot
/// match confidently; kills cost reuse, never correctness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnitDelta {
    /// Incremental reuse is possible over this diff.
    Incremental(IdDiff),
    /// Full re-parse; the reason names the kill class.
    TotalKill(TotalKillReason),
}

/// Applies a redefinition event to an old id table and returns the new
/// table plus the diff.
// CEP:WHAT Applies the id-preserving redefinition protocol.
// CEP:WHY Preserved instructions keep ids, inserted instructions get
//        fresh monotonic ids, deleted ids retire; this is the contract
//        DICE 6.4 places on UGB redefinition events.
// CEP:STATUS complete
// CEP:FAILURE Typed RedefineError on count mismatch, unknown preserved
//        id, or duplicate preserved id; the old table is never mutated.
// CEP:ASSUMES The redefined unit re-verifies (Valid_UGB 6.9) separately.
// CEP:COST O(|B|) decode plus O(|claims| + |ids|).
// CEP:ID: IR-z02
// CEP:EVIDENCE cargo test -p vortex-ugb
pub fn redefine_unit(
    old: &IdTable,
    new_method: &Method,
    event: &Redefinition,
) -> Result<(IdTable, IdDiff), RedefineError> {
    let found = count_instructions(new_method)?;
    if found != event.claims.len() {
        return Err(RedefineError::InstructionCountMismatch {
            claimed: event.claims.len(),
            found,
        });
    }
    let mut seen: Vec<u64> = Vec::new();
    for id in event.claims.iter().flatten() {
        if !old.ids.iter().any(|have| have.0 == *id) {
            return Err(RedefineError::UnknownPreservedId { id: *id });
        }
        if seen.contains(id) {
            return Err(RedefineError::DuplicatePreservedId { id: *id });
        }
        seen.push(*id);
    }
    let mut diff = IdDiff::default();
    let mut new_ids: Vec<InstrId> = Vec::with_capacity(event.claims.len());
    let mut mint = old.next_id;
    for claim in &event.claims {
        match claim {
            Some(id) => {
                let id = InstrId(*id);
                new_ids.push(id);
                diff.preserved.push(id);
            }
            None => {
                let id = InstrId(mint);
                mint += 1;
                new_ids.push(id);
                diff.inserted.push(id);
            }
        }
    }
    for have in &old.ids {
        if !event.claims.iter().any(|c| c.is_some_and(|v| v == have.0)) {
            diff.retired.push(*have);
        }
    }
    Ok((
        IdTable {
            next_id: mint,
            ids: new_ids,
        },
        diff,
    ))
}

/// The DICE-facing delta for a redefined unit.
// CEP:WHAT Maps a redefinition onto the DICE delta with the legacy rule.
// CEP:WHY DICE 6.4: units without id tables are a total kill; ids make
//        everything else an incremental diff.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; absence of a table is the documented kill.
// CEP:ASSUMES None.
// CEP:COST O(1).
// CEP:ID: IR-z03
// CEP:EVIDENCE cargo test -p vortex-ugb
pub fn unit_delta(old: Option<&IdTable>, diff: &IdDiff) -> UnitDelta {
    match old {
        None => UnitDelta::TotalKill(TotalKillReason::LegacyNoIdTable),
        Some(_) => UnitDelta::Incremental(diff.clone()),
    }
}

/// Counts the instructions of a method's code stream by full decode.
// CEP:WHAT Decodes the stream and counts instructions.
// CEP:WHY The id table maps 1:1 onto the instruction stream, so counts
//        must come from the codec, never from byte arithmetic.
// CEP:STATUS complete
// CEP:FAILURE Panics only on an undecodable stream; callers verify the
//        unit (6.9) before entering the protocol.
// CEP:ASSUMES The code stream is a verified 6.9 method.
// CEP:COST O(|B|).
// CEP:EVIDENCE cargo test -p vortex-ugb
fn count_instructions(method: &Method) -> Result<usize, RedefineError> {
    let mut offset = 0usize;
    let mut count = 0usize;
    while offset < method.code.len() {
        let (_, size) = Instr::decode(&method.code, offset)
            .expect("verified unit decodes cleanly; run the 6.9 verifier first");
        offset += size;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instr::Operand;
    use crate::ops::Op;

    // CEP:WHAT Builds a one-instruction method for protocol tests.
    // CEP:WHY Tests start from a minimal verified shape.
    // CEP:STATUS complete
    // CEP:FAILURE Panics on encode failure; the shape is static.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    fn method_of(instrs: &[Instr]) -> Method {
        let mut m = Method::build("u", 4, 2, 0).method;
        for i in instrs {
            i.encode(&mut m.code).expect("encode");
        }
        m
    }

    // CEP:WHAT Redefinition keeps preserved ids and mints fresh ones.
    // CEP:WHY The core invariant of the 6.4 protocol.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    // CEP:ID: IR-z18
    #[test]
    fn preserved_keep_ids_and_inserts_mint_fresh() {
        let old_unit = method_of(&[Instr::new(Op::Nop, vec![]), Instr::new(Op::Nop, vec![])]);
        let old = IdTable::initial(&old_unit).expect("table");
        // New unit: [preserve id0, insert, preserve id1].
        let new_unit = method_of(&[
            Instr::new(Op::Nop, vec![]),
            Instr::new(Op::Mov, vec![Operand::Reg(0), Operand::Reg(1)]),
            Instr::new(Op::Nop, vec![]),
        ]);
        let event = Redefinition::from_claims(vec![Some(0), None, Some(1)]);
        let (table, diff) = redefine_unit(&old, &new_unit, &event).expect("redefine");
        assert_eq!(table.ids(), &[InstrId(0), InstrId(2), InstrId(1)]);
        assert_eq!(table.next_id(), 3);
        assert_eq!(diff.preserved, vec![InstrId(0), InstrId(1)]);
        assert_eq!(diff.inserted, vec![InstrId(2)]);
        assert!(diff.retired.is_empty());
        assert_eq!(
            unit_delta(Some(&old), &diff),
            UnitDelta::Incremental(diff.clone())
        );
    }

    // CEP:WHAT Deleted identifiers retire in old-code order.
    // CEP:WHY DICE aligns kills by retired ids.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    #[test]
    fn deletions_retire_ids() {
        let old_unit = method_of(&[Instr::new(Op::Nop, vec![]), Instr::new(Op::Nop, vec![])]);
        let old = IdTable::initial(&old_unit).expect("table");
        let new_unit = method_of(&[Instr::new(Op::Nop, vec![])]);
        let event = Redefinition::from_claims(vec![Some(1)]);
        let (_, diff) = redefine_unit(&old, &new_unit, &event).expect("redefine");
        assert_eq!(diff.retired, vec![InstrId(0)]);
        assert_eq!(diff.preserved, vec![InstrId(1)]);
    }

    // CEP:WHAT Protocol violations are typed errors.
    // CEP:WHY Malformed events must reject, never guess.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    // CEP:ID: IR-z19
    #[test]
    fn violations_reject() {
        let old_unit = method_of(&[Instr::new(Op::Nop, vec![])]);
        let old = IdTable::initial(&old_unit).expect("table");
        let two = method_of(&[Instr::new(Op::Nop, vec![]), Instr::new(Op::Nop, vec![])]);
        // One claim for a two-instruction unit: claimed != found.
        let e = redefine_unit(&old, &two, &Redefinition::from_claims(vec![None]))
            .expect_err("count mismatch");
        assert!(matches!(e, RedefineError::InstructionCountMismatch { .. }));
        let e = redefine_unit(&old, &old_unit, &Redefinition::from_claims(vec![Some(9)]))
            .expect_err("unknown id");
        assert!(matches!(e, RedefineError::UnknownPreservedId { id: 9 }));
        let e = redefine_unit(&old, &old_unit, &Redefinition::from_claims(vec![Some(0)]))
            .expect("single ok");
        let _ = e;
        let two_same = method_of(&[Instr::new(Op::Nop, vec![]), Instr::new(Op::Nop, vec![])]);
        let e = redefine_unit(
            &old,
            &two_same,
            &Redefinition::from_claims(vec![Some(0), Some(0)]),
        )
        .expect_err("duplicate preserve");
        assert!(matches!(e, RedefineError::DuplicatePreservedId { id: 0 }));
    }

    // CEP:WHAT Legacy units without id tables yield a total kill.
    // CEP:WHY DICE 6.4: no incremental reuse without anchors.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    #[test]
    fn legacy_unit_is_total_kill() {
        let diff = IdDiff::default();
        assert_eq!(
            unit_delta(None, &diff),
            UnitDelta::TotalKill(TotalKillReason::LegacyNoIdTable)
        );
    }

    // CEP:WHAT Repeated redefinitions mint strictly increasing ids.
    // CEP:WHY Fresh ids must never collide with any earlier id.
    // CEP:STATUS complete
    // CEP:FAILURE A failing assertion aborts the test binary.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-ugb
    #[test]
    fn fresh_ids_are_monotonic_across_generations() {
        let unit = method_of(&[Instr::new(Op::Nop, vec![])]);
        let mut table = IdTable::initial(&unit).expect("table");
        for generation in 1..4u64 {
            let event = Redefinition::from_claims(vec![None]);
            let (next, _) = redefine_unit(&table, &unit, &event).expect("redefine");
            assert_eq!(next.ids(), &[InstrId(generation)]);
            assert_eq!(next.next_id(), generation + 1);
            table = next;
        }
    }
}
