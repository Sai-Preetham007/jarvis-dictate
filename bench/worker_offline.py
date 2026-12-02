#!/usr/bin/env python3
"""W5 focused retest (R1) worker for offline recognisers. Launched by retest.py.

    python worker_offline.py JOB.json

Modes:
  segment            frozen Silero VAD once per recording -> segment offsets (no ASR)
  offline_accuracy   decode the SAVED segments of each item, stitched in order; with
                     "whole": true, also decode each whole clip (hold-to-talk reference)
  offline_perf       phases baseline / load / loaded_idle / active, process tree sampled by
                     the controller: paced VAD pipeline latency, then hold-to-talk latency

Like worker.py, it proves the frozen runtime is what got loaded and prints PHASE lines.
"""
import json
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import numpy as np  # noqa: E402
import sherpa_onnx  # noqa: E402,F401

from jarvisbench import engines, offline, pipeline  # noqa: E402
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
    vad_cfg = engines.load_config("silero-vad")
    window = vad_cfg["vad"]["window_size"]

    if mode == "segment":
        vad = engines.build_vad(vad_cfg, 1)
        for it in items:
            x = read_wav(HERE / it["path"])
            segs = offline.segment(vad, x, window)
            emit({"type": "segments", "id": it["id"], "num_samples": len(x), "segments": segs})

    elif mode == "offline_accuracy":
        phase("load")
        t = time.perf_counter()
        rec = offline.build_offline(engines.load_config(job["model"]), threads)
        emit({"type": "load", "load_s": round(time.perf_counter() - t, 3)})
        phase("run")
        for it in items:
            x = read_wav(HERE / it["path"])
            text, secs, seg_texts = offline.decode_segments(rec, x, it["segments"])
            row = {"type": "asr", "id": it["id"], "text": text, "segments": seg_texts, "compute_s": round(secs, 4),
                   "audio_s": len(x) / SR, "speech_s": sum(b - a for a, b in it["segments"]) / SR}
            if job.get("whole") and it.get("whole"):
                t1 = time.perf_counter()
                row["whole_text"] = offline.decode_one(rec, pipeline.with_preroll(x))
                row["whole_compute_s"] = round(time.perf_counter() - t1, 4)
            emit(row)

    elif mode == "offline_perf":
        phase("baseline")
        time.sleep(job.get("baseline_s", 10))
        phase("load")
        t = time.perf_counter()
        rec = offline.build_offline(engines.load_config(job["model"]), threads)
        vad = engines.build_vad(vad_cfg, threads)
        emit({"type": "load", "load_s": round(time.perf_counter() - t, 3)})
        phase("loaded_idle")  # model + VAD loaded; 10 s of silence through the VAD at real time
        silence = np.zeros(int(job.get("idle_s", 10) * SR), np.float32)
        t0 = time.monotonic()
        for i in range(0, len(silence), pipeline.CHUNK):
            pipeline._sleep_until(t0 + (i + pipeline.CHUNK) / SR)
            vad.accept_waveform(silence[i : i + pipeline.CHUNK])
            while not vad.empty():
                vad.pop()
        vad.reset()
        phase("active")
        for k, it in enumerate(items):
            x = read_wav(HERE / it["path"])
            r = offline.paced_vad_pipeline(rec, vad, x, it["speech_end_s"])
            emit({"type": "vad_pipeline", "id": it["id"], "order": k, "cold": k == 0, **r})
        phase("active_hold")
        for k, it in enumerate(items):
            x = read_wav(HERE / it["path"])
            emit({"type": "hold_to_talk", "id": it["id"], "order": k,
                  **offline.hold_to_talk_offline(rec, x, it["speech_end_s"])})
    else:
        sys.exit(f"unknown mode {mode}")
    phase("done")
    out.close()


if __name__ == "__main__":
    main()
