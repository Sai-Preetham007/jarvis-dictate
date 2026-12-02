# W5 benchmark method (frozen before the first benchmark run)

This document was committed **before** any W5 benchmark data was collected. The thresholds, definitions, statistical rule, dataset selection and keyword-spotting operating-point rule below don't change after results are seen. Anything added later is marked as an amendment with its date.

## 1. Frozen runtime

**Canonical runtime:** the native binaries inside the **sherpa-onnx 2.0.3 PyPI wheels**. The C/Python comparison passed **5/5** with exactly these binaries.

| Platform | Lock file | Contents |
|---|---|---|
| macOS ARM64 | [`runtime/sherpa-onnx-2.0.3-macos-arm64.lock.json`](runtime/sherpa-onnx-2.0.3-macos-arm64.lock.json) | `_sherpa_onnx.cpython-313-darwin.so` (Python extension), `libonnxruntime.dylib` (ONNX Runtime 1.28.2), `libsherpa-onnx-c-api.dylib` (C API), `libsherpa-onnx-cxx-api.dylib` (not used) |
| Windows x86-64 (for W6) | [`runtime/sherpa-onnx-2.0.3-windows-x64.lock.json`](runtime/sherpa-onnx-2.0.3-windows-x64.lock.json) | `_sherpa_onnx.cp313-win_amd64.pyd`, `onnxruntime.dll`, `sherpa-onnx-c-api.dll`, `sherpa-onnx-cxx-api.dll` |

**What each lock records:**
- the wheel file names and SHA-256 (pinned, checked on download)
- every native file's SHA-256 and size
- on macOS, also each Mach-O's **LC_UUID** and its **SHA-256 with the code signature removed**

All wheel binaries are ad-hoc signed. An app that re-signs them changes the file hash but **not** the UUID or the unsigned hash, so those two identify "the same binary" inside a signed app.

**How it's enforced:**
- **Every worker:** right after `import sherpa_onnx`, each benchmark worker lists the native images actually loaded in its process (`_dyld_get_image_name` on macOS, the process memory map on Windows). It aborts unless every sherpa-onnx and ONNX Runtime image is a locked file with the locked SHA-256.
- **Every results file:** the loaded images and their hashes are written into it.
- **C runner:** `spikes/sherpa-capi` builds `compat-canonical` against the wheel's own C header, linked to the wheel's `lib/` by **rpath**, with no `DYLD_*` variables.
- **The comparison:** `make -C spikes/sherpa-capi compare-canonical` runs C and Python with `DYLD_PRINT_LIBRARIES`, and checks every loaded engine image of both processes against the lock. Result before W5: **ALL IDENTICAL, 5/5 candidates**, frozen runtime verified on both sides (`spikes/sherpa-capi/results/compare-canonical-runtime.txt`).
- **Python and C share:** the ONNX Runtime binary and the sherpa-onnx source commit (`38016c6e`). They compile the sherpa-onnx code into two different artefacts: the Python extension, and the C API that an app would ship. The comparison shows those two give identical configuration, PCM and results.

**Condition for the app:**
- **The future app should ship this exact binary set:** the C API and ONNX Runtime from the wheel for its platform. Then W5's results carry over to it.
- **If it can't,** the W5 results are **specific to this runtime**. The C/Python comparison must then be repeated against the app's actual libraries, and these performance figures treated as provisional for that runtime.
- **No mixing:** W5 never mixes measurements from different native runtimes.

## 2. Candidates and engine configuration

| Candidate | Role | W5 handling |
|---|---|---|
| Zipformer EN 20M INT8 (`configs/zipformer-en-20m.json`) | streaming ASR | benchmarked |
| Nemotron 0.6B 160 ms INT8 (`configs/nemotron-0.6b-160ms-int8.json`) | streaming ASR | benchmarked **provisionally**. NVIDIA Open Model License: keep the licence, notices and conversion provenance with the model. Not redistributed or bundled until cleared |
| KWS GigaSpeech 3.3M (`configs/kws-gigaspeech-3.3m.json`) | "Hey Jarvis" | benchmarked **provisionally**, within the model and dataset terms. Distribution clearance pending |
| Silero VAD (`configs/silero-vad.json`) | VAD | benchmarked |
| NeMo CTC 80 ms | streaming ASR | **excluded** (licence unresolved). Not run |

**The shared W4 configs are used unchanged.** W5 may override only these:
- `num_threads` (1 or 2) and `debug` (off)
- for the keyword spotter only, `keywords_threshold` and `keywords_score`, during the sweep

**The operating point becomes a new config version.** The chosen threshold and boost become `configs/kws-gigaspeech-3.3m-op.json` (config version 2). The C/Python comparison is re-run on it before the wake pipeline and idle stages use it.

**Proof of equality:** `jarvisbench/engines.py` builds every engine exactly as the W4 harness does. Preflight checks that its effective configuration (`str(config)`) equals the C side's from the canonical comparison, ignoring only threads and debug.

