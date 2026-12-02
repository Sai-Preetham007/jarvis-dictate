#!/usr/bin/env python3
"""Freeze (or verify) the canonical sherpa-onnx 2.0.3 runtime binaries for W5.

    python tools/freeze_runtime.py freeze   # download the pinned wheels, write bench/runtime/*.lock.json
    python tools/freeze_runtime.py verify   # installed venv binaries == this platform's lock

`freeze` downloads the four pinned PyPI wheels (macOS ARM64 + Windows x86-64; the
wheel SHA-256 values are pinned below and checked) into a fresh temporary folder,
hashes every native file inside them without executing anything, and writes one
lock per platform. On macOS it also checks the installed venv files are
byte-identical to the downloaded wheel, and records each Mach-O's LC_UUID and the
SHA-256 with the code signature removed: an app that re-signs these dylibs
changes the file hash but not the UUID or the unsigned hash.

Run from the repo root or bench/; writes only bench/runtime/.
"""
import ctypes
import json
import os
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from jarvisbench.runtime import BENCH, lock_path, sha256_file  # noqa: E402

VERSION = "2.0.3"
GIT_SHA1 = "38016c6e"
PYPI = "https://pypi.org/pypi/{name}/{version}/json"
# Pinned wheel digests (PyPI JSON, checked 2026-11-30; also in bench/models.md).
WHEELS = {
    "macos-arm64": [
        ("sherpa-onnx", "sherpa_onnx-2.0.3-cp313-cp313-macosx_11_0_arm64.whl",
         "5d8794b2ce86b5bc76f7e8a09ed13c174be5241b5f0428de76843c2739799b40"),
        ("sherpa-onnx-core", "sherpa_onnx_core-2.0.3-py3-none-macosx_11_0_arm64.whl",
         "ca19ab0ae8c78b9a0a987ebd1aa69b73e3b7490733646e831db46260dab85316"),
    ],
    "windows-x64": [
        ("sherpa-onnx", "sherpa_onnx-2.0.3-cp313-cp313-win_amd64.whl",
         "472329ad2f8ca5e2d0e517cba279d61c86c23729060920abe6a5816fb6e50fab"),
        ("sherpa-onnx-core", "sherpa_onnx_core-2.0.3-py3-none-win_amd64.whl",
         "798ba3803b6461bac9eca5a7f3927f04e7a54173155e3f0479e6abd89bb4bc59"),
    ],
}
NATIVE = (".dylib", ".so", ".dll", ".pyd")


def role_of(name):
    n = name.lower()
    if n.startswith("_sherpa_onnx"):
        return ("sherpa-onnx 2.0.3 Python extension (sherpa-onnx compiled in; links ONNX Runtime)", ["python"])
    if "onnxruntime" in n and "provider" not in n:
        return ("ONNX Runtime 1.28.2 (shared by the Python extension and the C API)", ["python", "c-api"])
    if "sherpa-onnx-c-api" in n:
        return ("sherpa-onnx 2.0.3 C API (the C runner; what a native app would ship)", ["c-api"])
    if "sherpa-onnx-cxx-api" in n:
        return ("sherpa-onnx C++ wrapper over the C API (not used by W5)", [])
    return ("other native file in the wheel (not used by W5)", [])


def curl(url, dest):
    subprocess.run(["curl", "-fsSL", "--retry", "3", "-o", str(dest), url], check=True)


def wheel_url(dist, filename):
    out = subprocess.run(["curl", "-fsSL", PYPI.format(name=dist, version=VERSION)],
                         check=True, capture_output=True, text=True).stdout
    for u in json.loads(out)["urls"]:
        if u["filename"] == filename:
            return u["url"]
    raise SystemExit(f"{filename} not on PyPI")


def macho_uuid(path):
    out = subprocess.run(["dwarfdump", "--uuid", str(path)], capture_output=True, text=True).stdout
    return out.split()[1] if out.startswith("UUID:") else None


def unsigned_sha256(path, workdir):
    tmp = Path(workdir) / ("unsigned-" + Path(path).name)
    shutil.copyfile(path, tmp)
    subprocess.run(["codesign", "--remove-signature", str(tmp)], check=True, capture_output=True)
    digest = sha256_file(tmp)
    tmp.unlink()
    return digest


