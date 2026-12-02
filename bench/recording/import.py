#!/usr/bin/env python3
"""Import consented real-speaker recordings into the W5 manifest (see recording/README.md).

    python recording/import.py RECORDINGS_DIR SPEAKERS_CSV

Files must be named <speaker>_<mic>_<promptid>.wav (e.g. S03_laptop_cmd017.wav).
Converts each one to 16 kHz mono 16-bit WAV in audio/w5/recorded/ and appends
source=recorded rows to manifest.csv (sets `commands` / `wake_pos`), with the
prompt's reference text kept in audio/w5/refs.jsonl like every other item.
"""
import csv
import hashlib
import json
import re
import sys
from pathlib import Path

BENCH = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(BENCH))
sys.path.insert(0, str(BENCH / "datasets"))
from build import Manifest, kws_split  # noqa: E402

from jarvisbench.audio import load_any, write_wav  # noqa: E402

NAME = re.compile(r"^(S\d{2,3})_(laptop|headset|phone)_((?:cmd|wake)\d+)\.wav$", re.I)


def main():
    src, speakers_csv = Path(sys.argv[1]), Path(sys.argv[2])
    accents = {r["speaker"]: r["accent_group"] for r in csv.DictReader(open(speakers_csv))}
    cmds = {c["id"]: c for c in json.loads((BENCH / "datasets" / "commands-spoken-v1.json").read_text())["commands"]}
    wakes = {w["id"]: w for w in json.loads((BENCH / "datasets" / "wake-positives-v1.json").read_text())["sentences"]}
    out = BENCH / "audio" / "w5" / "recorded"
    out.mkdir(parents=True, exist_ok=True)
    manifest = BENCH / "manifest.csv"
    existing = {r["id"] for r in csv.DictReader(open(manifest))}
    rows, refs, bad = [], [], []
    for f in sorted(src.glob("*.wav")):
        m = NAME.match(f.name)
        if not m or m.group(1) not in accents or m.group(3).lower() not in {**cmds, **wakes}:
            bad.append(f.name)
            continue
        spk, mic, pid = m.group(1).upper(), m.group(2).lower(), m.group(3).lower()
        item_id = f"rec-{spk}-{mic}-{pid}"
        if item_id in existing:
            continue
        p = out / f"{item_id}.wav"
        x = load_any(f)
        sha = write_wav(p, x)
        is_cmd = pid in cmds
        text = cmds[pid]["text"] if is_cmd else wakes[pid]["text"]
        row = {c: "" for c in Manifest.COLS}
        row.update({"id": item_id, "set": "commands" if is_cmd else "wake_pos", "source": "recorded",
                    "licence": "consented, local only", "path": str(p.relative_to(BENCH)), "sha256": sha,
                    "duration_s": f"{len(x) / 16000:.3f}", "speaker": spk, "accent_group": accents[spk],
                    "channel": f"{mic} mic", "noise": "clean", "voice": "", "ref_text": "",
                    "ref_sha256": hashlib.sha256(text.encode()).hexdigest()[:10],
                    "expected_action": json.dumps(cmds[pid]["action"], sort_keys=True) if is_cmd else "",
                    "expect_wake": "0" if is_cmd else "1", "kws_split": kws_split(item_id),
                    "category": "command" if is_cmd else "wake phrase"})
        rows.append(row)
        refs.append({"id": item_id, "ref": text})
    with open(manifest, "a", newline="") as fh:
        csv.DictWriter(fh, fieldnames=Manifest.COLS).writerows(rows)
    with open(BENCH / "audio" / "w5" / "refs.jsonl", "a") as fh:
        for r in refs:
            fh.write(json.dumps(r, ensure_ascii=False) + "\n")
    print(f"imported {len(rows)} recordings; skipped (bad name/speaker/prompt): {bad}")


if __name__ == "__main__":
    main()
