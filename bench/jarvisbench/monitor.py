"""Run one worker process and sample its whole process tree (bench/METHOD.md, "Resources").

RSS_tree every 100 ms, USS_tree every 1 s (own thread; slow on macOS), CPU as exact
tree CPU-time deltas between the worker's PHASE markers plus 1 s windows. Nothing is
subtracted. The OS peak (macOS ru_maxrss from wait4; Windows peak_wset) is recorded
as a cross-check.
"""
import json
import os
import subprocess
import sys
import threading
import time
from pathlib import Path

import psutil

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
from procmon import cpu_seconds, rss_tree, tree, uss_tree  # noqa: E402  (the W0 sampler's functions)


def footprint(pid):
    """macOS only: (phys_footprint, lifetime_max_phys_footprint) in bytes via proc_pid_rusage(V4).

    Unlike RSS, the physical footprint includes compressed memory, so memory pressure can't
    hide it. Cross-check only; RSS_tree stays the frozen pass/fail metric.
    """
    if sys.platform != "darwin":
        return None
    import ctypes

    lib = ctypes.CDLL("/usr/lib/libproc.dylib")
    buf = (ctypes.c_uint64 * 48)()  # rusage_info_v4: 16-byte uuid + 35 uint64 fields
    if lib.proc_pid_rusage(ctypes.c_int(pid), ctypes.c_int(4), ctypes.byref(buf)) != 0:
        return None
    # uint64 index = 2 (uuid) + field index: phys_footprint is field 7, lifetime max field 28
    return buf[2 + 7], buf[2 + 28]


def run_worker(cmd, cwd, sample=True, rss_interval=0.1, uss_interval=1.0, log=None):
    p = subprocess.Popen(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, bufsize=1)
    proc = psutil.Process(p.pid)
    state = {"phase": "startup"}
    marks = []  # (t, phase, tree cpu seconds)
    rss, uss, windows, fps = [], [], [], []
    errors = []
    t_start = time.monotonic()
    marks.append((t_start, "startup", cpu_seconds(tree(proc))))
    done = threading.Event()

    def reader():
        for line in p.stdout:
            if line.startswith("PHASE "):
                name = line.split(" ", 1)[1].strip()
                marks.append((time.monotonic(), name, cpu_seconds(tree(proc))))
                state["phase"] = name
                if log:
                    log(name)

    def err_reader():
        for line in p.stderr:
            errors.append(line.rstrip())

    def uss_loop():
        while not done.is_set():
            t0 = time.monotonic()
            procs = tree(proc)
            if procs:
                uss.append((t0, state["phase"], uss_tree(procs)))
            fp = footprint(p.pid)
            if fp:
                fps.append((t0, state["phase"], fp[0], fp[1]))
            done.wait(max(0.0, uss_interval - (time.monotonic() - t0)))

    threads = [threading.Thread(target=reader, daemon=True), threading.Thread(target=err_reader, daemon=True)]
    if sample:
        threads.append(threading.Thread(target=uss_loop, daemon=True))
    for t in threads:
        t.start()
    rusage = None
    finished = {"status": None}

    def alive():
        # wait4(WNOHANG) instead of poll(): poll() would reap the child and lose its rusage.
        if sys.platform == "win32":
            return p.poll() is None
        if finished["status"] is None:
            pid, status, ru = os.wait4(p.pid, os.WNOHANG)
            if pid:
                finished["status"], finished["maxrss"] = status, ru.ru_maxrss
        return finished["status"] is None

    if sample:
        next_tick = time.monotonic()
        w_start, w_cpu = next_tick, cpu_seconds(tree(proc))
        while alive():
            procs = tree(proc)
            now = time.monotonic()
            if procs:
                rss.append((now, state["phase"], rss_tree(procs)))
                if now - w_start >= 1.0:
                    c = cpu_seconds(procs)
                    windows.append((now, state["phase"], 100.0 * (c - w_cpu) / (now - w_start)))
                    w_start, w_cpu = now, c
            next_tick += rss_interval
            time.sleep(max(0.0, next_tick - time.monotonic()))
    if sys.platform != "win32":
        if finished["status"] is None:
            _, status, ru = os.wait4(p.pid, 0)
            finished["status"], finished["maxrss"] = status, ru.ru_maxrss
        p.returncode = os.waitstatus_to_exitcode(finished["status"])
        rusage = finished["maxrss"]  # bytes on macOS
    else:
        p.wait()
        try:
            rusage = psutil.Process(p.pid).memory_info().peak_wset
        except psutil.Error:
            rusage = None
    done.set()
    for t in threads:
        t.join(timeout=5)
    end = time.monotonic()
    return {"returncode": p.returncode, "stderr_tail": errors[-30:], "marks": marks, "end": end,
            "rss": rss, "uss": uss, "cpu_windows": windows, "os_peak_bytes": rusage, "footprint": fps,
            "wall_s": end - t_start}


