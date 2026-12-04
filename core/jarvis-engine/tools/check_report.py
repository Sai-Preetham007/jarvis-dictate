#!/usr/bin/env python3
"""Checks a report.txt written by `jarvis-transcribe --report` (the CI run of the check kit)."""
import json
import sys

text = open(sys.argv[1], encoding="utf-8").read()
head, _, body = text.partition("--- JSON")
report = json.loads(body.split("\n", 1)[1])
problems = []
configs = report["configs"]
if len(configs) != 4:
    problems.append(f"{len(configs)} configs, expected 4 (2 engines x 2 thread counts)")
for c in configs:
    tag = f"{c['engine']} x{c['threads']}"
    if "error" in c:
        problems.append(f"{tag}: {c['error']}")
        continue
    if len(c["clips"]) != 20 or any(not x["text"] for x in c["clips"]):
        problems.append(f"{tag}: missing transcripts")
    if len(c["runs"]) != 3:
        problems.append(f"{tag}: {len(c['runs'])} runs")
    if not c["peak_working_set_bytes"] or not c["segment_decode_ms"]["count"]:
        problems.append(f"{tag}: no memory or timing figures")
    if len(c["live_preview"]["lengths"]) != 4 or c["live_preview"]["simulation"]["cpu_percent_of_one_core"] is None:
        problems.append(f"{tag}: no live-preview figures")
sysinfo = report["system"]
for key in ("os", "cpu_model", "ram_bytes", "cpu_features"):
    if not sysinfo.get(key):
        problems.append(f"system.{key} missing")
for heading in ("SPEED AND MEMORY", "LIVE PREVIEW COST", "TRANSCRIPTS"):
    if heading not in head:
        problems.append(f"no '{heading}' section")
print(head.split("SPEED AND MEMORY")[0].strip())
print()
print("SPEED AND MEMORY" + head.split("SPEED AND MEMORY")[1].split("TRANSCRIPTS")[0].rstrip())
if problems:
    sys.exit("FAILED: " + "; ".join(problems))
print("\nOK: 4 configurations, 20 clips each, system info present")
