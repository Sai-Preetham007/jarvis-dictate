#!/usr/bin/env python3
"""W5 benchmark controller (bench/METHOD.md). Same command on macOS and Windows.

    python run.py --models compatible --set manifest.csv --repeats 3            # every stage
    python run.py --stage accuracy|kws-sweep|kws-select|wake|apple|perf|idle|score

Stages, in order:
  preflight   frozen runtime verified; engine configs == the C side's; router built
  accuracy    ASR on every scored item, fast (not timed), N parallel workers, 3 repeats
  kws-sweep   keyword spotting over a threshold x boost grid (ungated), dev+test items
  kws-select  operating point from the dev split only (rule in METHOD.md); writes a new
              config version and re-runs the C/Python comparison on it
  wake        the deployed VAD-gated wake pipeline at that operating point
  apple       Apple on-device baseline (Jarvis 1.1 --transcribe-file, en_IN), macOS only
  perf        latency, memory, active CPU: one fresh worker per (model, threads, repeat),
              real-time pace, quiet machine, process tree sampled
  idle        the 30-minute idle mix through VAD + keyword spotting, real-time, 3 repeats
  score       metrics, confidence bounds, thresholds -> results/results-<machine>-<date>.json
Raw outputs go to results/raw/<date>/ (local only).
"""
import argparse
import csv
import json
import platform
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import psutil  # noqa: E402

from jarvisbench import monitor  # noqa: E402

ASR_MODELS = ["zipformer-en-20m", "nemotron-0.6b-160ms-int8"]  # COMPATIBLE streaming ASR in models.md
EXCLUDED = {"nemo-ctc-80ms-int8": "EXCLUDED in W4 (licence unresolved)"}
KWS_MODEL = "kws-gigaspeech-3.3m"
KWS_OP_MODEL = "kws-gigaspeech-3.3m-op"
ASR_SETS = {"commands", "neg_text_spoken", "real_utt", "neg_speech", "neg_noise", "dictation"}
KWS_SETS = {"wake_pos", "neg_speech", "neg_noise", "neg_text_spoken", "real_utt"}
THRESHOLDS = [0.15, 0.20, 0.25, 0.30, 0.40, 0.50]
SCORES = [1.0, 2.0]
REPEAT_SAMPLE = 0.10  # accuracy passes 2-3 and the 2-thread check: seeded 10% of every set
SEED = 20261130
BIG_MODEL_WORKERS = {"nemotron-0.6b-160ms-int8": 3}  # ~1.9 GB each (memory-bound)
FULL_REPEAT_MODELS = {"zipformer-en-20m"}  # fast: 3 full passes; others: verified 10% sample (owner, 2026-11-30)
THREADS = [1, 2]
PY = sys.executable


def log(msg):
    line = f"[{time.strftime('%H:%M:%S')}] {msg}"
    print(line, flush=True)
    with open(HERE / "results" / "raw" / "progress.log", "a") as f:
        f.write(line + "\n")


def load_manifest(path):
    rows = list(csv.DictReader(open(path)))
    refs_path = HERE / "audio" / "w5" / "refs.jsonl"
    refs = {}
    if refs_path.exists():
        for line in refs_path.open():
            d = json.loads(line)
            refs[d["id"]] = d["ref"]
    return rows, refs


def raw_dir(args):
    d = HERE / "results" / "raw" / args.date
    d.mkdir(parents=True, exist_ok=True)
    return d


def worker_job(path, job):
    Path(path).write_text(json.dumps(job))
    return [PY, str(HERE / "worker.py"), str(path)]


def shard(items, n):
    items = sorted(items, key=lambda r: -float(r["duration_s"]))
    shards = [[] for _ in range(n)]
    loads = [0.0] * n
    for it in items:
        k = loads.index(min(loads))
        shards[k].append({"id": it["id"], "path": it["path"]})
        loads[k] += float(it["duration_s"])
    return [s for s in shards if s]


def done_ids(d, prefix, key=("id",)):
    """Item ids already present in <prefix>-s*.jsonl outputs (stages are incremental)."""
    ids = set()
    for f in d.glob(f"{prefix}-s*.jsonl"):
        for line in f.open():
            o = json.loads(line)
            if o.get("type") != "runtime":
                ids.add(tuple(o.get(k) for k in key) if len(key) > 1 else o["id"])
    return ids