def summarize(res, logical_cores):
    """Per-phase RSS/USS/CPU from a run_worker() result. CPU% is of one logical core."""
    marks = res["marks"]
    phases = {}
    for i, (t, name, cpu) in enumerate(marks):
        t_next, cpu_next = (marks[i + 1][0], marks[i + 1][2]) if i + 1 < len(marks) else (res["end"], None)
        if cpu_next is None:
            continue  # the last phase ("done") has no end mark; it is negligible
        key = name.split(":")[0] + (":" + name.split(":")[1] if ":" in name else "")
        ph = phases.setdefault(key, {"wall_s": 0.0, "cpu_s": 0.0})
        ph["wall_s"] += t_next - t
        ph["cpu_s"] += cpu_next - cpu
    mb = lambda b: round(b / 1048576, 1)
    for name, ph in phases.items():
        r = [v for _, p, v in res["rss"] if p == name]
        u = [v for _, p, v in res["uss"] if p == name]
        w = sorted(v for _, p, v in res["cpu_windows"] if p == name)
        ph["cpu_pct_one_core"] = round(100.0 * ph["cpu_s"] / ph["wall_s"], 3) if ph["wall_s"] > 0 else None
        ph["cpu_pct_all_cores"] = round(ph["cpu_pct_one_core"] / logical_cores, 4) if ph["cpu_pct_one_core"] is not None else None
        ph["cpu_window_p90_one_core"] = round(w[int(0.9 * (len(w) - 1))], 2) if w else None
        ph["rss_tree_mb"] = {"peak": mb(max(r)), "median": mb(sorted(r)[len(r) // 2]), "samples": len(r)} if r else None
        ph["uss_tree_mb"] = {"peak": mb(max(u)), "median": mb(sorted(u)[len(u) // 2]), "samples": len(u)} if u else None
        fp = [v for _, p, v, _ in res.get("footprint", []) if p == name]
        ph["phys_footprint_mb"] = {"peak": mb(max(fp)), "median": mb(sorted(fp)[len(fp) // 2])} if fp else None
        ph["wall_s"] = round(ph["wall_s"], 2)
        ph["cpu_s"] = round(ph["cpu_s"], 3)
    allr = [v for _, _, v in res["rss"]]
    return {"phases": phases, "rss_tree_peak_mb_all": mb(max(allr)) if allr else None,
            "os_peak_rss_mb": mb(res["os_peak_bytes"]) if res["os_peak_bytes"] else None,
            "lifetime_max_phys_footprint_mb": mb(max(x[3] for x in res["footprint"])) if res.get("footprint") else None,
            "wall_s": round(res["wall_s"], 2)}


def machine_state():
    def sh(*cmd):
        try:
            return subprocess.run(cmd, capture_output=True, text=True, timeout=10).stdout.strip()
        except Exception as e:  # noqa: BLE001
            return f"unavailable: {e}"

    state = {"loadavg_1_5_15": [round(x, 2) for x in os.getloadavg()] if hasattr(os, "getloadavg") else None,
             "cpu_percent_system_1s": psutil.cpu_percent(interval=1.0),
             "memory_available_gb": round(psutil.virtual_memory().available / 2**30, 2),
             "swap_used_gb": round(psutil.swap_memory().used / 2**30, 2)}
    # Other workloads on the machine (their CPU isn't in the worker's tree, but they compete).
    procs = []
    for pr in psutil.process_iter(["name"]):
        try:
            procs.append((pr.cpu_percent(None), pr))
        except psutil.Error:
            pass
    time.sleep(1.0)
    top = []
    for _, pr in procs:
        try:
            top.append((pr.cpu_percent(None), pr.info["name"]))
        except psutil.Error:
            pass
    state["top_cpu_processes_pct_one_core"] = [(n, round(c, 1)) for c, n in sorted(top, reverse=True)[:6]]
    if sys.platform == "darwin":
        state["power"] = sh("pmset", "-g", "batt").splitlines()[:2]
        state["low_power_mode"] = [ln.strip() for ln in sh("pmset", "-g").splitlines() if "lowpowermode" in ln]
        state["thermal"] = sh("pmset", "-g", "therm").splitlines()[-3:]
        state["memory_pressure"] = [ln for ln in sh("memory_pressure").splitlines() if "free percentage" in ln]
    return state


def dump(path, obj):
    Path(path).write_text(json.dumps(obj, indent=1, ensure_ascii=False, default=str))
