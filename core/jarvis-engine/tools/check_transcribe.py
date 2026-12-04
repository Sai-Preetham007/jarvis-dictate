#!/usr/bin/env python3
"""Checks the JSON printed by `jarvis-transcribe` for the Parakeet sample clip 0.wav
(CI smoke test): right engine version, the expected words, timings and peak memory."""
import json
import sys

out = json.load(open(sys.argv[1], encoding="utf-8"))
text = out["text"].lower()
problems = []
if out["engine"]["sherpa_onnx_version"] != "2.0.3":
    problems.append(f"engine version {out['engine']['sherpa_onnx_version']}")
for phrase in ("wish to see it anymore", "very like the old portrait"):
    if phrase not in text:
        problems.append(f"missing '{phrase}'")
if not out["segments"] or any(s["decode_ms"] <= 0 for s in out["segments"]):
    problems.append("no segments or no decode timings")
if not out["peak_working_set_bytes"] or out["peak_working_set_bytes"] < 50_000_000:
    problems.append(f"peak memory {out['peak_working_set_bytes']}")

print(f"text: {out['text']}")
print(f"segments: {len(out['segments'])}, threads: {out['engine']['threads']}, "
      f"sherpa-onnx {out['engine']['sherpa_onnx_version']} ({out['engine']['git_sha1']})")
print(f"decode: {out['timing_ms']['decode_total']:.0f} ms for {out['audio']['seconds']:.2f} s of audio, "
      f"model load {out['timing_ms']['model_load']:.0f} ms")
print(f"peak working set: {out['peak_working_set_bytes'] / 1e6:.0f} MB")
if problems:
    sys.exit("FAILED: " + "; ".join(problems))
print("OK")
