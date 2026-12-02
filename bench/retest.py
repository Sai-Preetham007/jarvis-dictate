#!/usr/bin/env python3
"""W5 focused retest (R1) controller: Parakeet TDT-CTC 110M and Moonshine v2 Base EN (offline).

    python retest.py                       # all stages
    python retest.py --stage segment|accuracy|perf|score

Pre-registered in bench/METHOD.md, section R1. Reuses run.py's helpers (manifest, sharding,
parallel workers, process-tree monitor); the W5 results stay untouched. Raw outputs go to
results/raw/<date>-retest/ (local only).

Stages:
  preflight  frozen runtime verified; offline engine configs == the C side's
  segment    frozen Silero VAD once per recording -> datasets/vad-segments-v1.csv (committed);
             reused as-is if it exists, so every recogniser decodes the same segments
  accuracy   pass 1 + passes 2-3 + a 2-thread pass, all on every item (both models are fast)
  perf       latency / memory / active CPU: fresh worker per (model, threads, repeat), real
             time, AC power required
  score      score_retest.py
"""
import argparse
import csv
import json
import subprocess
import sys
import time
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import psutil  # noqa: E402

import run  # noqa: E402
from jarvisbench import monitor, offline  # noqa: E402

MODELS = ["parakeet-tdt-ctc-110m-int8", "moonshine-v2-base-en-quantized"]
SEGMENTS_CSV = HERE / "datasets" / "vad-segments-v1.csv"
THREADS = [1, 2]
PY = sys.executable


def raw(args):
    d = HERE / "results" / "raw" / f"{args.date}-retest"
    d.mkdir(parents=True, exist_ok=True)
    return d


def log(msg):
    line = f"[{time.strftime('%H:%M:%S')}] R1 {msg}"
    print(line, flush=True)
    with open(HERE / "results" / "raw" / "progress.log", "a") as f:
        f.write(line + "\n")


def asr_items(rows):
    return [r for r in rows if r["set"] in run.ASR_SETS and r.get("asr", "1") == "1"]


def segment_targets(rows):
    """Every ASR item, plus Svarah's single utterances (for the VAD coverage report)."""
    return asr_items(rows) + [r for r in rows if r["set"] == "real_utt" and r["source"] == "Svarah"]


def load_segments():
    segs = {}
    for r in csv.DictReader(open(SEGMENTS_CSV)):
        segs.setdefault(r["id"], []).append((int(r["start_sample"]), int(r["end_sample"])))
    return segs


def stage_preflight(args, rows):
    subprocess.run([PY, str(HERE / "tools" / "freeze_runtime.py"), "verify"], check=True)
    ok = {m: offline.check_effective_config(m) for m in MODELS}
    if not all(ok.values()):
        raise SystemExit(f"offline engine config differs from the C side: {ok}")
    subprocess.run(["cargo", "build", "--release", "-q", "-p", "jarvis-core", "--bin", "jarvis-route"],
                   cwd=HERE.parent / "core", check=True)
    monitor.dump(raw(args) / "preflight.json", {"effective_config_equals_c": ok, "state": monitor.machine_state(),
                                                "python": sys.version, "machine": {"logical_cores": psutil.cpu_count()}})
    log(f"preflight ok: {ok}")


def stage_segment(args, rows):
    if SEGMENTS_CSV.exists():
        log(f"segment: reusing the saved {SEGMENTS_CSV.name} (frozen)")
        return
    d = raw(args) / "segment"
    d.mkdir(exist_ok=True)
    items = segment_targets(rows)
    jobs = [run.worker_job(d / f"seg-s{k}.job.json", {"mode": "segment", "items": s, "out": str(d / f"seg-s{k}.jsonl")})
            for k, s in enumerate(run.shard(items, args.workers))]
    jobs = [[PY, str(HERE / "worker_offline.py"), j[-1]] for j in jobs]
    run.parallel(jobs, args.workers)
    out = []
    for f in sorted(d.glob("seg-s*.jsonl")):
        for line in f.open():
            o = json.loads(line)
            if o["type"] == "segments":
                out += [{"id": o["id"], "seg_index": i, "start_sample": a, "end_sample": b,
                         "num_samples": o["num_samples"]} for i, (a, b) in enumerate(o["segments"])]
                if not o["segments"]:
                    out.append({"id": o["id"], "seg_index": -1, "start_sample": 0, "end_sample": 0,
                                "num_samples": o["num_samples"]})
    out.sort(key=lambda r: (r["id"], r["seg_index"]))
    with open(SEGMENTS_CSV, "w", newline="") as fh:
        w = csv.DictWriter(fh, fieldnames=["id", "seg_index", "start_sample", "end_sample", "num_samples"])
        w.writeheader()
        w.writerows(out)
    log(f"segment: {len(items)} recordings -> {sum(1 for r in out if r['seg_index'] >= 0)} segments")


