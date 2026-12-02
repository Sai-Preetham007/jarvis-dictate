# Golden reference (Phase 0, W0)

This records exactly what the **unchanged** Jarvis 1.1 logic (`Sources/JarvisCore`) does when it runs its **own** tests (`Sources/JarvisCoreChecks/main.swift`). The Rust port must reproduce the recording.

```bash
make trace      # checks + extra: build, record, verify (run from this folder)
make checks     # only the recorded test run + coverage check
make extra      # only the ~4,600 generated extra cases
make clean      # remove build outputs (never sources or traces)
```

## How it works

1. `Sources/JarvisCore/*.swift`, unchanged, is compiled as the module `JarvisCoreReal`.
2. `StandIn/` is a **recording stand-in module named `JarvisCore`**.
   - **Same API:** it mirrors the public API exactly.
   - **What it records:** it forwards every call to `JarvisCoreReal` and appends the call, property read or state change, with real inputs and outputs, to a JSON-lines trace.
   - **Stateful types:** `Transcript` and `HotkeyGesture` carry an instance id.
3. **The test file:** a derived copy of `JarvisCoreChecks/main.swift` is built in `build/derived/`. **Only one line differs:** `func expect(` becomes `func __originalExpect(`. The Makefile fails the build if `diff` shows anything else. `RecorderExpect.swift` then supplies `expect` with the same signature and counting, plus `assert_begin` / `assert_end` records.
4. **The run:** it must still print **"all 79 checks passed"**.
5. **`coverage.py`:**
   - **Assertion count:** the 75 `expect` call sites must give exactly 79 assertion events (line 39 is in a 5-step loop), all true.
   - **Links:** each assertion is linked to the calls inside it, the calls since the previous assertion, and the full history of every stateful instance it touched.
   - **Same function:** linked calls must come from the same test function.
   - **Output:** the mapping is written to `checks.coverage.json`.
6. **`Extra/main.swift`:** **4,882** deterministic extra calls through the same stand-in. This is **extra coverage, not a substitute** for the recorded test run.
   - **First recording (4,643 calls):** emoji, combining accents, canonical equivalence, CJK, mis-heard wake phrases, gesture sequences, the `timeRange` UTF-16 cases (characters outside the basic plane before, inside and after the name), and `trimSilence` edges.
   - **Added after W2 mutation testing (239 calls, appended, so the first 4,643 are unchanged):**
     - ICU whitespace separators (U+000B, U+0085, U+00A0, U+2009, U+2028, U+3000, U+200B, CRLF)
     - combining marks next to `\b`
     - `trimSilence` threshold ramps
     - stepped noise floors

## Outputs (committed; the Rust port's reference)

All in `core/jarvis-core/tests/golden/`:
- `checks.trace.jsonl`: the recorded test run (79 assertions, 103 calls, 8 instances)
- `checks.coverage.json`: each assertion with its line, function, linked calls and instance history
- `extra.trace.jsonl`: the extra cases. The same build always writes byte-identical output.

## Trace format (one JSON object per line, in order)

```json
{"seq":12,"kind":"call","op":"Transcript.apply","instance":1,"line":47,"args":{"segment":"hello","isFinal":false},"result":{"finalized":"","volatile":"hello"}}
{"seq":13,"kind":"assert_begin","line":48}
{"seq":14,"kind":"call","op":"Transcript.text","instance":1,"line":null,"args":{},"result":"hello"}
{"seq":15,"kind":"assert_end","line":48,"result":true}
```

- **`line`:** the call site, captured via `#line`. It's `null` for property reads.
- **`null` arguments** mean the API's default was used (for example `occurrence`, `words`, `window`, `pad`, `holdThreshold`), so a port must reproduce the same default.
- **Floats** use Swift's shortest round-trip form, exact for `Float` and `Double`.

## Findings recorded here

**ICU behaviour that differs from what was assumed** (from the added cases; details in `core/README.md`):
- **`\s`:** ICU's `\s` is Unicode White_Space, including U+000B and U+0085.
- **`\b`:** ICU's `\b` skips combining marks and format characters such as U+200B, unlike the Rust `regex` crate's.

For interim one-run `timeRange` results, the Swift code places the name by **UTF-16** position. In the extra trace, a UTF-16 formula reproduces **48/48** recorded results; a character-count formula reproduces only **24/48** (the other 24 contain emoji or characters outside the basic plane). The Rust port must compute that fraction in UTF-16 code units.
