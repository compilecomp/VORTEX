// CEP:FILE crates/vortex-kernelis/src/allocfx.rs
// CEP:WHAT The allocation-effect bit machinery: per-method effect
//        declarations, the O(|B|) static allocation scan, call-graph
//        reachability, and the heapless soundness check (design 6.4).
// CEP:WHY Heapless mode soundness rests on the front-end declaration plus
//        this unit-level verifier; no interprocedural pointer analysis is
//        used (red-team amendment 1), only declared effects plus opcode
//        classification plus static call edges.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE check_heapless returns typed compile errors with the
//        offending site offset.
// CEP:ASSUMES The program passed the UGB verifier; declarations default
//        to may_alloc when absent.
// CEP:COST O(|B|) per unit: one decode scan per method plus BFS.
// CEP:EVIDENCE cargo test -p vortex-kernelis
//! Allocation-effect bit: declarations, scan, reachability, soundness.

use crate::status::{failure, Failure, Status};
use vortex_ugb::{Instr, Op, Program};

/// Declared allocation effect of one function (the UGB extension bit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllocEffect {
    /// The function allocates nothing (verified statically).
    NoAlloc,
    /// The function may allocate (arena/managed modes, or runtime-deny
    /// sites in an approved heapless unit).
    MayAlloc,
}

/// Static allocation summary of one method.
#[derive(Debug, Clone, Default)]
pub struct MethodFx {
    /// Declared effect (MayAlloc when undeclared).
    pub declared: Option<AllocEffect>,
    /// Byte offset of the first allocating/tainting site, if any.
    pub first_alloc_site: Option<u32>,
    /// The method contains an always-tainting dynamic opcode.
    pub has_taint: bool,
    /// The method contains a register-indirect call (dynamic site).
    pub has_dyn_call: bool,
    /// Static call targets (CallMethod/CallDirect constant-pool callee
    /// indices, valid ones only).
    pub call_targets: Vec<u32>,
}

/// Unit-wide allocation summary.
#[derive(Debug, Clone, Default)]
pub struct UnitFx {
    /// Per-method summaries in method order.
    pub methods: Vec<MethodFx>,
    /// Methods reachable from the entry through static call edges.
    pub reachable: Vec<bool>,
}

/// Op is an always-tainting dynamic opcode (design 6.4 rule c).
// CEP:WHAT Classifies always-tainting dynamic opcodes.
// CEP:WHY DYN_CALL, EVAL, REFLECT, LANG_SWITCH and FFI_CALL (this
//        build's marshaling boxes) cannot be no_alloc.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail.
// CEP:ASSUMES FFI marshaling boxes in this engine build.
// CEP:COST O(1).
// CEP:EVIDENCE cargo test -p vortex-kernelis
fn is_tainting(op: Op) -> bool {
    matches!(
        op,
        Op::DynCall | Op::Eval | Op::Reflect | Op::LangSwitch | Op::FfiCall
    )
}

/// Scans the whole unit: effects, allocating sites, dynamic sites, static
/// call edges, and entry reachability (design 6.4 check, O(|B|)).
// CEP:WHAT Computes the unit allocation summary and reachability.
// CEP:WHY Both the heapless compile check and the runtime-deny
//        diagnostics consume one scan instead of re-decoding per fault.
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; undecodable tails stop the scan for that
//        method (the UGB verifier rejects them first anyway).
// CEP:ASSUMES program was verified (verify()) before scanning.
// CEP:COST O(|B|) total: one linear decode per method plus BFS.
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a05
pub fn scan_unit(program: &Program, effects: &[AllocEffect], entry: u32) -> UnitFx {
    let mut fx = UnitFx::default();
    for (mi, method) in program.methods.iter().enumerate() {
        let mut mfx = MethodFx {
            declared: effects.get(mi).copied(),
            ..MethodFx::default()
        };
        let code = &method.code;
        let mut pos = 0;
        while pos < code.len() {
            let Ok((instr, size)) = Instr::decode(code, pos) else {
                break;
            };
            if instr.op == Op::Alloc || is_tainting(instr.op) {
                if mfx.first_alloc_site.is_none() {
                    mfx.first_alloc_site = Some(pos as u32);
                }
                if instr.op != Op::Alloc {
                    mfx.has_taint = true;
                }
            }
            if instr.op == Op::Call {
                mfx.has_dyn_call = true;
            }
            if matches!(instr.op, Op::CallMethod | Op::CallDirect) {
                if let Some(vortex_ugb::Operand::ConstIdx(c)) = instr.operands.get(1) {
                    mfx.call_targets.push(*c);
                }
            }
            pos += size;
        }
        fx.methods.push(mfx);
    }
    // Reachability from the entry over static call edges.
    let n = fx.methods.len();
    let mut reachable = vec![false; n];
    let mut queue: Vec<usize> = Vec::new();
    if (entry as usize) < n {
        reachable[entry as usize] = true;
        queue.push(entry as usize);
    }
    while let Some(m) = queue.pop() {
        for t in &fx.methods[m].call_targets {
            let ti = *t as usize;
            if ti < n && !reachable[ti] {
                reachable[ti] = true;
                queue.push(ti);
            }
        }
    }
    fx.reachable = reachable;
    fx
}

