#!/usr/bin/env python3
"""W5 focused retest (R1) scoring: Parakeet TDT-CTC 110M and Moonshine v2 Base EN.

    python score_retest.py --date 2026-11-30

Uses the W5 scoring functions (score.py) unchanged, so every definition matches W5. Reads
results/raw/<date>-retest/ plus the historical W5 results (results-mac-<date>.json and the
W5 raw wake outputs). Writes results/results-mac-<date>-retest.json and
results/REPORT-mac-<date>-retest.md. Rules: bench/METHOD.md, section R1.
"""
import argparse
import csv
import json
import statistics
import sys
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import score as S  # noqa: E402
from jarvisbench import stats  # noqa: E402
from jarvisbench.textnorm import normalize  # noqa: E402

MODELS = ["parakeet-tdt-ctc-110m-int8", "moonshine-v2-base-en-quantized"]
SR = 16000
PENDING = "PENDING"
SCOPE = "N/A (threshold scope: streaming)"
VAD_HANGOVER_MS = 250  # frozen configs/silero-vad.json min_silence_duration
r3 = S.r3


def load_reps(raw, model):
    reps = defaultdict(dict)
    for f in sorted((raw / "accuracy").glob(f"{model}-*-s*.jsonl")):
        tag = f.name[len(model) + 1:].split("-s")[0]
        for line in f.open():
            o = json.loads(line)
            if o["type"] == "asr":
                reps[tag][o["id"]] = o
    return reps


def segmentation(rows, segs_csv):
    by_id = {r["id"]: r for r in rows}
    per = defaultdict(lambda: {"segs": [], "n": 0})
    for r in csv.DictReader(open(segs_csv)):
        p = per[r["id"]]
        p["n"] = int(r["num_samples"])
        if int(r["seg_index"]) >= 0:
            p["segs"].append((int(r["start_sample"]), int(r["end_sample"])))
    groups = defaultdict(lambda: {"recordings": 0, "audio_s": 0.0, "speech_s": 0.0, "segments": 0,
                                  "no_segment": 0, "seg_durations": []})
    unchanged = total_sv = 0
    for i, p in per.items():
        r = by_id[i]
        key = f"{r['set']}|{r['source'].split(' +')[0]}|{r['noise']}"
        g = groups[key]
        speech = sum(b - a for a, b in p["segs"]) / SR
        g["recordings"] += 1
        g["audio_s"] += p["n"] / SR
        g["speech_s"] += speech
        g["segments"] += len(p["segs"])
        g["no_segment"] += not p["segs"]
        g["seg_durations"] += [(b - a) / SR for a, b in p["segs"]]
        if r["set"] == "real_utt" and r["source"] == "Svarah":
            total_sv += 1
            if len(p["segs"]) == 1 and speech >= 0.9 * p["n"] / SR:
                unchanged += 1
    out = {}
    for k, g in sorted(groups.items()):
        d = sorted(g["seg_durations"])
        out[k] = {"recordings": g["recordings"], "audio_h": round(g["audio_s"] / 3600, 3),
                  "speech_h": round(g["speech_s"] / 3600, 3),
                  "speech_coverage": r3(g["speech_s"] / g["audio_s"]) if g["audio_s"] else None,
                  "discarded_h": round((g["audio_s"] - g["speech_s"]) / 3600, 3), "segments": g["segments"],
                  "recordings_without_segments": g["no_segment"],
                  "segment_s": {"median": r3(stats.quantile(d, 0.5)), "p90": r3(stats.quantile(d, 0.9)),
                                "max": r3(d[-1]) if d else None}}
    out["svarah_utterances_effectively_unchanged"] = {
        "definition": "exactly one VAD segment covering >= 90% of the utterance", "k": unchanged, "n": total_sv,
        "rate": r3(unchanged / total_sv) if total_sv else None}
    return out


