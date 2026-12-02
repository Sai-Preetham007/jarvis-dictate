"""Decode procedures shared by every W5 mode (frozen in bench/METHOD.md, "Procedures").

Streaming ASR, per utterance: 0.5 s pre-roll of silence, then the clip in 100 ms
chunks, decoding whenever the engine is ready; on an endpoint the segment text is
kept and the stream reset; at the end 800 ms tail padding, input finished, final
decode. Text = the kept segments + the final text, joined by spaces. This is the W4
procedure plus the pre-roll.

Wake pipeline (deployed design): Silero VAD on every chunk; keyword spotting runs
only while the VAD reports speech, starting with the last 0.5 s of audio (pre-roll
ring) and ending with 800 ms tail padding when the VAD reports the end of speech.
"""
import time
from collections import deque

import numpy as np

from .audio import SR

CHUNK = SR // 10  # 100 ms
PREROLL_S = 0.5
TAIL_S = 0.8
ZEROS_TAIL = np.zeros(int(TAIL_S * SR), np.float32)


def with_preroll(x, preroll_s=PREROLL_S):
    return np.concatenate([np.zeros(int(preroll_s * SR), np.float32), x])


def decode_fast(rec, x, preroll_s=PREROLL_S):
    """Accuracy mode: as fast as possible. Returns (text, compute seconds, segment texts)."""
    t0 = time.perf_counter()
    s = rec.create_stream()
    y = with_preroll(x, preroll_s)
    segs = []
    for i in range(0, len(y), CHUNK):
        s.accept_waveform(SR, y[i : i + CHUNK])
        while rec.is_ready(s):
            rec.decode_stream(s)
        if rec.is_endpoint(s):
            t = rec.get_result(s)
            if t.strip():
                segs.append(t.strip())
            rec.reset(s)
    s.accept_waveform(SR, ZEROS_TAIL)
    s.input_finished()
    while rec.is_ready(s):
        rec.decode_stream(s)
    t = rec.get_result(s)
    if t.strip():
        segs.append(t.strip())
    return " ".join(segs), time.perf_counter() - t0, segs


def _sleep_until(deadline):
    while True:
        d = deadline - time.monotonic()
        if d <= 0:
            return
        time.sleep(min(d, 0.05))


def hold_to_talk(rec, x, speech_start_s, speech_end_s):
    """Real-time pace. The hotkey is released at the end of speech (VAD end of the clip).

    Returns dict with: first_partial_ms (from speech start), finalize_ms (release -> final
    text), backlog_ms (how far decoding lagged real time at release), text.
    """
    end = int(np.ceil(speech_end_s * SR))
    y = with_preroll(x[:end])
    s = rec.create_stream()
    segs, first_partial = [], None
    t0 = time.monotonic()
    onset = t0 + PREROLL_S + speech_start_s
    for i in range(0, len(y), CHUNK):
        part = y[i : i + CHUNK]
        _sleep_until(t0 + (i + len(part)) / SR)  # the chunk has been "captured"
        s.accept_waveform(SR, part)
        while rec.is_ready(s):
            rec.decode_stream(s)
        if first_partial is None and rec.get_result(s).strip():
            first_partial = max(0.0, time.monotonic() - onset)
        if rec.is_endpoint(s):
            t = rec.get_result(s)
            if t.strip():
                segs.append(t.strip())
            rec.reset(s)
    release = t0 + len(y) / SR
    backlog = max(0.0, time.monotonic() - release)
    s.accept_waveform(SR, ZEROS_TAIL)
    s.input_finished()
    while rec.is_ready(s):
        rec.decode_stream(s)
    t = rec.get_result(s)
    final_at = time.monotonic()
    if t.strip():
        segs.append(t.strip())
    return {"first_partial_ms": None if first_partial is None else round(first_partial * 1000, 1),
            "finalize_ms": round((final_at - release) * 1000, 1), "backlog_ms": round(backlog * 1000, 1),
            "text": " ".join(segs)}


def endpoint_latency(rec, x, speech_end_s, max_silence_s=3.0):
    """Wake/command mode: no release; real-time silence after the clip until the endpoint fires.

    Returns ms from the end of speech to the endpoint decision (None if it never fired).
    """
    y = np.concatenate([with_preroll(x), np.zeros(int(max_silence_s * SR), np.float32)])
    s = rec.create_stream()
    t0 = time.monotonic()
    speech_end = t0 + PREROLL_S + speech_end_s
    for i in range(0, len(y), CHUNK):
        part = y[i : i + CHUNK]
        _sleep_until(t0 + (i + len(part)) / SR)
        s.accept_waveform(SR, part)
        while rec.is_ready(s):
            rec.decode_stream(s)
        if rec.is_endpoint(s):
            at = time.monotonic()
            if at >= speech_end and rec.get_result(s).strip():
                return round((at - speech_end) * 1000, 1)
            rec.reset(s)
    return None


class WakePipeline:
    """VAD-gated keyword spotting (the deployed wake design). Feed 100 ms chunks."""

    def __init__(self, vad, kws):
        self.vad, self.kws = vad, kws
        self.ring = deque(maxlen=int(PREROLL_S * SR / CHUNK))
        self.stream = None
        self.detections = 0
        self.gated_chunks = 0
        self.samples = 0

    def _drain(self):
        while self.kws.is_ready(self.stream):
            self.kws.decode_stream(self.stream)
            if self.kws.get_result(self.stream).keyword:
                self.detections += 1
                self.last_detection_s = self.samples / SR
                self.kws.reset(self.stream)

    def feed(self, chunk):
        self.samples += len(chunk)
        self.vad.accept_waveform(chunk)
        speech = self.vad.is_speech_detected()
        while not self.vad.empty():
            self.vad.pop()
        if speech and self.stream is None:
            self.stream = self.kws.create_stream()
            for old in self.ring:
                self.stream.accept_waveform(SR, old)
        if self.stream is not None:
            self.gated_chunks += 1
            self.stream.accept_waveform(SR, chunk)
            self._drain()
            if not speech:
                self.stream.accept_waveform(SR, ZEROS_TAIL)
                self.stream.input_finished()
                self._drain()
                self.stream = None
        self.ring.append(chunk)

    def finish(self):
        self.vad.flush()
        while not self.vad.empty():
            self.vad.pop()
        if self.stream is not None:
            self.stream.accept_waveform(SR, ZEROS_TAIL)
            self.stream.input_finished()
            self._drain()
            self.stream = None


def kws_ungated(kws, x):
    """Keyword spotting on the whole clip (no VAD gate): detection times in seconds."""
    s = kws.create_stream()
    y = with_preroll(x)
    hits = []
    fed = 0
    for i in range(0, len(y), CHUNK):
        s.accept_waveform(SR, y[i : i + CHUNK])
        fed += len(y[i : i + CHUNK])
        while kws.is_ready(s):
            kws.decode_stream(s)
            if kws.get_result(s).keyword:
                hits.append(round(fed / SR - PREROLL_S, 2))
                kws.reset(s)
    s.accept_waveform(SR, ZEROS_TAIL)
    s.input_finished()
    while kws.is_ready(s):
        kws.decode_stream(s)
        if kws.get_result(s).keyword:
            hits.append(round(len(y) / SR - PREROLL_S, 2))
            kws.reset(s)
    return hits
