# Jarvis shared core (Rust)

`jarvis-core` is pure Rust: no FFI, no ONNX, no operating-system APIs. Phase 0 (W2) ports `Sources/JarvisCore` from Jarvis 1.1 and proves it behaves **exactly** like the Swift original. Jarvis 1.1 itself is unchanged; the Mac app doesn't use this code yet (that's the separate integration step).

```bash
cd core
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                          # typing-core tests
cargo test --test golden_replay -- --nocapture      # W2 parity summary
```

## What's here

| Rust | Ported from (1.1, unchanged) | Notes |
|---|---|---|
| `text::edit`, `TextEdit` | `TextDiff.swift` | grapheme clusters, canonical equivalence |
| `text::Transcript` | `Transcript.swift` | join rules on Swift `Character` semantics |
| `hotkey::HotkeyGesture` | `HotkeyGesture.swift` | time passed in, never read from a clock |
| `voice::wake_phrase` | `WakePhrase.swift` + `timeRange` (in `VoiceMatch.swift`) | ICU-faithful matching; UTF-16 position rule |
| `voice::stop_phrase` | `StopPhrase.swift` | ICU-faithful matching |
| `voice::voice_match` | `VoiceMatch.swift` | `f32` math in the same order, bit-identical |
| `voice::cancel_phrase` | **new** | "Cancel Jarvis" / "Stop Jarvis" cancel commands and routines; never in dictation |
| `unicode`, `icu` | — | Swift `Character` and ICU regex semantics |

**Not here yet:** `jarvis-ffi`, the UniFFI wrapper, is added at the integration step, following `spikes/uniffi-swift/FINDINGS.md`.

## The router (W3)

`Router::v1(apps, routines).resolve(utterance)` returns one of three results:
- `Action(Resolved { command, action, requires_confirmation, destructive, matched_by })`
- `Unknown { reason, hint }`
- `Ambiguous { command, candidates }`

**It never executes anything:** the crate has no process, filesystem-write or network code. Phase 1 wires it in after the wake phrase is stripped (`text_after_wake`), the stop phrase removed (`text_before_stop`), and cancelling checked (`is_cancel`).

**How it's built:**
- **Catalogue v1 is data** (`catalogue/v1.json`, embedded at build time): exactly the 10 frozen commands with their phrases, the confirm/alias/fuzzy rules, wrappers, fillers, guard vocabularies, app aliases, providers with allowlisted HTTPS URL templates, folders and devices. Fixtures declare `catalogue_version: 1`.
- **Pipeline:**
  1. normalise
  2. drop fillers
  3. strip request wrappers
  4. match the **whole** utterance against each pattern
  5. resolve slots: name → alias → restricted fuzzy
  6. apply the guards to everything outside a literal payload, in this order: quoted speech, negation, question, hypothetical, narration, reported speech, compound
  7. apply the destructive rule
  8. validate parameters, settle ambiguity, encode the URL
