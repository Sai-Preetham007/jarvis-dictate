#!/usr/bin/env python3
"""Process-tree resource sampler, shared by the W0 baseline and the W5 benchmark.

Measures one process and all of its children (recursively), the same way on macOS
and Windows (psutil):

  RSS_tree  sum of RSS over the tree (working set on Windows), every --rss-interval
            (default 0.1 s). Its peak is the pass/fail RAM metric in W5.
  USS_tree  sum of USS (memory unique to the tree), every --uss-interval (default 1 s).
            For interpretation only.
  CPU       tree CPU time per wall second, as % of one core (like Activity Monitor)
            and normalised over all logical cores.

Nothing is subtracted. Writes a JSON summary (and all samples) to --out.

  procmon.py --name Jarvis --seconds 300 --out baseline/idle-wake-off.json
  procmon.py --pid 1234   --seconds 60  --out result.json
"""
import argparse
import json
import os
import platform
import statistics
import subprocess
import sys
import threading
import time

import psutil


def tree(proc):
    try:
        return [proc] + proc.children(recursive=True)
    except psutil.NoSuchProcess:
        return []


def rss_tree(procs):
    total = 0
    for p in procs:
        try:
            total += p.memory_info().rss
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            pass
    return total


def uss_tree(procs):
    total = 0
    for p in procs:
        try:
            total += p.memory_full_info().uss
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            pass
    return total


def cpu_seconds(procs):
    total = 0.0
    for p in procs:
        try:
            t = p.cpu_times()
            total += t.user + t.system
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            pass
    return total


def find(name):
    matches = [p for p in psutil.process_iter(["name"]) if p.info["name"] == name]
    if len(matches) != 1:
        sys.exit(f"expected exactly one process named {name!r}, found {len(matches)}")
    return matches[0]


def pct(values, q):
    if not values:
        return None
    s = sorted(values)
    return s[min(len(s) - 1, int(round(q * (len(s) - 1))))]


def progress(log, cur, tot, label):
    script = os.path.expanduser("~/.claude/bin/progress.sh")
    if not log or not os.path.exists(script):
        return
    line = subprocess.run([script, str(cur), str(tot), label], capture_output=True, text=True).stdout
    with open(log, "a", encoding="utf-8") as f:
        f.write(line)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    who = ap.add_mutually_exclusive_group(required=True)
    who.add_argument("--pid", type=int)
    who.add_argument("--name")
    ap.add_argument("--seconds", type=float, required=True)
    ap.add_argument("--rss-interval", type=float, default=0.1)
    ap.add_argument("--uss-interval", type=float, default=1.0)
    ap.add_argument("--label", default="")
    ap.add_argument("--out", required=True)
    ap.add_argument("--progress-log", help="append progress-bar lines here (uses ~/.claude/bin/progress.sh)")
    args = ap.parse_args()

    root = psutil.Process(args.pid) if args.pid else find(args.name)
    cores = psutil.cpu_count(logical=True)
    rss_samples, uss_samples, cpu_windows = [], [], []

    # USS is slow to read on macOS (it walks the address space), so it gets its own
    # thread; otherwise it would stall the 100 ms RSS sampling.
    stop = threading.Event()

    def uss_loop():
        while not stop.is_set():
            t0 = time.monotonic()
            procs = tree(root)
            if procs:
                uss_samples.append(uss_tree(procs))
            stop.wait(max(0.0, args.uss_interval - (time.monotonic() - t0)))

    uss_thread = threading.Thread(target=uss_loop, daemon=True)
    uss_thread.start()

    # CPU is measured over whole windows of --uss-interval seconds only; a window
    # is closed when at least that much wall time has passed.
    start = time.monotonic()
    cpu_prev, wall_prev = cpu_seconds(tree(root)), start
    next_progress = start
    next_tick = start
    while (now := time.monotonic()) - start < args.seconds:
        procs = tree(root)
        if not procs:
            stop.set()
            sys.exit("process exited during measurement")
        rss_samples.append(rss_tree(procs))
        if now - wall_prev >= args.uss_interval:
            cpu_now = cpu_seconds(procs)
            cpu_windows.append(100.0 * (cpu_now - cpu_prev) / (now - wall_prev))
            cpu_prev, wall_prev = cpu_now, now
        if now >= next_progress:
            progress(args.progress_log, int(now - start), int(args.seconds), args.label or "procmon")
            next_progress = now + 5
        next_tick += args.rss_interval
        time.sleep(max(0.0, next_tick - time.monotonic()))
    stop.set()
    uss_thread.join()

    mb = lambda b: round(b / 1048576, 1) if b is not None else None
    summary = {
        "label": args.label,
        "process": {"pid": root.pid, "name": root.name(), "tree_size_at_end": len(tree(root))},
        "machine": {"os": platform.platform(), "cpu": platform.processor() or platform.machine(), "logical_cores": cores,
                    "ram_gb": round(psutil.virtual_memory().total / 1073741824, 1)},
        "python": sys.version.split()[0], "psutil": psutil.__version__,
        "seconds": args.seconds, "rss_interval_s": args.rss_interval, "uss_interval_s": args.uss_interval,
        "rss_tree_mb": {"peak": mb(max(rss_samples)), "median": mb(statistics.median(rss_samples)),
                        "p90": mb(pct(rss_samples, 0.9)), "samples": len(rss_samples)},
        "uss_tree_mb": {"peak": mb(max(uss_samples)), "median": mb(statistics.median(uss_samples)),
                        "samples": len(uss_samples)},
        "cpu_percent_of_one_core": {"mean": round(statistics.mean(cpu_windows), 3),
                                    "p90": round(pct(cpu_windows, 0.9), 3), "max": round(max(cpu_windows), 3)},
        "cpu_percent_all_cores": {"mean": round(statistics.mean(cpu_windows) / cores, 3),
                                  "p90": round(pct(cpu_windows, 0.9) / cores, 3)},
    }
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump({"summary": summary, "rss_tree_bytes": rss_samples, "uss_tree_bytes": uss_samples,
                   "cpu_percent_one_core_windows": [round(c, 3) for c in cpu_windows]}, f)
    progress(args.progress_log, int(args.seconds), int(args.seconds), args.label or "procmon")
    print(json.dumps(summary, indent=1))


if __name__ == "__main__":
    main()
