#!/usr/bin/env python3
"""Build the W5 evaluation sets and the manifest from the fetched sources.

    python datasets/build.py            # after datasets/fetch.py; re-runnable, deterministic

Writes (all audio local and git-ignored):
  audio/w5/...                 prepared 16 kHz mono 16-bit WAV
  audio/w5/refs.jsonl          reference texts for every item (third-party texts stay local)
  manifest.csv                 committed: ids, hashes, durations, categories, and reference
                               text only for our own synthetic items
  datasets/commands-spoken-v1.json, datasets/wake-positives-v1.json   committed prompt lists

Selection rules are frozen in bench/METHOD.md ("Datasets"). Nothing here looks at any
model output.
"""
import csv
import hashlib
import json
import random
import subprocess
import sys
import tempfile
from collections import defaultdict
from pathlib import Path

import numpy as np

BENCH = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(BENCH))
from jarvisbench import engines  # noqa: E402
from jarvisbench.audio import SR, read_wav, scale_to_dbfs, mix_at_snr  # noqa: E402
from jarvisbench.audio import write_wav_atomic as write_wav  # noqa: E402
from jarvisbench.textnorm import normalize  # noqa: E402

FIXTURES = BENCH.parent / "core" / "jarvis-core" / "tests" / "fixtures" / "v1"
RAW = BENCH / "audio" / "raw"
OUT = BENCH / "audio" / "w5"
HERE = Path(__file__).resolve().parent
SEED = 20261130

VOICES_IN = ["Aman", "Rishi", "Tara"]  # macOS en_IN voices
VOICES_OTHER = ["Samantha", "Daniel", "Karen", "Moira", "Tessa"]  # en_US, en_GB, en_AU, en_IE, en_ZA
NOISE_SNR_DB = 10  # the "noisy" category: DEMAND cafeteria (PCAFETER ch01) at 10 dB SNR
GAP_S = 0.5  # silence between utterances inside a dictation session
SESSION_MAX_S = 60.0
EDACC_CAP_S = 360.0  # per EdAcc speaker
SVARAH_CAP_S = 30.0  # per Svarah speaker (first utterances in corpus order until >= 30 s)
MIN_WORDS = 3  # dictation utterances need >= 3 normalised reference words
# EdAcc marks segments that must not be scored, and tags overlapping or non-speech audio.
LIBRI_ASR_N = 1000  # LibriSpeech utterances also decoded by ASR (all are used for keyword spotting)
UNSCORABLE = ("IGNORE_TIME_SEGMENT_IN_SCORING", "<OVERLAP>", "<DTMF>", "<NO-SPEECH>")


def scorable(text):
    return not any(tag in text for tag in UNSCORABLE)

# Written-only command variants: misspellings test the router's fuzzy matching and
# can't be carried by a voice; symbol-dependent payloads can't be spoken unambiguously.
EXCLUDED_COMMANDS = {
    "open spotfy": "misspelling (text-only fuzzy test)",
    "open notio": "misspelling (text-only fuzzy test)",
    "launch obsidan": "misspelling (text-only fuzzy test)",
    "switch to firfox": "misspelling (text-only fuzzy test)",
    "start study mod": "misspelling (text-only fuzzy test)",
    "search google for C++ & Rust": "symbols can't be spoken unambiguously",
    "search google for a/b testing #tips": "symbols can't be spoken unambiguously",
    "type 'quoted text'": "the payload is defined by its quote marks",
}

WAKE_SENTENCES = [
    "Hey Jarvis.", "Hey Jarvis, open Spotify.", "Hey Jarvis, set the volume to fifty.",
    "Hey Jarvis, search Google for Python tutorials.", "Hey Jarvis, start study mode.",
    "Hey Jarvis, type hello world.", "Hey Jarvis, switch to Chrome.", "Hey Jarvis, open my downloads.",
    "Hey Jarvis, volume up.", "So, hey Jarvis, open Notion.", "Okay, hey Jarvis, launch Chrome.",
    "Hey Jarvis, please open Slack.", "Hey Jarvis, quit Zoom.", "Hey Jarvis, what's on my calendar?",
    "Hey Jarvis, take a note.",
]


