#!/usr/bin/env python3
"""W4 Python-wheel side of the sherpa-onnx compatibility smoke test.

    python tools/compat_py.py configs/NAME.json      (run from the bench/ folder)

Reads the SAME shared config as spikes/sherpa-capi/compat.c, verifies every model
file and input clip against its pinned SHA-256, runs the SAME decode procedure
through the sherpa-onnx Python wheel, and prints one JSON object (same shape as
the C program): library version, PCM identity (FNV-1a 64 of the float32 samples
fed to the engine) and results per clip. The engine's effective configuration is
printed to stderr in the same form sherpa-onnx's C API prints it, from the
engine's own config object (str(config) = the C++ ToString()).

Some engine settings exist in the C++ config but are not exposed by the C API, so
the C library always uses its built-in values for them. They are passed here
explicitly as C_API_FIXED so both sides run with the same effective config; the
comparison (compare.py) diffs the full effective configs, so any drift shows.

Compatibility test only: it says nothing about recognition accuracy.
"""
import hashlib
import json
import sys
import wave

import numpy as np
import sherpa_onnx
from sherpa_onnx.lib import _sherpa_onnx as native

# Engine settings the C API cannot set (sherpa-onnx 2.0.3 c-api.cc uses these
# fixed values); the Python factory's own defaults differ for some of them.
C_API_FIXED = {
    "lm_scale": 0.5,
    "lodr_scale": 0.01,
    "temperature_scale": 2.0,
    "low_freq": 20.0,
    "high_freq": -400.0,
    "dither": 0.0,
    "trt_engine_cache_path": ".",
    "trt_timing_cache_path": ".",
}


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def fnv1a64(samples: np.ndarray) -> str:
    h = 1469598103934665603
    for b in samples.astype("<f4").tobytes():
        h ^= b
        h = (h * 1099511628211) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def read_wave(path):
    """16-bit PCM WAV -> float32 in [-1, 1), exactly as SherpaOnnxReadWave does."""
    with wave.open(path, "rb") as w:
        assert w.getsampwidth() == 2 and w.getnchannels() == 1, f"{path}: need 16-bit mono"
        sr = w.getframerate()
        pcm = np.frombuffer(w.readframes(w.getnframes()), dtype="<i2")
    return sr, (pcm.astype(np.float32) / np.float32(32768.0))


def times4(values):
    return [f"{float(np.float32(t)):.4f}" for t in values]


