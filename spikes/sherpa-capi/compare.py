#!/usr/bin/env python3
"""W4 comparison: C library vs Python wheel, one shared config per candidate.

For every bench/configs/*.json (or the names given on the command line):
  1. run spikes/sherpa-capi/build/compat (C API) and bench/tools/compat_py.py
     (Python wheel) on the same config, from the bench/ folder;
  2. compare the engine's effective configuration printed by each side;
  3. compare library version + git commit, PCM identity per clip, and the full
     results per clip (transcripts, tokens, timestamps / detections / segments).

Writes results/compare.txt and results/compare.json next to this file and exits
non-zero if any candidate differs. Compatibility only; not an accuracy benchmark.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
BENCH = HERE.parent.parent / "bench"
C_EXE = HERE / "build" / "compat"
C_EXE_CANONICAL = HERE / "build" / "compat-canonical"
PY = BENCH / ".venv" / "bin" / "python"
CONFIG_CLASSES = ("OfflineRecognizerConfig(", "OnlineRecognizerConfig(", "KeywordSpotterConfig(", "VadModelConfig(")


def effective_config(stderr: str, side: str) -> list[str]:
    """The engine's own config ToString() lines, without log prefixes."""
    found = []
    for line in stderr.splitlines():
        if side == "python" and line.startswith("EFFECTIVE_CONFIG "):
            found.append(line[len("EFFECTIVE_CONFIG ") :].strip())
        elif side == "c":
            for cls in CONFIG_CLASSES:
                i = line.find(cls)
                if i >= 0 and re.search(r"\.cc:\w+:\d+ ", line[:i]):
                    found.append(line[i:].strip())
                    break
    return sorted(set(found))


def wheel_lib_dir() -> str:
    out = subprocess.run(
        [str(PY), "-c", "import sherpa_onnx, os; print(os.path.join(os.path.dirname(sherpa_onnx.__file__), 'lib'))"],
        capture_output=True, text=True, check=True,
    )
    return out.stdout.strip()


def loaded_engine_images(stderr: str) -> list[str]:
    """Engine dylibs a process loaded, from DYLD_PRINT_LIBRARIES output."""
    paths = []
    for line in stderr.splitlines():
        m = re.match(r"dyld\[\d+\]: <[0-9A-F-]+> (.+)$", line)
        if m and any(k in Path(m.group(1)).name.lower() for k in ("onnxruntime", "sherpa")):
            paths.append(m.group(1))
    return sorted(set(paths))


def check_frozen(paths: list[str], required: set[str]) -> tuple[bool, list[str]]:
    """Every loaded engine image is a locked file with the locked SHA-256 (W5 frozen runtime)."""
    sys.path.insert(0, str(BENCH))
    from jarvisbench.runtime import load_lock, sha256_file

    locked = {Path(f["path"]).name: f["sha256"] for f in load_lock()["files"]}
    notes, ok = [], True
    for path in paths:
        name = Path(path).name
        good = locked.get(name) == sha256_file(path)
        ok &= good
        notes.append(f"{'✔' if good else '✘'} {name} sha256 {'= lock' if good else '≠ lock'}")
    missing = required - {Path(p).name for p in paths}
    if missing:
        ok = False
        notes.append(f"✘ not loaded: {sorted(missing)}")
    return ok, notes


def run(cmd, env=None):
    p = subprocess.run(cmd, cwd=BENCH, capture_output=True, text=True, env=env)
    if p.returncode != 0:
        raise RuntimeError(f"{cmd[0]} failed ({p.returncode}):\n{p.stderr[-2000:]}")
    return json.loads(p.stdout), p.stderr


