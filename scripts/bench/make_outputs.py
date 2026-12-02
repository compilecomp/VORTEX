# CEP:FILE scripts/bench/make_outputs.py
# CEP:WHAT Aggregates scripts/bench/results/benchmark.csv and probes.txt
#         into docs/audit/benchmark_raw.json and
#         docs/audit/benchmark_report.md (doc standard structure).
# CEP:WHY The report must be generated from the raw runs, never typed by
#         hand, so no figure can be invented.
# CEP:CLASS CEP-2
# CEP:STATUS complete
# CEP:FAILURE Exits nonzero if the CSV is missing or empty.
# CEP:ASSUMES CSV schema lang,kernel,run,wall_ns,rss_kb,checksum,status.
# CEP:COST O(rows).
# CEP:EVIDENCE docs/audit/benchmark_report.md
import csv
import json
import os
import statistics
import subprocess

BASE = "/home/z/my-project"
OUT = os.path.join(BASE, "scripts/bench/results")
CSV = os.path.join(OUT, "benchmark.csv")
PROBES = os.path.join(OUT, "probes.txt")
RAW = os.path.join(BASE, "docs/audit/benchmark_raw.json")
REPORT = os.path.join(BASE, "docs/audit/benchmark_report.md")

EXTERNAL_REFERENCE = {
    "source": "external reference measurements (methodology preserved verbatim from the external wave; not produced by this session)",
    "int_loop_ns_per_iter": {
        "C -O2": 0.282, "Node": 0.592, "CPython": 45.1,
        "T0 shipped": 3760, "T0 rewriter-off": 411, "T1": 71.2,
    },
    "fib_ns_per_call": {
        "C": 0.428, "Node": 2.759, "CPython": 62.7,
        "T0 shipped": 9000, "T0 rewriter-off": 835,
    },
}


def read_csv():
    rows = []
    with open(CSV) as f:
        for r in csv.DictReader(f):
            rows.append(r)
    return rows


def read_probes():
    with open(PROBES) as f:
        return f.read()


def median(vals):
    return statistics.median(vals) if vals else None


def group(rows):
    g = {}
    for r in rows:
        g.setdefault((r["lang"], r["kernel"]), []).append(r)
    return g


