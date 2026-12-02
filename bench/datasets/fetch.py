#!/usr/bin/env python3
"""Download the public W5 datasets into bench/audio/raw/<source>/ (git-ignored).

    python datasets/fetch.py librispeech | demand | edacc | svarah | all

Every source is pinned (archive checksum or an immutable dataset revision) and
recorded in datasets/sources.lock.json. Downloads are data only: nothing from them
is executed, archives are extracted with tarfile's "data" filter, and audio is
decoded to 16 kHz mono 16-bit WAV with soundfile (+ soxr when resampling).

Sources and licences (details in bench/METHOD.md):
  LibriSpeech dev-clean   CC BY 4.0      OpenSLR SLR12          negative speech
  DEMAND (16 kHz, ch01)   CC BY 4.0      Zenodo 1227121         noise
  EdAcc                   CC BY-SA 4.0   HF edinburghcstr/edacc  Indian-English conversation
  Svarah                  CC BY 4.0      HF ai4bharat/Svarah     Indian-English, 19 accents
                          (licence confirmed from the gated dataset card, 2026-11-30)
                          (gated: needs the owner's HF token in ~/.cache/huggingface/token)
"""
import hashlib
import io
import json
import os
import ssl
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
import zipfile
from pathlib import Path

BENCH = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(BENCH))
from jarvisbench.audio import load_any, write_wav  # noqa: E402

RAW = BENCH / "audio" / "raw"
LOCK = Path(__file__).resolve().parent / "sources.lock.json"
CTX = ssl.create_default_context(cafile="/etc/ssl/cert.pem" if os.path.exists("/etc/ssl/cert.pem") else None)

LIBRI_URL = "https://www.openslr.org/resources/12/dev-clean.tar.gz"
LIBRI_MD5 = "42e2234ba48799c1f50f24a7926300a1"  # published by OpenSLR
DEMAND_ENVS = {  # Zenodo 1227121, md5 as published
    "PCAFETER": "99927d148128254141a9417d051510bb",
    "OOFFICE": "7b61cc2d182d5a654cb9c3101ddd4041",
    "DKITCHEN": "7ffbf52d7f4699f96927846103dc8788",
    "DLIVING": "46741384d9e434a0bd8b3ec1830b6052",
    "OMEETING": "62f7cfe7fe6d30b7d8a215fe37c2dfd2",
}
EDACC_REV = "d9ae7bd344f0562b766ec93ee5ce8f2f9568ce66"
SVARAH_REV = "ebbf7777fe771490696a3f7b007097606fa8c924"


def lock_update(key, value):
    data = json.loads(LOCK.read_text()) if LOCK.exists() else {}
    data[key] = value
    LOCK.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n")


def digest(path, algo):
    h = hashlib.new(algo)
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def curl(url, dest, headers=()):
    """Download with resume and retries. Secret headers go through a private temp file
    (curl -H @file), never on the command line, so they can't appear in `ps` or in errors."""
    cmd = ["curl", "-fL", "--http1.1", "--retry", "5", "--retry-all-errors", "-C", "-", "-sS", "-o", str(dest), url]
    hfile = None
    if headers:
        fd, hfile = tempfile.mkstemp(prefix="hdr-")
        os.chmod(hfile, 0o600)
        with os.fdopen(fd, "w") as fh:
            fh.write("\n".join(headers) + "\n")
        cmd[1:1] = ["-H", f"@{hfile}"]
    try:
        r = subprocess.run(cmd, capture_output=True, text=True)
        if r.returncode != 0:
            raise SystemExit(f"download failed (curl exit {r.returncode}) for {url.split('?')[0]}")
    finally:
        if hfile:
            os.unlink(hfile)


def hf_token():
    p = Path.home() / ".cache" / "huggingface" / "token"
    return p.read_text().strip() if p.exists() else os.environ.get("HF_TOKEN")