def stage_accuracy(args, rows):
    segs = load_segments()
    d = raw(args) / "accuracy"
    d.mkdir(exist_ok=True)
    items = asr_items(rows)
    by_id = {r["id"]: r for r in rows}
    for model in args.models:
        for tag, threads in [("r1", 1), ("r2", 1), ("r3", 1), ("t2", 2)]:
            prefix = f"{model}-{tag}"
            have = run.done_ids(d, prefix)
            todo = [r for r in items if r["id"] not in have]
            if not todo:
                continue
            t = time.time()
            k = max(1, args.workers // threads)
            base = run.next_shard_base(d, prefix)
            jobs = []
            for i, s in enumerate(run.shard(todo, k)):
                for it in s:
                    it["segments"] = [p for p in segs.get(it["id"], []) if p[1] > p[0]]
                    # Whole-clip (hold-to-talk) reference decode: short command clips only. An
                    # unsegmented 5-min file drove Moonshine past 19 GB in the smoke test.
                    it["whole"] = by_id[it["id"]]["set"] == "commands"
                job = {"mode": "offline_accuracy", "model": model, "threads": threads, "items": s,
                       "whole": tag == "r1", "out": str(d / f"{prefix}-s{base + i}.jsonl")}
                path = d / f"{prefix}-s{base + i}.job.json"
                path.write_text(json.dumps(job))
                jobs.append([PY, str(HERE / "worker_offline.py"), str(path)])
            run.parallel(jobs, k)
            log(f"accuracy {model} {tag} ({threads} thread): {len(todo)} items in {time.time() - t:.0f} s")


PAD_S = 0.3  # experiment X1: each saved segment extended by 0.3 s on both sides (clamped)


def stage_padded(args, rows):
    """Experiment X1 (separate, not a threshold row): the same saved segments, padded."""
    segs = load_segments()
    d = raw(args) / "accuracy"
    d.mkdir(exist_ok=True)
    items = asr_items(rows)
    pad = int(PAD_S * 16000)
    for model in args.models:
        prefix = f"{model}-x1pad"
        have = run.done_ids(d, prefix)
        todo = [r for r in items if r["id"] not in have]
        if not todo:
            continue
        base = run.next_shard_base(d, prefix)
        jobs = []
        for i, s in enumerate(run.shard(todo, args.workers)):
            for it in s:
                raw_segs = [p for p in segs.get(it["id"], []) if p[1] > p[0]]
                it["segments"] = [(max(0, a - pad), b + pad) for a, b in raw_segs]  # end clamped by slicing
            job = {"mode": "offline_accuracy", "model": model, "threads": 1, "items": s, "whole": False,
                   "out": str(d / f"{prefix}-s{base + i}.jsonl")}
            path = d / f"{prefix}-s{base + i}.job.json"
            path.write_text(json.dumps(job))
            jobs.append([PY, str(HERE / "worker_offline.py"), str(path)])
        run.parallel(jobs, args.workers)
        log(f"experiment X1 (padded segments) {model}: {len(todo)} items")


def stage_perf(args, rows):
    run.require_ac_power()
    items = sorted([r for r in rows if r["latency"] == "1"], key=lambda r: r["id"])
    lat = [{"id": r["id"], "path": r["path"], "speech_start_s": float(r["speech_start_s"]),
            "speech_end_s": float(r["speech_end_s"])} for r in items]
    d = raw(args) / "perf"
    d.mkdir(exist_ok=True)
    cores = psutil.cpu_count(logical=True)
    for rep in range(1, args.repeats + 1):
        for model in args.models:
            for threads in THREADS:
                tag = f"{model}-t{threads}-r{rep}"
                if (d / f"{tag}.json").exists():
                    continue
                state = monitor.machine_state()
                path = d / f"{tag}.job.json"
                path.write_text(json.dumps({"mode": "offline_perf", "model": model, "threads": threads, "items": lat,
                                            "out": str(d / f"{tag}.jsonl")}))
                res = monitor.run_worker([PY, str(HERE / "worker_offline.py"), str(path)], HERE, sample=True)
                if res["returncode"] != 0:
                    raise SystemExit("\n".join(res["stderr_tail"]))
                summ = monitor.summarize(res, cores)
                monitor.dump(d / f"{tag}.json", {"summary": summ, "state_before": state})
                log(f"perf {tag}: {summ['rss_tree_peak_mb_all']} MB peak RSS_tree")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--stage", default="preflight,segment,accuracy,padded,perf,score")
    ap.add_argument("--set", default=str(HERE / "manifest.csv"))
    ap.add_argument("--models", default=",".join(MODELS))
    ap.add_argument("--repeats", type=int, default=3)
    ap.add_argument("--workers", type=int, default=4)
    ap.add_argument("--date", default=date.today().isoformat())
    ap.add_argument("--segments", default=None, help="segments CSV (smoke tests only; default datasets/vad-segments-v1.csv)")
    args = ap.parse_args()
    args.models = args.models.split(",")
    global SEGMENTS_CSV
    if args.segments:
        SEGMENTS_CSV = Path(args.segments)
    rows, _ = run.load_manifest(args.set)
    for s in args.stage.split(","):
        log(f"stage {s}: start")
        if s == "score":
            subprocess.run([PY, str(HERE / "score_retest.py"), "--date", args.date, "--set", args.set], check=True)
        else:
            {"preflight": stage_preflight, "segment": stage_segment, "accuracy": stage_accuracy,
             "padded": stage_padded, "perf": stage_perf}[s](args, rows)
        log(f"stage {s}: done")


if __name__ == "__main__":
    main()
