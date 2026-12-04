"""Shared helpers for fetch-sherpa.py and fetch-models.py (stdlib only).

Downloads go through curl (present on macOS, Windows 10+ and the GitHub runners)
so TLS uses the operating system's trust store, never a bundled or disabled one.
"""
import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Where engine binaries and models go. Defaults to <repo>/vendor (git-ignored);
# set JARVIS_VENDOR_DIR to put them elsewhere (e.g. when `vendor` is a symlink).
VENDOR = Path(os.environ.get("JARVIS_VENDOR_DIR") or ROOT / "vendor")


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def sha256_bytes(data):
    return hashlib.sha256(data).hexdigest()


def fail(message):
    print(f"error: {message}", file=sys.stderr)
    sys.exit(1)


def curl(url, dest=None):
    """Download `url` to `dest` (atomic via .part), or return the body as bytes."""
    cmd = ["curl", "-fsSL", "--retry", "3", "--retry-delay", "2", url]
    if dest is None:
        return subprocess.run(cmd, check=True, capture_output=True).stdout
    dest = Path(dest)
    dest.parent.mkdir(parents=True, exist_ok=True)
    part = dest.with_name(dest.name + ".part")
    subprocess.run(cmd + ["-o", str(part)], check=True)
    part.replace(dest)
    return None


def download_verified(url, dest, sha256):
    """Download `url` to `dest` and require its SHA-256 to equal `sha256`."""
    dest = Path(dest)
    if dest.exists() and sha256_file(dest) == sha256:
        return
    print(f"downloading {url}")
    curl(url, dest)
    got = sha256_file(dest)
    if got != sha256:
        dest.unlink()
        fail(f"SHA-256 mismatch for {url}\n  expected {sha256}\n  got      {got}")