def main():
    args = sys.argv[1:]
    # --c-libs wheel: run the C program against the sherpa-onnx C API and ONNX
    # Runtime shipped inside the sherpa-onnx-core wheel (same binaries as Python),
    # instead of the vendor/ release C library it was linked with.
    # --c-libs canonical (W5): the C program built against the wheel's headers and
    # linked to the wheel's lib/ by rpath (no DYLD_LIBRARY_PATH); both processes run
    # with DYLD_PRINT_LIBRARIES and every loaded engine image is checked against the
    # frozen runtime lock (bench/runtime/).
    import os

    mode = "release-lib"
    c_env = py_env = None
    c_exe = C_EXE
    if "--c-libs" in args:
        i = args.index("--c-libs")
        if args[i + 1] == "wheel":
            mode = "wheel-binaries"
            c_env = {**os.environ, "DYLD_LIBRARY_PATH": wheel_lib_dir()}
        elif args[i + 1] == "canonical":
            mode = "canonical-runtime"
            clean = {k: v for k, v in os.environ.items() if not k.startswith("DYLD_")}
            c_env = py_env = {**clean, "DYLD_PRINT_LIBRARIES": "1"}
            c_exe = C_EXE_CANONICAL
        else:
            sys.exit("--c-libs takes 'wheel' or 'canonical'")
        del args[i : i + 2]
    names = args or sorted(p.stem for p in (BENCH / "configs").glob("*.json"))
    repo = HERE.parent.parent
    wheel_rel = Path(wheel_lib_dir()).relative_to(repo) if c_env else None
    label = {
        "release-lib": "vendor/ sherpa-onnx 2.0.3 release C library",
        "wheel-binaries": f"sherpa-onnx-core wheel binaries via DYLD_LIBRARY_PATH ({wheel_rel})",
        "canonical-runtime": f"frozen W5 runtime: wheel headers + wheel lib/ linked by rpath ({wheel_rel}), loaded images checked against bench/runtime/",
    }[mode]
    report, summary, all_ok = [f"C library: {label}\n"], {}, True
    for name in names:
        cfg_path = f"configs/{name}.json"
        cfg = json.loads((BENCH / cfg_path).read_text())
        try:
            py, py_err = run([str(PY), "tools/compat_py.py", cfg_path], env=py_env)
            c, c_err = run([str(c_exe), cfg_path], env=c_env)
        except RuntimeError as e:
            report.append(f"== {name}: ERROR\n{e}")
            summary[name] = {"ok": False, "error": str(e)[:500]}
            all_ok = False
            continue
        checks = {}
        ec_py, ec_c = effective_config(py_err, "python"), effective_config(c_err, "c")
        checks["effective_config_identical"] = bool(ec_py) and ec_py == ec_c
        checks["version_identical"] = (py["sherpa_onnx_version"], py["git_sha1"]) == (c["sherpa_onnx_version"], c["git_sha1"])
        clip_rows = []
        for cp, cc in zip(py["clips"], c["clips"]):
            same_pcm = (cp["pcm_fnv1a64"], cp["num_samples"], cp["sample_rate"]) == (cc["pcm_fnv1a64"], cc["num_samples"], cc["sample_rate"])
            strip = lambda d: {k: v for k, v in d.items() if k not in ("path", "sample_rate", "num_samples", "pcm_fnv1a64")}
            same_result = strip(cp) == strip(cc)
            clip_rows.append((cp["path"], cp["pcm_fnv1a64"], same_pcm, same_result, strip(cp), strip(cc)))
        checks["clip_count"] = len(py["clips"]) == len(c["clips"]) == len(cfg["inputs"]) == 3
        checks["pcm_identical"] = all(r[2] for r in clip_rows)
        checks["results_identical"] = all(r[3] for r in clip_rows)
        frozen_notes = []
        if mode == "canonical-runtime":
            c_ok, c_notes = check_frozen(loaded_engine_images(c_err), {"libsherpa-onnx-c-api.dylib", "libonnxruntime.dylib"})
            p_ok, p_notes = check_frozen(loaded_engine_images(py_err), {"_sherpa_onnx.cpython-313-darwin.so", "libonnxruntime.dylib"})
            checks["c_loaded_frozen_runtime"], checks["python_loaded_frozen_runtime"] = c_ok, p_ok
            frozen_notes = [f"C: {n}" for n in c_notes] + [f"Python: {n}" for n in p_notes]
        ok = all(checks.values())
        all_ok &= ok
        summary[name] = {
            "ok": ok,
            "checks": checks,
            "version": f'{c["sherpa_onnx_version"]} ({c["git_sha1"]})',
            "clips": [{"path": r[0], "pcm_fnv1a64": r[1], "result": r[4]} for r in clip_rows],
            "effective_config": ec_c,
            **({"frozen_runtime": frozen_notes} if frozen_notes else {}),
        }
        report.append(f"== {name} ({cfg['kind']}, {cfg['mode']}): {'IDENTICAL' if ok else 'DIFFERS'}")
        report.append(f"   sherpa-onnx C {c['sherpa_onnx_version']} ({c['git_sha1']}) | Python {py['sherpa_onnx_version']} ({py['git_sha1']})")
        for k, v in checks.items():
            report.append(f"   {'✔' if v else '✘'} {k}")
        for n in frozen_notes:
            report.append(f"      {n}")
        for path, fnv, same_pcm, same_res, rp, rc in clip_rows:
            short = json.dumps(rp, ensure_ascii=False)
            report.append(f"   {'✔' if same_pcm and same_res else '✘'} {path} pcm={fnv} {short[:160]}")
            if not same_res:
                report.append(f"      C:      {json.dumps(rc, ensure_ascii=False)[:300]}")
        if not checks["effective_config_identical"]:
            report.append(f"      C config:      {ec_c[:1] and ec_c[0][:400]}")
            report.append(f"      Python config: {ec_py[:1] and ec_py[0][:400]}")
    out_dir = HERE / "results"
    out_dir.mkdir(exist_ok=True)
    text = "\n".join(report) + f"\n\nOVERALL: {'ALL IDENTICAL' if all_ok else 'DIFFERENCES FOUND'}\n"
    (out_dir / f"compare-{mode}.txt").write_text(text)
    (out_dir / f"compare-{mode}.json").write_text(json.dumps(summary, indent=1, ensure_ascii=False))
    print(text)
    sys.exit(0 if all_ok else 1)


if __name__ == "__main__":
    main()
