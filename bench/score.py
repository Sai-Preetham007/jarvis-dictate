#!/usr/bin/env python3
"""W5 scoring: raw outputs -> metrics, confidence bounds, threshold verdicts.

    python score.py --date 2026-11-30

Reads results/raw/<date>/ and the manifest; writes results/results-<machine>-<date>.json
(versioned schema) and results/REPORT-<machine>-<date>.md. Every rule here is frozen
in bench/METHOD.md before the first benchmark run.
"""
import argparse
import csv
import json
import platform
import statistics
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import jiwer  # noqa: E402

from jarvisbench import stats  # noqa: E402
from jarvisbench.textnorm import normalize  # noqa: E402

ROUTER = HERE.parent / "core" / "target" / "release" / "jarvis-route"
CONTEXT = HERE.parent / "core" / "jarvis-core" / "tests" / "fixtures" / "v1" / "commands.json"
NOT_COMMANDS = CONTEXT.parent / "not_commands.json"
ASR_MODELS = ["zipformer-en-20m", "nemotron-0.6b-160ms-int8"]
SYNTH_NOTE = "NOT MEASURED ON REAL SPEECH"
SCHEMA = "jarvis-w5-results/1"


# ---------------------------------------------------------------- helpers
def route(texts):
    """Resolve each text with the catalogue v1 router (fixture context). One JSON per text."""
    if not texts:
        return []
    clean = [t.replace("\n", " ").replace("\r", " ") for t in texts]
    p = subprocess.run([str(ROUTER), "--context", str(CONTEXT)], input="\n".join(clean) + "\n",
                       capture_output=True, text=True, check=True)
    out = [json.loads(line)["resolution"] for line in p.stdout.splitlines()]
    assert len(out) == len(texts), "router output count mismatch"
    return out


def actionable(res):
    return "Action" in res


def destructive(res):
    return actionable(res) and res["Action"]["destructive"]


def action_of(res):
    return res["Action"]["action"] if actionable(res) else None


def action_matches(expected, got):
    if got is None:
        return False
    (ek, ev), (gk, gv) = next(iter(expected.items())), next(iter(got.items()))
    if ek != gk:
        return False
    if not isinstance(ev, dict):
        return ev == gv
    for field, val in ev.items():
        if field == "url":
            continue  # derived from the query
        if field in ("text", "query"):
            if normalize(str(val)) != normalize(str(gv.get(field, ""))):
                return False
        elif gv.get(field) != val:
            return False
    return True


def prop(k, n):
    lo, hi = stats.wilson(k, n)
    return {"k": k, "n": n, "rate": (k / n) if n else None, "ci95": [lo, hi],
            "lower95_one_sided": stats.wilson_lower_one_sided(k, n) if n else None,
            "upper95_one_sided": stats.wilson_upper_one_sided(k, n) if n else None}


def wer_counts(ref, hyp):
    r, h = normalize(ref), normalize(hyp)
    if not r:
        return None
    o = jiwer.process_words(r, h if h else "")
    return (o.substitutions + o.deletions + o.insertions, len(r.split()), o.substitutions, o.deletions, o.insertions)


def med_p90(values):
    v = sorted(x for x in values if x is not None)
    return {"median": stats.quantile(v, 0.5), "p90": stats.quantile(v, 0.9), "n": len(v)} if v else None


def r3(x):
    return None if x is None else round(x, 4)


# ---------------------------------------------------------------- loading
def load(args):
    rows = list(csv.DictReader(open(args.set)))
    refs = {}
    for line in (HERE / "audio" / "w5" / "refs.jsonl").open():
        d = json.loads(line)
        refs[d["id"]] = d["ref"]
    raw = HERE / "results" / "raw" / args.date
    return rows, refs, raw


def load_asr(raw, model):
    reps = {}
    for f in sorted((raw / "accuracy").glob(f"{model}-r[0-9]*-s*.jsonl")):
        rep = f.name.split("-r")[-1].split("-s")[0]
        for line in f.open():
            o = json.loads(line)
            if o["type"] == "asr":
                reps.setdefault(rep, {})[o["id"]] = o
    t2 = {}
    for f in sorted((raw / "accuracy").glob(f"{model}-t2-s*.jsonl")):
        for line in f.open():
            o = json.loads(line)
            if o["type"] == "asr":
                t2[o["id"]] = o
    return reps, t2


# ---------------------------------------------------------------- metrics
def dictation(rows, refs, hyps_by_system):
    """Session-level WER; bootstrap by speaker. hyps_by_system: {system: {id: text}}."""
    sess = [r for r in rows if r["set"] == "dictation"]
    out = {}
    for system, hyps in hyps_by_system.items():
        per = {}
        for r in sess:
            if r["id"] not in hyps:
                continue
            c = wer_counts(refs[r["id"]], hyps[r["id"]])
            if c:
                per[r["id"]] = (r, c)
        res = {}
        for noise in sorted({r["noise"] for r, _ in per.values()}):
            sub = {k: v for k, v in per.items() if v[0]["noise"] == noise}
            if not sub:
                continue
            by_spk = defaultdict(list)
            for r, c in sub.values():
                by_spk[r["speaker"]].append(c)
            point = stats.wer_from_counts([c for _, c in sub.values()])
            boot = stats.speaker_bootstrap(by_spk, lambda s: stats.wer_from_counts([c for cs in s for c in cs]))
            groups = {}
            for key in ("accent_group", "source", "channel"):
                g = defaultdict(list)
                for r, c in sub.values():
                    g[r[key]].append((r["speaker"], c))
                groups[key] = {name: {"wer": r3(stats.wer_from_counts([c for _, c in v])),
                                      "speakers": len({s for s, _ in v}), "sessions": len(v),
                                      "ref_words": sum(c[1] for _, c in v)} for name, v in sorted(g.items())}
            res[noise] = {"wer": r3(point), "ci95_speaker_bootstrap": [r3(stats.quantile(boot, 0.025)),
                                                                       r3(stats.quantile(boot, 0.975))],
                          "sessions": len(sub), "speakers": len(by_spk),
                          "ref_words": sum(c[1] for _, c in sub.values()),
                          "sub_del_ins": [sum(c[k] for _, c in sub.values()) for k in (2, 3, 4)],
                          "by": groups, "_per_speaker": by_spk}
        out[system] = res
    return out


