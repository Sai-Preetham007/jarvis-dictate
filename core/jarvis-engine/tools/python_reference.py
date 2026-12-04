#!/usr/bin/env python3
"""Reference transcripts from the sherpa-onnx 2.0.3 *Python wheel*, for the parity test.

Does exactly what `jarvis-transcribe` does, through the Python API: Silero VAD (threshold
0.5, min silence 0.25 s, min speech 0.25 s, window 512, max speech 20 s, 30 s buffer) fed
in 512-sample frames then flushed, then one offline decode per speech segment (greedy
search, max_active_paths 4, modeling_unit cjkchar, hotwords_score 1.5, 1 thread, CPU).
Segment texts are stripped; the transcript is the non-empty ones joined by one space.

Run it on the same machine as the Rust test (the comparison is only fair within one
machine: Mac and Windows ONNX Runtime builds use different kernels; see bench/models.md).

  python3 python_reference.py --models DIR --engine parakeet --out reference.json clip1.wav clip2.wav ...
"""
import argparse
import array
import json
import wave
from pathlib import Path

import sherpa_onnx
from sherpa_onnx.lib import _sherpa_onnx as native

PARAKEET = "sherpa-onnx-nemo-parakeet_tdt_ctc_110m-en-36000-int8"
MOONSHINE = "sherpa-onnx-moonshine-base-en-quantized-2026-02-27"


def make_recognizer(models, engine):
    common = dict(num_threads=1, provider="cpu", decoding_method="greedy_search", debug=False)
    if engine == "parakeet":
        d = models / PARAKEET
        rec = sherpa_onnx.OfflineRecognizer.from_nemo_ctc(
            model=str(d / "model.int8.onnx"), tokens=str(d / "tokens.txt"), **common
        )
    else:
        d = models / MOONSHINE
        rec = sherpa_onnx.OfflineRecognizer.from_moonshine_v2(
            encoder=str(d / "encoder_model.ort"),
            decoder=str(d / "decoder_model_merged.ort"),
            tokens=str(d / "tokens.txt"),
            **common,
        )
    # The Python factories default a few fields differently from the C API that the Rust
    # engine uses. Match them, exactly as bench/tools/compat_py.py does (found by diffing
    # the engines' effective configs), so the two sides run the same configuration.
    c = rec.config
    c.feat_config.sampling_rate = 16000
    c.feat_config.feature_dim = 80
    c.model_config.modeling_unit = "cjkchar"
    c.max_active_paths = 4
    c.hotwords_score = 1.5
    c.blank_penalty = 0.0
    c.model_config.sense_voice.language = ""
    c.model_config.canary.use_pnc = False
    c.model_config.cohere_transcribe.use_punct = False
    c.model_config.cohere_transcribe.use_itn = False
    c.model_config.funasr_nano.itn = False
    c.model_config.model_type = ""
    c.lm_config.scale = 1.0
    rec.recognizer = native.OfflineRecognizer(c)
    return rec


def read_wav(path):
    with wave.open(str(path)) as w:
        assert w.getnchannels() == 1 and w.getframerate() == 16000 and w.getsampwidth() == 2, path
        raw = w.readframes(w.getnframes())
    pcm = array.array("h")
    pcm.frombytes(raw)  # little-endian on every supported platform
    return [s / 32768.0 for s in pcm]  # same scaling as SherpaOnnxReadWave


def make_vad(models):
    cfg = sherpa_onnx.VadModelConfig()
    cfg.silero_vad.model = str(models / "silero_vad.onnx")
    cfg.silero_vad.threshold = 0.5
    cfg.silero_vad.min_silence_duration = 0.25
    cfg.silero_vad.min_speech_duration = 0.25
    cfg.silero_vad.window_size = 512
    cfg.silero_vad.max_speech_duration = 20.0
    cfg.sample_rate = 16000
    cfg.num_threads = 1
    cfg.provider = "cpu"
    cfg.debug = False
    return sherpa_onnx.VoiceActivityDetector(cfg, buffer_size_in_seconds=30)


def transcribe(vad, rec, samples):
    texts = []

    def drain():
        while not vad.empty():
            seg = vad.front
            stream = rec.create_stream()
            stream.accept_waveform(16000, list(seg.samples))
            rec.decode_stream(stream)
            texts.append(stream.result.text.strip())
            vad.pop()

    for i in range(0, len(samples), 512):
        vad.accept_waveform(samples[i : i + 512])
        drain()
    vad.flush()
    drain()
    vad.reset()
    return " ".join(t for t in texts if t)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--models", required=True, type=Path)
    ap.add_argument("--engine", choices=["parakeet", "moonshine"], default="parakeet")
    ap.add_argument("--out", required=True, type=Path)
    ap.add_argument("wavs", nargs="+", type=Path)
    a = ap.parse_args()
    rec, vad = make_recognizer(a.models, a.engine), make_vad(a.models)
    out = {
        "sherpa_onnx_version": sherpa_onnx.__version__,
        "engine": a.engine,
        "clips": {str(Path(w).resolve()): transcribe(vad, rec, read_wav(w)) for w in a.wavs},
    }
    a.out.write_text(json.dumps(out, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    for path, text in out["clips"].items():
        print(f"{Path(path).name}: {text}")


if __name__ == "__main__":
    main()