def sid(text):
    return hashlib.sha256(text.encode()).hexdigest()[:10]


def kws_split(item_id):
    return "dev" if int(hashlib.sha256(item_id.encode()).hexdigest()[:8], 16) % 2 == 0 else "test"


def say(text, voice, path):
    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as f:
        f.write(text)
    try:
        subprocess.run(["say", "-v", voice, "--file-format=WAVE", "--data-format=LEI16@16000",
                        "-o", str(path), "-f", f.name], check=True)
    finally:
        Path(f.name).unlink()
    read_wav(path)  # format check


def spoken_commands():
    cases = json.loads((FIXTURES / "commands.json").read_text())["cases"]
    seen, keep, dropped = set(), [], []
    for i, c in enumerate(cases):
        key = " ".join("".join(ch for ch in c["text"].lower() if ch.isalnum() or ch.isspace()).split())
        if c["text"] in EXCLUDED_COMMANDS:
            dropped.append({"case": i, "text": c["text"], "reason": EXCLUDED_COMMANDS[c["text"]]})
        elif key in seen:
            dropped.append({"case": i, "text": c["text"], "reason": "same words as an earlier case (case/punctuation variant)"})
        else:
            seen.add(key)
            keep.append({"id": f"cmd{len(keep):03d}", "case": i, "text": c["text"], "action": c["action"]})
    doc = {"catalogue_version": 1, "source": "core/jarvis-core/tests/fixtures/v1/commands.json",
           "rule": "every positive case, minus written-only variants and same-words duplicates",
           "voices": {"en_IN": VOICES_IN, "other": VOICES_OTHER}, "commands": keep, "excluded": dropped}
    (HERE / "commands-spoken-v1.json").write_text(json.dumps(doc, indent=1, ensure_ascii=False) + "\n")
    return keep


def not_command_texts():
    cats = json.loads((FIXTURES / "not_commands.json").read_text())["categories"]
    return [(cat, t) for cat, texts in cats.items() for t in texts if any(ch.isalpha() for ch in t)]


class Manifest:
    COLS = ["id", "set", "source", "licence", "path", "sha256", "duration_s", "speaker", "accent_group",
            "channel", "noise", "voice", "ref_text", "ref_sha256", "expected_action", "expect_wake",
            "kws_split", "latency", "speech_start_s", "speech_end_s", "category", "asr"]

    def __init__(self):
        self.rows, self.refs = [], {}

    def add(self, path, sha, ref="", synthetic=False, **kw):
        x = read_wav(path)
        row = {c: "" for c in self.COLS}
        row.update(kw)
        row.setdefault("asr", "1")
        if not row["asr"]:
            row["asr"] = "1"
        row.update({"path": str(Path(path).relative_to(BENCH)), "sha256": sha,
                    "duration_s": f"{len(x) / SR:.3f}", "ref_sha256": sid(ref) if ref else "",
                    "ref_text": ref if synthetic else "", "kws_split": kws_split(kw["id"])})
        self.rows.append(row)
        self.refs[kw["id"]] = ref
        return x


def synth_set(m, name, items, voices, cafe, noisy=True, **common):
    """items: list of (item_id, text, extra) -> clean + 10 dB cafe variants per voice."""
    d = OUT / name
    d.mkdir(parents=True, exist_ok=True)
    for item_id, text, extra in items:
        for v in voices:
            clean_id = f"{name}-{item_id}-{v.lower()}-clean"
            p = d / f"{clean_id}.wav"
            if not p.exists():
                say(text, v, p)
            sha = hashlib.sha256(p.read_bytes()).hexdigest()
            group = "synthetic en_IN" if v in VOICES_IN else "synthetic other English"
            x = m.add(p, sha, text, synthetic=True, id=clean_id, set=name, source="macOS say", licence="own",
                      voice=v, accent_group=group, channel="synthetic (TTS)", noise="clean", **extra, **common)
            if noisy:
                nid = f"{name}-{item_id}-{v.lower()}-cafe{NOISE_SNR_DB}"
                q = d / f"{nid}.wav"
                off = int(hashlib.sha256(nid.encode()).hexdigest()[:8], 16)
                sha2 = write_wav(q, mix_at_snr(x, cafe, NOISE_SNR_DB, off))
                m.add(q, sha2, text, synthetic=True, id=nid, set=name, source="macOS say + DEMAND PCAFETER",
                      licence="own + CC BY 4.0", voice=v, accent_group=group, channel="synthetic (TTS)",
                      noise=f"cafe {NOISE_SNR_DB} dB SNR", **extra, **common)