def tail_truncation(rows, refs, hyps, tail=10):
    """Deletion rate in each clean session's last `tail` reference words vs the rest.
    A much higher tail rate means the system stops before the end (Apple: Jarvis 1.1 stops
    0.5 s after the file ends), which inflates its WER and flatters any ratio against it."""
    tail_del = tail_n = body_del = body_n = cut = sessions = 0
    for r in rows:
        if r["set"] != "dictation" or r["noise"] != "clean" or r["id"] not in hyps:
            continue
        ref = normalize(refs[r["id"]]).split()
        if len(ref) <= tail:
            continue
        hyp = normalize(hyps[r["id"]])
        out = jiwer.process_words(" ".join(ref), hyp if hyp else "")
        deleted = [False] * len(ref)
        for ch in out.alignments[0]:
            if ch.type == "delete":
                for i in range(ch.ref_start_idx, ch.ref_end_idx):
                    deleted[i] = True
        sessions += 1
        tail_del += sum(deleted[-tail:])
        tail_n += tail
        body_del += sum(deleted[:-tail])
        body_n += len(ref) - tail
        cut += all(deleted[-5:])
    if not sessions:
        return None
    return {"sessions": sessions, "tail_words": tail, "tail_deletion_rate": r3(tail_del / tail_n),
            "body_deletion_rate": r3(body_del / body_n), "sessions_with_last_5_words_all_deleted": cut}


def wer_ratio(dict_res, model, base="apple", noise="clean"):
    a, b = dict_res.get(model, {}).get(noise), dict_res.get(base, {}).get(noise)
    if not a or not b:
        return None
    shared = sorted(set(a["_per_speaker"]) & set(b["_per_speaker"]))
    paired = {s: (a["_per_speaker"][s], b["_per_speaker"][s]) for s in shared}

    def ratio(sample):
        wa = stats.wer_from_counts([c for pa, _ in sample for c in pa])
        wb = stats.wer_from_counts([c for _, pb in sample for c in pb])
        return None if not wb else wa / wb

    point = ratio(list(paired.values()))
    boot = stats.speaker_bootstrap(paired, ratio)
    return {"ratio": r3(point), "speakers": len(shared), "ci95": [r3(stats.quantile(boot, 0.025)), r3(stats.quantile(boot, 0.975))],
            "upper95_one_sided": r3(stats.quantile(boot, 0.95))}


def commands_metrics(rows, refs, hyps):
    cmd = [r for r in rows if r["set"] == "commands"]
    texts = [hyps.get(r["id"], {}).get("text", "") for r in cmd]
    res = route(texts)
    groups = defaultdict(lambda: {"n": 0, "correct": 0, "mis": 0, "unknown": 0, "destructive_fp": 0})
    fails = []
    for r, t, rr in zip(cmd, texts, res):
        exp = json.loads(r["expected_action"])
        got = action_of(rr)
        ok = action_matches(exp, got)
        mis = actionable(rr) and not ok
        exp_destructive = next(iter(exp)) in ("QuitApp", "Power") or (next(iter(exp)) == "RunRoutine" and exp["RunRoutine"]["id"] == "deploy_mode")
        dfp = destructive(rr) and not (ok and exp_destructive)
        src = "recorded" if r["source"] == "recorded" else "synthetic"
        for key in (f"{src}|all", f"{src}|noise={r['noise']}", f"{src}|group={r['accent_group']}",
                    f"{src}|noise={r['noise']}|group={r['accent_group']}", f"{src}|channel={r['channel']}"):
            g = groups[key]
            g["n"] += 1
            g["correct"] += ok
            g["mis"] += mis
            g["unknown"] += not actionable(rr)
            g["destructive_fp"] += dfp
        if not ok and len(fails) < 400:
            fails.append({"id": r["id"], "ref": refs[r["id"]], "asr": t, "got": got})
    out = {k: {"n": g["n"], "accuracy": prop(g["correct"], g["n"]), "misresolution": prop(g["mis"], g["n"]),
               "safe_miss_unknown_or_ambiguous": prop(g["unknown"], g["n"]), "destructive_fp": g["destructive_fp"]}
           for k, g in sorted(groups.items())}
    return out, fails


def router_only(rows, refs):
    spoken = json.loads((HERE / "datasets" / "commands-spoken-v1.json").read_text())["commands"]
    res = route([c["text"] for c in spoken])
    ok = sum(action_matches(c["action"], action_of(r)) for c, r in zip(spoken, res))
    cases = json.loads(CONTEXT.read_text())["cases"]
    res2 = route([c["text"] for c in cases])
    ok2 = sum(action_matches(c["action"], action_of(r)) for c, r in zip(cases, res2))
    return {"spoken_prompt_list": prop(ok, len(spoken)), "w3_commands_fixture": prop(ok2, len(cases))}


def text_negatives():
    cats = json.loads(NOT_COMMANDS.read_text())["categories"]
    texts = [(c, t) for c, ts in cats.items() for t in ts]
    res = route([t for _, t in texts])
    act = [(c, t) for (c, t), r in zip(texts, res) if actionable(r)]
    dfp = [(c, t) for (c, t), r in zip(texts, res) if destructive(r)]
    return {"n": len(texts), "actionable": len(act), "destructive": len(dfp), "examples": act[:20]}


