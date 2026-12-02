"""Build sherpa-onnx engines from the shared bench/configs/*.json (the W4 configs).

Construction is identical to the W4 Python harness (tools/compat_py.py), including
the C_API_FIXED values, so the effective engine configuration is the one the C API
produces for the same JSON. Only these runtime fields may be overridden in W5:
num_threads (1 or 2) and debug (0); for the keyword spotter, keywords_threshold
and keywords_score (the operating-point sweep). check_effective_config() proves it
against the canonical-runtime comparison results.
"""
import json
import os
import re
import sys
import tempfile
from pathlib import Path

BENCH = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(BENCH / "tools"))

import sherpa_onnx  # noqa: E402
from compat_py import C_API_FIXED  # noqa: E402
from sherpa_onnx.lib import _sherpa_onnx as native  # noqa: E402

from .runtime import sha256_file  # noqa: E402


def load_config(name):
    cfg = json.loads((BENCH / "configs" / f"{name}.json").read_text())
    for key, spec in cfg["files"].items():
        path = BENCH / spec["path"]
        if sha256_file(path) != spec["sha256"]:
            raise SystemExit(f"{name}: SHA-256 mismatch for {key} ({path})")
    return cfg


def _p(cfg, key):
    return str(BENCH / cfg["files"][key]["path"])


def build_asr(cfg, threads):
    dec, ep = cfg["decoding"], cfg["endpoint"]
    common = dict(
        tokens=_p(cfg, "tokens"), num_threads=threads, provider=cfg["runtime"]["provider"], debug=False,
        sample_rate=cfg["feature"]["sample_rate"], feature_dim=cfg["feature"]["feature_dim"],
        enable_endpoint_detection=bool(ep["enable"]),
        rule1_min_trailing_silence=ep["rule1_min_trailing_silence"],
        rule2_min_trailing_silence=ep["rule2_min_trailing_silence"],
        rule3_min_utterance_length=ep["rule3_min_utterance_length"],
        decoding_method=dec["method"],
    )
    if cfg["kind"] != "online_transducer":
        raise SystemExit(f"{cfg['candidate']}: only streaming transducers are W5 candidates")
    return sherpa_onnx.OnlineRecognizer.from_transducer(
        encoder=_p(cfg, "encoder"), decoder=_p(cfg, "decoder"), joiner=_p(cfg, "joiner"),
        max_active_paths=dec["max_active_paths"], modeling_unit=dec["modeling_unit"],
        hotwords_score=dec["hotwords_score"], blank_penalty=dec["blank_penalty"],
        **{k: C_API_FIXED[k] for k in ("lm_scale", "lodr_scale", "temperature_scale", "low_freq", "high_freq",
                                       "dither", "trt_engine_cache_path", "trt_timing_cache_path")},
        **common,
    )


def kws_config(cfg, threads, threshold=None, score=None):
    f, k = cfg["files"], cfg["kws"]
    model_config = native.OnlineModelConfig(
        transducer=native.OnlineTransducerModelConfig(encoder=_p(cfg, "encoder"), decoder=_p(cfg, "decoder"),
                                                      joiner=_p(cfg, "joiner")),
        tokens=_p(cfg, "tokens"), num_threads=threads,
        provider_config=native.ProviderConfig(provider=cfg["runtime"]["provider"], device=0),
        debug=False, modeling_unit=k["modeling_unit"],
    )
    return native.KeywordSpotterConfig(
        feat_config=native.FeatureExtractorConfig(sampling_rate=cfg["feature"]["sample_rate"],
                                                  feature_dim=cfg["feature"]["feature_dim"]),
        model_config=model_config, max_active_paths=k["max_active_paths"],
        num_trailing_blanks=k["num_trailing_blanks"],
        keywords_score=k["keywords_score"] if score is None else score,
        keywords_threshold=k["keywords_threshold"] if threshold is None else threshold,
        keywords_file=str(BENCH / f["keywords"]["path"]),
    )


def build_kws(cfg, threads, threshold=None, score=None):
    return native.KeywordSpotter(kws_config(cfg, threads, threshold, score))


def vad_config(cfg, threads):
    v = cfg["vad"]
    c = sherpa_onnx.VadModelConfig()
    c.silero_vad.model = _p(cfg, "model")
    c.silero_vad.threshold = v["threshold"]
    c.silero_vad.min_silence_duration = v["min_silence_duration"]
    c.silero_vad.min_speech_duration = v["min_speech_duration"]
    c.silero_vad.window_size = v["window_size"]
    c.silero_vad.max_speech_duration = v["max_speech_duration"]
    c.sample_rate = cfg["sample_rate"]
    c.num_threads = threads
    c.provider = cfg["runtime"]["provider"]
    c.debug = False
    return c


def build_vad(cfg, threads):
    return sherpa_onnx.VoiceActivityDetector(vad_config(cfg, threads),
                                             buffer_size_in_seconds=cfg["vad"]["buffer_size_seconds"])


def effective_config(cfg, threads=1, **kw):
    if cfg["kind"] == "kws":
        return str(kws_config(cfg, threads, kw.get("threshold"), kw.get("score")))
    if cfg["kind"] == "vad":
        return str(vad_config(cfg, threads))
    return str(build_asr(cfg, threads).config)


def _canon(s):
    """Neutralise the only fields W5 may change (threads, debug) and absolute paths."""
    s = re.sub(r"num_threads=\d+", "num_threads=N", s)
    s = re.sub(r"debug=(True|False)", "debug=D", s)
    return s.replace(str(BENCH) + os.sep, "")


def check_effective_config(name):
    """W5 engine config == the C side's effective config from the canonical-runtime comparison."""
    res = BENCH.parent / "spikes" / "sherpa-capi" / "results" / "compare-canonical-runtime.json"
    c_side = json.loads(res.read_text())[name]["effective_config"]
    mine = effective_config(load_config(name))
    ok = [_canon(mine)] == [_canon(x) for x in c_side]
    return ok, _canon(mine)