/// The heapless static allocation check (design 6.4).
///
/// Strict (unapproved) units: every entry-reachable method must carry a
/// `no_alloc` declaration, contain no allocating or tainting opcode, and
/// call only `no_alloc` targets; register-indirect calls are rejected.
/// Units explicitly approved for runtime-checked dynamic sites skip the
/// compile-time rejection; their allocating sites are denied at runtime
/// with the statically known site offset.
// CEP:WHAT Enforces heapless mode soundness over the unit.
// CEP:WHY Invariant 4: heapless executes no allocation outside approved
//        sites; the compile-time gate is the front-of-the-wall check.
// CEP:STATUS complete
// CEP:FAILURE Typed ErrCompile with method index and site offset.
// CEP:ASSUMES fx came from scan_unit over the same program.
// CEP:COST O(reachable methods).
// CEP:EVIDENCE cargo test -p vortex-kernelis
// CEP:ID: KERNELIS-a06
pub fn check_heapless(fx: &UnitFx, runtime_deny_approved: bool) -> Result<(), Failure> {
    for (mi, mfx) in fx.methods.iter().enumerate() {
        if !fx.reachable[mi] {
            continue;
        }
        if runtime_deny_approved {
            continue;
        }
        if mfx.declared != Some(AllocEffect::NoAlloc) {
            return Err(failure(
                Status::ErrCompile,
                0,
                mi as u64,
                "heapless unit: method lacks a no-alloc declaration",
            ));
        }
        if let Some(site) = mfx.first_alloc_site {
            return Err(failure(
                Status::ErrCompile,
                site,
                mi as u64,
                "heapless unit: allocating or tainting opcode in a no-alloc method",
            ));
        }
        if mfx.has_dyn_call {
            return Err(failure(
                Status::ErrCompile,
                0,
                mi as u64,
                "heapless strict: register-indirect call is an unresolved dynamic site",
            ));
        }
        for t in &mfx.call_targets {
            let ti = *t as usize;
            if ti < fx.methods.len() && fx.methods[ti].declared != Some(AllocEffect::NoAlloc) {
                return Err(failure(
                    Status::ErrCompile,
                    0,
                    mi as u64,
                    "heapless unit: call target is not declared no-alloc",
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vortex_ugb::{assemble, CapReq, Constant, Method};

    /// Scan finds allocating sites and reachability over call edges.
    // CEP:WHAT Tests scan_unit classification.
    // CEP:WHY The runtime-deny diagnostic needs the exact site offset.
    // CEP:STATUS complete
    // CEP:FAILURE Assertion failure only.
    // CEP:ASSUMES None.
    // CEP:COST O(small unit).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    #[test]
    fn scan_finds_alloc_sites_and_edges() {
        let mut caller = Method::build("caller", 4, 0, 1).method;
        assemble(&mut caller, "CALL_METHOD r3, const1, x0\nRETURN r0\n").expect("asm");
        let mut allocer = Method::build("allocer", 4, 0, 0).method;
        allocer.env_caps.push(CapReq::MemAlloc);
        assemble(&mut allocer, "ALLOC r2, x4\nRETURN r2\n").expect("asm");
        let p = Program {
            methods: vec![caller, allocer],
            constants: vec![Constant::Int(1)],
            ..Default::default()
        };
        let fx = scan_unit(&p, &[AllocEffect::NoAlloc, AllocEffect::MayAlloc], 0);
        assert!(fx.reachable[0] && fx.reachable[1]);
        assert_eq!(fx.methods[1].first_alloc_site, Some(0));
        assert!(fx.methods[0].call_targets.contains(&1));
    }

    /// Strict heapless rejects undeclared, allocating, and dynamic-site
    /// methods; approved units are admitted for the runtime deny path.
    // CEP:WHAT Tests check_heapless accept/reject paths.
    // CEP:WHY Invariant 4 negative tests: violations must error.
    // CEP:STATUS complete
    // CEP:FAILURE Assertion failure only.
    // CEP:ASSUMES None.
    // CEP:COST O(small unit).
    // CEP:EVIDENCE cargo test -p vortex-kernelis
    #[test]
    fn heapless_check_paths() {
        let mut m = Method::build("m", 4, 0, 0).method;
        assemble(&mut m, "ALLOC r2, x4\nRETURN r2\n").expect("asm");
        let p = Program {
            methods: vec![m],
            ..Default::default()
        };
        let fx = scan_unit(&p, &[AllocEffect::NoAlloc], 0);
        assert!(check_heapless(&fx, false).is_err());
        let fx2 = scan_unit(&p, &[AllocEffect::MayAlloc], 0);
        assert!(check_heapless(&fx2, false).is_err());
        assert!(check_heapless(&fx2, true).is_ok());
    }
}