def negative_audio(rows, hyps):
    """Any actionable resolution of the joined text or of any endpoint segment = false positive."""
    sets = ("neg_text_spoken", "neg_speech", "neg_noise", "real_utt", "dictation")
    items = [r for r in rows if r["set"] in sets and r["id"] in hyps
             and not (r["set"] == "dictation" and r["noise"] != "clean")]
    flat, owners = [], []
    for r in items:
        h = hyps[r["id"]]
        for t in [h["text"]] + [s for s in h.get("segments", []) if s != h["text"]]:
            flat.append(t)
            owners.append(r["id"])
    res = route(flat)
    act, dest, hits = set(), set(), defaultdict(list)
    for oid, t, rr in zip(owners, flat, res):
        if actionable(rr):
            act.add(oid)
            hits[oid].append({"text": t, "action": action_of(rr), "destructive": destructive(rr)})
        if destructive(rr):
            dest.add(oid)
    by = defaultdict(lambda: [0, 0, 0])
    for r in items:
        key = f"{r['set']}|{r['source']}"
        by[key][0] += 1
        by[key][1] += r["id"] in act
        by[key][2] += r["id"] in dest
    real = [r for r in items if r["set"] != "neg_text_spoken"]
    # Informational (amendment A4): spoken W3 negatives by W3 category. "quoted" and
    # "near_miss" items carry their negativity in writing (quote marks, misspellings),
    # which speech can't carry; the frozen verdict still counts them.
    spoken_by_cat = defaultdict(lambda: {"n": 0, "fp": 0, "destructive": 0})
    for r in items:
        if r["set"] == "neg_text_spoken":
            c = spoken_by_cat[r["category"]]
            c["n"] += 1
            c["fp"] += r["id"] in act
            c["destructive"] += r["id"] in dest
    return {"all": {"fp": prop(len(act), len(items)), "destructive": prop(len(dest), len(items))},
            "real_audio_only": {"fp": prop(sum(r["id"] in act for r in real), len(real)),
                                "destructive": prop(sum(r["id"] in dest for r in real), len(real))},
            "by_source": {k: {"n": v[0], "fp": prop(v[1], v[0]), "destructive": v[2]} for k, v in sorted(by.items())},
            "spoken_w3_negatives_by_category": dict(sorted(spoken_by_cat.items())),
            "hits": dict(list(hits.items())[:60])}


def kws_results(rows, raw):
    by_id = {r["id"]: r for r in rows}
    sel = json.loads((raw / "kws" / "selection.json").read_text())
    pick = sel["picked"]
    grid = defaultdict(lambda: {"dev": [0, 0, 0.0, 0], "test": [0, 0, 0.0, 0]})
    for f in (raw / "kws").glob("sweep-s*.jsonl"):
        for line in f.open():
            o = json.loads(line)
            if o["type"] != "kws":
                continue
            r = by_id[o["id"]]
            g = grid[(o["threshold"], o["score"])][r["kws_split"]]
            if r["expect_wake"] == "1":
                g[0] += 1
                g[1] += 0 if o["hits"] else 1
            else:
                g[2] += float(r["duration_s"]) / 3600
                g[3] += len(o["hits"])
    table = [{"threshold": k[0], "score": k[1],
              **{f"{s}_miss_rate": r3(v[s][1] / v[s][0]) if v[s][0] else None for s in ("dev", "test")},
              **{f"{s}_false_wakes_per_h": r3(v[s][3] / v[s][2]) if v[s][2] else None for s in ("dev", "test")}}
             for k, v in sorted(grid.items())]
    test = grid[(pick["threshold"], pick["score"])]["test"]
    wake = {}
    for f in (raw / "wake").glob("wake-s*.jsonl"):
        for line in f.open():
            o = json.loads(line)
            if o["type"] == "wake":
                wake[o["id"]] = o
    out = {"operating_point": {"threshold": pick["threshold"], "boost": pick["score"], "chosen_on": "dev split",
                               "dev": {k: pick[k] for k in ("miss_rate", "false_wakes_per_h", "pos", "neg_h")}},
           "sweep_table": table,
           "test_ungated": {"misses": prop(test[1], test[0]), "false_wakes": stats.rate_per_hour(test[3], test[2])}}
    for split in ("test", "dev", "all"):
        pos = [r for r in rows if r["expect_wake"] == "1" and r["id"] in wake and split in (r["kws_split"], "all")]
        neg = [r for r in rows if r["expect_wake"] == "0" and r["id"] in wake and r["set"] in
               ("neg_speech", "neg_noise", "neg_text_spoken", "real_utt") and split in (r["kws_split"], "all")]
        hours = sum(float(r["duration_s"]) for r in neg) / 3600
        fw = sum(wake[r["id"]]["detections"] for r in neg)
        real_neg = [r for r in neg if r["set"] != "neg_text_spoken"]
        synth_pos = [r for r in pos if r["source"] != "recorded"]
        rec_pos = [r for r in rows if r["expect_wake"] == "1" and r["id"] in wake and r["source"] == "recorded"]
        out[f"gated_{split}"] = {
            "misses": prop(sum(wake[r["id"]]["detections"] == 0 for r in synth_pos), len(synth_pos)),
            "misses_recorded": prop(sum(wake[r["id"]]["detections"] == 0 for r in rec_pos), len(rec_pos)),
            "misses_by_noise": {n: prop(sum(wake[r["id"]]["detections"] == 0 for r in pos if r["noise"] == n),
                                        sum(r["noise"] == n for r in pos)) for n in sorted({r["noise"] for r in pos})},
            "false_wakes": stats.rate_per_hour(fw, hours),
            "false_wakes_real_audio_only": stats.rate_per_hour(sum(wake[r["id"]]["detections"] for r in real_neg),
                                                               sum(float(r["duration_s"]) for r in real_neg) / 3600),
            "gated_fraction": r3(sum(wake[r["id"]]["gated_s"] for r in neg) / max(1e-9, hours * 3600)),
            "false_wake_items": [r["id"] for r in neg if wake[r["id"]]["detections"]][:40]}
    return out


