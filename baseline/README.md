# Jarvis 1.1 baseline (Phase 0, W0)

This records how Jarvis 1.1 behaves **before** any Phase 0 code touches it. Everything here was produced by running or compiling the **unchanged** 1.1 sources on branch `phase0`.

| What | Result | File |
|---|---|---|
| Environment | Apple M4, 10 cores, 16 GB, macOS 27.2.1; Swift 6.4.2 (Command Line Tools only); Rust 1.99.0; Python 3.13.7 | [env.md](env.md) |
| Existing tests (`make test`) | **all 79 checks passed** (75 `expect` lines; line 39 sits in a 5-step loop) | [make-test.txt](make-test.txt) |
| App build (`make app`) | bundle 63 MB: binary 1.6 MB, ONNX Runtime 27.4 MB, voice-ID model 28.2 MB, sherpa C API 4.1 MB | [build.md](build.md) |
| UI screenshots (`--snapshot --fresh`) | 13 images: welcome pages, settings tabs, overlay, menu-bar icon frames | [snapshots.sha256](snapshots.sha256) (PNGs kept local) |
| Golden recording of the unchanged tests | 75 `expect` lines → **79 assertion events, all true**, each linked to its calls; 103 calls on 8 stateful instances | `core/jarvis-core/tests/golden/checks.*` |
| Extra generated cases | 4,882 recorded calls, deterministic (byte-identical across runs). 4,643 in W0, plus 239 appended in W2 after mutation testing; the first 4,643 are unchanged. | `core/jarvis-core/tests/golden/extra.trace.jsonl` |
| Idle resources, installed 1.1, **wake word off** (5 min, `bench/tools/procmon.py`) | see below | [idle-wake-off.json](idle-wake-off.json) |
| Idle resources, installed 1.1, **wake word on** | **Waived by the owner (2026-11-30).** Not measured, and the "Always Listen for 'Hey Jarvis'" setting was not enabled or changed. | — |

## Idle resources, wake word off (the user's normal setting)

Process: the installed `/Applications/Jarvis.app` (pid 35644, a single process with no children), measured for 300 s.

| Metric | Value |
|---|---|
| RSS_tree peak / median / p90 (3,000 samples at 100 ms) | **21.5 MB** / 18.2 MB / 18.7 MB |
| USS_tree peak / median (299 samples at 1 s) | 6.6 MB / 3.4 MB |
| CPU, % of one core: mean / p90 / max (1 s windows) | **0.032%** / 0.037% / 0.35% |
| CPU, % of all 10 cores: mean | 0.003% |

With the wake word off, the microphone is closed and Jarvis 1.1 is effectively free at idle. That's the reference the new command features must not make worse when commands aren't in use.

## Waived measurement

**Idle resources with the wake word on** were explicitly **waived by the owner** on 2026-11-30.
- **Why it wasn't taken:** measuring it would have meant turning on "Always Listen for 'Hey Jarvis'" in the owner's installed app, which keeps the microphone open. The setting was **not enabled or changed** (it stays off).
- **What this means:** there's no 1.1 reference for wake-word-on idle cost. The W5 idle-CPU figure for the new wake pipeline (VAD + keyword spotting) is judged against its own ≤ 2% bar, not against a 1.1 number.