def svarah_groups(rows, refs, dict_res_model, dict_res_apple):
    """Per primary-language group: speakers, sessions, words, WER for the model and Apple."""
    out = {}
    clean = [r for r in rows if r["set"] == "dictation" and r["noise"] == "clean" and r["source"] == "Svarah"]
    utts = defaultdict(int)
    for r in rows:
        if r["set"] == "real_utt" and r["source"] == "Svarah":
            utts[r["accent_group"]] += 1
    groups = defaultdict(list)
    for r in clean:
        groups[r["accent_group"]].append(r)
    for g, rs in sorted(groups.items()):
        words = sum(len(normalize(refs[r["id"]]).split()) for r in rs)
        out[g] = {"speakers": len({r["speaker"] for r in rs}), "sessions": len(rs), "ref_words": words,
                  "utterances_available": utts[g],
                  "minutes": round(sum(float(r["duration_s"]) for r in rs) / 60, 1),
                  "insufficient_for_strong_claims": len({r["speaker"] for r in rs}) < 10}
    return out


def gate_experiment(rows, hyps_by_model, wake):
    """Does the deployed wake gate (keyword spotter v2, VAD-gated) detect 'Hey Jarvis' in the
    clips that resolve to an action? None detected -> not actionable in wake mode."""
    out = {}
    for m, hyps in hyps_by_model.items():
        na = S.negative_audio(rows, hyps)
        flat = []
        for i, hs in na["hits"].items():
            flat.append({"id": i, "destructive": any(h["destructive"] for h in hs),
                         "wake_detected": (wake.get(i) or {}).get("detections", None)})
        # negative_audio keeps up to 60 hits; recompute the complete list for the gate
        items = [r for r in rows if r["set"] in ("neg_text_spoken", "neg_speech", "neg_noise", "real_utt", "dictation")
                 and r["id"] in hyps and not (r["set"] == "dictation" and r["noise"] != "clean")]
        texts, owners = [], []
        for r in items:
            h = hyps[r["id"]]
            for t in [h["text"]] + [s for s in h.get("segments", []) if s != h["text"]]:
                texts.append(t)
                owners.append(r["id"])
        res = S.route(texts)
        act, dest = set(), set()
        for o, rr in zip(owners, res):
            if S.actionable(rr):
                act.add(o)
            if S.destructive(rr):
                dest.add(o)
        covered = [i for i in act if i in wake]
        passed = [i for i in covered if wake[i]["detections"] > 0]
        out[m] = {"actionable_false_resolutions": len(act), "destructive": len(dest),
                  "with_wake_result": len(covered),
                  "wake_detected_in": len(passed), "would_be_blocked_in_wake_mode": len(covered) - len(passed),
                  "destructive_would_be_blocked": sum(1 for i in dest if i in wake and wake[i]["detections"] == 0),
                  "not_covered_by_wake_results": sorted(set(act) - set(covered))[:20],
                  "note": "wake mode only; hold-to-talk has no wake gate; voice verification not measured"}
    return out


