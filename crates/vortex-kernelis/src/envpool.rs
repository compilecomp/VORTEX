// CEP:FILE crates/vortex-kernelis/src/envpool.rs
// CEP:WHAT The preallocated exception pool of the throw path: records
//        drawn without allocation, released on catch, with the
//        exhaustion watermark (design 6.4 amendment).
// CEP:WHY The throw path must be allocation-free and bounded; the pool
//        is built once at environment creation and never grows.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE draw returns None on exhaustion (the caller maps the
//        outcome to the documented status).
// CEP:ASSUMES slots >= 1 (enforced by config validation).
// CEP:COST O(1) per draw and release; O(slots) at construction.
// CEP:EVIDENCE cargo test -p vortex-kernelis
//! The preallocated exception pool (moved out of env for file size).

/// One preallocated exception-pool record (design 6.4 amendment).
#[derive(Debug, Clone, Copy)]
pub struct ExceptionRecord {
    /// Guest exception kind id.
    pub kind: u32,
    /// UGB offset of the throw site.
    pub offset: u32,
    /// Message bytes (truncated at the record size).
    pub message: [u8; 96],
    /// Valid message length.
    pub message_len: u32,
}

/// The preallocated exception pool: slots drawn without allocation on
/// the throw path; exhaustion is a defined runtime outcome.
#[derive(Debug)]
pub struct ExceptionPool {
    slots: Vec<Option<ExceptionRecord>>,
    free: Vec<u32>,
}

impl ExceptionPool {
    /// Preallocates `slots` free records at creation time.
    // CEP:WHAT Builds the pool with its full complement of free slots.
    // CEP:WHY Design 6.4: the throw path must be allocation-free, so the
    //        pool is built once at env creation.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES slots >= 1 (enforced by config validation).
    // CEP:COST O(slots).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn new(slots: u32) -> ExceptionPool {
        ExceptionPool {
            slots: vec![None; slots as usize],
            free: (0..slots).rev().collect(),
        }
    }

    /// Draws one record slot; `None` when the pool is exhausted.
    // CEP:WHAT Draws a preallocated exception record.
    // CEP:WHY The boundary fills the record without allocation; pool
    //        exhaustion converts to ErrAllocDenied by design 6.4.
    // CEP:STATUS complete
    // CEP:FAILURE None when exhausted (the caller maps the outcome).
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    // CEP:ID: KERNELIS-a11
    pub fn draw(&mut self, kind: u32, offset: u32, msg: &str) -> Option<u32> {
        let idx = self.free.pop()?;
        let bytes = msg.as_bytes();
        let n = bytes.len().min(96);
        let mut rec = ExceptionRecord {
            kind,
            offset,
            message: [0; 96],
            message_len: n as u32,
        };
        rec.message[..n].copy_from_slice(&bytes[..n]);
        self.slots[idx as usize] = Some(rec);
        Some(idx)
    }

    /// Returns a drawn slot to the free list.
    // CEP:WHAT Releases a drawn exception record.
    // CEP:WHY Caught exceptions must recycle their records or the pool
    //        would drain under repeated caught throws.
    // CEP:STATUS complete
    // CEP:FAILURE Unknown slots are ignored (idempotent).
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn release(&mut self, slot: u32) {
        let idx = slot as usize;
        if idx < self.slots.len() && self.slots[idx].is_some() {
            self.slots[idx] = None;
            self.free.push(slot);
        }
    }

    /// Number of free slots remaining.
    // CEP:WHAT Reports free-pool capacity.
    // CEP:WHY Tests and diagnostics read the watermark of the pool.
    // CEP:STATUS complete
    // CEP:FAILURE Cannot fail.
    // CEP:ASSUMES None.
    // CEP:COST O(1).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    pub fn free_slots(&self) -> u32 {
        self.free.len() as u32
    }
}
