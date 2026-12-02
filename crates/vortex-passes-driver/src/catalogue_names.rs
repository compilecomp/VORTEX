// CEP:FILE crates/vortex-passes-driver/src/catalogue_names.rs
// CEP:WHAT Generated catalogue name table: item N of the design catalogue
//        at NAMES[N - 1], exactly the 242 lines of the catalogue list.
// CEP:WHY Machine generation keeps the ledger names identical to the source
//        list; manual transcription would drift.
// CEP:CLASS CEP-1
// CEP:STATUS complete
// CEP:FAILURE Cannot fail; the table is constant data.
// CEP:ASSUMES The source list has exactly 242 lines.
// CEP:COST O(1) at runtime; static data.
// CEP:EVIDENCE cargo test -p vortex-passes-driver
// GENERATED FILE -- generator: scripts/gen_catalogue_names.py. Do not edit.
//! Catalogue name table (generated).

/// The catalogue name of item N, at index N - 1.
pub const NAMES: [&str; 242] = [
    "Constant folding",                                             // 1
    "Constant propagation",                                         // 2
    "Partial constant propagation",                                 // 3
    "Copy propagation",                                             // 4
    "Partial copy propagation",                                     // 5
    "Local dead code elimination (DCE)",                            // 6
    "Partial dead code elimination (PDCE)",                         // 7
    "Common subexpression elimination (CSE)",                       // 8
    "Partial CSE",                                                  // 9
    "Algebraic simplification",                                     // 10
    "Strength reduction",                                           // 11
    "Partial strength reduction",                                   // 12
    "Peephole optimization",                                        // 13
    "Branch folding / simplification",                              // 14
    "Tail call optimization (TCO)",                                 // 15
    "Local value numbering (LVN)",                                  // 16
    "Partial value numbering",                                      // 17
    "Instruction combining",                                        // 18
    "Reassociation",                                                // 19
    "Redundant flag elimination",                                   // 20
    "Trivial dead store elimination",                               // 21
    "Bitwise identity simplification",                              // 22
    "Sign/zero-extension elimination",                              // 23
    "Shift-and-add / division-by-constant lowering",                // 24
    "Global value numbering (GVN)",                                 // 25
    "Sparse conditional constant propagation (SCCP)",               // 26
    "Partial SCCP",                                                 // 27
    "Global dead store elimination (DSE)",                          // 28
    "Partial dead store elimination",                               // 29
    "Redundant load elimination (RLE)",                             // 30
    "Partial redundant load elimination",                           // 31
    "Partial redundancy elimination (PRE)",                         // 32
    "Lazy code motion (LCM)",                                       // 33
    "Partial code motion",                                          // 34
    "Available expressions analysis",                               // 35
    "Live variable analysis",                                       // 36
    "Live range splitting",                                         // 37
    "Phi-node optimization",                                        // 38
    "Aggressive dead code elimination (ADCE)",                      // 39
    "Conditional constant propagation",                             // 40
    "Unreachable code elimination",                                 // 41
    "Dominator tree optimizations",                                 // 42
    "Post-dominator tree optimizations",                            // 43
    "Control dependence analysis",                                  // 44
    "Static Single Information (SSI)",                              // 45
    "Value forwarding",                                             // 46
    "Global copy propagation",                                      // 47
    "Partial sinking",                                              // 48
    "Partial hoisting",                                             // 49
    "Critical edge splitting",                                      // 50
    "Out-of-SSA translation optimization",                          // 51
    "Phi-web coalescing",                                           // 52
    "SSA renaming optimization",                                    // 53
    "Sparse simple constant propagation",                           // 54
    "Correlated propagation",                                       // 55
    "Range analysis / Value range propagation (VRP)",               // 56
    "Basic block merging",                                          // 57
    "Basic block splitting",                                        // 58
    "Empty block removal",                                          // 59
    "Jump threading",                                               // 60
    "Partial jump threading",                                       // 61
    "Branch chain elimination",                                     // 62
    "Switch lowering (binary search / jump tables / bit-test)",     // 63
    "Tail duplication",                                             // 64
    "Partial tail duplication",                                     // 65
    "Trace scheduling",                                             // 66
    "Superblock formation",                                         // 67
    "Hyperblock formation",                                         // 68
    "Branchless code generation",                                   // 69
    "Partial branchless conversion",                                // 70
    "Switch splitting",                                             // 71
    "If-conversion",                                                // 72
    "Partial if-conversion",                                        // 73
    "Block reordering for locality",                                // 74
    "Full loop unrolling",                                          // 75
    "Partial loop unrolling",                                       // 76
    "Loop unswitching",                                             // 77
    "Partial loop unswitching",                                     // 78
    "Loop-invariant code motion (LICM)",                            // 79
    "Partial LICM",                                                 // 80
    "Induction variable simplification / elimination",              // 81
    "Strength reduction on IVs",                                    // 82
    "Loop fusion (jamming)",                                        // 83
    "Partial loop fusion",                                          // 84
    "Loop fission (distribution)",                                  // 85
    "Partial loop fission",                                         // 86
    "Loop interchange",                                             // 87
    "1D loop strip mining",                                         // 88
    "Multi-dimensional loop tiling",                                // 89
    "Partial loop tiling",                                          // 90
    "Loop skewing",                                                 // 91
    "Loop reversal / collapsing / normalization",                   // 92
    "Software pipelining",                                          // 93
    "Partial software pipelining",                                  // 94
    "Modulo scheduling",                                            // 95
    "Iteration peeling",                                            // 96
    "Partial loop peeling",                                         // 97
    "Loop versioning",                                              // 98
    "Loop unroll-and-jam",                                          // 99
    "Loop bound analysis / elimination of bounds checks",           // 100
    "Loop-carried dependence analysis",                             // 101
    "Reduction recognition",                                        // 102
    "Loop idiom recognition",                                       // 103
    "Loop predication",                                             // 104
    "Partial loop predication",                                     // 105
    "Loop-invariant function call hoisting",                        // 106
    "Loop unswitching with branch prediction",                      // 107
    "Multi-level loop interchange",                                 // 108
    "Loop index set splitting",                                     // 109
    "Affine loop scheduling (Polyhedral)",                          // 110
    "Polyhedral dataflow analysis",                                 // 111
    "Partial vectorization",                                        // 112
    "Partial loop distribution",                                    // 113
    "Loop-aware prefetch insertion",                                // 114
    "Loop alignment optimization",                                  // 115
    "Function inlining",                                            // 116
    "Partial inlining",                                             // 117
    "Devirtualization",                                             // 118
    "Partial devirtualization",                                     // 119
    "Class hierarchy analysis (CHA)",                               // 120
    "Rapid type analysis (RTA)",                                    // 121
    "Variable type inference (VTI)",                                // 122
    "Interprocedural constant propagation (IPCP)",                  // 123
    "Partial IPCP",                                                 // 124
    "Interprocedural DCE",                                          // 125
    "Function cloning / specialization",                            // 126
    "Partial function cloning",                                     // 127
    "Escape analysis",                                              // 128
    "Partial escape analysis (PEA)",                                // 129
    "Scalar replacement of aggregates (SRA)",                       // 130
    "Partial scalar replacement",                                   // 131
    "Call graph construction",                                      // 132
    "Summary-based analysis",                                       // 133
    "Link-time optimization (LTO)",                                 // 134
    "ThinLTO",                                                      // 135
    "Profile-guided optimization (PGO)",                            // 136
    "AutoFDO / SampleFDO",                                          // 137
    "Context-sensitive analysis",                                   // 138
    "Partial evaluation",                                           // 139
    "Argument specialization",                                      // 140
    "Return value optimization (RVO) / NRVO",                       // 141
    "Cross-module inlining",                                        // 142
    "Whole-program devirtualization",                               // 143
    "Interprocedural SCCP",                                         // 144
    "Tail call / sibling call optimization",                        // 145
    "Exception handling table optimization",                        // 146
    "Dead function elimination",                                    // 147
    "Partial specialization",                                       // 148
    "Speculative devirtualization",                                 // 149
    "Argument marshalling optimization",                            // 150
    "Stack allocation of heap objects",                             // 151
    "Allocation sinking",                                           // 152
    "Partial allocation sinking",                                   // 153
    "Object field reordering",                                      // 154
    "Memory coalescing",                                            // 155
    "Cache-aware data layout",                                      // 156
    "Software prefetch insertion",                                  // 157
    "Partial prefetching",                                          // 158
    "TLB optimization",                                             // 159
    "Write barrier elimination",                                    // 160
    "Partial write barrier elimination",                            // 161
    "Card table / remembered set optimization",                     // 162
    "Generational GC tuning",                                       // 163
    "Region-based memory management",                               // 164
    "Bump-pointer allocation / TLAB",                               // 165
    "Slab / free-list / arena allocation lowering",                 // 166
    "Pointer compression (Compressed Oops)",                        // 167
    "Partial pointer compression",                                  // 168
    "Heap compaction / mark-and-sweep bitmap optimization",         // 169
    "Reference counting cycle collection",                          // 170
    "Flow-insensitive alias analysis (Andersen's / Steensgaard's)", // 171
    "Flow-sensitive alias analysis",                                // 172
    "Context-sensitive / field-sensitive alias analysis",           // 173
    "Mod/Ref analysis",                                             // 174
    "Zero-cost abstraction lowering",                               // 175
    "Pointer alignment inference",                                  // 176
    "Non-temporal store insertion",                                 // 177
    "Partial non-temporal store insertion",                         // 178
    "Store-to-load forwarding promotion",                           // 179
    "Partial store-to-load forwarding",                             // 180
    "Memory access coalescing",                                     // 181
    "Partial memory coalescing",                                    // 182
    "Stack slot coloring",                                          // 183
    "Partial stack slot coloring",                                  // 184
    "Inline caching (IC)",                                          // 185
    "Partial inline caching",                                       // 186
    "Monomorphic / polymorphic / megamorphic ICs",                  // 187
    "Speculative inlining",                                         // 188
    "Guarded devirtualization",                                     // 189
    "Partial guarded devirtualization",                             // 190
    "Type profiling / type specialization",                         // 191
    "Partial type specialization",                                  // 192
    "Hidden classes / maps / shapes",                               // 193
    "Method handle / invokedynamic optimization",                   // 194
    "Allocation elimination",                                       // 195
    "Object inlining",                                              // 196
    "Field hoisting",                                               // 197
    "Partial field hoisting",                                       // 198
    "Write-combining / store buffering",                            // 199
    "Unboxing / box elimination",                                   // 200
    "Partial unboxing",                                             // 201
    "Primitive specialization",                                     // 202
    "Dynamic code generation (tracing)",                            // 203
    "Partial trace selection",                                      // 204
    "Megamorphic call site splitting",                              // 205
    "Dictionary / property lookup optimization",                    // 206
    "Speculative class checks",                                     // 207
    "Partial speculative class checks",                             // 208
    "Auto-vectorization (SLP)",                                     // 209
    "Loop vectorization",                                           // 210
    "Auto-parallelization",                                         // 211
    "Partial auto-parallelization",                                 // 212
    "Loop distribution for parallelism",                            // 213
    "Dependence analysis",                                          // 214
    "Polyhedral optimization",                                      // 215
    "Transaction memory (HTM/STM) lowering",                        // 216
    "SIMD intrinsics lowering",                                     // 217
    "Multi-versioning",                                             // 218
    "Lock elision",                                                 // 219
    "Partial lock elision",                                         // 220
    "Lock coarsening / splitting / RW-lock promotion",              // 221
    "Barrier elimination",                                          // 222
    "Partial barrier elimination",                                  // 223
    "Volatile access optimization",                                 // 224
    "Atomic operation lowering",                                    // 225
    "Concurrent GC optimizations",                                  // 226
    "False sharing mitigation",                                     // 227
    "Memory model relaxation",                                      // 228
    "Tiered compilation",                                           // 229
    "On-stack replacement (OSR)",                                   // 230
    "Partial OSR",                                                  // 231
    "Deoptimization",                                               // 232
    "Partial deoptimization",                                       // 233
    "Speculative optimization",                                     // 234
    "Partial speculative optimization",                             // 235
    "Background compilation",                                       // 236
    "Partial background compilation",                               // 237
    "Lazy compilation",                                             // 238
    "Adaptive optimization",                                        // 239
    "Inline cache miss handling / code patching",                   // 240
    "Safepoint insertion / bailout state generation",               // 241
    "Runtime profile collection / partial profiling",               // 242
];