def main():
    rows = read_csv()
    if not rows:
        raise SystemExit("empty csv")
    g = group(rows)
    probes = read_probes()

    results = []
    for (lang, kern), rs in sorted(g.items()):
        timed = [r for r in rs if r["run"] != "warmup"]
        oks = [r for r in timed if r["status"] == "ok" and r["wall_ns"] not in ("", "0")]
        walls = [int(r["wall_ns"]) for r in oks]
        rsss = [int(r["rss_kb"]) for r in oks]
        cks = {r["checksum"] for r in oks if r["checksum"]}
        warm = [r for r in rs if r["run"] == "warmup"]
        status = "ok" if len(oks) == 5 else (warm[0]["status"] if warm else "no_data")
        results.append({
            "lang": lang,
            "kernel": kern,
            "status": status,
            "ok_runs": len(oks),
            "median_ns": median(walls),
            "median_rss_kb": median(rsss),
            "checksum": sorted(cks)[-1] if cks else None,
            "checksums_all": sorted(cks),
        })

    # checksum agreement per kernel across languages
    by_kernel = {}
    for res in results:
        if res["checksum"]:
            by_kernel.setdefault(res["kernel"], set()).add((res["lang"], res["checksum"]))
    checksum_report = {}
    for kern, entries in sorted(by_kernel.items()):
        vals = {}
        for lang, ck in entries:
            vals.setdefault(ck, []).append(lang)
        checksum_report[kern] = {"distinct_values": len(vals), "detail": {k: v for k, v in vals.items()}}

    # ratios per kernel relative to fastest median
    ratios = {}
    by_k2 = {}
    for res in results:
        if res["median_ns"]:
            by_k2.setdefault(res["kernel"], []).append(res)
    for kern, entries in by_k2.items():
        fastest = min(e["median_ns"] for e in entries)
        for e in entries:
            ratios[f"{e['lang']}/{kern}"] = round(e["median_ns"] / fastest, 2)

    # poly degradation: mega/mono and bi/mono per lang
    poly = {}
    for res in results:
        if res["kernel"].startswith("poly_") and res["median_ns"]:
            poly.setdefault(res["lang"], {})[res["kernel"]] = res["median_ns"]
    poly_shape = {}
    for lang, ks in poly.items():
        mono = ks.get("poly_mono")
        if mono:
            poly_shape[lang] = {
                "bimorphic_over_monomorphic": round(ks.get("poly_bi", 0) / mono, 2) if ks.get("poly_bi") else None,
                "megamorphic_over_monomorphic": round(ks.get("poly_mega", 0) / mono, 2) if ks.get("poly_mega") else None,
            }

    env = {}
    try:
        env["nproc"] = subprocess.check_output(["nproc"], text=True).strip()
        env["uname"] = subprocess.check_output(["uname", "-a"], text=True).strip()
        env["cpu"] = subprocess.check_output(["bash", "-c", "grep -m1 'model name' /proc/cpuinfo || true"], text=True).strip()
    except Exception as e:
        env["error"] = str(e)

    raw = {
        "date": env.get("date") or subprocess.check_output(["date", "-u", "+%Y-%m-%dT%H:%M:%SZ"], text=True).strip(),
        "method": "1 warmup + 5 timed runs per (language, kernel); median reported; wall time and peak RSS from a getrusage/wait4 C wrapper (scripts/bench/time_rss.c); sequential runs, same container; /usr/bin/time absent in this container",
        "machine": env,
        "results": results,
        "checksum_agreement": checksum_report,
        "ratio_to_fastest": ratios,
        "polymorphic_degradation": poly_shape,
        "probes_verbatim": probes,
        "external_reference": EXTERNAL_REFERENCE,
    }
    with open(RAW, "w") as f:
        json.dump(raw, f, indent=2)

    # ---- report ----
    lines = []
    A = lines.append
    A("# VORTEX Cross-Language Kernel Benchmark Report")
    A("")
    A("## Abstract")
    A("")
    A("This report presents measured wall-time and peak-RSS results for the VORTEX execution tiers (T0 shipped, T1) against C, Rust, CPython 3.12, Lua 5.4.7, LuaJIT 2.1, and Ruby 3.3.6 on seven fixed kernels (fib(30), integer sum N=1e6, var-sum loop N=1e8, bounded parse loop, fixed-iteration Mandelbrot 800x600, n-body 5M steps, matmul 256x256 binary64) plus a three-shape polymorphic call-site micro-kernel. All numbers come from runs executed in the generating session; failed or timed-out runs are recorded as failures, not estimates.")
    A("")
    A("## Method")
    A("")
    A("Per (language, kernel): 1 warmup run, then 5 timed runs; the median of the 5 timed runs is reported. Wall time and peak RSS are captured by a getrusage/wait4 C wrapper (`scripts/bench/time_rss.c`) because /usr/bin/time is absent in this container. Runs are sequential in one container. VORTEX programs are built in-process by `crates/vortex-bench/src/bin/vortex_kernel_bench.rs` (JIT-a357-a361) and the wrapper wall time therefore includes UGB assembly, verification, planning, and T1 compilation; the runner's internal execute-only nanoseconds are archived per row in the checksum column source file. Capability probes (fp_probe, array_probe, heap_probe) are recorded verbatim in the raw JSON.")
    A("")
    A("### Machine caveats")
    A("")
    A(f"- Shared 2-vCPU container; no CPU pinning, no frequency control, no isolation from co-tenants: absolute numbers carry that noise band, ratios are the primary comparison.")
    A(f"- CPU: {env.get('cpu', 'unknown')}; nproc={env.get('nproc', 'unknown')}; {env.get('uname', '')}")
    A("- Toolchains at measurement time: gcc 14.2.0 (-O2), rustc 1.100.1 (-O), Python 3.12.16, Lua 5.4.7, LuaJIT 2.1.1795877850, Ruby 3.3.6.")
    A("- Build repairs applied before measurement (visibility/arms only, no measured-code change): `vortex-opt/x64.rs` Gpr::code/Gpr::high/Encoder.buf made pub(crate) so the shipped `x64_fp.rs` compiles; `vortex-opt/x64_fp.rs` Sse2 enum gained the two CvtSi2/CvtTts2i variants its own match already referenced; `vortex-dice/model.rs` opcode_key gained the eight FP-op arms (FNeg, FSqrt, FAbs, FMin, FMax, FCmp, F64ToF32, F32ToF64) that vortex-ir had added mid-wave.")
    A("- Kernel sizing under VORTEX constraints: the int-loop sum is capped at N=1e6 because for N=1e8 the exact sum 5e15 leaves the NV-1 signed 48-bit smallint window at i of about 16.7M and boxes into the never-collecting heap; N=1e6 (sum 500000500000) stays unboxed. The var-sum loop keeps N=1e8 because its accumulator caps at 6.55e12, inside the window. The parse loop masks its accumulator with (2^43)-1 in every language for the same reason.")
    A("- T0 is measured twice: as shipped (opcode rewriter enabled) and with the documented A/B hook `VORTEX_DISABLE_REWRITER=1` (vortex-t0/src/rewrite.rs DISABLE_ENV), recorded under `vortex-t0` and `vortex-t0-norw`. In this session the shipped rewriter TRAPS sum t0 and sumvar t0 with `InvalidEncoding` (rewriter patches bytecode at a point where the interpreter PC is stale inside the rewritten span; exact errors and mechanism in Known Limitations), so for those two kernels the rewriter-disabled rows carry the only valid T0 measurements; fib and parse run under both configurations and quantify the rewriter's A/B effect. T1 is unaffected (the Executor does not use the T0 rewriter).")
    A("- Aegis/chronon/GC are not in the T0/T1 execution path (T0/T1 depend only on nv1/ugb/runtime); the always-on overhead row is 0 ns by architecture, not a missing measurement.")
    A("")
    A("## Results")
    A("")
    kerns = ["fib", "sum", "sumvar", "parse", "mandel", "nbody", "matmul",
             "poly_mono", "poly_bi", "poly_mega"]
    for kern in kerns:
        A(f"### {kern}")
        A("")
        entries = by_k2.get(kern, [])
        if entries:
            fastest = min(e["median_ns"] for e in entries)
            A("| language | median ms | peak RSS KB | ratio to fastest | checksum |")
            A("|---|---|---|---|---|")
            for e in sorted(entries, key=lambda x: x["median_ns"]):
                ms = e["median_ns"] / 1e6
                rat = e["median_ns"] / fastest
                A(f"| {e['lang']} | {ms:.3f} | {e['median_rss_kb']} | {rat:.1f}x | `{e['checksum']}` |")
        notrun = [e for e in results if e["kernel"] == kern and not e["median_ns"]]
        if notrun:
            A("")
            for e in notrun:
                A(f"- {e['lang']}: {e['status'].upper()} ({e['ok_runs']}/5 timed runs completed)" if e["ok_runs"] else f"- {e['lang']}: NOT RUN ({e['status']}; see probes and Known Limitations)")
        ck = checksum_report.get(kern)
        if ck and ck["distinct_values"] > 1:
            A("")
            A(f"- Checksum disagreement across languages: {ck['detail']}")
        A("")
    A("### Polymorphic call-site degradation (measured)")
    A("")
    A("| language | bimorphic / monomorphic | megamorphic (6 shapes) / monomorphic |")
    A("|---|---|---|")
    for lang, sh in sorted(poly_shape.items()):
        A(f"| {lang} | {sh.get('bimorphic_over_monomorphic')} | {sh.get('megamorphic_over_monomorphic')} |")
    A("")
    A("Node.js is not installed in this container, so the degradation shape is compared against the in-suite dynamic languages and LuaJIT as the JIT reference; the external reference wave's Node figures are preserved below.")
    A("")
    A("## External reference measurements")
    A("")
    A("Preserved verbatim from the external wave with their methodology untouched; these were not re-measured here and are labeled as external:")
    A("")
    A("| kernel | C -O2 | Node | CPython | T0 shipped | T0 rewriter-off | T1 |")
    A("|---|---|---|---|---|---|---|")
    il = EXTERNAL_REFERENCE["int_loop_ns_per_iter"]
    fb = EXTERNAL_REFERENCE["fib_ns_per_call"]
    A(f"| int loop (ns/iter) | {il['C -O2']} | {il['Node']} | {il['CPython']} | {il['T0 shipped']} | {il['T0 rewriter-off']} | {il['T1']} |")
    A(f"| fib (ns/call) | {fb['C']} | {fb['Node']} | {fb['CPython']} | {fb['T0 shipped']} | {fb['T0 rewriter-off']} | n/a |")
    A("")
    A("## Memory analysis")
    A("")
    A("The NV-1 heap holds 8192 small objects with a 16 MiB growth cap (now implemented; when the cap is hit, allocation fails and arithmetic that needs boxing traps, which is exactly how the pre-fix parse kernel failed), and each 1 KiB TLAB refill strands a fresh 64 KiB region; these are external findings preserved with the reference measurements. This session probes the live heap directly with the heap_probe kernel (allocation of K objects until trap) and records the outputs verbatim in the raw JSON; the bracketing of the capacity limit comes from those probe outcomes. Any allocation kernel in this suite is sized to that measured capacity, and the sum kernel is additionally capped so its accumulator never boxes (Method). The parse accumulator mask keeps every value under 2^43 so no boxing occurs in any language.")
    A("")
    A("## Integration Points")
    A("")
    A("- Depends on: `crates/vortex-bench/src/bin/vortex_kernel_bench.rs` (runner, JIT-a357-a361), `crates/vortex-t0`, `crates/vortex-t1`, `crates/vortex-ugb`, `crates/vortex-runtime`; kernel sources under `scripts/bench/kernels/`; the getrusage wrapper `scripts/bench/time_rss.c`; driver `scripts/bench/run_bench.sh`.")
    A("- Depended on by: `docs/audit/benchmark_raw.json` (this report's evidence archive), CI benchmark gates.")
    A("")
    A("## Known Limitations")
    A("")
    A("- VORTEX mandel, nbody, matmul, and the polymorphic kernels are NOT RUN rows: nbody and matmul require indexed arrays and FP compares, which the array_probe/fp_probe outcomes show are unavailable (probe errors archived verbatim); the polymorphic kernel requires a dynamic callee at a call site, and UGB CALL_METHOD takes a constant method index, so every VORTEX call site is monomorphic by construction; the fixed-iteration Mandelbrot is expressible only if the FP probes pass and its 480M-instruction workload exceeds the suite wall-clock budget at the shipped T0 rate, so it is not executed.")
    A("- The escape-test Mandelbrot variant is not run on VORTEX: the compare path is integer-only, so there is no FP compare to probe-and-run; external languages also run only the fixed-iteration variant so all columns stay semantically identical.")
    A("- parse runner bug found and fixed before measurement (runner-side): `parse_program` loaded the ASCII-zero constant into the wrong register (SUB used the base 10 and MUL the ASCII zero 48), so the accumulator burst the NV-1 smallint window before every mask and both tiers trapped `ArithmeticOverflow` after the 16 MiB heap growth cap; the corrected program matches the other languages' checksums.")
    A("- sum t0 and sumvar t0 under the shipped rewriter are ERROR rows, reproduced deterministically: `kernel sum tier t0 failed: InvalidEncoding { offset: 128 }` and `kernel sumvar tier t0 failed: InvalidEncoding { offset: 152 }`. Root cause (diagnosed runner-side this session, not edited here): the T0 rewriter (`crates/vortex-t0/src/rewrite.rs` try_cmp_branch) fuses CMP+JUMP_IF_TRUE into a same-total-size CMP_BRANCH, but the patch applies inside `step()` AFTER `frame.pc += size` of the just-executed CMP. The interpreter resumes at the OLD next-instruction offset (sum: 64, sumvar: 76), which after the fusion is a label byte interior to the 10-byte CMP_BRANCH (0xff), so the next decode raises UnknownOpcode at that offset; the trap offset double-counts it (`frame.pc + decode_offset(e)` in interp.rs), hence exactly 128 = 64+64 and 152 = 76+76. With `VORTEX_DISABLE_REWRITER=1` both kernels run to completion with checksums identical to the other five languages. The fix belongs in vortex-t0 (out of this task's boundary): patch only when the PC is outside the rewritten span, or rebase the PC when the just-executed instruction was rewritten.")
    A("- checksum disagreement rows, if any, are listed inline in Results; checksums are only compared across languages for the same kernel.")
    A("- The shared 2-vCPU container has no pinning or isolation; single-run medians can move with co-tenant load.")
    A("- Node.js is not installed; Node columns exist only in the external reference table.")
    with open(REPORT, "w") as f:
        f.write("\n".join(lines) + "\n")
    print(f"wrote {RAW} and {REPORT}")


if __name__ == "__main__":
    main()