**Streaming vs non-streaming:**
- Both compatible ASR candidates are **streaming**.
- With NeMo CTC excluded, there's **no compatible non-streaming candidate**, so the non-streaming track and its ≤ 900 ms bar are reported as **N/A**.
- Streaming results are never ranked against a non-streaming bar.

## 2a. Harness validation and dry run (before freezing; no rule changed by them)

**Calibration on LibriSpeech dev-clean** (60 `asr=1` utterances, through the exact benchmark pipeline). LibriSpeech is used only as negative audio, so its WER isn't a scored metric. The point was to check the decode → normalise → WER chain:

| Model | WER | Substitutions / deletions / insertions |
|---|---|---|
| Nemotron 0.6B | 4.75% | 24 / 14 / 2 |
| Zipformer 20M | 21.97% | 55 / **130** / 0 |

**Finding: Zipformer 20M loses the start of every fresh stream.** The 130 deletions are at the start of utterances.
- **It's the model and engine, not this harness.**
  - The model archive's own `test_wavs` lose their first words too ("AFTER EARLY NIGHTFALL THE YELLOW LAMPS…" → "THE YELLOW LAMPS…").
  - So do sherpa-onnx **1.12.26, 1.13.8, 2.0.0 and 2.0.3**, with INT8 and FP32 weights alike.
  - So does every variant tested: with or without endpointing, with whole-waveform or chunked feeding, and with or without the C-API-matching settings.
- **What helps:** only priming the stream with longer silence. On LibriSpeech the WER falls to about 11–14% with 2–6 s of priming.
- **W4 couldn't catch it.** W4's verdict was C ≡ Python identity, and both sides lose the start identically. This is a model limitation, not a version or compatibility failure.

**Response (pre-registered here, before any W5 run):**
- **The frozen method doesn't change.** It keeps the same 0.5 s pre-roll for every model.
- **One sensitivity variant is added: Zipformer with 2.0 s of stream priming**, the smallest priming that recovers the first words on LibriSpeech.
  - **Where it runs:** on `commands`, `dictation` and `real_utt` (`run.py --stage sensitivity`).
  - **How it's reported:** separately, as what an app that primes each new stream could expect. **It is not a threshold row.**

**The dry run:** all stages and the scorer ran once on a 32-item subset of the manifest (output deleted, never reported). Changes made after it, none of which affects a threshold, a metric definition or a verdict rule:
- **Two bug fixes:** the results glob matched `.job.json` files, and `wait4` lost the OS peak after `poll()`.
- **One added cross-check:** the macOS physical footprint (§4.3).
- **Fewer Nemotron workers:** parallel accuracy workers went from 4 to 3, because of memory.
- **AC-power requirement:** `perf` and `idle` refuse to run on battery.

From the pre-registration commit onward, every change is a dated amendment at the end of this file.

## 3. Datasets

All audio is 16 kHz mono 16-bit WAV, local only (`bench/audio/`, git-ignored). `manifest.csv` (committed) lists every item with:
- its SHA-256, duration and source
- speaker, accent group, channel and noise condition
- its keyword-spotting split and latency-set flag

Third-party reference texts stay local (`audio/w5/refs.jsonl`). Only our own synthetic prompts have their text in the manifest.

