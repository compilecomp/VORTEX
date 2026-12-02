# Catalogue status audit

Written by scripts/gen_catalogue_audit.py while the pass-family
sibling crates are mid-wave; `cargo run -p vortex-cli -- catalogue`
regenerates the identical file from the Rust ledger.

| id | name | family | owner | status | note |
|---:|---|---|---|---|---|
| 1 | Constant folding | Scalar, Local & Peephole | vortex-opt::passes | implemented | fold_constants over constant pairs (CEP JIT-a09). |
| 2 | Constant propagation | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 3 | Partial constant propagation | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 4 | Copy propagation | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 5 | Partial copy propagation | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 6 | Local dead code elimination (DCE) | Scalar, Local & Peephole | vortex-opt::passes | implemented | dead_code_elim removes unconsumed pure nodes. |
| 7 | Partial dead code elimination (PDCE) | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 8 | Common subexpression elimination (CSE) | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 9 | Partial CSE | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 10 | Algebraic simplification | Scalar, Local & Peephole | vortex-opt::passes | implemented | algebraic_simplify applies identity and annihilator rules. |
| 11 | Strength reduction | Scalar, Local & Peephole | vortex-opt::passes | implemented | algebraic_simplify includes shift-based strength reduction. |
| 12 | Partial strength reduction | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 13 | Peephole optimization | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 14 | Branch folding / simplification | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 15 | Tail call optimization (TCO) | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 16 | Local value numbering (LVN) | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 17 | Partial value numbering | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 18 | Instruction combining | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 19 | Reassociation | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 20 | Redundant flag elimination | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 21 | Trivial dead store elimination | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 22 | Bitwise identity simplification | Scalar, Local & Peephole | vortex-opt::passes | implemented | bitwise_identity simplifies and/ or identities. |
| 23 | Sign/zero-extension elimination | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 24 | Shift-and-add / division-by-constant lowering | Scalar, Local & Peephole | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 25 | Global value numbering (GVN) | Global, SSA & Data-Flow | vortex-ir::gvn | implemented | gvn proves expression equivalence; incremental variant in vortex-dice::gvn_inc. |
| 26 | Sparse conditional constant propagation (SCCP) | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 27 | Partial SCCP | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 28 | Global dead store elimination (DSE) | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 29 | Partial dead store elimination | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 30 | Redundant load elimination (RLE) | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 31 | Partial redundant load elimination | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 32 | Partial redundancy elimination (PRE) | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 33 | Lazy code motion (LCM) | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 34 | Partial code motion | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 35 | Available expressions analysis | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 36 | Live variable analysis | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 37 | Live range splitting | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 38 | Phi-node optimization | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 39 | Aggressive dead code elimination (ADCE) | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 40 | Conditional constant propagation | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 41 | Unreachable code elimination | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 42 | Dominator tree optimizations | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 43 | Post-dominator tree optimizations | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 44 | Control dependence analysis | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 45 | Static Single Information (SSI) | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 46 | Value forwarding | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 47 | Global copy propagation | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 48 | Partial sinking | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 49 | Partial hoisting | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 50 | Critical edge splitting | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 51 | Out-of-SSA translation optimization | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 52 | Phi-web coalescing | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 53 | SSA renaming optimization | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 54 | Sparse simple constant propagation | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 55 | Correlated propagation | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 56 | Range analysis / Value range propagation (VRP) | Global, SSA & Data-Flow | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 57 | Basic block merging | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 58 | Basic block splitting | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 59 | Empty block removal | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 60 | Jump threading | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 61 | Partial jump threading | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 62 | Branch chain elimination | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 63 | Switch lowering (binary search / jump tables / bit-test) | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 64 | Tail duplication | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 65 | Partial tail duplication | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 66 | Trace scheduling | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 67 | Superblock formation | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 68 | Hyperblock formation | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 69 | Branchless code generation | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 70 | Partial branchless conversion | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 71 | Switch splitting | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 72 | If-conversion | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 73 | Partial if-conversion | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 74 | Block reordering for locality | Control Flow Graph (CFG) | vortex-passes-scalar | in-progress | pass-family wave in flight |
| 75 | Full loop unrolling | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 76 | Partial loop unrolling | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 77 | Loop unswitching | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 78 | Partial loop unswitching | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 79 | Loop-invariant code motion (LICM) | Loop Transformations | vortex-dice::licm_inc | implemented | incremental loop-invariant code motion with red-green reuse. |
| 80 | Partial LICM | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 81 | Induction variable simplification / elimination | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 82 | Strength reduction on IVs | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 83 | Loop fusion (jamming) | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 84 | Partial loop fusion | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 85 | Loop fission (distribution) | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 86 | Partial loop fission | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 87 | Loop interchange | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 88 | 1D loop strip mining | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 89 | Multi-dimensional loop tiling | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 90 | Partial loop tiling | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 91 | Loop skewing | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 92 | Loop reversal / collapsing / normalization | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 93 | Software pipelining | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 94 | Partial software pipelining | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 95 | Modulo scheduling | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 96 | Iteration peeling | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 97 | Partial loop peeling | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 98 | Loop versioning | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 99 | Loop unroll-and-jam | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 100 | Loop bound analysis / elimination of bounds checks | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 101 | Loop-carried dependence analysis | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 102 | Reduction recognition | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 103 | Loop idiom recognition | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 104 | Loop predication | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 105 | Partial loop predication | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 106 | Loop-invariant function call hoisting | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 107 | Loop unswitching with branch prediction | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 108 | Multi-level loop interchange | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 109 | Loop index set splitting | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 110 | Affine loop scheduling (Polyhedral) | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 111 | Polyhedral dataflow analysis | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 112 | Partial vectorization | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 113 | Partial loop distribution | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 114 | Loop-aware prefetch insertion | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 115 | Loop alignment optimization | Loop Transformations | vortex-passes-loop | in-progress | pass-family wave in flight |
| 116 | Function inlining | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 117 | Partial inlining | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 118 | Devirtualization | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 119 | Partial devirtualization | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 120 | Class hierarchy analysis (CHA) | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 121 | Rapid type analysis (RTA) | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 122 | Variable type inference (VTI) | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 123 | Interprocedural constant propagation (IPCP) | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 124 | Partial IPCP | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 125 | Interprocedural DCE | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 126 | Function cloning / specialization | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 127 | Partial function cloning | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 128 | Escape analysis | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 129 | Partial escape analysis (PEA) | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 130 | Scalar replacement of aggregates (SRA) | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 131 | Partial scalar replacement | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 132 | Call graph construction | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 133 | Summary-based analysis | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 134 | Link-time optimization (LTO) | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 135 | ThinLTO | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 136 | Profile-guided optimization (PGO) | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 137 | AutoFDO / SampleFDO | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 138 | Context-sensitive analysis | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 139 | Partial evaluation | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 140 | Argument specialization | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 141 | Return value optimization (RVO) / NRVO | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 142 | Cross-module inlining | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 143 | Whole-program devirtualization | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 144 | Interprocedural SCCP | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 145 | Tail call / sibling call optimization | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 146 | Exception handling table optimization | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 147 | Dead function elimination | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 148 | Partial specialization | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 149 | Speculative devirtualization | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 150 | Argument marshalling optimization | Interprocedural & Whole-Program | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 151 | Stack allocation of heap objects | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 152 | Allocation sinking | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 153 | Partial allocation sinking | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 154 | Object field reordering | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 155 | Memory coalescing | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 156 | Cache-aware data layout | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 157 | Software prefetch insertion | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 158 | Partial prefetching | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 159 | TLB optimization | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 160 | Write barrier elimination | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 161 | Partial write barrier elimination | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 162 | Card table / remembered set optimization | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 163 | Generational GC tuning | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 164 | Region-based memory management | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 165 | Bump-pointer allocation / TLAB | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 166 | Slab / free-list / arena allocation lowering | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 167 | Pointer compression (Compressed Oops) | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 168 | Partial pointer compression | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 169 | Heap compaction / mark-and-sweep bitmap optimization | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 170 | Reference counting cycle collection | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 171 | Flow-insensitive alias analysis (Andersen's / Steensgaard's) | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 172 | Flow-sensitive alias analysis | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 173 | Context-sensitive / field-sensitive alias analysis | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 174 | Mod/Ref analysis | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 175 | Zero-cost abstraction lowering | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 176 | Pointer alignment inference | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 177 | Non-temporal store insertion | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 178 | Partial non-temporal store insertion | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 179 | Store-to-load forwarding promotion | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 180 | Partial store-to-load forwarding | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 181 | Memory access coalescing | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 182 | Partial memory coalescing | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 183 | Stack slot coloring | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 184 | Partial stack slot coloring | Memory, Pointers, Alias & GC | vortex-passes-memory | in-progress | pass-family wave in flight |
| 185 | Inline caching (IC) | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 186 | Partial inline caching | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 187 | Monomorphic / polymorphic / megamorphic ICs | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 188 | Speculative inlining | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 189 | Guarded devirtualization | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 190 | Partial guarded devirtualization | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 191 | Type profiling / type specialization | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 192 | Partial type specialization | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 193 | Hidden classes / maps / shapes | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 194 | Method handle / invokedynamic optimization | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 195 | Allocation elimination | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 196 | Object inlining | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 197 | Field hoisting | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 198 | Partial field hoisting | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 199 | Write-combining / store buffering | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 200 | Unboxing / box elimination | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 201 | Partial unboxing | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 202 | Primitive specialization | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 203 | Dynamic code generation (tracing) | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 204 | Partial trace selection | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 205 | Megamorphic call site splitting | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 206 | Dictionary / property lookup optimization | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 207 | Speculative class checks | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 208 | Partial speculative class checks | Object-Oriented & Dynamic-Language | vortex-passes-ipc | in-progress | pass-family wave in flight |
| 209 | Auto-vectorization (SLP) | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 210 | Loop vectorization | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 211 | Auto-parallelization | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 212 | Partial auto-parallelization | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 213 | Loop distribution for parallelism | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 214 | Dependence analysis | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 215 | Polyhedral optimization | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 216 | Transaction memory (HTM/STM) lowering | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 217 | SIMD intrinsics lowering | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 218 | Multi-versioning | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 219 | Lock elision | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 220 | Partial lock elision | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 221 | Lock coarsening / splitting / RW-lock promotion | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 222 | Barrier elimination | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 223 | Partial barrier elimination | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 224 | Volatile access optimization | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 225 | Atomic operation lowering | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 226 | Concurrent GC optimizations | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 227 | False sharing mitigation | Parallelism, Vectorization & Concurrency | vortex-camt::dslo | implemented | DSLO false-sharing elimination from co-access affinity (audited during the CAMT wave). |
| 228 | Memory model relaxation | Parallelism, Vectorization & Concurrency | vortex-passes-memory | in-progress | pass-family wave in flight |
| 229 | Tiered compilation | JIT-Specific & Runtime Mechanisms | vortex-tier::controller | implemented | Tier state machine T0..T4, thresholds, monotonic promotion. |
| 230 | On-stack replacement (OSR) | JIT-Specific & Runtime Mechanisms | vortex-passes-driver::osr | implemented | OSR entry with total interpreter-to-optimized state mapping (this wave; design 6383 gap). |
| 231 | Partial OSR | JIT-Specific & Runtime Mechanisms | vortex-passes-driver::osr | implemented | partial OSR: entries only for loops over the heat threshold (this wave). |
| 232 | Deoptimization | JIT-Specific & Runtime Mechanisms | vortex-ir::deopt | implemented | DeoptMeta bailout state; vortex-t0 DeoptState capture; runtime deopt window. |
| 233 | Partial deoptimization | JIT-Specific & Runtime Mechanisms | vortex-tier::concurrent | partial | InvalidationMap invalidates per method; region-level frame-aware partial deopt pending. |
| 234 | Speculative optimization | JIT-Specific & Runtime Mechanisms | vortex-t0::interp | implemented | guarded arithmetic with DeoptState; T4 trace guards (Assumption, Guard, guard_failed). |
| 235 | Partial speculative optimization | JIT-Specific & Runtime Mechanisms | vortex-t4::trace | partial | speculation restricted to recorded hot traces; profile-confidence gate pending. |
| 236 | Background compilation | JIT-Specific & Runtime Mechanisms | vortex-tier::controller | implemented | worker threads, request queue, cancellation, wait_done. |
| 237 | Partial background compilation | JIT-Specific & Runtime Mechanisms | vortex-tier::budget | partial | deadline policy and budget checkpoints exist; priority-class sync/background split modeled in vortex-passes-driver::runtime_mech. |
| 238 | Lazy compilation | JIT-Specific & Runtime Mechanisms | vortex-passes-driver::runtime_mech | implemented | compile-on-first-call LazyPlan model (this wave); production install hook pending. |
| 239 | Adaptive optimization | JIT-Specific & Runtime Mechanisms | vortex-tier::controller | implemented | note_execution thresholds and T0 HotEvent feed tier decisions; hooks wrapped in runtime_mech. |
| 240 | Inline cache miss handling / code patching | JIT-Specific & Runtime Mechanisms | vortex-t0::frames | partial | InlineCache states with hit/miss counts; compiled-site patching flow modeled in runtime_mech; T1 has no IC flow. |
| 241 | Safepoint insertion / bailout state generation | JIT-Specific & Runtime Mechanisms | vortex-runtime::safepoint | implemented | SafepointCoordinator, SafepointGate, DeoptMeta; mapping totality check added in osr (DeoptMeta dedups silently). |
| 242 | Runtime profile collection / partial profiling | JIT-Specific & Runtime Mechanisms | vortex-runtime::profile | implemented | ProfileData counters, type maps, branch and IC stats; T0 ProfileSlots; T4 records hot regions only (partial profiling). |

## Coverage summary

Counts per status:

- implemented: 18
- in-progress: 220
- partial: 4

Counts per family (total, then per status):

- Scalar, Local & Peephole: 24
- Global, SSA & Data-Flow: 32
- Control Flow Graph (CFG): 18
- Loop Transformations: 41
- Interprocedural & Whole-Program: 35
- Memory, Pointers, Alias & GC: 34
- Object-Oriented & Dynamic-Language: 24
- Parallelism, Vectorization & Concurrency: 20
- JIT-Specific & Runtime Mechanisms: 14
