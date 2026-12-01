// CEP:FILE crates/vortex-babel/src/exposure.rs
// CEP:WHAT Revocable exposure cells (design 6.5): per-context table
//        entries holding a raw offset plus a generation, granted under
//        PERM_FOREIGN_EXPOSE, checked with an O(1) generation compare at
//        every crossing, and revoked by a generation bump; cells record
//        the grant site and context for the audit trail.
// CEP:WHY Raw-pointer exchange across languages must be capability-gated
//        and revocable; revocation poisons the cell so new crossings fail
//        immediately and loudly, while references already held inside a
//        context remain valid (the honest revocation scope).
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Typed VomError: KIND_CAPABILITY_VIOLATION for grants
//        without the ForeignExpose permission, KIND_REVOKED_EXPOSURE for
//        crossings through a revoked cell, KIND_BAD_REFERENCE for unknown
//        contexts or cells.
// CEP:ASSUMES Exposure cells are roots in the GC root set (design 6.10);
//        the collection reconciliation refreshes cell offsets, so a
//        granted raw offset stays current across evacuation.
// CEP:COST Grant O(1); crossing check O(1) (generation compare); revoke O(1).
// CEP:EVIDENCE cargo test -p vortex-babel
//! Revocable exposure cells (design 6.5, invariant 3).

use crate::error::{
    VomError, VomResult, KIND_BAD_REFERENCE, KIND_CAPABILITY_VIOLATION, KIND_REVOKED_EXPOSURE,
};
use crate::vom::{Vom, VomRef};
use std::collections::HashMap;
use vortex_runtime::caps_ext::PERM_FOREIGN_EXPOSE;

/// One per-context exposure cell: the granted raw offset, the generation
/// checked at every crossing, and the audit-trail record (grant site and
/// granting context).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExposureCell {
    /// The granted raw arena offset.
    pub offset: u64,
    /// The generation; a bump revokes every grant of the old generation.
    pub generation: u64,
    /// The audit-trail grant site id.
    pub grant_site: u64,
    /// The context the cell was granted to.
    pub context: u32,
}

/// The handle returned by a grant; carries the cell id and the generation
/// the crossing must present.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExposureGrant {
    /// The cell id.
    pub cell: u64,
    /// The generation at grant time.
    pub generation: u64,
}

/// The per-context exposure-cell table.
#[derive(Debug, Default)]
pub struct ExposureTable {
    cells: HashMap<u64, ExposureCell>,
    next_cell: u64,
}

impl ExposureTable {
    /// Grants a cell for an offset to a context; records the grant site.
    // CEP:WHAT Creates one exposure cell with audit fields.
    // CEP:WHY Design 6.5: every raw-pointer exposure is recorded with its
    //        grant site and context (the audit trail's home).
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES The permission gate ran before the grant.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn grant(&mut self, offset: u64, grant_site: u64, context: u32) -> ExposureGrant {
        let cell = self.next_cell;
        self.next_cell += 1;
        self.cells.insert(
            cell,
            ExposureCell {
                offset,
                generation: 0,
                grant_site,
                context,
            },
        );
        ExposureGrant {
            cell,
            generation: 0,
        }
    }

    /// The O(1) crossing check: the presented generation must equal the
    /// cell's live generation.
    // CEP:WHAT Checks a crossing against the cell generation.
    // CEP:WHY Design 6.5: crossings check the generation (O(1)); a
    //        revoked cell fails immediately and loudly.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_REVOKED_EXPOSURE for a stale generation;
    //        KIND_BAD_REFERENCE for an unknown cell.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn cross(&self, grant: ExposureGrant) -> VomResult<u64> {
        let cell = self
            .cells
            .get(&grant.cell)
            .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))?;
        if cell.generation != grant.generation {
            return Err(VomError::core(KIND_REVOKED_EXPOSURE));
        }
        Ok(cell.offset)
    }

    /// Revokes a cell by bumping its generation; returns the new
    /// generation. Held references are unaffected (cells gate new
    /// crossings, not held references).
    // CEP:WHAT Poisons a cell with a generation bump.
    // CEP:WHY Design 6.5: revocation must fail new crossings immediately;
    //        the honest scope does not retract already-held references.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for an unknown cell.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn revoke(&mut self, cell: u64) -> VomResult<u64> {
        let cell_ref = self
            .cells
            .get_mut(&cell)
            .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))?;
        cell_ref.generation += 1;
        Ok(cell_ref.generation)
    }

    /// Refreshes a cell's offset after the collection reconciliation
    /// moved the object (cells are roots, design 6.10).
    // CEP:WHAT Updates a cell's raw offset after a move.
    // CEP:WHY The collector updates root words; the cell table mirrors
    //        its root entry so granted offsets stay current.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for an unknown cell.
    // CEP:ASSUMES new_offset is the reconciled root word.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn update_offset(&mut self, cell: u64, new_offset: u64) -> VomResult<()> {
        let cell_ref = self
            .cells
            .get_mut(&cell)
            .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))?;
        cell_ref.offset = new_offset;
        Ok(())
    }

    /// The cell record, if present.
    // CEP:WHAT Reads one cell record.
    // CEP:WHY Tests and audits inspect the recorded grant site and context.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail; unknown cells return None.
    // CEP:ASSUMES None.
    // CEP:COST O(1) average.
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn cell(&self, id: u64) -> Option<ExposureCell> {
        self.cells.get(&id).copied()
    }

    /// All live cell ids, in id order.
    // CEP:WHAT Enumerates the cell ids.
    // CEP:WHY The collection reconciliation walks cells as root entries.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(|cells|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn cell_ids(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self.cells.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// The number of live cells.
    // CEP:WHAT Reports the live cell count.
    // CEP:WHY Tests and cost checks need the table size.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    /// Whether the table holds no cells.
    // CEP:WHAT Reports table emptiness.
    // CEP:WHY Clippy requires an explicit negation of len.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
}