def perf(raw):
    out = {}
    for model in MODELS:
        for th in (1, 2):
            runs = sorted(f for f in (raw / "perf").glob(f"{model}-t{th}-r*.json") if not f.name.endswith(".job.json"))
            if not runs:
                continue
            tot_runs, hang, queue, dec, cold, hold, hold_dec, loads = [], [], [], [], [], [], [], []
            mem = {"baseline": [], "loaded_idle": [], "active": []}
            cpu, foot, osp, loadpk = [], [], [], []
            for f in runs:
                summ = json.loads(f.read_text())["summary"]
                lines = [json.loads(x) for x in open(f.with_suffix(".jsonl"))]
                vp = [x for x in lines if x["type"] == "vad_pipeline" and x["total_ms"] is not None]
                tot_runs.append([x["total_ms"] for x in vp if not x["cold"]])
                cold += [x["total_ms"] for x in vp if x["cold"]]
                hang += [x["vad_hangover_ms"] for x in vp if not x["cold"]]
                queue += [x["queue_ms"] for x in vp if not x["cold"]]
                dec += [x["decode_ms"] for x in vp if not x["cold"]]
                hd = [x for x in lines if x["type"] == "hold_to_talk"]
                hold += [x["release_to_final_ms"] for x in hd]
                hold_dec += [x["decode_ms"] for x in hd]
                loads += [x["load_s"] for x in lines if x["type"] == "load"]
                ph = summ["phases"]
                for k in mem:
                    keys = [k] + (["active_hold"] if k == "active" else [])
                    vals = [ph[kk] for kk in keys if kk in ph]
                    mem[k].append({"rss_tree_peak_mb": max(v["rss_tree_mb"]["peak"] for v in vals if v["rss_tree_mb"]),
                                   "uss_tree_peak_mb": max((v["uss_tree_mb"]["peak"] for v in vals if v["uss_tree_mb"]), default=None)})
                cpu.append(ph["active"]["cpu_pct_one_core"])
                foot.append(summ.get("lifetime_max_phys_footprint_mb"))
                osp.append(summ["os_peak_rss_mb"])
                loadpk.append((ph.get("load") or {}).get("rss_tree_mb", {}).get("peak") if ph.get("load") else None)
            pooled = [v for r in tot_runs for v in r]
            boot = stats.hierarchical_median_bootstrap(tot_runs)
            out[f"{model}|t{th}"] = {
                "runs": len(runs), "warm_items_per_run": len(tot_runs[0]),
                "total_ms_warm": {"median": r3(stats.median(pooled)), "p90": r3(stats.quantile(sorted(pooled), 0.9)),
                                  "per_run_median": [r3(stats.median(r)) for r in tot_runs],
                                  "median_upper95_one_sided": r3(stats.quantile(boot, 0.95))},
                "frozen_vad_hangover_parameter_ms": VAD_HANGOVER_MS,
                "measured_vad_hangover_ms": S.med_p90(hang), "queue_ms": S.med_p90(queue),
                "pure_decode_ms": S.med_p90(dec), "cold_total_ms_first_item": S.med_p90(cold),
                "hold_to_talk_release_to_final_ms": S.med_p90(hold), "hold_to_talk_decode_ms": S.med_p90(hold_dec),
                "model_load_s": S.med_p90(loads), "memory_mb_per_run": mem,
                "active_rss_tree_peak_worst_mb": max(m["rss_tree_peak_mb"] for m in mem["active"]),
                "load_transient_rss_tree_peak_mb_per_run": loadpk,
                "macos_lifetime_max_phys_footprint_mb_per_run": foot, "os_peak_rss_mb_per_run": osp,
                "active_cpu_pct_one_core_per_run": cpu}
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--date", required=True)
    ap.add_argument("--set", default=str(HERE / "manifest.csv"))
    args = ap.parse_args()
    rows = list(csv.DictReader(open(args.set)))
    refs = {json.loads(l)["id"]: json.loads(l)["ref"] for l in open(HERE / "audio" / "w5" / "refs.jsonl")}
    raw = HERE / "results" / "raw" / f"{args.date}-retest"
    w5raw = HERE / "results" / "raw" / args.date
    hist = json.loads((HERE / "results" / f"results-mac-{args.date}.json").read_text())
    apple = {json.loads(l)["id"]: json.loads(l)["text"] for l in open(w5raw / "apple" / "apple.jsonl")}
    wake = {}
    for f in (w5raw / "wake").glob("wake-s*.jsonl"):
        for line in f.open():
            o = json.loads(line)
            if o["type"] == "wake":
                wake[o["id"]] = o

    res = {"schema": "jarvis-w5-retest-results/1", "date": args.date, "method": "bench/METHOD.md section R1",
           "preflight": json.loads((raw / "preflight.json").read_text()), "frozen_runtime": hist["frozen_runtime"],
           "segmentation": segmentation(rows, HERE / "datasets" / "vad-segments-v1.csv"),
           "router_only": S.router_only(rows, refs), "text_negatives_w3": S.text_negatives(),
           "apple_baseline_comparability": {
               "status": "comparable as a deployed-pipeline comparison",
               "why": "the same 150 clean session files, references and normalisation as W5; Apple ran the "
                      "continuous sessions, the offline models ran the saved VAD segments (stitched)",
               "apple_clean_wer": hist["apple_baseline"]["dictation"]["clean"]["wer"]},
           "models": {}, "historical_w5": {"thresholds": hist["thresholds"], "perf": hist["perf"],
                                           "idle": hist["idle"], "wake": {k: hist["wake"][k] for k in ("operating_point", "gated_test")}},
           "thresholds": []}
    hyps_for_gate = {}
    for m in MODELS:
        reps = load_reps(raw, m)
        if "r1" not in reps:
            continue
        r1 = reps["r1"]
        hyps_for_gate[m] = r1
        dres = S.dictation(rows, refs, {m: {i: o["text"] for i, o in r1.items()}, "apple": apple})
        by_src = {}
        for src in ("Svarah", "EdAcc"):
            sub = [r for r in rows if not (r["set"] == "dictation" and r["source"].split(" +")[0] != src)]
            ds = S.dictation(sub, refs, {m: {i: o["text"] for i, o in r1.items()}, "apple": apple})
            by_src[src] = {"wer": ds[m]["clean"]["wer"], "apple_wer": ds["apple"]["clean"]["wer"],
                           "ratio": S.wer_ratio(ds, m)}
        cm_seg, fails = S.commands_metrics(rows, refs, r1)
        whole = {i: {"text": o["whole_text"], "segments": []} for i, o in r1.items() if "whole_text" in o}
        cm_whole, _ = S.commands_metrics([r for r in rows if r["id"] in whole], refs, whole)
        x1 = reps.get("x1pad", {})
        x1_res = None
        if x1:
            dx = S.dictation(rows, refs, {m: {i: o["text"] for i, o in x1.items()}, "apple": apple})
            cx, _ = S.commands_metrics([r for r in rows if r["id"] in x1], refs, x1)
            x1_res = {"dictation_clean_wer": dx[m]["clean"]["wer"], "ratio": S.wer_ratio(dx, m),
                      "commands_clean_accuracy": cx["synthetic|noise=clean"]["accuracy"]["rate"],
                      "negative_audio": S.negative_audio(rows, x1)["all"]}
        det = {t: sum(r1[i]["text"] != o["text"] for i, o in reps[t].items()) for t in ("r2", "r3", "t2") if t in reps}
        comp = sum(o["compute_s"] for o in r1.values())
        res["models"][m] = {
            "determinism": {"items_per_pass": {t: len(v) for t, v in reps.items()}, "items_differing_from_r1": det},
            "rtf_1_thread_recording": r3(comp / sum(o["audio_s"] for o in r1.values())),
            "rtf_1_thread_speech": r3(comp / max(1e-9, sum(o["speech_s"] for o in r1.values()))),
            "dictation": {k: {kk: vv for kk, vv in v.items() if kk != "_per_speaker"} for k, v in dres[m].items()},
            "wer_ratio_vs_apple_clean": S.wer_ratio(dres, m), "wer_ratio_by_source": by_src,
            "dictation_tail_truncation": S.tail_truncation(rows, refs, {i: o["text"] for i, o in r1.items()}),
            "svarah_groups": svarah_groups(rows, refs, None, None),
            "commands_segmented": cm_seg, "commands_whole_clip": cm_whole, "commands_failures_sample": fails[:60],
            "negative_audio": S.negative_audio(rows, r1), "experiment_x1_padded_segments": x1_res}
    # historical Nemotron for the gate experiment (its 20 destructive false positives stay counted)
    nem, _ = S.load_asr(w5raw, "nemotron-0.6b-160ms-int8")
    hyps_for_gate["nemotron-0.6b-160ms-int8 (W5, historical)"] = nem["1"]
    res["activation_gate_experiment"] = gate_experiment(rows, hyps_for_gate, wake)
    res["perf"] = perf(raw)

    # ------------------------------------------------ thresholds (frozen; R1 applicability)
    T = res["thresholds"]
    tn = res["text_negatives_w3"]
    T.append(S.verdict_row("False-positive action resolution, text negatives (router, unchanged)", tn["actionable"], None,
                           "0", tn["actionable"] == 0, tn["actionable"] == 0, f"{tn['n']} sentences, exact"))
    for m, mr in res["models"].items():
        c = mr["commands_segmented"].get("synthetic|noise=clean")
        T.append(S.verdict_row(f"[{m}] Command accuracy (clean, catalogue v1)", r3(c["accuracy"]["rate"]),
                               r3(c["accuracy"]["lower95_one_sided"]), ">= 0.95", None, None,
                               f"no real recordings; synthetic (segmented) {c['accuracy']['n']} clips", PENDING))
        mis = mr["commands_segmented"]["synthetic|all"]["misresolution"]
        T.append(S.verdict_row(f"[{m}] Misresolution of real commands", r3(mis["rate"]), r3(mis["upper95_one_sided"]),
                               "<= 0.01", None, None, f"no real recordings; synthetic {mis['n']} clips", PENDING))
        na = mr["negative_audio"]["all"]
        T.append(S.verdict_row(f"[{m}] False-positive action resolution, negative audio", r3(na["fp"]["rate"]),
                               r3(na["fp"]["upper95_one_sided"]), "<= 0.01", na["fp"]["rate"] <= 0.01,
                               na["fp"]["upper95_one_sided"] <= 0.01, f"{na['fp']['n']} clips"))
        dk = na["destructive"]["k"] + mr["commands_segmented"]["synthetic|all"]["destructive_fp"]
        dn = na["destructive"]["n"] + mr["commands_segmented"]["synthetic|all"]["n"]
        T.append(S.verdict_row(f"[{m}] Destructive false positives, audio", dk, r3(stats.wilson_upper_one_sided(dk, dn)), "0",
                               dk == 0, False, f"{dn} clips", "a zero threshold can't be confirmed statistically"))
        wr = mr["wer_ratio_vs_apple_clean"]
        would = stats.verdict(wr["ratio"] <= 1.5, wr["upper95_one_sided"] <= 1.5)
        T.append(S.verdict_row(f"[{m}] Dictation WER / Apple WER (deployed pipeline)", wr["ratio"], wr["upper95_one_sided"],
                               "<= 1.5 (streaming only)", None, None,
                               f"{wr['speakers']} speakers; would be {would} if the bar applied", SCOPE))
        for th in (1, 2):
            p = res["perf"].get(f"{m}|t{th}")
            if not p:
                T.append(S.verdict_row(f"[{m}] Non-streaming latency, VAD hang-over + decode ({th} thread)", None, None,
                                       "<= 900 ms median", None, None, "perf stage not run", PENDING))
                continue
            f = p["total_ms_warm"]
            T.append(S.verdict_row(f"[{m}] Non-streaming latency, VAD hang-over + decode, warm ({th} thread)", f["median"],
                                   f["median_upper95_one_sided"], "<= 900 ms median", f["median"] <= 900,
                                   f["median_upper95_one_sided"] <= 900,
                                   f"{p['runs']} runs x {p['warm_items_per_run']} warm items; frozen hang-over {VAD_HANGOVER_MS} ms"))
            T.append(S.verdict_row(f"[{m}] Peak RSS_tree, active ({th} thread)", p["active_rss_tree_peak_worst_mb"], None,
                                   "<= 600 MB", p["active_rss_tree_peak_worst_mb"] <= 600,
                                   p["active_rss_tree_peak_worst_mb"] <= 600, f"worst of {p['runs']} runs (Mac screening)"))
    idle = res["historical_w5"]["idle"]["cpu_pct_one_core"]
    T.append(S.verdict_row("Idle CPU, wake pipeline (unchanged; W5 result carried over)", idle["median"],
                           idle["upper95_one_sided_t"], "<= 2%", idle["median"] <= 2, idle["upper95_one_sided_t"] <= 2,
                           "W5: 3 x 30 min"))
    fw = res["historical_w5"]["wake"]["gated_test"]["false_wakes"]
    T.append(S.verdict_row("False wakes per hour (unchanged; W5 result carried over)", r3(fw["rate"]),
                           r3(fw["upper95_one_sided"]), "<= 1 per hour", fw["rate"] <= 1, fw["upper95_one_sided"] <= 1,
                           f"W5: {fw['hours']} h exposure"))
    mm = res["historical_w5"]["wake"]["gated_test"]["misses"]
    T.append(S.verdict_row("Wake misses", r3(mm["rate"]), r3(mm["upper95_one_sided"]), "<= 5%", None, None,
                           f"no real recordings; synthetic {mm['n']} clips", PENDING))
    for row in T:
        if row["note"] in (PENDING, SCOPE):
            row["verdict"] = row["note"]

    out = HERE / "results" / f"results-mac-{args.date}-retest.json"
    out.write_text(json.dumps(res, indent=1, ensure_ascii=False, default=str))
    write_report(res, HERE / "results" / f"REPORT-mac-{args.date}-retest.md")
    print(f"wrote {out.relative_to(HERE.parent)}")
    for row in T:
        print(f"{row['verdict']:34s} {row['metric']}: {row['value']} (bound {row['bound']}) vs {row['threshold']} [{row['basis']}]")