def load_meta(name):
    p = RAW / name / "meta.jsonl"
    return [json.loads(line) for line in p.open()] if p.exists() else []


def svarah_speaker(r):
    key = "|".join(str(r.get(k, "")) for k in ("gender", "age-group", "primary_language", "native_place_state",
                                                "native_place_district", "highest_qualification", "job_category",
                                                "occupation_domain"))
    return "svarah-" + hashlib.sha256(key.encode()).hexdigest()[:8]


def real_speech(m, cafe):
    """EdAcc (Indian-English rows as real utterances; other rows as negative conversation) + Svarah."""
    real = []  # (row, speaker, accent_group, channel, source, licence)
    for r in load_meta("edacc"):
        if r["accent"] == "Indian English" and scorable(r["text"]):
            real.append((r, r["speaker"], f"EdAcc (L1 {r['l1']})", "video call (EdAcc)", "EdAcc", "CC BY-SA 4.0"))
        else:
            m.add(BENCH / r["wav"], r["sha256"], r["text"], id=r["id"], set="neg_speech", source="EdAcc",
                  licence="CC BY-SA 4.0", speaker=r["speaker"], accent_group=r["accent"],
                  channel="video call (EdAcc)", noise="clean", expect_wake="0",
                  category="conversation" if r["accent"] != "Indian English" else "conversation (unscored segment)")
    for r in load_meta("svarah"):
        real.append((r, svarah_speaker(r), r.get("primary_language") or "unknown", "Svarah recording", "Svarah",
                     "CC BY 4.0"))
    by_speaker = defaultdict(list)
    for r, spk, acc, ch, src, lic in real:
        m.add(BENCH / r["wav"], r["sha256"], r["text"], id=r["id"], set="real_utt", source=src, licence=lic,
              speaker=spk, accent_group=acc, channel=ch, noise="clean", expect_wake="0", category="real speech",
              asr="1" if src == "EdAcc" else "0")
        by_speaker[(src, spk)].append((r, acc, ch, lic))
    # Dictation sessions: per speaker, utterances in corpus order (>= MIN_WORDS words) until the cap.
    d = OUT / "dictation"
    d.mkdir(parents=True, exist_ok=True)
    for (src, spk), rows in sorted(by_speaker.items()):
        cap = EDACC_CAP_S if src == "EdAcc" else SVARAH_CAP_S
        chosen, total = [], 0.0
        for r, acc, ch, lic in sorted(rows, key=lambda t: t[0]["id"]):
            if total >= cap:
                break
            if len(normalize(r["text"]).split()) < MIN_WORDS:
                continue
            x = read_wav(BENCH / r["wav"])
            chosen.append((x, r["text"], acc, ch, lic))
            total += len(x) / SR
        sessions, cur, dur = [], [], 0.0
        for item in chosen:
            n = len(item[0]) / SR
            if cur and dur + n > SESSION_MAX_S:
                sessions.append(cur)
                cur, dur = [], 0.0
            cur.append(item)
            dur += n + GAP_S
        if cur:
            sessions.append(cur)
        for k, sess in enumerate(sessions):
            gap = np.zeros(int(GAP_S * SR), np.float32)
            audio = np.concatenate([p for x in sess for p in (x[0], gap)][:-1])
            ref = " ".join(x[1] for x in sess)
            acc, ch, lic = sess[0][2], sess[0][3], sess[0][4]
            sid_ = f"dict-{spk}-{k:02d}"
            p = d / f"{sid_}-clean.wav"
            sha = write_wav(p, audio)
            m.add(p, sha, ref, id=f"{sid_}-clean", set="dictation", source=src, licence=lic, speaker=spk,
                  accent_group=acc, channel=ch, noise="clean", expect_wake="0", category="dictation session")
            q = d / f"{sid_}-cafe{NOISE_SNR_DB}.wav"
            off = int(hashlib.sha256(sid_.encode()).hexdigest()[:8], 16)
            sha2 = write_wav(q, mix_at_snr(audio, cafe, NOISE_SNR_DB, off))
            m.add(q, sha2, ref, id=f"{sid_}-cafe{NOISE_SNR_DB}", set="dictation", source=src + " + DEMAND",
                  licence=lic + " + CC BY 4.0", speaker=spk, accent_group=acc, channel=ch,
                  noise=f"cafe {NOISE_SNR_DB} dB SNR", expect_wake="0", category="dictation session")