def signature_of(path):
    err = subprocess.run(["codesign", "-dv", str(path)], capture_output=True, text=True).stderr
    for line in err.splitlines():
        if line.startswith("Signature="):
            return line.split("=", 1)[1]
    return "none" if "not signed" in err else "unknown"


def ort_version(libdir):
    lib = ctypes.CDLL(str(Path(libdir) / "libonnxruntime.dylib"))
    lib.OrtGetApiBase.restype = ctypes.c_void_p

    class OrtApiBase(ctypes.Structure):
        _fields_ = [("GetApi", ctypes.c_void_p), ("GetVersionString", ctypes.CFUNCTYPE(ctypes.c_char_p))]

    base = OrtApiBase.from_address(lib.OrtGetApiBase())
    return base.GetVersionString().decode()


def installed_libdir():
    import sherpa_onnx

    return Path(sherpa_onnx.__file__).resolve().parent / "lib"


def freeze():
    work = Path(tempfile.mkdtemp(prefix="w5-wheels-"))
    try:
        for key, wheels in WHEELS.items():
            lock = {"lock_version": 1, "platform": key, "sherpa_onnx_version": VERSION, "git_sha1": GIT_SHA1,
                    "source": "native files inside the pinned PyPI wheels below (byte-identical copies)",
                    "wheels": [], "files": []}
            for dist, filename, digest in wheels:
                dest = work / filename
                curl(wheel_url(dist, filename), dest)
                got = sha256_file(dest)
                if got != digest:
                    raise SystemExit(f"{filename}: sha256 {got} != pinned {digest}")
                lock["wheels"].append({"file": filename, "sha256": digest, "size": dest.stat().st_size})
                with zipfile.ZipFile(dest) as z:
                    for info in z.infolist():
                        if not info.filename.endswith(NATIVE):
                            continue
                        data = z.read(info)
                        member = work / "members" / key / Path(info.filename).name
                        member.parent.mkdir(parents=True, exist_ok=True)
                        member.write_bytes(data)
                        role, used_by = role_of(Path(info.filename).name)
                        entry = {"path": info.filename, "wheel": filename, "size": len(data),
                                 "sha256": sha256_file(member), "role": role, "used_by": used_by}
                        if key.startswith("macos"):
                            entry["macho_uuid"] = macho_uuid(member)
                            entry["signature"] = signature_of(member)
                            entry["unsigned_sha256"] = unsigned_sha256(member, work)
                        lock["files"].append(entry)
            lock["files"].sort(key=lambda f: f["path"])
            if key == "macos-arm64" and sys.platform == "darwin":
                libdir = installed_libdir()
                for f in lock["files"]:
                    inst = libdir / Path(f["path"]).name
                    if sha256_file(inst) != f["sha256"]:
                        raise SystemExit(f"installed {inst} differs from the pinned wheel")
                lock["onnxruntime_version"] = ort_version(libdir)
                lock["installed_venv_matches_wheels"] = True
            else:
                lock["onnxruntime_version"] = "1.28.2 (per the sherpa-onnx 2.0.3 build; re-check on the Windows machine)"
            path = lock_path(key)
            path.write_text(json.dumps(lock, indent=2) + "\n")
            print(f"wrote {path.relative_to(BENCH.parent)}: {len(lock['files'])} native files")
    finally:
        shutil.rmtree(work, ignore_errors=True)


def verify():
    from jarvisbench.runtime import load_lock

    lock = load_lock()
    libdir = installed_libdir()
    bad = []
    for f in lock["files"]:
        inst = libdir / Path(f["path"]).name
        if not inst.exists() or sha256_file(inst) != f["sha256"]:
            bad.append(str(inst))
    if bad:
        raise SystemExit("installed runtime differs from the lock: " + ", ".join(bad))
    print(f"OK: {len(lock['files'])} installed native files match {lock_path().name}")


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else ""
    {"freeze": freeze, "verify": verify}.get(cmd, lambda: sys.exit(__doc__))()