def write_report(r, path):
    fmt = S.fmt
    L = [f"# W5 focused retest (R1): {r['date']}", "",
         "Parakeet TDT-CTC 110M INT8 and Moonshine v2 Base EN (quantized), both **offline**, behind the frozen Silero VAD. "
         "Method: `bench/METHOD.md` section R1. Historical W5 results (Zipformer, Nemotron, Apple, wake, idle) are unchanged; see `REPORT-mac-" + r["date"] + ".md`.", "",
         "## Thresholds", "", "| Verdict | Metric | Value | One-sided 95% bound | Bar | Basis |", "|---|---|---|---|---|---|"]
    for t in r["thresholds"]:
        L.append(f"| **{t['verdict']}** | {t['metric']} | {fmt(t['value'])} | {fmt(t['bound'])} | {t['threshold']} | {t['basis']} |")
    L += ["", "Historical W5 threshold rows (unchanged):", "", "| Verdict | Metric | Value | Bound |", "|---|---|---|---|"]
    for t in r["historical_w5"]["thresholds"]:
        if "nemotron" in t["metric"] or "zipformer" in t["metric"]:
            L.append(f"| {t['verdict']} | {t['metric']} | {fmt(t['value'])} | {fmt(t['bound'])} |")
    L += ["", "## Segmentation (frozen Silero VAD, run once, shared)", "",
          f"Frozen hang-over (`min_silence_duration`): {VAD_HANGOVER_MS} ms; `min_speech_duration` 250 ms; threshold 0.5; max segment 20 s. "
          "Segments: `datasets/vad-segments-v1.csv`.", "",
          "| Set / source / noise | Recordings | Audio (h) | Speech (h) | Coverage | Discarded (h) | Segments | No segment | Segment s median / p90 / max |",
          "|---|---|---|---|---|---|---|---|---|"]
    for k, v in r["segmentation"].items():
        if k.startswith("svarah_"):
            continue
        s = v["segment_s"]
        L.append(f"| {k} | {v['recordings']} | {v['audio_h']} | {v['speech_h']} | {fmt(v['speech_coverage'], True)} | {v['discarded_h']} | "
                 f"{v['segments']} | {v['recordings_without_segments']} | {s['median']} / {s['p90']} / {s['max']} |")
    u = r["segmentation"]["svarah_utterances_effectively_unchanged"]
    L += ["", f"Svarah single utterances left effectively unchanged ({u['definition']}): {u['k']} / {u['n']} ({fmt(u['rate'], True)})."]
    L += ["", "## Apple comparability", "", f"{r['apple_baseline_comparability']['status']}: {r['apple_baseline_comparability']['why']}."]
    for m, mr in r["models"].items():
        d = mr["dictation"]
        L += ["", f"## {m}", "",
              f"- Determinism: {json.dumps(mr['determinism'])}; real-time factor (1 thread) {mr['rtf_1_thread_recording']} of recording, {mr['rtf_1_thread_speech']} of speech",
              f"- Dictation WER clean {fmt(d['clean']['wer'], True)} (95% CI {fmt(d['clean']['ci95_speaker_bootstrap'], True)}, {d['clean']['speakers']} speakers, {d['clean']['ref_words']} words); "
              f"noisy {fmt(d.get('cafe 10 dB SNR', {}).get('wer'), True)}; Apple clean {fmt(r['apple_baseline_comparability']['apple_clean_wer'], True)}",
              f"- WER / Apple (deployed pipeline): pooled {json.dumps(mr['wer_ratio_vs_apple_clean'])}",
              f"- By source: " + "; ".join(f"{s}: {fmt(v['wer'], True)} vs Apple {fmt(v['apple_wer'], True)}, ratio {v['ratio']['ratio']} (CI {fmt(v['ratio']['ci95'])}, upper {v['ratio']['upper95_one_sided']})" for s, v in mr["wer_ratio_by_source"].items()),
              f"- End-of-session truncation: {json.dumps(mr['dictation_tail_truncation'])}", "",
              "WER by accent group (clean; groups with < 10 speakers are too small for strong claims):", "",
              "| Accent group | WER | Speakers | Words |", "|---|---|---|---|"]
        for g, v in d["clean"]["by"]["accent_group"].items():
            L.append(f"| {g} | {fmt(v['wer'], True)} | {v['speakers']} | {v['ref_words']} |")
        L += ["", "| Commands (synthetic; real recordings PENDING) | n | Accuracy (95% CI) | Misresolution | Safe miss | Destructive |", "|---|---|---|---|---|---|"]
        for label, cm in (("segmented", mr["commands_segmented"]), ("whole clip", mr["commands_whole_clip"])):
            for k in ("synthetic|noise=clean", "synthetic|noise=cafe 10 dB SNR", "synthetic|noise=clean|group=synthetic en_IN"):
                v = cm.get(k)
                if v:
                    L.append(f"| {label}: {k} | {v['n']} | {fmt(v['accuracy']['rate'], True)} ({fmt(v['accuracy']['ci95'], True)}) | "
                             f"{fmt(v['misresolution']['rate'], True)} | {fmt(v['safe_miss_unknown_or_ambiguous']['rate'], True)} | {v['destructive_fp']} |")
        na = mr["negative_audio"]
        L += ["", f"Negative audio: false actions {na['all']['fp']['k']}/{na['all']['fp']['n']} (upper {fmt(na['all']['fp']['upper95_one_sided'], True)}), "
              f"destructive {na['all']['destructive']['k']}; real audio only {na['real_audio_only']['fp']['k']}/{na['real_audio_only']['fp']['n']}, "
              f"destructive {na['real_audio_only']['destructive']['k']}. Spoken W3 negatives by category: {json.dumps(na['spoken_w3_negatives_by_category'])}"]
        if mr["experiment_x1_padded_segments"]:
            x = mr["experiment_x1_padded_segments"]
            L += ["", f"Experiment X1 (segments padded 0.3 s): dictation clean WER {fmt(x['dictation_clean_wer'], True)}, ratio {x['ratio']['ratio']}; "
                  f"commands clean {fmt(x['commands_clean_accuracy'], True)}; negative-audio false actions {x['negative_audio']['fp']['k']}, destructive {x['negative_audio']['destructive']['k']}"]
    L += ["", "## Activation-gate experiment (non-executing; wake mode only)", "", "| Model | False resolutions | Destructive | Wake detected | Blocked in wake mode | Destructive blocked |", "|---|---|---|---|---|---|"]
    for m, g in r["activation_gate_experiment"].items():
        L.append(f"| {m} | {g['actionable_false_resolutions']} | {g['destructive']} | {g['wake_detected_in']} | {g['would_be_blocked_in_wake_mode']} | {g['destructive_would_be_blocked']} |")
    L += ["", "Hold-to-talk has no wake gate; voice verification is not measured."]
    L += ["", "## Latency, memory, CPU", "", "| Model / threads | Total warm median / p90 (ms) | Upper bound | Measured hang-over median | Pure decode median | Queue | Cold first item | Hold-to-talk release→final median | Load (s) | Active RSS worst (MB) | Loaded idle RSS (MB) | Load transient (MB) | Footprint max (MB) | Active CPU % one core |",
          "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"]
    for k, p in r["perf"].items():
        f = p["total_ms_warm"]
        g = lambda x: (x or {}).get("median")
        L.append(f"| {k} | {fmt(f['median'])} / {fmt(f['p90'])} | {fmt(f['median_upper95_one_sided'])} | {fmt(g(p['measured_vad_hangover_ms']))} | {fmt(g(p['pure_decode_ms']))} | "
                 f"{fmt(g(p['queue_ms']))} | {fmt(g(p['cold_total_ms_first_item']))} | {fmt(g(p['hold_to_talk_release_to_final_ms']))} | {fmt(g(p['model_load_s']))} | "
                 f"{p['active_rss_tree_peak_worst_mb']} | {max(m['rss_tree_peak_mb'] for m in p['memory_mb_per_run']['loaded_idle'])} | "
                 f"{max([x for x in p['load_transient_rss_tree_peak_mb_per_run'] if x] or [0])} | {max([x for x in p['macos_lifetime_max_phys_footprint_mb_per_run'] if x] or [0])} | "
                 f"{', '.join(fmt(x) for x in p['active_cpu_pct_one_core_per_run'])} |")
    Path(path).write_text("\n".join(L) + "\n")


if __name__ == "__main__":
    main()
