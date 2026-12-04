#!/usr/bin/env python3 -I
"""Fetch the exact sherpa-onnx 2.0.3 native binaries that the speech benchmarks
used, for this platform, into <vendor>/engine/<platform>/ (<vendor> = $JARVIS_VENDOR_DIR, default ./vendor).

The pins live in bench/runtime/sherpa-onnx-2.0.3-<platform>.lock.json. The binaries
come from the PyPI `sherpa-onnx-core` wheel named there (NOT the GitHub release
libraries, whose ONNX Runtime is a different build; see bench/models.md). The wheel
is checked against the lock's SHA-256, and so is every file taken out of it.

Layout written (git-ignored):
  vendor/engine/<platform>/lib/<c-api library and ONNX Runtime>
  vendor/engine/<platform>/include/sherpa-onnx/c-api/c-api.h   (from the same wheel)
  vendor/engine/<platform>/engine.json                          (what was verified)

Usage: python3 -I scripts/fetch-sherpa.py [--platform windows-x64|macos-arm64]
"""
import argparse
import json
import platform
import sys
import tempfile
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from _fetchlib import ROOT, VENDOR, curl, download_verified, fail, sha256_bytes  # noqa: E402

VERSION = "2.0.3"
HEADER = "sherpa_onnx/include/sherpa-onnx/c-api/c-api.h"


def detect_platform():
    machine = platform.machine().lower()
    if sys.platform == "win32" and machine in ("amd64", "x86_64"):
        return "windows-x64"
    if sys.platform == "darwin" and machine == "arm64":
        return "macos-arm64"
    fail(f"unsupported platform {sys.platform}/{machine} (supported: windows-x64, macos-arm64)")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--platform", choices=["windows-x64", "macos-arm64"])
    plat = (ap.parse_args().platform) or detect_platform()

    lock_path = ROOT / "bench" / "runtime" / f"sherpa-onnx-{VERSION}-{plat}.lock.json"
    lock = json.loads(lock_path.read_text())
    if lock["sherpa_onnx_version"] != VERSION or lock["platform"] != plat:
        fail(f"{lock_path} does not describe sherpa-onnx {VERSION} on {plat}")

    # The engine files a native app ships: the C API library and ONNX Runtime.
    wanted = {}
    for entry in lock["files"]:
        if "c-api" in entry["used_by"] and entry["path"].startswith("sherpa_onnx/lib/"):
            wanted[entry["path"]] = entry
    wheel = next(w for w in lock["wheels"] if w["file"].startswith("sherpa_onnx_core-"))

    out = VENDOR / "engine" / plat
    marker = out / "engine.json"
    if marker.exists():
        try:
            done = json.loads(marker.read_text())
            if done.get("wheel_sha256") == wheel["sha256"] and all(
                (out / "lib" / Path(p).name).exists() for p in wanted
            ):
                print(f"engine binaries already present in {out}")
                return
        except ValueError:
            pass

    info = json.loads(curl(f"https://pypi.org/pypi/sherpa-onnx-core/{VERSION}/json"))
    urls = [u["url"] for u in info["urls"] if u["filename"] == wheel["file"]]
    if not urls:
        fail(f"PyPI has no file named {wheel['file']}")

    with tempfile.TemporaryDirectory() as tmp:
        whl = Path(tmp) / wheel["file"]
        download_verified(urls[0], whl, wheel["sha256"])
        (out / "lib").mkdir(parents=True, exist_ok=True)
        (out / "include" / "sherpa-onnx" / "c-api").mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(whl) as z:
            for path, entry in wanted.items():
                data = z.read(path)
                if sha256_bytes(data) != entry["sha256"]:
                    fail(f"{path}: SHA-256 differs from {lock_path.name}")
                (out / "lib" / Path(path).name).write_bytes(data)
            # The header is not in the lock's file list; it is covered by the
            # wheel's own SHA-256, checked above.
            (out / "include" / "sherpa-onnx" / "c-api" / "c-api.h").write_bytes(z.read(HEADER))

    marker.write_text(
        json.dumps(
            {
                "sherpa_onnx_version": VERSION,
                "platform": plat,
                "wheel": wheel["file"],
                "wheel_sha256": wheel["sha256"],
                "files": {Path(p).name: e["sha256"] for p, e in wanted.items()},
            },
            indent=2,
        )
        + "\n"
    )
    print(f"engine binaries for {plat} verified and written to {out}")


if __name__ == "__main__":
    main()