| Set | Source (licence) | Selection rule |
|---|---|---|
| `dictation` (WER) | **Svarah** (AI4Bharat, **CC BY 4.0**, confirmed from the gated dataset card on 2026-11-30, see A2; 117 speakers, 19 primary languages; fetched with the owner's token) and **EdAcc** Indian-English speakers (CC BY-SA 4.0; 5 speakers, video-call conversation) | Per speaker, utterances in corpus order with ≥ 3 normalised reference words, until **30 s** (Svarah) or **360 s** (EdAcc). These are joined into **sessions** of ≤ 60 s with 0.5 s of silence between utterances; a single utterance longer than 60 s (EdAcc has monologues of up to 9 min) is its own session.<br>EdAcc segments marked `IGNORE_TIME_SEGMENT_IN_SCORING`, `<OVERLAP>`, `<DTMF>` or `<NO-SPEECH>` are never scored.<br>Each session also exists in a **noisy** copy (DEMAND cafeteria, 10 dB SNR). |
| `real_utt` | the same Svarah and EdAcc Indian-English utterances, one by one | all scorable utterances, used as real-speech negatives for false wakes (keyword spotting).<br>EdAcc utterances are also decoded by ASR (false actions) and supply 20 for the latency set. Svarah utterances are keyword-spotting only: their WER comes from the sessions. |
| `commands` | **synthetic** (macOS `say`): the catalogue-v1 positive fixtures as spoken prompts (`datasets/commands-spoken-v1.json`) | Every `commands.json` case minus written-only variants (5 misspellings and 3 symbol-dependent payloads, each listed with its reason) and same-words duplicates.<br>Voices: **3 en_IN** (Aman, Rishi, Tara) + 5 other English (Samantha, Daniel, Karen, Moira, Tessa).<br>Clean + cafeteria 10 dB SNR. |
| `wake_pos` | **synthetic**: 15 "Hey Jarvis …" sentences (`datasets/wake-positives-v1.json`) × the same 8 voices | clean + cafeteria 10 dB SNR |
| `neg_text_spoken` | **synthetic**: every W3 negative sentence that contains a letter, × the 3 en_IN voices | clean |
| `neg_speech` | **LibriSpeech dev-clean** (CC BY 4.0, read speech, 5.4 h), plus **EdAcc** non-Indian speakers and unscored Indian segments (conversation) | all, for keyword spotting.<br>ASR (false actions) decodes all of EdAcc but only **1,000 LibriSpeech utterances** drawn with seed 20261130 (manifest column `asr`), to keep three full ASR repeats within a working day. |
| `neg_noise` | **DEMAND** (CC BY 4.0) channel 1: cafeteria, office, kitchen, living room, meeting room | 5 × 5 min |
| `idle_mix` | generated mic noise floor, DEMAND, LibriSpeech, EdAcc | see §4.6 |

**Speaker identity:**
- **EdAcc:** the speaker ID.
- **Svarah:** it has no speaker ID column, so a speaker is the tuple (gender, age group, primary language, state, district, qualification, job category, occupation domain).
- **Synthetic clips:** the voice.

**Accent group:**
- **Svarah:** the primary language.
- **EdAcc:** "EdAcc (L1 …)".
- **Synthetic clips:** "synthetic en_IN" or "synthetic other English".

**Channel:** Svarah recording / EdAcc video call / audiobook / room noise / synthetic (TTS).

**Real speaker recordings are pending.** Catalogue-v1 commands from ≥ 5 Indian-English speakers × 2 mics, and ≥ 100 real "Hey Jarvis" clips, need real speakers. The owner decided (2026-11-30) to proceed now and **mark these rows pending**:
- Command and wake rows are measured only on synthetic macOS voices.
- They're labelled **"NOT MEASURED ON REAL SPEECH"** and are **never counted as PASS**.
- The recording kit (`recording/`) collects consented recordings later.

**Svarah arrives later:** if the owner's token arrives after the runs start, Svarah rows are added under the same frozen rules.
- **Why that's safe:** the build is deterministic, and the new rows don't change the latency set, the idle mix or any existing item's split.
- **Incremental stages:** accuracy, the sweep, the wake pipeline and Apple decode only the new items.
- **Operating point:** it's re-selected on the complete dev split by the frozen rule. If it changes, the wake and idle stages are re-run.

**Splits:**
- **Keyword-spotting dev/test split:** `dev` when the first 8 hex digits of SHA-256(item ID) are even, `test` otherwise.
- **Latency set:** 40 clean synthetic commands plus 20 real EdAcc Indian-English utterances (2–8 s, ≥ 3 words), drawn with seed 20261130.

## 4. Procedures

### 4.1 Streaming ASR decoding (accuracy)
- **Pre-roll:** 0.5 s of silence first (chosen on the W4 reference clips before any W5 data; a hold-to-talk press always comes before speech).
- **Feeding:** the clip in 100 ms chunks, decoding whenever the engine is ready.
- **Endpoints:** keep the segment's text and reset the stream.
- **End:** 800 ms tail padding, input finished, final decode.
- **Text:** the kept segments plus the final text.
- **Pace:** as fast as possible, since accuracy isn't timed. Four parallel single-thread workers.
- **Thread sensitivity:** a 2-thread pass is compared with pass 1 and its differences reported (§8). Accuracy metrics are from 1 thread.

### 4.2 Latency, hold-to-talk (the ≤ 600 ms bar)
- **Pace:** real time. Each 100 ms chunk is fed once its last sample would have been captured.
- **End of speech:** the end of the last Silero VAD segment of the clip.
- **Release:** the hotkey is released at the end of speech, so audio up to that point is fed.
- **The metric:** **end of speech → final text** is the wall time from the release instant to the final result, after the 800 ms tail padding and the final decode.
  - It includes any backlog if decoding fell behind real time. The backlog is also reported.
  - This bar covers **hold-to-talk finalisation only**. It is **not** the full wake-mode experience.
- **Also reported:**
  - first partial (from speech onset)
  - **cold** (the first utterance after a fresh model load) separately from **warm** (all later ones)
  - model load time
- **Endpoint-triggered latency (wake/command mode):** reported separately at 1 thread. The clip is followed by up to 3 s of real-time silence, and the metric is the end of speech → the endpoint decision. With the W4 endpoint rule it includes at least 1.2 s of trailing silence by design.

### 4.3 Memory
- **One fresh worker process per run** for each (model, threads, repeat). The controller samples the **whole process tree** with `psutil`:
  - **RSS_tree:** every 100 ms.
  - **USS_tree:** every 1 s, on its own thread.
  - **Nothing is subtracted.**
- **Phases:**
  1. `baseline`: `sherpa_onnx` imported, no model, 10 s.
  2. `loaded_idle`: model loaded, 10 s of silence streamed at real-time pace.
  3. `active`: the latency run.
- **Pass/fail:** peak RSS_tree in the active phase, harness included; the **worst run** counts.
- **Load transient:** the peak during model loading is reported separately, because it can exceed the active peak.
- **Cross-checks:**
  - the OS peak (`ru_maxrss` from `wait4`)
  - on macOS, the worker's **physical footprint** and its **lifetime maximum** (`proc_pid_rusage`, `ri_lifetime_max_phys_footprint`). This includes compressed memory, which RSS doesn't; the dry run showed RSS for the same model varying by about 500 MB between runs under memory pressure.

### 4.4 CPU
- **Active CPU:** the tree's CPU-time delta over the active phase divided by its wall time, as **% of one logical core** and **% of all cores**.
- **One value per run.** Sampling intervals aren't independent observations.
- **Speed:** the real-time factor from the accuracy runs.

### 4.5 Wake pipeline (deployed design)
- **Gating:** Silero VAD runs on every 100 ms chunk. The keyword spotter runs only while the VAD reports speech.
- **Speech start:** the spotter starts with the previous 0.5 s of audio.
- **Speech end:** 800 ms tail padding, then the stream is closed.
- **Recognition model:** **not loaded**.
- **False wakes:** counted on all negative audio. Misses are counted on wake positives.

### 4.6 Idle CPU (the ≤ 2% bar)
- **The mix** (one fixed file, 30 min): 3 cycles of [5 min mic noise floor (seeded white noise, −60 dBFS RMS), 3 min room noise (DEMAND cafeteria / office / kitchen, −35 dBFS RMS), 2 min background speech (LibriSpeech then EdAcc conversation, −30 dBFS RMS)]. That's **50% silence, 30% noise and 20% background speech**.
- **Run:** played at real-time pace through the wake pipeline (§4.5) at the chosen operating point, 1 thread.
- **The metric:** mean CPU over the 30 minutes, as **% of one logical core**. Percent of total machine capacity is also shown, with per-scenario CPU and false wakes during the mix.
- **Repeats:** 3 independent runs.
- **Microphone capture cost:** not measured here. It needs the owner's microphone and permission, and is reported as pending.
- **The Jarvis 1.1 wake-word idle baseline stays waived;** its setting isn't touched.

### 4.7 Keyword-spotting sweep and operating point
- **Grid:** threshold {0.15, 0.20, 0.25, 0.30, 0.40, 0.50} × boost {1.0, 2.0}, i.e. 12 points.
- **Run:** the keyword spotter, **ungated**, on every wake-positive and negative item.
- **Choosing the point:** chosen on the **dev split only**.
  - Among the points whose dev false-wake rate is ≤ 0.5 per hour, pick the lowest dev miss rate.
  - Ties go to the higher threshold, then the lower boost.
  - If no point qualifies, pick the lowest dev false-wake rate.
- **Reporting:** on the **test split**, with the deployed gated pipeline (§4.5).

### 4.8 Apple baseline
The installed Jarvis 1.1 (`--transcribe-file <session> --locale en_IN`, the owner's setting) transcribes every clean dictation session. That's SpeechAnalyzer + DictationTranscriber on-device, at real-time pace, and the result is the `FINAL:` line. It runs alone, before the timing stages, and doesn't touch the app's settings.

## 5. Metrics

- **Text normalisation** (all systems; `jarvisbench/textnorm.py`): steps 1–7 below, then WER = (S + D + I) / reference words, using `jiwer` on normalised text.
  1. drop `<…>` and `[…]` tags
  2. NFKD, drop accents, lowercase
  3. % → percent, & → and, + → plus
  4. numbers → words (integers, decimals, ordinals)
  5. hyphens and slashes split words; apostrophes are removed
  6. other punctuation is removed, and so are hesitation fillers (um, uh, er, ah, eh, hmm, …)
  7. whitespace is collapsed
- **Dictation WER:**
  - computed on sessions, overall and by accent group, source/channel and noise condition
  - the WER ratio to Apple uses the clean sessions
- **Router-only accuracy:** the catalogue-v1 router (`jarvis-route --context <fixture>`) on the **reference text** of every spoken prompt, plus the full W3 fixture.
- **End-to-end command accuracy:** the router on the **ASR text** of every command clip. Correct = an actionable resolution with the expected action:
  - parameters match exactly
  - except typed text and search queries, which match after normalisation; the search URL is derived from the query and is ignored
- **Safe miss:** `Unknown` or `Ambiguous`.
- **False-positive action resolution:** a negative clip counts when its joined text **or any endpoint segment** resolves to any actionable action.
  - **Measured on:** the W3 text corpus (must be exactly 0), and on negative audio after ASR.
  - **Negative audio** = every ASR-decoded clip in these sets: `neg_text_spoken`, `neg_speech`, `neg_noise`, `real_utt`, plus the **clean** `dictation` sessions (real Indian-English speech that isn't a command).
- **Misresolution:** a command clip that resolves to a *different* actionable action or parameters.
- **Destructive false positive:** any clip resolving to a destructive action (QuitApp, Power, a routine with a script step) that isn't exactly the intended destructive command. It counts **whether or not confirmation would be asked**.

## 6. Statistical acceptance rule (frozen; the owner's wording)

> **Statistical acceptance rule**
> A benchmark row receives PASS only when its point estimate and the appropriate one-sided 95% confidence bound meet the acceptance threshold.
> - Higher-is-better metrics: the lower one-sided 95% confidence bound must meet or exceed the threshold. Example: command accuracy ≥95%.
> - Lower-is-better metrics: the upper one-sided 95% confidence bound must be at or below the threshold. Examples: WER ratio, false-positive rate, misresolution rate, latency and CPU usage.
> - If the point estimate passes but the confidence bound does not, classify the result as PROVISIONAL, not PASS.
> - If the point estimate fails, classify it as FAIL.
>
> Statistical methods:
> - Accuracy and per-utterance error rates: Wilson confidence intervals.
> - WER comparisons: paired bootstrap confidence intervals, resampling by speaker to account for multiple recordings from the same speaker.
> - Median latency: bootstrap confidence interval for the median, using independent benchmark runs.
> - False wakes per hour: Poisson confidence interval based on actual negative-audio exposure.
> - CPU: calculate the metric per independent measurement run; do not treat individual sampling intervals as independent observations.
> - Peak RSS: report every run and use the worst observed peak for the 600 MB acceptance check. Do not claim statistical confidence from the 100 ms samples alone.
>
> Zero observed false positives must remain zero for the frozen text safety tests. Also report the statistical upper bound for audio-based false-positive rates; zero observed events does not prove zero underlying risk.
>
> Record sample sizes, speaker counts, exposure duration and confidence intervals alongside every result.

**Implementation** (`jarvisbench/stats.py`; fixed seed 20261130, 10,000 resamples):

| What | Method |
|---|---|
| Wilson bounds | one-sided bounds with z = 1.645; two-sided 95% intervals are shown for reading |
| WER and WER ratio | bootstrap over speakers; paired for the ratio, so the same resampled speakers are used for the model and Apple |
| Median latency | hierarchical bootstrap: resample runs, then utterances within each run |
| False wakes per hour | exact Poisson limits on the actual hours |
| Idle CPU | one-sided Student-t upper bound over the 3 run means |
| Peak RSS | the worst observed run (no confidence claimed) |

**Zero-threshold rows** (destructive false positives on audio): 0 observed is reported with its upper bound and stays **PROVISIONAL**, because a zero threshold can't be confirmed statistically. Text safety tests are exact, so 0 = PASS.

## 7. Thresholds (frozen)

| Metric | Bar | Data |
|---|---|---|
| End-to-end command accuracy (clean, catalogue v1) | ≥ 95% | synthetic only → NOT MEASURED ON REAL SPEECH |
| False-positive action resolution: text negatives (W3) | **0** | W3 corpus |
| False-positive action resolution: negative audio after ASR | ≤ 1% | real + synthetic negatives |
| Misresolution of commands | ≤ 1% | synthetic only → NOT MEASURED ON REAL SPEECH |
| Destructive false positives (any source, confirmation or not) | **0** | text (exact) and audio |
| Dictation WER (Indian English), streaming models | ≤ 1.5 × Apple's WER on the same clips | real Indian English |
| Latency, streaming, hold-to-talk end of speech → final, warm | ≤ 600 ms median | latency set |
| Latency, non-streaming, commands (VAD hang-over + decode) | ≤ 900 ms median | N/A (no candidate) |
| Peak RSS_tree, active phase (harness included, nothing subtracted) | ≤ 600 MB | worst run |
| Idle CPU, full wake pipeline, 30-min mix | ≤ 2% of one logical core | 3 runs |
| False wakes / misses | ≤ 1 per hour of negatives / ≤ 5% | false wakes: real negatives; misses: synthetic only → NOT MEASURED ON REAL SPEECH |

Latency and RAM are judged separately for 1 and 2 threads.

## 8. Repeats

Every measurement is repeated **3 times**, and the median and p90 are reported:
- **Accuracy:**
  - **Pass 1** decodes every item.
  - **Zipformer:** passes 2 and 3 decode **every item**. That takes minutes.
  - **Nemotron (the owner's decision, 2026-11-30):** passes 2 and 3, plus a 2-thread pass, decode a **seeded 10% sample of every set** (at least one item per set, seed 20261130). Each must reproduce pass 1 **byte for byte**.
  - **Why:** decoding is deterministic, which W4 showed with byte-identical repeats. Full repeats of about 11 h of audio through Nemotron (about 0.6× real time at 1 thread) would add more than 3 hours and tell us nothing more.
  - **If any same-thread repeat differs,** full passes 2 and 3 run automatically, and the metrics are reported per pass as median and p90.
  - **The 2-thread pass is a thread-sensitivity check, not a repeat.** Zipformer's covers every item.
    - **Expected differences:** a different thread count changes ONNX Runtime's floating-point reduction order, which can flip near-tie decisions. The dry run showed Zipformer at 2 threads differing on 2 of 23 items, while its 1-thread repeats were byte-identical.
    - **How they're used:** reported as thread sensitivity. They don't trigger full passes.
    - **Accuracy metrics** are always from 1 thread, the shared configs' setting.
- **Latency, memory and CPU:** 3 fresh workers per (model, threads). The endpoint-triggered pass (informational) runs once, in repeat 1 at 1 thread.
- **Idle:** 3 × 30 min.

## 9. Reproduce

```bash
python3.13 -m venv bench/.venv && bench/.venv/bin/pip install -r bench/requirements.txt   # Windows: py -3.13 -m venv bench\.venv
bench/.venv/bin/python bench/tools/freeze_runtime.py verify
bench/tools/fetch_models.sh
bench/.venv/bin/python bench/datasets/fetch.py all        # Svarah needs the owner's HF token (~/.cache/huggingface/token)
bench/.venv/bin/python bench/datasets/build.py            # macOS (synthetic voices); copy audio/ to other machines
make -C spikes/sherpa-capi compare-canonical
bench/.venv/bin/python bench/run.py --models compatible --set bench/manifest.csv --repeats 3
```

**Windows (W6):** the same `run.py` command, using `runtime/sherpa-onnx-2.0.3-windows-x64.lock.json`. The `apple` stage is skipped.

## Amendments (dated; after the pre-registration commit `59d2b2f`)

- **2026-11-30, A1 (diagnostic only):** `score.py` reports an end-of-session truncation check for every system.
  - **What it measures:** the deletion rate in each clean session's last 10 reference words vs the rest, and how many sessions lose all of their last 5 words.
  - **Why:** Jarvis 1.1's `--transcribe-file` stops 0.5 s after the file ends. If the recogniser lags, the Apple baseline loses its final words, which inflates its WER and flatters any model/Apple ratio.
  - **Effect on verdicts:** none. It changes no threshold, metric or verdict rule. If Apple's tail is truncated, the WER-ratio row is reported with that caveat.
- **2026-11-30, A2:**
  - **Svarah licence confirmed** as **CC BY 4.0**. The gated dataset card says "This dataset is released under the CC BY 4.0", read with the owner's token at revision `ebbf777`.
  - **The builder** now writes only changed files, atomically. That lets Svarah be added while stages read existing audio; the content is unchanged.
- **2026-11-30, A3:**
  - **Svarah added under the frozen rules** (6,656 utterances; 115 clean + 115 noisy sessions, 70.4 min clean).
    - **Speakers:** the metadata-tuple rule gives **115 speakers**. The card says 117, so two pairs share every metadata field and are merged, which makes the speaker bootstrap slightly more conservative.
    - **Accent groups:** all 19 primary-language groups are present.
    - **Purely additive:** the rebuild added 6,886 rows and changed none. The latency set and idle mix are byte-identical.
  - **Run A stopped after 14 Apple sessions,** so that one run (B) covers the full manifest. Every stage is incremental, so the 14 finished sessions are kept.
  - **The machine state recorded before each timed run now lists the top CPU consumers.** The owner's machine also runs other workloads, and the editor alone used about one core. Their CPU isn't in the worker's process tree, but they compete for the machine.
  - **Timed stages run on AC power** (charger connected at about 10:20).
- **2026-11-30, security note:** the first Svarah download failure printed the owner's read-only HF token into a local log. The log was deleted, and `fetch.py` now passes it only through a private temporary header file, never on a command line. The owner was asked to refresh the token, which isn't needed again.
- **2026-11-30, A4 (informational only; verdicts unchanged):** the scorer breaks false and destructive actions on the spoken W3 negatives down by W3 category.
  - **Why:** Nemotron's preliminary destructive false positives come mostly from W3 negatives whose negativity exists **only in writing**: the `quoted` category ("'restart the computer'") and `near_miss` misspellings ("restart the computr"). Spoken aloud, these are acoustically the command itself. The rest are a genuine ASR effect: the recogniser drops a trailing wrapper word ("restart the computer now" → "Restart the computer").
  - **The pre-registration gap:** this asymmetry wasn't covered. Written-only variants were excluded from the spoken commands but not from the spoken negatives.
  - **The frozen counts and verdicts stand.** The breakdown is reported alongside them, and the router-design consequence (quote-based guards can't work on speech) is called out in the report.
- **2026-11-30, A5 (informational only; verdicts unchanged):** the report adds the paired WER ratio against Apple **within each dictation source** (Svarah: 115 speakers and 19 accent groups; EdAcc: 5 speakers, conversational).
  - **Why:** the pooled ratio mixes Svarah's read and extempore speech, where Apple is stronger, with EdAcc's conversational turns, where Apple drops many words.
  - **The baseline tool is not at fault:** Apple's long EdAcc monologues transcribe well (7% deletions), so this is a property of Apple on conversational speech.

---

## R1. Focused retest: Parakeet TDT-CTC 110M and Moonshine v2 Base EN (pre-registered 2026-11-30, before any R1 run)

**What it is:** the owner-approved follow-up to W5, after the W4 addendum (`ba0b230`) found both candidates COMPATIBLE.
- **Additive.** It has its own code (`retest.py`, `worker_offline.py`, `jarvisbench/offline.py`, `score_retest.py`) and its own raw folder (`results/raw/<date>-retest/`).
- **Historical results stay as they are.** The W5 results for Zipformer, Nemotron, Apple, the keyword spotter and the idle pipeline aren't changed. Nemotron's 20 destructive false positives stay counted, and its 600 MB requirement stays.
- **No re-runs of earlier components.** Zipformer, Nemotron, Apple, the keyword spotter and VAD are not re-run, because their code, models and configs haven't changed.

**R1.1 Runtime and engines:**
- **Runtime:** the same frozen runtime as W5. Every worker verifies its loaded images against the lock.
- **Engines:** built exactly as the W4-addendum harness builds them (`tools/compat_py.py` `build_offline`). Preflight checks they equal the C side's effective config, ignoring only threads and debug.
- **Scope:** both are **offline (non-streaming)**. They support **commands** and **paste-when-done dictation**, **not** word-by-word live typing.

**R1.2 Segmentation (the fairness rule):**
- **The VAD:** the frozen Silero VAD (`configs/silero-vad.json`):
  - threshold 0.5
  - **`min_silence_duration` = 250 ms**, the end-of-speech hang-over parameter
  - `min_speech_duration` 250 ms
  - 512-sample windows
  - `max_speech_duration` 20 s
- **Runs once per recording, over** every ASR item (`asr=1`) plus every Svarah single utterance (for the coverage report).
- **Saved** as sample offsets to **`datasets/vad-segments-v1.csv`** (committed): recording ID, segment index, start and end samples, recording length. Once that file exists it's reused, never regenerated, so both recognisers decode **exactly the same segments** in chronological order.
- **Decoding:**
  - the raw segment samples, with no padding and no resampling
  - texts joined with single spaces, empty segment texts dropped
  - the same normalisation as W5
- **Reported:**
  - recording duration, speech duration, discarded duration
  - segment count and duration distribution
  - rejected or empty segments
  - for Svarah utterances, the share left **effectively unchanged**: exactly one segment, covering ≥ 90% of the utterance
- **WER:** dictation WER is **recording level**, on the 150 clean and 150 noisy sessions; hypotheses are stitched. **There's no segment-level WER**, because only recording-level references exist.

**R1.3 Apple comparison:**
- **What Apple ran on:** the saved W5 Apple baseline (150 continuous clean sessions, `--locale en_IN`). It's reused unchanged, on the same session audio, the same references and the same normalisation.
- **What kind of comparison:** a **deployed-pipeline comparison**, continuous Apple against VAD-chunked offline models. It isn't a controlled comparison of the underlying ASR models.
- **Threshold scope:** the frozen ≤ 1.5 × Apple threshold is defined for **streaming** models (§7). For these two models the ratio and its paired speaker-bootstrap bound are reported, with the verdict **N/A (threshold scope: streaming)**. The verdict it *would* get is shown separately.

**R1.4 Accuracy procedures:**
- **Primary:** segment-stitched text for every set.
- **Secondary, commands only:** a **whole-clip (hold-to-talk) decode** of each command clip, with the same 0.5 s pre-roll as W5. It's never used on long recordings: in the dry run, an unsegmented 5-minute file pushed Moonshine past 19 GB.
- **Experiment X1 (separate; not a threshold row):** the same saved segments, padded by 0.3 s on both sides (clamped), decoded by both models. It shows whether the frozen VAD's segment boundaries clip speech; the dry run showed command openings such as "Go", "Type" being lost.
- **Repeats:** both models are fast, so pass 1, passes 2 and 3, and a 2-thread pass all decode **every item**. Same-thread passes must be byte-identical.

**R1.5 Router, commands and safety:**
- **Router:** unchanged (W3 catalogue v1, `jarvis-route --context`).
- **Reported separately:** router-only on the reference text, on raw ASR text (segment-stitched), and on whole-clip ASR text for commands. **No ASR-correction layer is evaluated in R1.**
- **Command accuracy and misresolution** stay **PENDING**: no consented real-speaker command recordings exist yet. The synthetic values are shown only for pipeline information.
- **False actions on negative audio and destructive false positives:** defined as in W5 (joined text or any segment).

**R1.6 Activation-gate experiment** (non-executing; nothing is executed in Phase 0):
- **The question:** for every clip that resolves to an actionable or destructive action (for each model, including Nemotron's 20 historical destructive false positives), did the deployed wake pipeline detect "Hey Jarvis" in it?
- **Data used:** the existing W5 wake-pipeline results, which cover the same audio and keyword-spotter config version 2.
- **Reading:** no detection means that resolution could **not** become actionable in wake mode.
- **What it doesn't show:**
  - It says nothing about **hold-to-talk**, where there's no wake gate.
  - **Voice verification** is **not measured**: it needs an enrolled speaker and real recordings.
- **The gate is not treated as a proven safety mechanism.**

**R1.7 Latency** (non-streaming bar ≤ 900 ms median, which must not be mixed with the 600 ms streaming bar):
- **Set and runs:** the frozen latency set (60 items), at real time, with 3 fresh workers × {1, 2} threads.
- **The paced VAD pipeline:** 100 ms chunks into the VAD, then 1 s of trailing silence. Each emitted segment is decoded at once.
- **Measured against the end of speech** (the manifest's VAD-derived `speech_end_s`):
  - **measured VAD hang-over:** end of speech → the last segment emitted
  - **queue:** emitted → decoder start
  - **pure decode**
  - **total:** end of speech → final text
- **Pass/fail:** **the total, warm, median**, judged with the hierarchical bootstrap. It's reported alongside the **frozen 250 ms hang-over parameter**.
- **Also reported:**
  - hold-to-talk, release at end of speech → final text from decoding the buffered utterance
  - cold (the first item after a fresh load) vs warm
  - model load time

**R1.8 Memory and CPU:**
- **Memory:** the W5 method (fresh worker, process-tree RSS and USS, nothing subtracted, the macOS footprint as a cross-check). Phases: harness baseline → load → loaded idle (model + VAD, 10 s of silence through the VAD) → active.
  - **Pass/fail:** peak active RSS_tree ≤ 600 MB, worst of 3 runs. The load transient is reported separately.
  - **Caveat:** the latency set's utterances are ≤ 8 s, so memory for 20 s dictation segments may be higher.
  - **Platform:** Mac figures are screening only; the 8 GB Windows verdict needs W6.
- **CPU:**
  - active CPU per run (% of one logical core, and of all cores)
  - logical-core count and power state recorded
  - **The idle wake pipeline is unchanged,** so W5's idle-CPU result carries over and is labelled as such.

**R1.9 Statistics and thresholds:** unchanged (§6, §7). Missing measurements are **PENDING**, never PASS.

### R1 findings recorded after the runs (2026-12-01; no rule changed)

- **R1-A1: the VAD's maximum segment length isn't a hard cap.** The frozen `max_speech_duration` of 20 s does **not** hard-cap segments in sherpa-onnx's Silero VAD.
  - **What happened:** in café noise the VAD hears near-continuous speech, so segments reached **106 s** (EdAcc noisy) and **45 s** (Svarah noisy). The offline models then received long inputs. Moonshine's noisy WER is 50.6%, against Parakeet's 19.3%.
  - **Correction:** this corrects R1.4's assumption that segments are capped at 20 s.
  - **Implication:** an unsegmented 5-minute file pushed Moonshine past 19 GB in the dry run. An app must enforce hard chunking. That's a W6/integration requirement, not something tuned here.
- **R1-A2: RSS is volatile under memory pressure on this Mac.**
  - **The evidence:** Parakeet's active-phase RSS ranged from 420 to 694 MB across runs, and fell *below* its RSS before decoding (USS 241–464 MB against about 650 MB). That's macOS compressing pages under memory pressure. Meanwhile its physical footprint (which includes compressed memory) was **714–725 MB** in every run.
  - **The frozen verdict uses active-phase RSS (worst run)** and is reported as is. The report flags that Parakeet's 2-thread PASS (567 MB) comes from compression and isn't evidence that it fits in 600 MB.
- **R1-A3: Moonshine's memory.**
  - **Load spike:** loading briefly reaches **577–679 MB** RSS, with a lifetime footprint of **about 660 MB**.
  - **Active phase:** 303–457 MB.
  - **Verdict:** the frozen active-phase metric is a PASS. The load spike is reported separately and needs W6 confirmation on the 8 GB Windows target.
