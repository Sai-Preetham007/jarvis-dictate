#!/usr/bin/env python3 -I
"""Fetch the speech models jarvis-engine uses into <vendor>/models/ (git-ignored;
<vendor> = $JARVIS_VENDOR_DIR, default ./vendor).

Archive digests are the ones recorded in bench/models.md. Each file used is then
checked against the SHA-256 in the bench config that describes it, so the models are
exactly the ones that were benchmarked.

  parakeet   Parakeet TDT-CTC 110M INT8 (default engine, CC-BY-4.0)
  moonshine  Moonshine v2 Base EN quantized (low-RAM fallback, MIT)
  vad        Silero VAD (MIT)

Usage: python3 -I scripts/fetch-models.py [--only parakeet,vad]
"""
import argparse
import json
import posixpath
import sys
import tarfile
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from _fetchlib import ROOT, VENDOR, download_verified, fail, sha256_file  # noqa: E402

RELEASE = "https://github.com/k2-fsa/sherpa-onnx/releases/download"

ARCHIVES = {
    "parakeet": {
        "url": f"{RELEASE}/asr-models/sherpa-onnx-nemo-parakeet_tdt_ctc_110m-en-36000-int8.tar.bz2",
        "sha256": "17f945007b52ccd8b7200ffc7c5652e9e8e961dfdf479cefcabd06cf5703630b",
        "dir": "sherpa-onnx-nemo-parakeet_tdt_ctc_110m-en-36000-int8",
        "config": "parakeet-tdt-ctc-110m-int8.json",
        # Sample clips shipped in the archive (16 kHz mono); used by the CI smoke test.
        "extra": {
            "test_wavs/0.wav": "5fceacff0315d49cb59fcc505bcecf1ed5f2f35c2897b1e65a59f30e5d922150",
            "test_wavs/1.wav": "bdf1efef7dcc337b2604de864418f1b049f02a4dae6639ad3b1ead0b40c5f7f5",
        },
    },
    "moonshine": {
        "url": f"{RELEASE}/asr-models/sherpa-onnx-moonshine-base-en-quantized-2026-02-27.tar.bz2",
        "sha256": "43232c1d13013d37317163baec3135bd771a186a4356f28c889bab453bb0e891",
        "dir": "sherpa-onnx-moonshine-base-en-quantized-2026-02-27",
        "config": "moonshine-v2-base-en-quantized.json",
    },
}
VAD = {
    "url": f"{RELEASE}/asr-models/silero_vad.onnx",
    "sha256": "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
}


def wanted_files(spec):
    """(archive member, destination, sha256) for each model file in the bench config."""
    cfg = json.loads((ROOT / "bench" / "configs" / spec["config"]).read_text())
    out = []
    for f in cfg["files"].values():
        rel = f["path"]  # models/<dir>/<file>, relative to bench/
        if not rel.startswith(f"models/{spec['dir']}/"):
            fail(f"{spec['config']}: unexpected path {rel}")
        name = rel.split("/", 2)[2]
        out.append((f"{spec['dir']}/{name}", VENDOR / "models" / spec["dir"] / name, f["sha256"]))
    for name, sha in spec.get("extra", {}).items():
        out.append((f"{spec['dir']}/{name}", VENDOR / "models" / spec["dir"] / name, sha))
    return out


def fetch_archive(key):
    spec = ARCHIVES[key]
    files = wanted_files(spec)
    if all(d.exists() and sha256_file(d) == h for _, d, h in files):
        print(f"{key}: already present and verified")
        return
    with tempfile.TemporaryDirectory() as tmp:
        archive = Path(tmp) / "model.tar.bz2"
        download_verified(spec["url"], archive, spec["sha256"])
        want = {m: (d, h) for m, d, h in files}
        with tarfile.open(archive, "r:bz2") as tar:
            for member in tar:
                name = posixpath.normpath(member.name)  # archives name members './dir/file'
                if name not in want or not member.isfile():
                    continue
                dest, sha = want.pop(name)
                dest.parent.mkdir(parents=True, exist_ok=True)
                with tar.extractfile(member) as src, open(dest, "wb") as dst:
                    for block in iter(lambda: src.read(1 << 20), b""):
                        dst.write(block)
                if sha256_file(dest) != sha:
                    dest.unlink()
                    fail(f"{member.name}: SHA-256 differs from bench/configs/{spec['config']}")
        if want:
            fail(f"{key}: archive is missing {sorted(want)}")
    print(f"{key}: verified and written to {VENDOR / 'models' / spec['dir']}")


def fetch_vad():
    dest = VENDOR / "models" / "silero_vad.onnx"
    download_verified(VAD["url"], dest, VAD["sha256"])
    print(f"vad: verified and written to {dest}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--only", default="parakeet,moonshine,vad", help="comma-separated subset")
    chosen = [k.strip() for k in ap.parse_args().only.split(",") if k.strip()]
    for k in chosen:
        if k not in ("parakeet", "moonshine", "vad"):
            fail(f"unknown model '{k}' (parakeet, moonshine, vad)")
    for k in chosen:
        fetch_vad() if k == "vad" else fetch_archive(k)


if __name__ == "__main__":
    main()
