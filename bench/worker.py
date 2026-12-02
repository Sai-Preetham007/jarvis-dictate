#!/usr/bin/env python3
"""W5 worker: one fresh process per (mode, model, setting). Launched by run.py.

    python worker.py JOB.json

The job names the mode, model config(s), thread count, items and output file.
The worker prints "PHASE <name>" lines (flushed) so the controller can attribute
its process-tree samples to phases, and writes one JSON line per result.
Right after `import sherpa_onnx` it proves the frozen runtime is what got loaded.
"""
import json
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import numpy as np  # noqa: E402
import sherpa_onnx  # noqa: E402,F401

from jarvisbench import engines, pipeline  # noqa: E402
from jarvisbench.audio import SR, read_wav  # noqa: E402
from jarvisbench.runtime import python_required_images, verify_loaded  # noqa: E402


def phase(name):
    print(f"PHASE {name}", flush=True)


def main():
    job = json.loads(Path(sys.argv[1]).read_text())
    runtime = verify_loaded(python_required_images())
    out = open(job["out"], "w")

    def emit(obj):
        out.write(json.dumps(obj, ensure_ascii=False) + "\n")
        out.flush()

    emit({"type": "runtime", "loaded_images": runtime, "sys_version": sys.version})
    mode, threads, items = job["mode"], job.get("threads", 1), job.get("items", [])

    if mode == "asr_accuracy":
        phase("load")
        t = time.perf_counter()
        rec = engines.build_asr(engines.load_config(job["model"]), threads)
        emit({"type": "load", "load_s": round(time.perf_counter() - t, 3)})
        phase("run")
        for it in items:
            x = read_wav(HERE / it["path"])
            text, secs, segs = pipeline.decode_fast(rec, x, job.get("preroll_s", pipeline.PREROLL_S))
            emit({"type": "asr", "id": it["id"], "text": text, "segments": segs, "compute_s": round(secs, 4),
                  "audio_s": len(x) / SR})

    elif mode == "kws_sweep":
        cfg = engines.load_config(job["kws_model"])
        audio = {it["id"]: read_wav(HERE / it["path"]) for it in items}
        for thr in job["thresholds"]:
            for score in job["scores"]:
                kws = engines.build_kws(cfg, threads, thr, score)
                for it in items:
                    emit({"type": "kws", "id": it["id"], "threshold": thr, "score": score,
                          "hits": pipeline.kws_ungated(kws, audio[it["id"]])})

    elif mode == "wake_pipeline":
        vad_cfg, kws_cfg = engines.load_config("silero-vad"), engines.load_config(job["kws_model"])
        kws = engines.build_kws(kws_cfg, threads, job["threshold"], job["score"])
        for it in items:
            x = pipeline.with_preroll(read_wav(HERE / it["path"]))
            wp = pipeline.WakePipeline(engines.build_vad(vad_cfg, threads), kws)
            for i in range(0, len(x), pipeline.CHUNK):
                wp.feed(x[i : i + pipeline.CHUNK])
            wp.finish()
            emit({"type": "wake", "id": it["id"], "detections": wp.detections,
                  "gated_s": round(wp.gated_chunks * pipeline.CHUNK / SR, 1), "audio_s": round(len(x) / SR, 2)})

    elif mode == "perf":
        phase("baseline")  # sherpa_onnx imported, no model loaded
        time.sleep(job.get("baseline_s", 10))
        phase("load")
        t = time.perf_counter()
        rec = engines.build_asr(engines.load_config(job["model"]), threads)
        emit({"type": "load", "load_s": round(time.perf_counter() - t, 3)})
        phase("loaded_idle")  # model loaded, 10 s of silence streamed at real-time pace
        silence = np.zeros(int(job.get("idle_s", 10) * SR), np.float32)
        s, t0 = rec.create_stream(), time.monotonic()
        for i in range(0, len(silence), pipeline.CHUNK):
            pipeline._sleep_until(t0 + (i + pipeline.CHUNK) / SR)
            s.accept_waveform(SR, silence[i : i + pipeline.CHUNK])
            while rec.is_ready(s):
                rec.decode_stream(s)
        phase("active")
        for k, it in enumerate(items):
            x = read_wav(HERE / it["path"])
            r = pipeline.hold_to_talk(rec, x, it["speech_start_s"], it["speech_end_s"])
            emit({"type": "hold_to_talk", "id": it["id"], "order": k, "cold": k == 0, **r})
        if job.get("endpoint_pass"):
            phase("active_endpoint")
            for k, it in enumerate(items):
                x = read_wav(HERE / it["path"])
                emit({"type": "endpoint", "id": it["id"],
                      "endpoint_ms": pipeline.endpoint_latency(rec, x, it["speech_end_s"])})

    elif mode == "idle":
        vad_cfg, kws_cfg = engines.load_config("silero-vad"), engines.load_config(job["kws_model"])
        phase("load")
        wp = pipeline.WakePipeline(engines.build_vad(vad_cfg, threads),
                                   engines.build_kws(kws_cfg, threads, job["threshold"], job["score"]))
        timeline = json.loads((HERE / job["timeline"]).read_text())
        x = read_wav(HERE / job["path"])
        seconds = job.get("seconds") or len(x) / SR
        x = x[: int(seconds * SR)]
        bounds = [(int(t["start_s"] * SR), t["scenario"]) for t in timeline]
        current = None
        t0 = time.monotonic()
        for i in range(0, len(x), pipeline.CHUNK):
            label = [b for b in bounds if b[0] <= i][-1][1]
            if label != current:
                current = label
                phase(f"idle:{label}")
            pipeline._sleep_until(t0 + (i + pipeline.CHUNK) / SR)
            wp.feed(x[i : i + pipeline.CHUNK])
        wp.finish()
        lag = time.monotonic() - (t0 + len(x) / SR)
        emit({"type": "idle", "detections": wp.detections, "gated_s": round(wp.gated_chunks * 0.1, 1),
              "seconds": round(len(x) / SR, 1), "end_lag_s": round(lag, 3)})
    else:
        sys.exit(f"unknown mode {mode}")
    phase("done")
    out.close()


if __name__ == "__main__":
    main()
