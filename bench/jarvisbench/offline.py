"""W5 focused retest (R1): offline (non-streaming) recognisers behind the frozen Silero VAD.

Pre-registered in bench/METHOD.md, section R1. Engines are built exactly as the W4 addendum
compatibility harness builds them (tools/compat_py.py build_offline, which matches the C
API's effective configuration); only num_threads and debug may change.

Procedures:
- segment(): the frozen Silero VAD over a whole recording in 512-sample windows, then a
  flush. The segments (sample offsets) are computed ONCE per recording, saved, and reused
  by every recogniser (fairness rule).
- decode_segments(): each saved segment decoded on its own, texts joined in chronological
  order with single spaces.
- paced_vad_pipeline(): real time, 100 ms chunks into the VAD; when the VAD emits a segment
  it is decoded immediately. Records VAD hang-over (speech end -> segment emitted), queue
  (emitted -> decoder start), pure decode, and the total speech end -> final text.
- hold_to_talk_offline(): real time up to the end of speech (release); then the whole
  buffered utterance is decoded. Records release -> final text.
"""
import copy
import sys
import time
from pathlib import Path

import numpy as np

from .audio import SR
from .pipeline import CHUNK, PREROLL_S, _sleep_until, with_preroll

BENCH = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(BENCH / "tools"))

from compat_py import build_offline as _compat_build_offline  # noqa: E402

from . import engines  # noqa: E402


def build_offline(cfg, threads):
    c = copy.deepcopy(cfg)
    c["runtime"]["num_threads"] = threads
    c["runtime"]["debug"] = 0
    for spec in c["files"].values():
        spec["path"] = str(BENCH / spec["path"])
    return _compat_build_offline(c)


def check_effective_config(name):
    """R1 engine config == the C side's effective config from the canonical comparison."""
    import json

    res = BENCH.parent / "spikes" / "sherpa-capi" / "results" / "compare-canonical-runtime.json"
    c_side = json.loads(res.read_text())[name]["effective_config"]
    mine = str(build_offline(engines.load_config(name), 1).config)
    return [engines._canon(mine)] == [engines._canon(x) for x in c_side]


def segment(vad, x, window):
    """Frozen VAD over the whole recording -> list of (start_sample, end_sample)."""
    segs = []

    def drain():
        while not vad.empty():
            f = vad.front
            segs.append((int(f.start), int(f.start) + len(f.samples)))
            vad.pop()

    for i in range(0, len(x) - window + 1, window):
        vad.accept_waveform(x[i : i + window])
        drain()
    vad.flush()
    drain()
    vad.reset()
    return segs


def decode_one(rec, samples):
    s = rec.create_stream()
    s.accept_waveform(SR, samples)
    rec.decode_stream(s)
    return s.result.text.strip()


def decode_segments(rec, x, segs):
    t0 = time.perf_counter()
    texts = [decode_one(rec, x[a:b]) for a, b in segs]
    texts = [t for t in texts if t]
    return " ".join(texts), time.perf_counter() - t0, texts


def paced_vad_pipeline(rec, vad, x, speech_end_s, tail_silence_s=1.0):
    """Real time through the VAD; each emitted segment decoded at once. Latencies in ms,
    measured against the end of speech of the last segment that ends at or before it."""
    y = np.concatenate([with_preroll(x), np.zeros(int(tail_silence_s * SR), np.float32)])
    t0 = time.monotonic()
    speech_end = t0 + PREROLL_S + speech_end_s
    events, texts = [], []
    for i in range(0, len(y), CHUNK):
        part = y[i : i + CHUNK]
        _sleep_until(t0 + (i + len(part)) / SR)
        vad.accept_waveform(part)
        while not vad.empty():
            emitted = time.monotonic()
            f = vad.front
            samples = np.asarray(f.samples, dtype=np.float32)
            vad.pop()
            d0 = time.monotonic()
            text = decode_one(rec, samples)
            d1 = time.monotonic()
            if text:
                texts.append(text)
            events.append({"emitted": emitted, "dec_start": d0, "dec_end": d1})
    vad.reset()
    if not events:
        return {"text": "", "segments": 0, "vad_hangover_ms": None, "queue_ms": None, "decode_ms": None,
                "total_ms": None}
    last = events[-1]
    return {"text": " ".join(texts), "segments": len(events),
            "vad_hangover_ms": round((last["emitted"] - speech_end) * 1000, 1),
            "queue_ms": round((last["dec_start"] - last["emitted"]) * 1000, 2),
            "decode_ms": round((last["dec_end"] - last["dec_start"]) * 1000, 1),
            "total_ms": round((last["dec_end"] - speech_end) * 1000, 1)}


def hold_to_talk_offline(rec, x, speech_end_s):
    """Real time until release at the end of speech; then decode the buffered utterance."""
    end = int(np.ceil(speech_end_s * SR))
    y = with_preroll(x[:end])
    t0 = time.monotonic()
    for i in range(0, len(y), CHUNK):
        _sleep_until(t0 + (i + min(CHUNK, len(y) - i)) / SR)
    release = t0 + len(y) / SR
    d0 = time.monotonic()
    text = decode_one(rec, y)
    d1 = time.monotonic()
    return {"text": text, "decode_ms": round((d1 - d0) * 1000, 1), "release_to_final_ms": round((d1 - release) * 1000, 1)}