def negatives(m):
    libri = sorted((RAW / "librispeech" / "LibriSpeech" / "dev-clean").rglob("*.flac"))
    d = OUT / "librispeech"
    d.mkdir(parents=True, exist_ok=True)
    from jarvisbench.audio import load_any

    texts = {}
    for t in (RAW / "librispeech" / "LibriSpeech" / "dev-clean").rglob("*.trans.txt"):
        for line in t.read_text().splitlines():
            k, _, v = line.partition(" ")
            texts[k] = v
    asr_subset = set(random.Random(SEED).sample([f.stem for f in libri], min(LIBRI_ASR_N, len(libri))))
    for f in libri:
        p = d / (f.stem + ".wav")
        sha = write_wav(p, load_any(f)) if not p.exists() else hashlib.sha256(p.read_bytes()).hexdigest()
        m.add(p, sha, texts.get(f.stem, ""), id=f"libri-{f.stem}", set="neg_speech", source="LibriSpeech dev-clean",
              licence="CC BY 4.0", speaker=f"libri-{f.stem.split('-')[0]}", accent_group="LibriSpeech (read)",
              channel="audiobook", noise="clean", expect_wake="0", category="read speech",
              asr="1" if f.stem in asr_subset else "0")
    for env in ("PCAFETER", "OOFFICE", "DKITCHEN", "DLIVING", "OMEETING"):
        p = RAW / "demand" / f"{env}_ch01.wav"
        m.add(p, hashlib.sha256(p.read_bytes()).hexdigest(), "", id=f"demand-{env}", set="neg_noise", source="DEMAND",
              licence="CC BY 4.0", channel="room noise", noise=env, expect_wake="0", category="noise")


def speech_bounds(vad_cfg, x):
    vad = engines.build_vad(vad_cfg, 1)
    win = vad_cfg["vad"]["window_size"]
    segs = []
    for i in range(0, len(x) - win + 1, win):
        vad.accept_waveform(x[i : i + win])
        while not vad.empty():
            segs.append((vad.front.start, vad.front.start + len(vad.front.samples)))
            vad.pop()
    vad.flush()
    while not vad.empty():
        segs.append((vad.front.start, vad.front.start + len(vad.front.samples)))
        vad.pop()
    return (segs[0][0] / SR, segs[-1][1] / SR) if segs else (None, None)


def latency_set(m):
    """40 clean synthetic commands (round-robin over voices) + 20 real EdAcc Indian utterances (2-8 s)."""
    rng = random.Random(SEED)
    vad_cfg = engines.load_config("silero-vad")
    cmds = [r for r in m.rows if r["set"] == "commands" and r["noise"] == "clean"]
    real = [r for r in m.rows if r["set"] == "real_utt" and r["source"] == "EdAcc"
            and 2.0 <= float(r["duration_s"]) <= 8.0 and len(normalize(m.refs[r["id"]]).split()) >= MIN_WORDS]
    picked = rng.sample(cmds, min(40, len(cmds))) + rng.sample(real, min(20, len(real)))
    for r in picked:
        s, e = speech_bounds(vad_cfg, read_wav(BENCH / r["path"]))
        if s is None:
            continue
        r.update({"latency": "1", "speech_start_s": f"{s:.3f}", "speech_end_s": f"{e:.3f}"})