impl Vom {
    /// Grants an exposure cell for `obj` to `context`, gated by the
    /// context's PERM_FOREIGN_EXPOSE capability; the cell records the
    /// grant site and context.
    // CEP:WHAT Grants a capability-gated, audited exposure cell.
    // CEP:WHY Design 6.5/6.9 invariant 3: raw-pointer exposure requires
    //        ForeignExpose and a recorded grant site and context.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_CAPABILITY_VIOLATION when the context lacks the
    //        ForeignExpose permission; KIND_BAD_REFERENCE for invalid
    //        words or unknown contexts.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a12
    pub fn expose(&self, context: u32, obj: VomRef, grant_site: u64) -> VomResult<ExposureGrant> {
        let caps = self.context_caps(context)?;
        if caps & PERM_FOREIGN_EXPOSE == 0 {
            return Err(VomError::core(KIND_CAPABILITY_VIOLATION));
        }
        let off = self.offset_of(obj)?;
        let grant = self.exposure.borrow_mut().grant(off, grant_site, context);
        self.stats.borrow_mut().exposure_grants += 1;
        Ok(grant)
    }

    /// Crosses an exposure cell: one O(1) generation compare returns the
    /// re-encoded VOM reference for the receiving context.
    // CEP:WHAT Performs the O(1) crossing through a cell.
    // CEP:WHY Design 6.5: the crossing check is a generation compare;
    //        the returned reference is a plain VOM word, not a copy.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_REVOKED_EXPOSURE for a stale generation;
    //        KIND_BAD_REFERENCE for unknown cells or encode failures.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a13
    pub fn cross(&self, grant: ExposureGrant) -> VomResult<VomRef> {
        let off = self.exposure.borrow().cross(grant)?;
        self.stats.borrow_mut().cell_crossings += 1;
        self.ref_from_offset(off)
    }

    /// Revokes an exposure cell: the generation bumps, so new crossings
    /// through the stale grant raise KIND_REVOKED_EXPOSURE. References
    /// already held by the receiving context remain valid per the honest
    /// revocation scope.
    // CEP:WHAT Revokes one exposure cell.
    // CEP:WHY Design 6.5: revocation poisons the cell so new crossings
    //        fail immediately and loudly.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for an unknown cell.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-babel
    // CEP:ID: BABEL-a14
    pub fn revoke_exposure(&self, grant: ExposureGrant) -> VomResult<u64> {
        self.exposure.borrow_mut().revoke(grant.cell)
    }

    /// The capability mask of a registered context.
    // CEP:WHAT Reads a context's capability mask.
    // CEP:WHY Crossing gates compare masks against the PERM_* constants.
    // CEP:STATUS complete
    // CEP:FAILURE KIND_BAD_REFERENCE for unknown context ids.
    // CEP:ASSUMES None.
    // CEP:COST O(|contexts|).
    // CEP:EVIDENCE cargo test -p vortex-babel
    pub(crate) fn context_caps(&self, context: u32) -> VomResult<u32> {
        self.contexts
            .borrow()
            .iter()
            .find(|c| c.id == context)
            .map(|c| c.caps)
            .ok_or_else(|| VomError::core(KIND_BAD_REFERENCE))
    }
}