- **Destructive commands** (`quit_app`, `power`, a routine with a script step): exact whole-utterance match, no fuzzy matching, no wrapper except "please", always `requires_confirmation`. A question form like "Can you restart the computer?" gives `Unknown` with the hint "Say 'restart the computer'".
- **Fuzzy matching:** app and routine names only, the same number of words, scored word by word (the weakest word decides, so "Microsoft Paint" can't reach "Microsoft PowerPoint"). The thresholds are named constants: `FUZZY_MIN_SCORE` 0.90 and `AMBIGUITY_MARGIN` 0.03.
- **Literal payloads:** search queries and `type` text are cut from the **original** utterance, starting right after the command word, and are never parsed for commands or guards. Queries are RFC 3986 percent-encoded into the provider's URL template.
- **Limit of the frozen grammar:** any utterance beginning with "type" is a `type {text}` command, and any "volume {number}" sets the volume. For example "type theory is fun" types "theory is fun". That's correct for catalogue v1; changing it would be a catalogue v2 decision.

**W3 results:**

| Check | Result |
|---|---|
| Positive fixtures (`tests/fixtures/v1/commands.json`) | **148/148 (100%)**, all 10 commands |
| Negative corpus (`not_commands.json`), 11 categories | **403** unique sentences, **0** actions, **0** destructive |
| Edge cases (`edge_cases.json`): requests vs questions, destructive exactness, validation, ambiguity | **53/53** |
| Search URLs: allowlisted template, encoded, decodes to the query | 17/17 |
| Fuzzy thresholds on both sides (4,409 generated misspellings) | 0 disagreements |
| Property tests (`tests/router_props.rs`): case, punctuation, fillers, random strings, word sequences, embedded phrases | 9 properties × 512 cases, all pass |
| Mutation test (11 router safety mistakes introduced one at a time) | all 11 caught |

## How parity is proven

1. **`tests/checks.rs`:** the 25 check functions of `JarvisCoreChecks/main.swift`, ported 1:1, with all **79** original assertions. Each function counts its assertions against the Swift original, and a table check confirms the total is 79.
2. **`tests/golden_replay.rs`:** replays `tests/golden/`, a recording of the **unchanged** Swift code made by `spikes/golden/`:
   - **Test run, sequential:** 103 recorded calls from the Swift test run, in order, with every stateful instance rebuilt step by step.
   - **Test run, assertion by assertion:** each of the **79** assertions (from 75 `expect` lines) replayed alone from fresh instances, using only its linked history, setup calls and inner calls.
   - **Extra cases:** **4,882** recorded calls, covering Unicode, mis-heard wake words, gestures, `timeRange` UTF-16 cases, ICU spaces and boundaries, and `trimSilence` thresholds.
   - **Exactness:** floats must be **bit-identical** (tolerance 0). Numbers are parsed from their recorded text, so there's no double rounding.

**Result: 0 mismatches.**

## Swift and ICU behaviour the port reproduces (found by the recording)

- **Characters:**
  - A character is an extended grapheme cluster.
  - Two characters are equal when canonically equivalent (`é` = `e` + U+0301).
  - `isWhitespace` and `isLetter` look at the cluster's **first** scalar.
- **Uppercasing:** each scalar's full uppercase mapping ("ß" → "SS").
- **`NSString` positions count UTF-16 code units.** `timeRange` places the name in an interim run by `UTF-16 offset ÷ UTF-16 length`. A character-count version gets 24 of the 48 interim cases wrong.
- **ICU `\s` is Unicode White_Space,** including U+000B and U+0085. It's the same set as Rust's `\s`. (Phase 0 had assumed the `[\t\n\f\r\p{Z}]` from ICU's docs; the recording proved otherwise.)
- **ICU `\b` differs from the Rust `regex` crate's:**
  - **At the position:** a combining mark or format character (e.g. U+200B) is never a boundary.
  - **Before the position:** the character is found by skipping back over such characters.
  - **Example 1:** `"\u{301}hey jarvis"` contains the wake phrase.
  - **Example 2:** `"so\u{200B}hey jarvis"` doesn't contain it.
  - **Fix:** the `regex` crate can't do this, so the wake and stop patterns are matched by hand (`icu.rs`), keeping the original alternation order and greediness.

**Known limit, not exercised by any recorded input:** ICU's full case folding of multi-character sequences (e.g. "ß" against "ss") inside the patterns. None of the patterns contain such sequences.

## Mutation testing: does the replay catch real porting mistakes?

Twelve plausible porting mistakes were introduced one at a time; **all 12 are caught**. The first round missed two, which showed gaps in the recorded data. Targeted cases were added to the extra recording; that's what exposed the ICU `\s` and `\b` behaviour above.

| # | Mistake | Caught by |
|---|---|---|
| 1 | `timeRange` counts characters, not UTF-16 | replay (24 mismatches) |
| 2 | no canonical equivalence | replay + unit tests |
| 3a, 3b | ICU `\b` without the mark/format rules | replay + unit tests |
| 4 | `trimSilence` threshold 0.12 → 0.13 | replay (1) |
| 5 | uppercasing maps one character only | replay + unit tests |
| 6 | hold threshold `<` → `<=` | replay (2) |
| 7 | Transcript punctuation set loses `’` | replay (25) |
| 8 | separators ASCII-only | unit tests |
| 9 | no fallback to the last wake occurrence | ported checks |
| 10 | noise floor at the 1/9 (or 1/11) percentile instead of 1/10 | replay (6 / 4) |
| 11 | tail default 2 → 3 | ported checks |
| 12 | stop phrase ignores "okay" | ported checks |