def perf_results(raw, models):
    out = {}
    for model in models:
        for threads in (1, 2):
            runs = sorted(f for f in (raw / "perf").glob(f"{model}-t{threads}-r*.json") if not f.name.endswith(".job.json"))
            if not runs:
                continue
            warm_runs, cold, first, endp, loads, backlog = [], [], [], [], [], []
            mem = {"baseline": [], "loaded_idle": [], "active": []}
            cpu_active, os_peaks, load_peaks, footprints = [], [], [], []
            for f in runs:
                summ = json.loads(f.read_text())["summary"]
                lines = [json.loads(x) for x in open(f.with_suffix(".jsonl"))]
                h = [x for x in lines if x["type"] == "hold_to_talk"]
                warm_runs.append([x["finalize_ms"] for x in h if not x["cold"]])
                cold += [x["finalize_ms"] for x in h if x["cold"]]
                first += [x["first_partial_ms"] for x in h if not x["cold"]]
                backlog += [x["backlog_ms"] for x in h]
                endp += [x["endpoint_ms"] for x in lines if x["type"] == "endpoint"]
                loads += [x["load_s"] for x in lines if x["type"] == "load"]
                ph = summ["phases"]
                for k in mem:
                    keys = [k] + (["active_endpoint"] if k == "active" else [])
                    vals = [ph[kk] for kk in keys if kk in ph]
                    mem[k].append({"rss_tree_peak_mb": max(v["rss_tree_mb"]["peak"] for v in vals if v["rss_tree_mb"]),
                                   "rss_tree_median_mb": vals[0]["rss_tree_mb"]["median"] if vals[0]["rss_tree_mb"] else None,
                                   "uss_tree_peak_mb": max((v["uss_tree_mb"]["peak"] for v in vals if v["uss_tree_mb"]), default=None)})
                cpu_active.append(ph["active"]["cpu_pct_one_core"])
                load_peaks.append((ph.get("load") or {}).get("rss_tree_mb", {}).get("peak") if ph.get("load") else None)
                os_peaks.append(summ["os_peak_rss_mb"])
                footprints.append(summ.get("lifetime_max_phys_footprint_mb"))
            boot = stats.hierarchical_median_bootstrap(warm_runs)
            pooled = [v for r in warm_runs for v in r]
            never = sum(v is None for v in endp)
            out[f"{model}|t{threads}"] = {
                "runs": len(runs), "utterances_per_run": len(warm_runs[0]) + 1,
                "finalize_ms_warm": {"median": r3(stats.median(pooled)), "p90": r3(stats.quantile(sorted(pooled), 0.9)),
                                     "per_run_median": [r3(stats.median(r)) for r in warm_runs],
                                     "median_upper95_one_sided": r3(stats.quantile(boot, 0.95))},
                "finalize_ms_cold_first_utterance": med_p90(cold),
                "model_load_s": med_p90(loads),
                "first_partial_ms_warm": med_p90(first),
                "backlog_at_release_ms": med_p90(backlog),
                "endpoint_ms_wake_mode": {**(med_p90([v for v in endp if v is not None]) or {}), "never_fired": never,
                                          "n": len(endp)} if endp else None,
                "memory_mb_per_run": mem,
                "active_rss_tree_peak_worst_mb": max(m["rss_tree_peak_mb"] for m in mem["active"]),
                "os_peak_rss_mb_per_run": os_peaks,
                "load_transient_rss_tree_peak_mb_per_run": load_peaks,
                "macos_lifetime_max_phys_footprint_mb_per_run": footprints,
                "active_cpu_pct_one_core_per_run": cpu_active,
            }
    return out


def idle_results(raw):
    runs = sorted(f for f in (raw / "idle").glob("idle-t1-r*.json") if not f.name.endswith(".job.json"))
    per_run, scen, fw, detail = [], defaultdict(list), 0, []
    for f in runs:
        ph = json.loads(f.read_text())["summary"]["phases"]
        idle = {k: v for k, v in ph.items() if k.startswith("idle")}
        cpu = sum(v["cpu_s"] for v in idle.values())
        wall = sum(v["wall_s"] for v in idle.values())
        per_run.append(100 * cpu / wall)
        for k, v in idle.items():
            scen[k].append(v["cpu_pct_one_core"])
        lines = [json.loads(x) for x in open(f.with_suffix(".jsonl"))]
        o = next(x for x in lines if x["type"] == "idle")
        fw += o["detections"]
        detail.append({"cpu_pct_one_core": round(100 * cpu / wall, 3), "wall_s": round(wall, 1),
                       "rss_tree_peak_mb": max(v["rss_tree_mb"]["peak"] for v in idle.values() if v["rss_tree_mb"]),
                       "detections": o["detections"], "gated_s": o["gated_s"], "end_lag_s": o["end_lag_s"]})
    if not per_run:
        return None
    return {"runs": len(runs), "per_run": detail, "cpu_pct_one_core": {"median": r3(stats.median(per_run)),
            "p90": r3(stats.quantile(sorted(per_run), 0.9)), "upper95_one_sided_t": r3(stats.t_upper_one_sided(per_run))},
            "by_scenario_cpu_pct_one_core": {k: {"median": r3(stats.median(v))} for k, v in scen.items()},
            "false_wakes": stats.rate_per_hour(fw, sum(d["wall_s"] for d in detail) / 3600)}


