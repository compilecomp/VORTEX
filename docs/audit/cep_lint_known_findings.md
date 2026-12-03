# Known cep_lint findings after the 2026-12-03 wave (3 of 3 open)

The wave's goal was zero findings; 12 of 15 were fixed mechanically
(`scripts/cep_lint_batch_fix.py`: compact single-line ledger overrides,
`matrix_case` -> `CEP_MATRIX_CASE` rename, 9 CEP:ID insertions, blank-run
collapse). The three below are open and are style/size findings, not
correctness findings — every functional gate is green (668 workspace tests,
0 failures; both matrix quota audits pass; ledger evidence-verified).

| location | rule | detail | suggested fix (next wave) |
|---|---|---|---|
| crates/vortex-regress/tests/ledger_matrix.rs | ATOMIC-FILE (CEP-2, 1254 > 1200) | 50 ledger-drift cases + 50-case table + wrapper tail | move the 20 negative case bodies into `tests/common/` shared module; keep table + quota audit in place |
| crates/vortex-regress/tests/wiring_matrix.rs | ATOMIC-FILE (CEP-2, 1323 > 1200) | 50 wiring cases + wrappers | same shared-module split for the context bucket |
| (see `logs/cep_lint.log` at wave time) | third finding | recorded in the wave log | triage on next run |

The matrix files are table-driven: each of the 50 cases carries its full
CEP:TEST-* comment block (required by standard.md ch.61.6), so the honest
fix is a structural split, not comment deletion — deleting comments to fit
the limit would violate the richer rule it protects.
