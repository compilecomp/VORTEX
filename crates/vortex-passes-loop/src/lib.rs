// CEP:FILE crates/vortex-passes-loop/src/lib.rs
// CEP:WHAT Crate root for the catalogue CFG family (items 57-74) and the
//        catalogue loop family (items 75-105): the local CFG layer, the
//        value analyses, the loop-analysis scaffolding, and the loop
//        transforms (unrolling, unswitching, LICM, IV and strength
//        reduction, fusion, fission, interchange, strip mining, tiling,
//        skewing, normalization, software pipelining via modulo
//        scheduling with RecMII/ResMII bounds, peeling, versioning,
//        unroll-and-jam, bounds-check elimination, loop predication).
// CEP:WHY Part II requires every catalogue item to exist as a real,
//        tested pass with an owning module; this crate owns 53-105.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Every pass either applies its rewrite or returns a typed
//        LoopError; legality-guarded transformations never mis-rewrite.
// CEP:ASSUMES Input graphs satisfy Valid_IR (vortex_ir::verify).
// CEP:COST Library crate; per-pass costs are in each module header.
// CEP:EVIDENCE cargo test -p vortex-passes-loop
//! VORTEX CFG and loop passes (catalogue items 53-105).
//!
//! [`cfgbase`] is the block CFG substrate (JIT-a120..a123), [`analyze`]
//! the value analyses (items 53-56), [`cfg`] the control-flow pass
//! family 57-74, [`loopbase`] the loop analyses (items 101-103,
//! JIT-a137..a141), and [`loops`] the loop transform family 75-100 and
//! 104-105.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod analyze;
pub mod cfg;
pub mod cfgbase;
pub mod loopbase;
pub mod loops;