def rtf(reps):
    r1 = reps.get("1", {})
    c = sum(o["compute_s"] for o in r1.values())
    a = sum(o["audio_s"] for o in r1.values())
    return r3(c / a) if a else None


def determinism(reps, t2):
    keys = sorted(reps)
    base = reps[keys[0]] if keys else {}
    diff = {k: sum(o["text"] != base.get(i, {}).get("text") for i, o in reps[k].items()) for k in keys[1:]}
    sizes = {k: len(reps[k]) for k in keys}
    t2diff = sum(t2[i]["text"] != base[i]["text"] for i in t2 if i in base)
    return {"repeats": keys, "items_per_pass": sizes, "items_differing_from_pass_1": diff, "two_thread_items": len(t2),
            "two_thread_items_differing": t2diff}


# ---------------------------------------------------------------- report
def verdict_row(name, value, bound, threshold, point_ok, bound_ok, basis, note=""):
    return {"metric": name, "value": value, "bound": bound, "threshold": threshold,
            "verdict": stats.verdict(point_ok, bound_ok), "basis": basis, "note": note}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--date", required=True)
    ap.add_argument("--set", default=str(HERE / "manifest.csv"))
    args = ap.parse_args()
    rows, refs, raw = load(args)
    preflight = json.loads((raw / "preflight.json").read_text())
    lock = json.loads(next((HERE / "runtime").glob("*macos-arm64.lock.json")).read_text()) if sys.platform == "darwin" else None

    asr = {m: load_asr(raw, m) for m in ASR_MODELS}
    apple = {}
    ap_path = raw / "apple" / "apple.jsonl"
    if ap_path.exists():
        for line in ap_path.open():
            o = json.loads(line)
            apple[o["id"]] = o["text"]
    hyps1 = {m: {i: o for i, o in reps.get("1", {}).items()} for m, (reps, _) in asr.items()}
    dict_res = dictation(rows, refs, {**{m: {i: o["text"] for i, o in hyps1[m].items()} for m in ASR_MODELS},
                                      **({"apple": apple} if apple else {})})

    # Informational (amendment A5): the paired ratio within each dictation source.
    by_source_ratio = {}
    for src in ("Svarah", "EdAcc"):
        sub = [r for r in rows if not (r["set"] == "dictation" and r["source"].split(" +")[0] != src)]
        dsub = dictation(sub, refs, {**{m: {i: o["text"] for i, o in hyps1[m].items()} for m in ASR_MODELS},
                                     **({"apple": apple} if apple else {})})
        by_source_ratio[src] = {m: wer_ratio(dsub, m) for m in ASR_MODELS}
    results = {"schema": SCHEMA, "date": args.date, "machine": preflight["machine"], "python": preflight["python"],
               "frozen_runtime": lock, "effective_config_equals_c": preflight["effective_config_equals_c"],
               "machine_state_at_preflight": preflight["state"], "models": {}, "thresholds": [],
               "wer_ratio_vs_apple_by_source_informational": by_source_ratio}

    # dataset counts
    counts = defaultdict(lambda: {"items": 0, "hours": 0.0, "speakers": set(), "accent_groups": set()})
    for r in rows:
        c = counts[r["set"] + "|" + r["source"]]
        c["items"] += 1
        c["hours"] += float(r["duration_s"]) / 3600
        if r["speaker"]:
            c["speakers"].add(r["speaker"])
        if r["accent_group"]:
            c["accent_groups"].add(r["accent_group"])
    results["dataset"] = {k: {"items": v["items"], "hours": round(v["hours"], 3), "speakers": len(v["speakers"]),
                              "accent_groups": len(v["accent_groups"])} for k, v in sorted(counts.items())}

    results["router_only"] = router_only(rows, refs)
    results["text_negatives_w3"] = text_negatives()
    for m in ASR_MODELS:
        reps, t2 = asr[m]
        if not reps:
            continue
        # Pass 1 covers every item; passes 2-3 re-decode a seeded sample that must match it.
        cm, fails = commands_metrics(rows, refs, reps["1"])
        neg = negative_audio(rows, reps["1"])
        src = "recorded" if any(k.startswith("recorded|") for k in cm) else "synthetic"
        sample_ids = set(reps.get("2", {}))
        acc_reps = []
        for rep in sorted(reps):
            sub = {i: o for i, o in reps[rep].items() if i in sample_ids}
            c2, _ = commands_metrics([r for r in rows if r["id"] in sample_ids], refs, sub) if sub else ({}, [])
            acc_reps.append((c2.get(f"{src}|all") or {}).get("accuracy", {}).get("rate"))
        results["models"][m] = {
            "determinism": determinism(reps, t2), "rtf_1_thread": rtf(reps),
            "commands_e2e": cm, "commands_judged_on": src,
            "commands_accuracy_on_repeat_sample_per_pass": acc_reps,
            "commands_failures_sample": fails[:80],
            "negative_audio": neg,
            "dictation": {k: {kk: vv for kk, vv in v.items() if kk != "_per_speaker"} for k, v in dict_res.get(m, {}).items()},
            "wer_ratio_vs_apple_clean": wer_ratio(dict_res, m),
            "dictation_tail_truncation": tail_truncation(rows, refs, {i: o["text"] for i, o in hyps1[m].items()}),
        }
    # Pre-registered sensitivity variant (METHOD.md 2a): Zipformer with 2.0 s of stream priming.
    sens = {}
    for f in sorted((raw / "accuracy").glob("zipformer-en-20m-prime2s-s*.jsonl")):
        for line in f.open():
            o = json.loads(line)
            if o["type"] == "asr":
                sens[o["id"]] = o
    if sens:
        sd = dictation(rows, refs, {"zipformer+prime2s": {i: o["text"] for i, o in sens.items()},
                                    **({"apple": apple} if apple else {})})
        cm_s, _ = commands_metrics([r for r in rows if r["id"] in sens], refs, sens)
        results["sensitivity_zipformer_prime_2s"] = {
            "note": "not a threshold row: Zipformer with 2.0 s of stream priming (METHOD.md 2a)",
            "dictation": {k: {kk: vv for kk, vv in v.items() if kk != "_per_speaker"} for k, v in sd["zipformer+prime2s"].items()},
            "wer_ratio_vs_apple_clean": wer_ratio(sd, "zipformer+prime2s"),
            "commands_e2e": {k: v for k, v in cm_s.items() if k.count("|") <= 1}}
    if apple:
        results["apple_baseline"] = {"system": "Jarvis 1.1 --transcribe-file (SpeechAnalyzer + DictationTranscriber), en_IN",
                                     "tail_truncation": tail_truncation(rows, refs, apple),
                                     "dictation": {k: {kk: vv for kk, vv in v.items() if kk != "_per_speaker"}
                                                   for k, v in dict_res.get("apple", {}).items()}}
    if (raw / "kws" / "selection.json").exists():
        results["wake"] = kws_results(rows, raw)
    results["perf"] = perf_results(raw, ASR_MODELS)
    results["idle"] = idle_results(raw)

    # ------------------------------------------------ thresholds (METHOD.md)
    T = results["thresholds"]
    tn = results["text_negatives_w3"]
    T.append(verdict_row("False-positive action resolution, text negatives (W3 corpus)", tn["actionable"], None, "0",
                         tn["actionable"] == 0, tn["actionable"] == 0, f"{tn['n']} sentences, exact"))
    T.append(verdict_row("Destructive false positives, text negatives (W3 corpus)", tn["destructive"], None, "0",
                         tn["destructive"] == 0, tn["destructive"] == 0, f"{tn['n']} sentences, exact"))
    for m, mr in results["models"].items():
        src = mr["commands_judged_on"]
        real = src == "recorded"
        c = mr["commands_e2e"].get(f"{src}|noise=clean")
        if c:
            a = c["accuracy"]
            T.append(verdict_row(f"[{m}] End-to-end command accuracy (clean, catalogue v1)", r3(a["rate"]),
                                 r3(a["lower95_one_sided"]), ">= 0.95", a["rate"] >= 0.95 if real else None,
                                 a["lower95_one_sided"] >= 0.95 if real else None,
                                 f"{a['n']} {'recorded' if real else 'synthetic (macOS voices)'} clips",
                                 "" if real else SYNTH_NOTE))
            mis = mr["commands_e2e"][f"{src}|all"]["misresolution"]
            T.append(verdict_row(f"[{m}] Misresolution of commands", r3(mis["rate"]), r3(mis["upper95_one_sided"]),
                                 "<= 0.01", mis["rate"] <= 0.01 if real else None,
                                 mis["upper95_one_sided"] <= 0.01 if real else None,
                                 f"{mis['n']} {'recorded' if real else 'synthetic'} clips, clean + noisy",
                                 "" if real else SYNTH_NOTE))
        na = mr["negative_audio"]["all"]
        T.append(verdict_row(f"[{m}] False-positive action resolution, negative audio after ASR", r3(na["fp"]["rate"]),
                             r3(na["fp"]["upper95_one_sided"]), "<= 0.01", na["fp"]["rate"] <= 0.01,
                             na["fp"]["upper95_one_sided"] <= 0.01, f"{na['fp']['n']} clips (real + synthetic negatives)"))
        all_cmd = [v for k, v in mr["commands_e2e"].items() if k.endswith("|all")]
        dk = na["destructive"]["k"] + sum(v["destructive_fp"] for v in all_cmd)
        dn = na["destructive"]["n"] + sum(v["n"] for v in all_cmd)
        T.append(verdict_row(f"[{m}] Destructive false positives, audio (any source)", dk,
                             r3(stats.wilson_upper_one_sided(dk, dn)), "0", dk == 0, False, f"{dn} clips",
                             "a zero threshold can't be confirmed statistically: 0 observed stays PROVISIONAL"))
        wr = mr["wer_ratio_vs_apple_clean"]
        if wr:
            T.append(verdict_row(f"[{m}] Dictation WER / Apple WER (Indian English, clean)", wr["ratio"],
                                 wr["upper95_one_sided"], "<= 1.5", wr["ratio"] <= 1.5, wr["upper95_one_sided"] <= 1.5,
                                 f"{wr['speakers']} speakers, paired speaker bootstrap"))
        else:
            T.append(verdict_row(f"[{m}] Dictation WER / Apple WER (Indian English, clean)", None, None, "<= 1.5",
                                 None, None, "Apple baseline missing"))
        for th in (1, 2):
            p = results["perf"].get(f"{m}|t{th}")
            if not p:
                continue
            f = p["finalize_ms_warm"]
            T.append(verdict_row(f"[{m}] Latency, streaming, end of speech -> final (warm, {th} thread)", f["median"],
                                 f["median_upper95_one_sided"], "<= 600 ms median", f["median"] <= 600,
                                 f["median_upper95_one_sided"] <= 600, f"{p['runs']} runs x {p['utterances_per_run'] - 1} warm utterances"))
            T.append(verdict_row(f"[{m}] Peak RSS_tree, active ({th} thread)", p["active_rss_tree_peak_worst_mb"], None,
                                 "<= 600 MB", p["active_rss_tree_peak_worst_mb"] <= 600,
                                 p["active_rss_tree_peak_worst_mb"] <= 600, f"worst of {p['runs']} runs (harness included)"))
    T.append(verdict_row("Latency, non-streaming (VAD hang-over + decode)", None, None, "<= 900 ms median", None, None,
                         "no COMPATIBLE non-streaming candidate (NeMo CTC excluded in W4)", "N/A"))
    idle = results["idle"]
    if idle:
        c = idle["cpu_pct_one_core"]
        T.append(verdict_row("Idle CPU, wake pipeline (VAD + KWS), 30-min mix, % of one core", c["median"],
                             c["upper95_one_sided_t"], "<= 2%", c["median"] <= 2, (c["upper95_one_sided_t"] or 99) <= 2,
                             f"{idle['runs']} independent 30-min runs"))
    w = results.get("wake")
    if w:
        g = w["gated_test"]
        fwr = g["false_wakes"]
        T.append(verdict_row("False wakes per hour (deployed gated pipeline, test-split negatives)", r3(fwr["rate"]),
                             r3(fwr["upper95_one_sided"]), "<= 1 per hour", fwr["rate"] <= 1, fwr["upper95_one_sided"] <= 1,
                             f"{fwr['hours']} h exposure, exact Poisson"))
        rec = g.get("misses_recorded")
        if rec and rec["n"]:
            T.append(verdict_row("Wake misses (deployed gated pipeline, recorded speakers)", r3(rec["rate"]),
                                 r3(rec["upper95_one_sided"]), "<= 5%", rec["rate"] <= 0.05,
                                 rec["upper95_one_sided"] <= 0.05, f"{rec['n']} recorded clips"))
        else:
            mm = g["misses"]
            T.append(verdict_row("Wake misses (deployed gated pipeline, test split)", r3(mm["rate"]),
                                 r3(mm["upper95_one_sided"]), "<= 5%", None, None,
                                 f"{mm['n']} synthetic clips (macOS voices)", SYNTH_NOTE))
    for row in T:
        if row["note"] == SYNTH_NOTE:
            row["verdict"] = SYNTH_NOTE
        elif row["note"] == "N/A":
            row["verdict"] = "N/A"

    machine = "mac" if sys.platform == "darwin" else "win"
    out = HERE / "results" / f"results-{machine}-{args.date}.json"
    out.write_text(json.dumps(results, indent=1, ensure_ascii=False, default=lambda o: sorted(o) if isinstance(o, set) else str(o)))
    print(f"wrote {out.relative_to(HERE.parent)}")
    rep = HERE / "results" / f"REPORT-{machine}-{args.date}.md"
    write_report(results, rep)
    print(f"wrote {rep.relative_to(HERE.parent)}")
    for row in T:
        print(f"{row['verdict']:28s} {row['metric']}: {row['value']} (bound {row['bound']}) vs {row['threshold']} [{row['basis']}]")


