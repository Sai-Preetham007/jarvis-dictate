# sherpa-onnx C-library compatibility smoke test (Phase 0, W4)

This checks that the sherpa-onnx **C API**, which the future Windows app will use, behaves exactly like the **Python wheel** the W5 benchmark uses: same configuration, same engine, same input, same output. **It's a compatibility test, not an accuracy benchmark.**

```bash
make                       # build build/compat (fetches cJSON 1.7.18, SHA-256 pinned)
make compare               # C (vendor/ sherpa-onnx 2.0.3 release library) vs Python wheel
make compare-wheel-libs    # C using the engine binaries bundled in the sherpa-onnx-core wheel
make compare-canonical     # W5 frozen runtime: C built on the wheel's header + lib (rpath), loaded images checked
make clean                 # remove build/ and third_party/ (never sources or results)
```

**Before running:** do the steps in `bench/models.md` ("How to reproduce"): the venv, `fetch_models.sh` and `make_reference_clips.sh`. You also need `vendor/sherpa` from the repo's `make voiceid`; it's linked read-only.

## How it works

- **Offline recognisers (W4 addendum):** `compat.c` `run_offline` and `compat_py.py` `run_offline` decode the whole clip at once with `OfflineNemoEncDecCtcModelConfig` (Parakeet) or `OfflineMoonshineModelConfig` with `merged_decoder` (Moonshine v2).
- **`compat.c`:** reads a shared `bench/configs/<candidate>.json` with cJSON, fills the sherpa-onnx C config structs from it, and runs the fixed procedure:
  1. stream 100 ms chunks, decoding while the engine is ready
  2. handle endpoints
  3. add 800 ms of tail padding and mark the input finished
  4. decode the rest

  For keyword spotting it uses the same loop, resetting after each detection; for VAD, 512-sample windows, then a flush. It prints JSON with the library version and commit, the FNV-1a-64 of the float32 PCM fed in, and the results. With `debug = 1` the engine prints its own effective configuration to stderr.
- **`bench/tools/compat_py.py`:** the same thing through the Python wheel. It also checks every model and clip against its pinned SHA-256, and prints the engine's effective configuration (`str(config)`).
- **`compare.py`:** runs both sides for every config and checks five things:
  1. the effective configs are byte-identical
  2. the version and commit match
  3. 3 clips ran on each side
  4. the PCM is identical
  5. every result field is identical

  It writes `results/compare-<mode>.{txt,json}`.

## Results (2026-11-30)

| Mode | Outcome |
|---|---|
| `compare-wheel-binaries` | **ALL IDENTICAL**: 5 candidates × 3 clips |
| `compare-release-lib` | 4/5 identical. Zipformer has the same text but **one 40 ms timestamp difference** on clip 3, caused by the different ONNX Runtime 1.28.2 *build* in the release C library (proven by swapping in the wheel's ONNX Runtime) |
| `compare-canonical-runtime` (W5 preflight) | **ALL IDENTICAL**: 5 candidates × 3 clips. Both processes loaded only the frozen binaries, which were verified by `DYLD_PRINT_LIBRARIES` and SHA-256 against `bench/runtime/` |
| `compare-canonical-runtime` (W4 addendum, 2026-11-30) | **ALL IDENTICAL: 9 configs**, adding the keyword spotter's operating point, Parakeet TDT-CTC 110M and Moonshine v2 Base EN (both offline), and Kroko |

Details, decisions and licences are in [`bench/models.md`](../../bench/models.md). The W5 runtime freeze is in [`bench/METHOD.md`](../../bench/METHOD.md).