class HTTPRange(io.RawIOBase):
    """Seekable read-only file over HTTP range requests (parquet column/row-group reads)."""

    def __init__(self, url, headers=None):
        self.headers = headers or {}
        req = urllib.request.Request(url, method="HEAD", headers=self.headers)
        with urllib.request.urlopen(req, context=CTX) as r:
            self.size, self.url = int(r.headers["Content-Length"]), r.url
        self.pos = 0

    def readable(self):
        return True

    def seekable(self):
        return True

    def tell(self):
        return self.pos

    def seek(self, off, whence=0):
        self.pos = off if whence == 0 else self.pos + off if whence == 1 else self.size + off
        return self.pos

    def readinto(self, b):
        n = min(len(b), self.size - self.pos)
        if n <= 0:
            return 0
        req = urllib.request.Request(self.url, headers={**self.headers, "Range": f"bytes={self.pos}-{self.pos + n - 1}"})
        with urllib.request.urlopen(req, context=CTX) as r:
            data = r.read()
        b[: len(data)] = data
        self.pos += len(data)
        return len(data)


def fetch_librispeech():
    out = RAW / "librispeech"
    out.mkdir(parents=True, exist_ok=True)
    tgz = out / "dev-clean.tar.gz"
    if not (out / "LibriSpeech" / "dev-clean").exists():
        curl(LIBRI_URL, tgz)
        if digest(tgz, "md5") != LIBRI_MD5:
            sys.exit("LibriSpeech dev-clean: md5 mismatch")
        sha = digest(tgz, "sha256")
        with tarfile.open(tgz) as t:
            t.extractall(out, filter="data")
        tgz.unlink()  # don't keep the archive
        lock_update("librispeech-dev-clean", {"url": LIBRI_URL, "md5": LIBRI_MD5, "sha256": sha,
                                              "licence": "CC BY 4.0"})
    print("librispeech: ok")


def fetch_demand():
    out = RAW / "demand"
    out.mkdir(parents=True, exist_ok=True)
    entries = {}
    for env, md5 in DEMAND_ENVS.items():
        wav = out / f"{env}_ch01.wav"
        if not wav.exists():
            z = out / f"{env}_16k.zip"
            curl(f"https://zenodo.org/api/records/1227121/files/{env}_16k.zip/content", z)
            if digest(z, "md5") != md5:
                sys.exit(f"DEMAND {env}: md5 mismatch")
            with zipfile.ZipFile(z) as zf:
                name = next(n for n in zf.namelist() if n.endswith("ch01.wav"))
                write_wav(wav, load_any(zf.read(name)))
            entries[env] = {"zip_md5": md5, "zip_sha256": digest(z, "sha256"), "member": name}
            z.unlink()
    if entries:
        lock_update("demand-16k-ch01", {"record": "zenodo 1227121", "licence": "CC BY 4.0", "envs": entries})
    print("demand: ok")


def _parquet_files(dataset, rev, headers):
    url = f"https://huggingface.co/api/datasets/{dataset}/tree/{rev}/data"
    with urllib.request.urlopen(urllib.request.Request(url, headers=headers), context=CTX) as r:
        return [(x["path"], (x.get("lfs") or {}).get("oid"), x["size"]) for x in json.load(r)]


def fetch_edacc():
    """Every row group that contains an 'Indian English' row (Indian speakers + their partners)."""
    import pyarrow.parquet as pq

    out = RAW / "edacc"
    (out / "wav").mkdir(parents=True, exist_ok=True)
    meta_path = out / "meta.jsonl"
    if meta_path.exists():
        print("edacc: ok (already fetched)")
        return
    rows_out, files_used = [], {}
    for path, oid, size in _parquet_files("edinburghcstr/edacc", EDACC_REV, {}):
        url = f"https://huggingface.co/datasets/edinburghcstr/edacc/resolve/{EDACC_REV}/{path}"
        pf = pq.ParquetFile(io.BufferedReader(HTTPRange(url), buffer_size=1 << 20))
        accents = pf.read(columns=["accent"]).column("accent").to_pylist()
        sizes = [pf.metadata.row_group(i).num_rows for i in range(pf.num_row_groups)]
        starts = [sum(sizes[:i]) for i in range(len(sizes))]
        groups = sorted({max(i for i, s in enumerate(starts) if s <= r)
                         for r, a in enumerate(accents) if a == "Indian English"})
        if not groups:
            continue
        files_used[path] = {"lfs_sha256": oid, "size": size, "row_groups": groups}
        split = Path(path).name.split("-")[0]
        shard = Path(path).name.split("-")[1]
        for g in groups:
            table = pf.read_row_group(g)
            cols = {c: table.column(c).to_pylist() for c in ("speaker", "text", "accent", "raw_accent", "gender", "l1")}
            audio = table.column("audio").to_pylist()
            for j in range(table.num_rows):
                rid = f"edacc-{split}-{shard}-{starts[g] + j:05d}"
                wav = out / "wav" / f"{rid}.wav"
                sha = write_wav(wav, load_any(audio[j]["bytes"]))
                rows_out.append({"id": rid, "wav": str(wav.relative_to(BENCH)), "sha256": sha, "split": split,
                                 **{c: cols[c][j] for c in cols}})
        print(f"edacc {path}: row groups {groups}", file=sys.stderr)
    with open(meta_path, "w") as f:
        for r in rows_out:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    lock_update("edacc", {"dataset": "edinburghcstr/edacc", "revision": EDACC_REV, "licence": "CC BY-SA 4.0",
                          "selection": "every row group containing an accent == 'Indian English' row",
                          "files": files_used, "rows": len(rows_out)})
    print(f"edacc: ok ({len(rows_out)} rows)")