def next_shard_base(d, prefix):
    return 1 + max([int(f.stem.split("-s")[-1]) for f in d.glob(f"{prefix}-s*.jsonl")] or [-1])


def parallel(jobs, n):
    with ThreadPoolExecutor(max_workers=n) as ex:
        results = list(ex.map(lambda c: monitor.run_worker(c, HERE, sample=False), jobs))
    bad = [r for r in results if r["returncode"] != 0]
    if bad:
        raise SystemExit("worker failed:\n" + "\n".join(bad[0]["stderr_tail"]))
    return results


def stage_preflight(args):
    out = {"date": args.date, "machine": {"platform": platform.platform(), "processor": platform.processor(),
           "machine": platform.machine(), "logical_cores": psutil.cpu_count(logical=True),
           "physical_cores": psutil.cpu_count(logical=False), "ram_gb": round(psutil.virtual_memory().total / 2**30, 1)},
           "python": sys.version}
    subprocess.run([PY, str(HERE / "tools" / "freeze_runtime.py"), "verify"], check=True)
    from jarvisbench import engines

    out["effective_config_equals_c"] = {m: engines.check_effective_config(m)[0]
                                        for m in ASR_MODELS + [KWS_MODEL, "silero-vad"]}
    if not all(out["effective_config_equals_c"].values()):
        raise SystemExit(f"engine config differs from the C side: {out['effective_config_equals_c']}")
    cargo = ["cargo", "build", "--release", "-q", "-p", "jarvis-core", "--bin", "jarvis-route"]
    subprocess.run(cargo, cwd=HERE.parent / "core", check=True)
    out["state"] = monitor.machine_state()
    monitor.dump(raw_dir(args) / "preflight.json", out)
    log(f"preflight ok: {out['effective_config_equals_c']}")


def repeat_sample(items):
    """Seeded 10% of every set (at least 1 item per set): accuracy passes 2-3 and the 2-thread check."""
    import random

    by_set = {}
    for r in items:
        by_set.setdefault(r["set"], []).append(r)
    rng = random.Random(SEED)
    out = []
    for name in sorted(by_set):
        group = sorted(by_set[name], key=lambda r: r["id"])
        out += rng.sample(group, max(1, round(REPEAT_SAMPLE * len(group))))
    return out


def differs_from_pass1(d, model):
    """True if any same-thread repeat transcript (r2, r3) differs from pass 1 for the same item.
    The 2-thread pass is a thread-sensitivity check: its differences are reported, not a trigger."""
    def texts(tag):
        out = {}
        for f in d.glob(f"{model}-{tag}-s*.jsonl"):
            for line in f.open():
                o = json.loads(line)
                if o.get("type") == "asr":
                    out[o["id"]] = o["text"]
        return out
    base = texts("r1")
    return any(base.get(i) != t for tag in ("r2", "r3") for i, t in texts(tag).items())


