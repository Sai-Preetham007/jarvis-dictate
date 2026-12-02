"""The frozen sherpa-onnx runtime: lock files and load-time verification.

The canonical W5 runtime is the set of native binaries inside the sherpa-onnx 2.0.3
wheels (see bench/METHOD.md, "Frozen runtime"). Every benchmark worker calls
verify_loaded() right after `import sherpa_onnx`: it lists the native images that
are actually loaded in the process, and fails unless every sherpa-onnx / ONNX
Runtime image is one of the locked files, byte-identical (SHA-256).
"""
import ctypes
import hashlib
import json
import os
import platform
import sys
from pathlib import Path

BENCH = Path(__file__).resolve().parent.parent
ENGINE_MARKERS = ("onnxruntime", "sherpa")


def sha256_file(path, block=1 << 20):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(block), b""):
            h.update(chunk)
    return h.hexdigest()


def platform_key():
    machine = platform.machine().lower()
    if sys.platform == "darwin" and machine == "arm64":
        return "macos-arm64"
    if sys.platform == "win32" and machine in ("amd64", "x86_64"):
        return "windows-x64"
    if sys.platform == "win32" and machine == "arm64":
        return "windows-arm64"
    return f"{sys.platform}-{machine}"


def lock_path(key=None):
    return BENCH / "runtime" / f"sherpa-onnx-2.0.3-{key or platform_key()}.lock.json"


def load_lock(key=None):
    path = lock_path(key)
    if not path.exists():
        raise SystemExit(f"no frozen runtime lock for this platform: {path}")
    return json.loads(path.read_text())


def loaded_images():
    """Paths of every native image (dylib/so/dll) mapped into this process."""
    if sys.platform == "darwin":
        libc = ctypes.CDLL(None)
        libc._dyld_image_count.restype = ctypes.c_uint32
        libc._dyld_get_image_name.restype = ctypes.c_char_p
        libc._dyld_get_image_name.argtypes = [ctypes.c_uint32]
        return [libc._dyld_get_image_name(i).decode() for i in range(libc._dyld_image_count())]
    import psutil  # Windows / Linux

    return sorted({m.path for m in psutil.Process().memory_maps() if m.path})


def engine_images(paths):
    return [p for p in paths if any(k in os.path.basename(p).lower() for k in ENGINE_MARKERS)]


def verify_loaded(required=None):
    """Fail unless every loaded engine image is a locked file with the locked SHA-256.

    `required`: basenames that must be loaded (e.g. the Python extension and ONNX
    Runtime). Returns a list of {path, sha256, role} for the results file.
    """
    lock = load_lock()
    by_name = {Path(f["path"]).name: f for f in lock["files"]}
    found = []
    for path in engine_images(loaded_images()):
        name = os.path.basename(path)
        entry = by_name.get(name)
        if entry is None:
            raise SystemExit(f"FROZEN RUNTIME VIOLATION: unlocked engine image loaded: {path}")
        digest = sha256_file(path)
        if digest != entry["sha256"]:
            raise SystemExit(f"FROZEN RUNTIME VIOLATION: {path} sha256 {digest} != locked {entry['sha256']}")
        found.append({"file": name, "sha256": digest, "role": entry["role"]})
    missing = set(required or []) - {f["file"] for f in found}
    if missing:
        raise SystemExit(f"FROZEN RUNTIME VIOLATION: expected engine images not loaded: {sorted(missing)}")
    return sorted(found, key=lambda f: f["file"])


def python_required_images():
    """The images a Python worker must have loaded: its extension and ONNX Runtime."""
    lock = load_lock()
    return [Path(f["path"]).name for f in lock["files"] if "python" in f["used_by"]]