def fetch_svarah():
    import pyarrow.parquet as pq

    token = hf_token()
    if not token:
        sys.exit("svarah: no Hugging Face token (save it to ~/.cache/huggingface/token, chmod 600)")
    out = RAW / "svarah"
    (out / "wav").mkdir(parents=True, exist_ok=True)
    meta_path = out / "meta.jsonl"
    if meta_path.exists():
        print("svarah: ok (already fetched)")
        return
    headers = {"Authorization": f"Bearer {token}"}
    files, rows_out = {}, []
    for path, oid, size in _parquet_files("ai4bharat/Svarah", SVARAH_REV, headers):
        local = out / Path(path).name
        curl(f"https://huggingface.co/datasets/ai4bharat/Svarah/resolve/{SVARAH_REV}/{path}", local,
             headers=[f"Authorization: Bearer {token}"])
        got = digest(local, "sha256")
        if oid and got != oid:
            sys.exit(f"svarah {path}: sha256 {got} != {oid}")
        files[path] = {"sha256": got, "size": size}
        table = pq.read_table(local)
        cols = [c for c in table.column_names if c != "audio_filepath"]
        data = {c: table.column(c).to_pylist() for c in cols}
        audio = table.column("audio_filepath").to_pylist()
        shard = Path(path).name.split("-")[1]
        for j in range(table.num_rows):
            rid = f"svarah-{shard}-{j:05d}"
            wav = out / "wav" / f"{rid}.wav"
            sha = write_wav(wav, load_any(audio[j]["bytes"]))
            rows_out.append({"id": rid, "wav": str(wav.relative_to(BENCH)), "sha256": sha,
                             "source_path": audio[j].get("path"), **{c: data[c][j] for c in cols}})
        local.unlink()  # keep decoded WAVs only
        print(f"svarah {path}: {table.num_rows} rows", file=sys.stderr)
    with open(meta_path, "w") as f:
        for r in rows_out:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    card_path = out / "README.card.md"
    curl(f"https://huggingface.co/datasets/ai4bharat/Svarah/raw/{SVARAH_REV}/README.md", card_path,
         headers=[f"Authorization: Bearer {token}"])
    card = card_path.read_text()
    lic = [ln.strip() for ln in card.splitlines() if "licen" in ln.lower()][:5]
    lock_update("svarah", {"dataset": "ai4bharat/Svarah", "revision": SVARAH_REV,
                           "licence": "CC BY 4.0 (dataset card, confirmed 2026-11-30)", "card_licence_lines": lic,
                           "files": files, "rows": len(rows_out)})
    print(f"svarah: ok ({len(rows_out)} rows)")


if __name__ == "__main__":
    jobs = {"librispeech": fetch_librispeech, "demand": fetch_demand, "edacc": fetch_edacc, "svarah": fetch_svarah}
    names = sys.argv[1:] or ["all"]
    for n in (list(jobs) if names == ["all"] else names):
        jobs[n]()