def run_asr(cfg, sr, samples):
    f, dec, ep, rt, st = cfg["files"], cfg["decoding"], cfg["endpoint"], cfg["runtime"], cfg["stream"]
    common = dict(
        tokens=f["tokens"]["path"],
        num_threads=rt["num_threads"],
        provider=rt["provider"],
        debug=bool(rt["debug"]),
        sample_rate=cfg["feature"]["sample_rate"],
        feature_dim=cfg["feature"]["feature_dim"],
        enable_endpoint_detection=bool(ep["enable"]),
        rule1_min_trailing_silence=ep["rule1_min_trailing_silence"],
        rule2_min_trailing_silence=ep["rule2_min_trailing_silence"],
        rule3_min_utterance_length=ep["rule3_min_utterance_length"],
        decoding_method=dec["method"],
    )
    if cfg["kind"] == "online_transducer":
        rec = sherpa_onnx.OnlineRecognizer.from_transducer(
            encoder=f["encoder"]["path"],
            decoder=f["decoder"]["path"],
            joiner=f["joiner"]["path"],
            max_active_paths=dec["max_active_paths"],
            modeling_unit=dec["modeling_unit"],
            hotwords_score=dec["hotwords_score"],
            blank_penalty=dec["blank_penalty"],
            lm_scale=C_API_FIXED["lm_scale"],
            lodr_scale=C_API_FIXED["lodr_scale"],
            temperature_scale=C_API_FIXED["temperature_scale"],
            low_freq=C_API_FIXED["low_freq"],
            high_freq=C_API_FIXED["high_freq"],
            dither=C_API_FIXED["dither"],
            trt_engine_cache_path=C_API_FIXED["trt_engine_cache_path"],
            trt_timing_cache_path=C_API_FIXED["trt_timing_cache_path"],
            **common,
        )
    else:
        rec = sherpa_onnx.OnlineRecognizer.from_nemo_ctc(model=f["model"]["path"], **common)
        # from_nemo_ctc() doesn't accept these, so set them on the engine's own
        # config object from the shared config and rebuild the native recognizer.
        rec.config.model_config.modeling_unit = dec["modeling_unit"]
        rec.config.hotwords_score = dec["hotwords_score"]
        rec.config.max_active_paths = dec["max_active_paths"]
        rec.config.blank_penalty = dec["blank_penalty"]
        rec.recognizer = native.OnlineRecognizer(rec.config)
    effective = str(rec.config)

    s = rec.create_stream()
    chunk = sr * st["chunk_ms"] // 1000
    segments = []

    def add(where):
        r = rec.get_result_all(s)
        if r.text:
            segments.append({"at": where, "text": r.text, "tokens": list(r.tokens), "timestamps": times4(r.timestamps)})

    for i in range(0, len(samples), chunk):
        s.accept_waveform(sr, samples[i : i + chunk])
        while rec.is_ready(s):
            rec.decode_stream(s)
        if ep["enable"] and rec.is_endpoint(s):
            add("endpoint")
            rec.reset(s)
    s.accept_waveform(sr, np.zeros(sr * st["tail_padding_ms"] // 1000, dtype=np.float32))
    s.input_finished()
    while rec.is_ready(s):
        rec.decode_stream(s)
    add("final")
    return effective, {"segments": segments}


def build_offline(cfg):
    """W4 addendum: non-streaming recognizers (NeMo CTC = Parakeet TDT-CTC's CTC branch;
    Moonshine v2 = encoder + merged decoder), built with the wheel's own factories and then
    set from the shared config, so the effective config matches what the C API builds."""
    f, dec, rt = cfg["files"], cfg["decoding"], cfg["runtime"]
    common = dict(tokens=f["tokens"]["path"], num_threads=rt["num_threads"], provider=rt["provider"],
                  debug=bool(rt["debug"]), decoding_method=dec["method"])
    if cfg["kind"] == "offline_nemo_ctc":
        rec = sherpa_onnx.OfflineRecognizer.from_nemo_ctc(model=f["model"]["path"], **common)
    elif cfg["kind"] == "offline_moonshine_v2":
        rec = sherpa_onnx.OfflineRecognizer.from_moonshine_v2(encoder=f["encoder"]["path"],
                                                              decoder=f["merged_decoder"]["path"], **common)
    else:
        raise SystemExit(f"unknown offline kind {cfg['kind']}")
    c = rec.config
    c.feat_config.sampling_rate = cfg["feature"]["sample_rate"]
    c.feat_config.feature_dim = cfg["feature"]["feature_dim"]
    c.model_config.modeling_unit = dec["modeling_unit"]
    c.max_active_paths = dec["max_active_paths"]
    c.hotwords_score = dec["hotwords_score"]
    c.blank_penalty = dec["blank_penalty"]
    for k, v in OFFLINE_C_API_FIXED.items():
        obj, attr = c, k
        for part in k.split(".")[:-1]:
            obj = getattr(obj, part)
        setattr(obj, k.split(".")[-1], v)
    rec.recognizer = native.OfflineRecognizer(c)
    return rec


# Offline settings where the Python factories' defaults differ from what the C API builds
# (found by the effective-config diff, 2026-11-30). All belong to model families or an LM
# that these candidates don't use, except model_type: the C API leaves it empty and the
# engine reads the type from the model's metadata.
OFFLINE_C_API_FIXED = {
    "model_config.sense_voice.language": "",
    "model_config.canary.use_pnc": False,
    "model_config.cohere_transcribe.use_punct": False,
    "model_config.cohere_transcribe.use_itn": False,
    "model_config.funasr_nano.itn": False,
    "model_config.model_type": "",
    "lm_config.scale": 1.0,
}


def run_offline(cfg, sr, samples):
    rec = build_offline(cfg)
    effective = str(rec.config)
    s = rec.create_stream()
    s.accept_waveform(sr, samples)
    rec.decode_stream(s)
    r = s.result
    segments = []
    if r.text:
        segments.append({"at": "final", "text": r.text, "tokens": list(r.tokens), "timestamps": times4(r.timestamps)})
    return effective, {"segments": segments, "lang": r.lang or ""}


def run_kws(cfg, sr, samples):
    f, k, rt, st = cfg["files"], cfg["kws"], cfg["runtime"], cfg["stream"]
    # Build the engine's own config objects (as KeywordSpotter.__init__ does) so the
    # effective config can be printed; the wrapper doesn't keep it.
    model_config = native.OnlineModelConfig(
        transducer=native.OnlineTransducerModelConfig(
            encoder=f["encoder"]["path"], decoder=f["decoder"]["path"], joiner=f["joiner"]["path"]
        ),
        tokens=f["tokens"]["path"],
        num_threads=rt["num_threads"],
        provider_config=native.ProviderConfig(provider=rt["provider"], device=0),
        debug=bool(rt["debug"]),
        modeling_unit=k["modeling_unit"],
    )
    config = native.KeywordSpotterConfig(
        feat_config=native.FeatureExtractorConfig(
            sampling_rate=cfg["feature"]["sample_rate"], feature_dim=cfg["feature"]["feature_dim"]
        ),
        model_config=model_config,
        max_active_paths=k["max_active_paths"],
        num_trailing_blanks=k["num_trailing_blanks"],
        keywords_score=k["keywords_score"],
        keywords_threshold=k["keywords_threshold"],
        keywords_file=f["keywords"]["path"],
    )
    kws = native.KeywordSpotter(config)
    effective = str(config)

    s = kws.create_stream()
    chunk = sr * st["chunk_ms"] // 1000
    detections = []
    chunk_index = 0

    def drain():
        while kws.is_ready(s):
            kws.decode_stream(s)
            r = kws.get_result(s)
            if r.keyword:
                detections.append(
                    {
                        "chunk": chunk_index,
                        "keyword": r.keyword,
                        "tokens": list(r.tokens),
                        "timestamps": times4(r.timestamps),
                    }
                )
                kws.reset(s)

    for i in range(0, len(samples), chunk):
        s.accept_waveform(sr, samples[i : i + chunk])
        drain()
        chunk_index += 1
    s.accept_waveform(sr, np.zeros(sr * st["tail_padding_ms"] // 1000, dtype=np.float32))
    s.input_finished()
    drain()
    return effective, {"detections": detections}


def run_vad(cfg, sr, samples):
    v, rt = cfg["vad"], cfg["runtime"]
    config = sherpa_onnx.VadModelConfig()
    config.silero_vad.model = cfg["files"]["model"]["path"]
    config.silero_vad.threshold = v["threshold"]
    config.silero_vad.min_silence_duration = v["min_silence_duration"]
    config.silero_vad.min_speech_duration = v["min_speech_duration"]
    config.silero_vad.window_size = v["window_size"]
    config.silero_vad.max_speech_duration = v["max_speech_duration"]
    config.sample_rate = cfg["sample_rate"]
    config.num_threads = rt["num_threads"]
    config.provider = rt["provider"]
    config.debug = bool(rt["debug"])
    vad = sherpa_onnx.VoiceActivityDetector(config, buffer_size_in_seconds=v["buffer_size_seconds"])
    effective = str(config)

    chunk = cfg["stream"]["chunk_samples"]
    segments = []

    def drain():
        while not vad.empty():
            seg = vad.front
            segments.append({"start": int(seg.start), "n": len(seg.samples)})
            vad.pop()

    for i in range(0, len(samples) - chunk + 1, chunk):
        vad.accept_waveform(samples[i : i + chunk])
        drain()
    vad.flush()
    drain()
    return effective, {"segments": segments}


def main():
    cfg = json.load(open(sys.argv[1]))
    for name, spec in list(cfg["files"].items()) + [(i["path"], i) for i in cfg["inputs"]]:
        got = sha256(spec["path"])
        if got != spec["sha256"]:
            sys.exit(f"SHA-256 mismatch for {name}: {spec['path']}: {got}")
    out = {
        "side": "python",
        "candidate": cfg["candidate"],
        "sherpa_onnx_version": sherpa_onnx.__version__,
        "git_sha1": getattr(sherpa_onnx, "git_sha1", ""),
        "clips": [],
    }
    runner = {"kws": run_kws, "vad": run_vad}.get(cfg["kind"], run_offline if cfg["kind"].startswith("offline_") else run_asr)
    effective_configs = set()
    for spec in cfg["inputs"]:
        sr, samples = read_wave(spec["path"])
        effective, result = runner(cfg, sr, samples)
        effective_configs.add(effective)
        out["clips"].append(
            {"path": spec["path"], "sample_rate": sr, "num_samples": len(samples), "pcm_fnv1a64": fnv1a64(samples), **result}
        )
    for e in sorted(effective_configs):
        print(f"EFFECTIVE_CONFIG {e}", file=sys.stderr)
    print(json.dumps(out, ensure_ascii=False, separators=(",", ":")))


if __name__ == "__main__":
    main()