def idle_mix(m):
    """30 min: 3 x [5 min mic noise floor, 3 min room noise, 2 min background speech] = 50/30/20 %."""
    rng = np.random.default_rng(SEED)
    d = OUT / "idle"
    d.mkdir(parents=True, exist_ok=True)
    noise_envs = ["PCAFETER", "OOFFICE", "DKITCHEN"]
    noise = {e: read_wav(RAW / "demand" / f"{e}_ch01.wav") for e in noise_envs}
    libri = [r for r in m.rows if r["source"] == "LibriSpeech dev-clean"]
    conv = [r for r in m.rows if r["set"] == "neg_speech" and r["source"] == "EdAcc"]
    parts, timeline, t = [], [], 0.0

    def add(x, scenario):
        nonlocal t
        parts.append(x.astype(np.float32))
        timeline.append({"start_s": round(t, 3), "end_s": round(t + len(x) / SR, 3), "scenario": scenario})
        t += len(x) / SR

    def speech(rows, seconds, offset):
        out, k = [], offset
        while sum(len(o) for o in out) < seconds * SR:
            out.append(read_wav(BENCH / rows[k % len(rows)]["path"]))
            k += 1
        return np.concatenate(out)[: int(seconds * SR)]

    for cycle in range(3):
        floor = (rng.standard_normal(300 * SR) * (10 ** (-60 / 20))).astype(np.float32)
        add(floor, "silence")
        add(np.concatenate([scale_to_dbfs(noise[e][cycle * 60 * SR : (cycle + 1) * 60 * SR], -35) for e in noise_envs]),
            "noise")
        add(np.concatenate([scale_to_dbfs(speech(libri, 60, cycle * 40), -30),
                            scale_to_dbfs(speech(conv, 60, cycle * 40), -30)]), "background speech")
    p = d / "idle-mix-30min.wav"
    sha = write_wav(p, np.concatenate(parts))
    (d / "idle-mix-30min.timeline.json").write_text(json.dumps(timeline, indent=1))
    m.add(p, sha, "", id="idle-mix-30min", set="idle_mix", source="generated + DEMAND + LibriSpeech + EdAcc",
          licence="own + CC BY 4.0 + CC BY-SA 4.0", noise="mix", expect_wake="0", category="idle mix")


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    cafe = read_wav(RAW / "demand" / "PCAFETER_ch01.wav")
    m = Manifest()
    cmds = spoken_commands()
    synth_set(m, "commands", [(c["id"], c["text"], {"expected_action": json.dumps(c["action"], sort_keys=True),
                                                    "expect_wake": "0", "category": "command"}) for c in cmds],
              VOICES_IN + VOICES_OTHER, cafe)
    wake = [{"id": f"wake{i:02d}", "text": t} for i, t in enumerate(WAKE_SENTENCES)]
    (HERE / "wake-positives-v1.json").write_text(json.dumps({"voices": VOICES_IN + VOICES_OTHER, "sentences": wake},
                                                            indent=1) + "\n")
    synth_set(m, "wake_pos", [(w["id"], w["text"], {"expect_wake": "1", "category": "wake phrase"}) for w in wake],
              VOICES_IN + VOICES_OTHER, cafe)
    negs = not_command_texts()
    synth_set(m, "neg_text_spoken", [(f"neg{i:03d}", t, {"expect_wake": "0", "category": cat})
                                     for i, (cat, t) in enumerate(negs)], VOICES_IN, cafe, noisy=False)
    real_speech(m, cafe)
    negatives(m)
    latency_set(m)
    idle_mix(m)
    with open(BENCH / "manifest.csv", "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=Manifest.COLS)
        w.writeheader()
        w.writerows(m.rows)
    with open(OUT / "refs.jsonl", "w") as f:
        for k, v in m.refs.items():
            f.write(json.dumps({"id": k, "ref": v}, ensure_ascii=False) + "\n")
    counts = defaultdict(lambda: [0, 0.0])
    for r in m.rows:
        counts[r["set"]][0] += 1
        counts[r["set"]][1] += float(r["duration_s"])
    for k, (n, s) in sorted(counts.items()):
        print(f"{k:16s} {n:6d} items {s / 3600:7.2f} h")


if __name__ == "__main__":
    main()
