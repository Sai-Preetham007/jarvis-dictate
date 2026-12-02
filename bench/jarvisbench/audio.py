"""Audio I/O and mixing. All benchmark audio is 16 kHz mono 16-bit PCM WAV."""
import hashlib
import wave

import numpy as np

SR = 16000


def read_wav(path):
    """16-bit mono WAV -> float32 in [-1, 1), exactly as the W4 harness (and SherpaOnnxReadWave)."""
    with wave.open(str(path), "rb") as w:
        if w.getsampwidth() != 2 or w.getnchannels() != 1 or w.getframerate() != SR:
            raise ValueError(f"{path}: need 16 kHz mono 16-bit PCM")
        pcm = np.frombuffer(w.readframes(w.getnframes()), dtype="<i2")
    return pcm.astype(np.float32) / np.float32(32768.0)


def to_pcm16(x):
    return np.clip(np.round(np.asarray(x, dtype=np.float64) * 32768.0), -32768, 32767).astype("<i2")


def write_wav(path, x):
    pcm = to_pcm16(x)
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(pcm.tobytes())
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


def write_wav_atomic(path, x):
    """Write only if the content changes, via a temp file + atomic rename (safe while readers run)."""
    import io
    import os

    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(to_pcm16(x).tobytes())
    data = buf.getvalue()
    digest = hashlib.sha256(data).hexdigest()
    path = str(path)
    if os.path.exists(path) and hashlib.sha256(open(path, "rb").read()).hexdigest() == digest:
        return digest
    tmp = path + ".tmp"
    with open(tmp, "wb") as f:
        f.write(data)
    os.replace(tmp, path)
    return digest


def load_any(path_or_bytes, target_sr=SR):
    """Decode any soundfile-readable audio (FLAC/WAV/...) to float32 mono at 16 kHz."""
    import io

    import soundfile as sf

    src = io.BytesIO(path_or_bytes) if isinstance(path_or_bytes, (bytes, bytearray)) else str(path_or_bytes)
    x, sr = sf.read(src, dtype="float32", always_2d=True)
    x = x.mean(axis=1).astype(np.float32)
    if sr != target_sr:
        import soxr

        x = soxr.resample(x, sr, target_sr, quality="VHQ").astype(np.float32)
    return x


def rms(x):
    x = np.asarray(x, dtype=np.float64)
    return float(np.sqrt(np.mean(x * x))) if len(x) else 0.0


def scale_to_dbfs(x, dbfs):
    r = rms(x)
    return x if r == 0 else (x * (10 ** (dbfs / 20) / r)).astype(np.float32)


def noise_segment(noise, n, offset):
    """n samples of `noise` starting at `offset`, looping if needed."""
    reps = int(np.ceil((offset % len(noise) + n) / len(noise))) + 1
    tiled = np.tile(noise, reps)
    start = offset % len(noise)
    return tiled[start : start + n]


def mix_at_snr(speech, noise, snr_db, offset):
    """speech + noise scaled so that RMS(speech)/RMS(noise) = snr_db over the whole clip."""
    seg = noise_segment(noise, len(speech), offset).astype(np.float64)
    rs, rn = rms(speech), rms(seg)
    if rs == 0 or rn == 0:
        return speech
    seg *= rs / (rn * 10 ** (snr_db / 20))
    out = speech.astype(np.float64) + seg
    peak = np.max(np.abs(out))
    if peak > 0.999:  # keep it representable without clipping (same gain on both parts)
        out *= 0.999 / peak
    return out.astype(np.float32)