def stage_accuracy(args, rows):
    """Pass 1 decodes every ASR item. Zipformer: passes 2-3 and the 2-thread pass also decode every
    item. Nemotron (owner's decision): they decode a seeded 10% sample that must match pass 1 byte
    for byte; if anything differs, full passes 2 and 3 run. Incremental: only missing items run."""
    items = [r for r in rows if r["set"] in ASR_SETS and r.get("asr", "1") == "1"]
    d = raw_dir(args) / "accuracy"
    d.mkdir(exist_ok=True)

    def run_pass(model, tag, threads, its):
        prefix = f"{model}-{tag}"
        have = done_ids(d, prefix)
        todo = [r for r in its if r["id"] not in have]
        if not todo:
            return
        t = time.time()
        k = max(1, BIG_MODEL_WORKERS.get(model, args.workers) // threads)
        base = next_shard_base(d, prefix)
        jobs = [worker_job(d / f"{prefix}-s{base + i}.job.json",
                           {"mode": "asr_accuracy", "model": model, "threads": threads, "items": s,
                            "out": str(d / f"{prefix}-s{base + i}.jsonl")})
                for i, s in enumerate(shard(todo, k))]
        parallel(jobs, k)
        log(f"accuracy {model} {tag} ({threads} thread): {len(todo)} items in {time.time() - t:.0f} s")

    for model in args.models:
        full = args.full_repeats or model in FULL_REPEAT_MODELS
        later = items if full else repeat_sample(items)
        run_pass(model, "r1", 1, items)
        for rep in range(2, args.repeats + 1):
            run_pass(model, f"r{rep}", 1, later)
        run_pass(model, "t2", 2, later)
        if not full and differs_from_pass1(d, model):
            log(f"accuracy {model}: a repeat differed from pass 1 -> full passes 2..{args.repeats}")
            for rep in range(2, args.repeats + 1):
                run_pass(model, f"r{rep}", 1, items)


def stage_kws_sweep(args, rows):
    items = [r for r in rows if r["set"] in KWS_SETS]
    d = raw_dir(args) / "kws"
    d.mkdir(exist_ok=True)
    have = {i for i, *_ in done_ids(d, "sweep", ("id", "threshold", "score"))}
    todo = [r for r in items if r["id"] not in have]
    if not todo:
        return
    t = time.time()
    base = next_shard_base(d, "sweep")
    jobs = [worker_job(d / f"sweep-s{base + k}.job.json", {"mode": "kws_sweep", "kws_model": KWS_MODEL, "threads": 1,
                                                            "thresholds": THRESHOLDS, "scores": SCORES, "items": s,
                                                            "out": str(d / f"sweep-s{base + k}.jsonl")})
            for k, s in enumerate(shard(todo, args.workers))]
    parallel(jobs, args.workers)
    log(f"kws sweep: {len(todo)} items x {len(THRESHOLDS) * len(SCORES)} points in {time.time() - t:.0f} s")


def stage_kws_select(args, rows):
    """Operating point from the DEV split only (METHOD.md): among grid points whose dev
    false-wake rate is <= 0.5 per hour, the lowest dev miss rate; ties -> higher threshold,
    then lower boost. If none qualifies, the point with the lowest dev false-wake rate."""
    d = raw_dir(args) / "kws"
    by_id = {r["id"]: r for r in rows}
    stats = {}
    for f in d.glob("sweep-s*.jsonl"):
        for line in f.open():
            o = json.loads(line)
            if o.get("type") != "kws":
                continue
            r = by_id[o["id"]]
            if r["kws_split"] != "dev":
                continue
            s = stats.setdefault((o["threshold"], o["score"]), {"pos": 0, "miss": 0, "neg_h": 0.0, "fw": 0})
            if r["expect_wake"] == "1":
                s["pos"] += 1
                s["miss"] += 0 if o["hits"] else 1
            else:
                s["neg_h"] += float(r["duration_s"]) / 3600
                s["fw"] += len(o["hits"])
    table = [{"threshold": k[0], "score": k[1], "miss_rate": v["miss"] / v["pos"], "false_wakes_per_h": v["fw"] / v["neg_h"],
              **v} for k, v in stats.items()]
    ok = [t for t in table if t["false_wakes_per_h"] <= 0.5]
    pick = (min(ok, key=lambda t: (t["miss_rate"], -t["threshold"], t["score"])) if ok
            else min(table, key=lambda t: (t["false_wakes_per_h"], t["miss_rate"])))
    base = json.loads((HERE / "configs" / f"{KWS_MODEL}.json").read_text())
    base.update({"candidate": KWS_OP_MODEL, "config_version": 2,
                 "purpose": f"W5 operating point chosen on the dev split from {KWS_MODEL} v1 (threshold/boost only)."})
    base["kws"]["keywords_threshold"], base["kws"]["keywords_score"] = pick["threshold"], pick["score"]
    (HERE / "configs" / f"{KWS_OP_MODEL}.json").write_text(json.dumps(base, indent=2) + "\n")
    monitor.dump(d / "selection.json", {"rule": stage_kws_select.__doc__, "dev_table": table, "picked": pick})
    log(f"kws operating point (dev): threshold {pick['threshold']} boost {pick['score']} "
        f"miss {pick['miss_rate']:.3f} false wakes/h {pick['false_wakes_per_h']:.3f}")
    r = subprocess.run(["make", "-C", str(HERE.parent / "spikes" / "sherpa-capi"), "compare-canonical"],
                       capture_output=True, text=True)
    (d / "compare-canonical-op.txt").write_text(r.stdout[-6000:] + r.stderr[-2000:])
    if r.returncode != 0:
        raise SystemExit("C/Python comparison failed for the new operating-point config")
    log("C/Python comparison on the operating-point config: ALL IDENTICAL")


def stage_wake(args, rows):
    op = json.loads((HERE / "configs" / f"{KWS_OP_MODEL}.json").read_text())["kws"]
    items = [r for r in rows if r["set"] in KWS_SETS]
    d = raw_dir(args) / "wake"
    d.mkdir(exist_ok=True)
    have = done_ids(d, "wake")
    todo = [r for r in items if r["id"] not in have]
    if not todo:
        return
    base = next_shard_base(d, "wake")
    jobs = [worker_job(d / f"wake-s{base + k}.job.json", {"mode": "wake_pipeline", "kws_model": KWS_OP_MODEL,
                                                           "threads": 1, "threshold": op["keywords_threshold"],
                                                           "score": op["keywords_score"], "items": s,
                                                           "out": str(d / f"wake-s{base + k}.jsonl")})
            for k, s in enumerate(shard(todo, args.workers))]
    parallel(jobs, args.workers)
    log(f"wake pipeline: {len(todo)} items")


def stage_apple(args, rows):
    if sys.platform != "darwin":
        log("apple: skipped (macOS only)")
        return
    exe = Path("/Applications/Jarvis.app/Contents/MacOS/Jarvis")
    d = raw_dir(args) / "apple"
    d.mkdir(exist_ok=True)
    out = d / "apple.jsonl"
    done = {json.loads(line)["id"] for line in out.open()} if out.exists() else set()
    items = [r for r in rows if r["set"] == "dictation" and r["noise"] == "clean" and r["id"] not in done]
    log(f"apple baseline: {len(items)} sessions to go (real time)")
    with open(out, "a") as f:
        for r in items:
            p = subprocess.run([str(exe), "--transcribe-file", str(HERE / r["path"]), "--locale", "en_IN"],
                               capture_output=True, text=True, timeout=float(r["duration_s"]) * 3 + 60)
            final = [ln[len("FINAL: "):] for ln in p.stdout.splitlines() if ln.startswith("FINAL: ")]
            f.write(json.dumps({"id": r["id"], "text": final[-1] if final else "", "returncode": p.returncode,
                                "error": None if final else p.stdout[-500:] + p.stderr[-500:]}) + "\n")
            f.flush()


def require_ac_power():
    """Timing stages need a plugged-in Mac: battery power changes performance and may not last."""
    if sys.platform == "darwin":
        batt = subprocess.run(["pmset", "-g", "batt"], capture_output=True, text=True).stdout
        if "AC Power" not in batt:
            raise SystemExit("perf/idle need AC power: plug in the charger and re-run this stage")


SENSITIVITY = {"model": "zipformer-en-20m", "preroll_s": 2.0, "sets": {"commands", "dictation", "real_utt"}}


def stage_sensitivity(args, rows):
    """Pre-registered sensitivity variant (not a threshold row): Zipformer with 2.0 s of stream priming."""
    items = [r for r in rows if r["set"] in SENSITIVITY["sets"] and r.get("asr", "1") == "1"]
    d = raw_dir(args) / "accuracy"
    d.mkdir(exist_ok=True)
    prefix = f"{SENSITIVITY['model']}-prime2s"
    have = done_ids(d, prefix)
    todo = [r for r in items if r["id"] not in have]
    if not todo:
        return
    base = next_shard_base(d, prefix)
    jobs = [worker_job(d / f"{prefix}-s{base + i}.job.json",
                       {"mode": "asr_accuracy", "model": SENSITIVITY["model"], "threads": 1, "items": s,
                        "preroll_s": SENSITIVITY["preroll_s"], "out": str(d / f"{prefix}-s{base + i}.jsonl")})
            for i, s in enumerate(shard(todo, args.workers))]
    parallel(jobs, args.workers)
    log(f"sensitivity {prefix}: {len(todo)} items")


def stage_perf(args, rows):
    items = sorted([r for r in rows if r["latency"] == "1"], key=lambda r: r["id"])
    lat = [{"id": r["id"], "path": r["path"], "speech_start_s": float(r["speech_start_s"]),
            "speech_end_s": float(r["speech_end_s"])} for r in items]
    require_ac_power()
    d = raw_dir(args) / "perf"
    d.mkdir(exist_ok=True)
    cores = psutil.cpu_count(logical=True)
    for rep in range(1, args.repeats + 1):
        for model in args.models:
            for threads in THREADS:
                tag = f"{model}-t{threads}-r{rep}"
                if (d / f"{tag}.json").exists():
                    continue
                state = monitor.machine_state()
                cmd = worker_job(d / f"{tag}.job.json", {"mode": "perf", "model": model, "threads": threads,
                                                         "items": lat, "endpoint_pass": threads == 1 and rep == 1,
                                                         "out": str(d / f"{tag}.jsonl")})
                res = monitor.run_worker(cmd, HERE, sample=True)
                if res["returncode"] != 0:
                    raise SystemExit("\n".join(res["stderr_tail"]))
                monitor.dump(d / f"{tag}.json", {"summary": monitor.summarize(res, cores), "state_before": state})
                log(f"perf {tag}: {monitor.summarize(res, cores)['rss_tree_peak_mb_all']} MB peak RSS_tree")


def stage_idle(args, rows):
    mix = next(r for r in rows if r["set"] == "idle_mix")
    op = json.loads((HERE / "configs" / f"{KWS_OP_MODEL}.json").read_text())["kws"]
    require_ac_power()
    d = raw_dir(args) / "idle"
    d.mkdir(exist_ok=True)
    cores = psutil.cpu_count(logical=True)
    for rep in range(1, args.repeats + 1):
        tag = f"idle-t1-r{rep}"
        if (d / f"{tag}.json").exists():
            continue
        state = monitor.machine_state()
        cmd = worker_job(d / f"{tag}.job.json", {"mode": "idle", "kws_model": KWS_OP_MODEL, "threads": 1,
                                                 "threshold": op["keywords_threshold"], "score": op["keywords_score"],
                                                 "path": mix["path"], "seconds": args.idle_seconds,
                                                 "timeline": "audio/w5/idle/idle-mix-30min.timeline.json",
                                                 "out": str(d / f"{tag}.jsonl")})
        res = monitor.run_worker(cmd, HERE, sample=True)
        if res["returncode"] != 0:
            raise SystemExit("\n".join(res["stderr_tail"]))
        monitor.dump(d / f"{tag}.json", {"summary": monitor.summarize(res, cores), "state_before": state})
        log(f"idle {tag} done")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--models", default="compatible")
    ap.add_argument("--set", default=str(HERE / "manifest.csv"))
    ap.add_argument("--repeats", type=int, default=3)
    ap.add_argument("--workers", type=int, default=4)
    ap.add_argument("--stage", default="all")
    ap.add_argument("--date", default=date.today().isoformat())
    ap.add_argument("--idle-seconds", type=float, default=None, help="shorten the idle mix (smoke tests only)")
    ap.add_argument("--full-repeats", action="store_true", help="accuracy passes 2-3 on every item, not the 10%% sample")
    args = ap.parse_args()
    args.models = ASR_MODELS if args.models == "compatible" else args.models.split(",")
    for m in args.models:
        if m in EXCLUDED:
            sys.exit(f"{m}: {EXCLUDED[m]}")
    raw_dir(args)
    rows, _ = load_manifest(args.set)
    order = ["preflight", "accuracy", "sensitivity", "kws-sweep", "kws-select", "wake", "apple", "perf", "idle", "score"]
    stages = order if args.stage == "all" else args.stage.split(",")
    for s in stages:
        log(f"stage {s}: start")
        if s == "score":
            subprocess.run([PY, str(HERE / "score.py"), "--date", args.date, "--set", args.set], check=True)
        elif s == "preflight":
            stage_preflight(args)
        else:
            {"accuracy": stage_accuracy, "sensitivity": stage_sensitivity, "kws-sweep": stage_kws_sweep, "kws-select": stage_kws_select,
             "wake": stage_wake, "apple": stage_apple, "perf": stage_perf, "idle": stage_idle}[s](args, rows)
        log(f"stage {s}: done")


if __name__ == "__main__":
    main()