# ---------------------------------------------------------------- markdown report
def fmt(x, pct=False, nd=3):
    if x is None:
        return "–"
    if isinstance(x, (list, tuple)):
        return "–".join(fmt(v, pct, nd) for v in x)
    if pct:
        return f"{100 * x:.{max(0, nd - 2)}f}%"
    if isinstance(x, float):
        return f"{x:.0f}" if abs(x) >= 100 else f"{x:.{nd}g}"
    return str(x)


def write_report(results, path):
    L = [f"# W5 speech benchmark: {results['date']} ({results['machine']['platform']})", "",
         "Generated by `bench/score.py` from `results/raw/` under the frozen method in `bench/METHOD.md`.", ""]
    L += ["## Thresholds", "", "| Verdict | Metric | Value | One-sided 95% bound | Bar | Basis |", "|---|---|---|---|---|---|"]
    for t in results["thresholds"]:
        L.append(f"| **{t['verdict']}** | {t['metric']} | {fmt(t['value'])} | {fmt(t['bound'])} | {t['threshold']} | {t['basis']} |")
    L += ["", "## Frozen runtime (loaded and verified in every worker)", "", "| File | SHA-256 | Role |", "|---|---|---|"]
    for f in (results.get("frozen_runtime") or {}).get("files", []):
        L.append(f"| `{f['path'].split('/')[-1]}` | `{f['sha256']}` | {f['role']} |")
    L += ["", "## Dataset", "", "| Set / source | Items | Hours | Speakers | Accent groups |", "|---|---|---|---|---|"]
    for k, v in results["dataset"].items():
        L.append(f"| {k} | {v['items']} | {v['hours']:.2f} | {v['speakers']} | {v['accent_groups']} |")
    ro = results["router_only"]
    L += ["", "## Commands", "",
          f"Router-only accuracy (reference text): spoken prompt list {fmt(ro['spoken_prompt_list']['rate'], True)} "
          f"({ro['spoken_prompt_list']['k']}/{ro['spoken_prompt_list']['n']}); W3 fixture {fmt(ro['w3_commands_fixture']['rate'], True)} "
          f"({ro['w3_commands_fixture']['k']}/{ro['w3_commands_fixture']['n']}).", "",
          "| Model | Subset | n | E2E accuracy (95% CI) | Misresolution | Safe miss | Destructive FP |", "|---|---|---|---|---|---|---|"]
    for m, mr in results["models"].items():
        for k, v in mr["commands_e2e"].items():
            if k.count("|") > 1 and "channel" not in k:
                continue
            L.append(f"| {m} | {k} | {v['n']} | {fmt(v['accuracy']['rate'], True)} ({fmt(v['accuracy']['ci95'], True)}) | "
                     f"{fmt(v['misresolution']['rate'], True)} | {fmt(v['safe_miss_unknown_or_ambiguous']['rate'], True)} | {v['destructive_fp']} |")
    L += ["", "## False actions on negative audio (after ASR)", "", "| Model | Source | n | FP rate (95% CI) | Destructive |", "|---|---|---|---|---|"]
    for m, mr in results["models"].items():
        for k, v in mr["negative_audio"]["by_source"].items():
            L.append(f"| {m} | {k} | {v['n']} | {fmt(v['fp']['rate'], True)} ({fmt(v['fp']['ci95'], True)}) | {v['destructive']} |")
    L += ["", "## Dictation WER (sessions; 95% CI by speaker bootstrap)", "", "| System | Noise | WER | 95% CI | Speakers | Words |", "|---|---|---|---|---|---|"]
    systems = {m: mr["dictation"] for m, mr in results["models"].items()}
    if results.get("apple_baseline"):
        systems["apple (en_IN)"] = results["apple_baseline"]["dictation"]
    for sname, d in systems.items():
        for noise, v in d.items():
            L.append(f"| {sname} | {noise} | {fmt(v['wer'], True)} | {fmt(v['ci95_speaker_bootstrap'], True)} | {v['speakers']} | {v['ref_words']} |")
    L += ["", "Paired WER ratio vs Apple **within each source** (informational, amendment A5; the frozen verdict uses the pooled ratio):", "",
          "| Source | Model | Ratio | 95% CI | One-sided upper | Speakers |", "|---|---|---|---|---|---|"]
    for src, per in results.get("wer_ratio_vs_apple_by_source_informational", {}).items():
        for m, x in per.items():
            if x:
                L.append(f"| {src} | {m} | {x['ratio']} | {fmt(x['ci95'])} | {x['upper95_one_sided']} | {x['speakers']} |")
    L += ["", "### WER by accent group (clean)", "", "| System | Accent group | WER | Speakers | Words |", "|---|---|---|---|---|"]
    for sname, d in systems.items():
        for g, v in (d.get("clean") or {}).get("by", {}).get("accent_group", {}).items():
            L.append(f"| {sname} | {g} | {fmt(v['wer'], True)} | {v['speakers']} | {v['ref_words']} |")
    L += ["", "## Latency, memory, CPU (3 fresh workers each)", "",
          "| Model / threads | Final after release, warm: median / p90 (ms) | Median upper bound | Cold first utterance | Load (s) | First partial median | Endpoint (wake mode) median | RSS_tree peak active, worst (MB) | Load transient (MB) | Loaded idle RSS / USS (MB) | Baseline RSS (MB) | Active CPU % of one core |",
          "|---|---|---|---|---|---|---|---|---|---|---|---|"]
    for k, p in results["perf"].items():
        f = p["finalize_ms_warm"]
        li = p["memory_mb_per_run"]["loaded_idle"][0]
        bl = p["memory_mb_per_run"]["baseline"][0]
        ep = p["endpoint_ms_wake_mode"] or {}
        L.append(f"| {k} | {fmt(f['median'])} / {fmt(f['p90'])} | {fmt(f['median_upper95_one_sided'])} | "
                 f"{fmt((p['finalize_ms_cold_first_utterance'] or {}).get('median'))} | {fmt((p['model_load_s'] or {}).get('median'))} | "
                 f"{fmt((p['first_partial_ms_warm'] or {}).get('median'))} | {fmt(ep.get('median'))} | {p['active_rss_tree_peak_worst_mb']} | "
                 f"{max([x for x in p['load_transient_rss_tree_peak_mb_per_run'] if x] or [0])} | {li['rss_tree_peak_mb']} / {li['uss_tree_peak_mb']} | "
                 f"{bl['rss_tree_peak_mb']} | {', '.join(fmt(x) for x in p['active_cpu_pct_one_core_per_run'])} |")
    for m, mr in results["models"].items():
        L.append(f"\n{m}: real-time factor (1 thread, accuracy runs) {mr['rtf_1_thread']}; determinism {json.dumps(mr['determinism'])}")
    idle = results.get("idle")
    if idle:
        L += ["", "## Idle wake pipeline (30-min mix)", "",
              f"CPU % of one core: median {idle['cpu_pct_one_core']['median']}, p90 {idle['cpu_pct_one_core']['p90']}, "
              f"one-sided 95% upper bound {idle['cpu_pct_one_core']['upper95_one_sided_t']} ({idle['runs']} runs). "
              f"By scenario: {json.dumps(idle['by_scenario_cpu_pct_one_core'])}. False wakes during the mix: {json.dumps(idle['false_wakes'])}.",
              "", "| Run | CPU % one core | RSS_tree peak (MB) | Detections | Gated seconds |", "|---|---|---|---|---|"]
        for i, d in enumerate(idle["per_run"], 1):
            L.append(f"| {i} | {d['cpu_pct_one_core']} | {d['rss_tree_peak_mb']} | {d['detections']} | {d['gated_s']} |")
    w = results.get("wake")
    if w:
        op = w["operating_point"]
        L += ["", "## Wake word", "", f"Operating point (dev split): threshold {op['threshold']}, boost {op['boost']}.", "",
              "| Split (gated pipeline) | Misses, synthetic positives | False wakes / h (95% CI) | One-sided upper | Exposure (h) |", "|---|---|---|---|---|"]
        for split in ("test", "dev", "all"):
            g = w[f"gated_{split}"]
            fwr = g["false_wakes"]
            L.append(f"| {split} | {fmt(g['misses']['rate'], True)} ({g['misses']['k']}/{g['misses']['n']}) | {fmt(fwr['rate'])} ({fmt(fwr.get('ci95'))}) | {fmt(fwr.get('upper95_one_sided'))} | {fwr['hours']} |")
    Path(path).write_text("\n".join(L) + "\n")


if __name__ == "__main__":
    main()
