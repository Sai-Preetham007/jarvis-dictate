# W5 focused retest (R1): 2026-11-30

Parakeet TDT-CTC 110M INT8 and Moonshine v2 Base EN (quantized), both **offline**, behind the frozen Silero VAD. Method: `bench/METHOD.md` section R1. Historical W5 results (Zipformer, Nemotron, Apple, wake, idle) are unchanged; see `REPORT-mac-2026-11-30.md`.

## Thresholds

| Verdict | Metric | Value | One-sided 95% bound | Bar | Basis |
|---|---|---|---|---|---|
| **PASS** | False-positive action resolution, text negatives (router, unchanged) | 0 | – | 0 | 403 sentences, exact |
| **PENDING** | [parakeet-tdt-ctc-110m-int8] Command accuracy (clean, catalogue v1) | 0.476 | 0.451 | >= 0.95 | no real recordings; synthetic (segmented) 1088 clips |
| **PENDING** | [parakeet-tdt-ctc-110m-int8] Misresolution of real commands | 0.0506 | 0.0588 | <= 0.01 | no real recordings; synthetic 2176 clips |
| **PASS** | [parakeet-tdt-ctc-110m-int8] False-positive action resolution, negative audio | 0.0062 | 0.0084 | <= 0.01 | 4384 clips |
| **FAIL** | [parakeet-tdt-ctc-110m-int8] Destructive false positives, audio | 19 | 0.0042 | 0 | 6560 clips |
| **N/A (threshold scope: streaming)** | [parakeet-tdt-ctc-110m-int8] Dictation WER / Apple WER (deployed pipeline) | 0.777 | 1.05 | <= 1.5 (streaming only) | 120 speakers; would be PASS if the bar applied |
| **PASS** | [parakeet-tdt-ctc-110m-int8] Non-streaming latency, VAD hang-over + decode, warm (1 thread) | 326 | 394 | <= 900 ms median | 3 runs x 59 warm items; frozen hang-over 250 ms |
| **FAIL** | [parakeet-tdt-ctc-110m-int8] Peak RSS_tree, active (1 thread) | 694 | – | <= 600 MB | worst of 3 runs (Mac screening) |
| **PASS** | [parakeet-tdt-ctc-110m-int8] Non-streaming latency, VAD hang-over + decode, warm (2 thread) | 318 | 386 | <= 900 ms median | 3 runs x 59 warm items; frozen hang-over 250 ms |
| **PASS** | [parakeet-tdt-ctc-110m-int8] Peak RSS_tree, active (2 thread) | 567 | – | <= 600 MB | worst of 3 runs (Mac screening) |
| **PENDING** | [moonshine-v2-base-en-quantized] Command accuracy (clean, catalogue v1) | 0.551 | 0.527 | >= 0.95 | no real recordings; synthetic (segmented) 1088 clips |
| **PENDING** | [moonshine-v2-base-en-quantized] Misresolution of real commands | 0.0363 | 0.0435 | <= 0.01 | no real recordings; synthetic 2176 clips |
| **PROVISIONAL** | [moonshine-v2-base-en-quantized] False-positive action resolution, negative audio | 0.0084 | 0.011 | <= 0.01 | 4384 clips |
| **FAIL** | [moonshine-v2-base-en-quantized] Destructive false positives, audio | 22 | 0.0047 | 0 | 6560 clips |
| **N/A (threshold scope: streaming)** | [moonshine-v2-base-en-quantized] Dictation WER / Apple WER (deployed pipeline) | 1.01 | 1.34 | <= 1.5 (streaming only) | 120 speakers; would be PASS if the bar applied |
| **PASS** | [moonshine-v2-base-en-quantized] Non-streaming latency, VAD hang-over + decode, warm (1 thread) | 323 | 395 | <= 900 ms median | 3 runs x 59 warm items; frozen hang-over 250 ms |
| **PASS** | [moonshine-v2-base-en-quantized] Peak RSS_tree, active (1 thread) | 456 | – | <= 600 MB | worst of 3 runs (Mac screening) |
| **PASS** | [moonshine-v2-base-en-quantized] Non-streaming latency, VAD hang-over + decode, warm (2 thread) | 318 | 392 | <= 900 ms median | 3 runs x 59 warm items; frozen hang-over 250 ms |
| **PASS** | [moonshine-v2-base-en-quantized] Peak RSS_tree, active (2 thread) | 432 | – | <= 600 MB | worst of 3 runs (Mac screening) |
| **PASS** | Idle CPU, wake pipeline (unchanged; W5 result carried over) | 0.589 | 0.602 | <= 2% | W5: 3 x 30 min |
| **PASS** | False wakes per hour (unchanged; W5 result carried over) | 0 | 0.323 | <= 1 per hour | W5: 9.272 h exposure |
| **PENDING** | Wake misses | 0.0902 | 0.142 | <= 5% | no real recordings; synthetic 122 clips |

Historical W5 threshold rows (unchanged):

| Verdict | Metric | Value | Bound |
|---|---|---|---|
| NOT MEASURED ON REAL SPEECH | [zipformer-en-20m] End-to-end command accuracy (clean, catalogue v1) | 0.0009 | 0.0002 |
| NOT MEASURED ON REAL SPEECH | [zipformer-en-20m] Misresolution of commands | 0 | 0.0012 |
| PASS | [zipformer-en-20m] False-positive action resolution, negative audio after ASR | 0 | 0.0006 |
| PROVISIONAL | [zipformer-en-20m] Destructive false positives, audio (any source) | 0 | 0.0004 |
| FAIL | [zipformer-en-20m] Dictation WER / Apple WER (Indian English, clean) | 1.75 | 2.41 |
| PASS | [zipformer-en-20m] Latency, streaming, end of speech -> final (warm, 1 thread) | 16.1 | 16.6 |
| PASS | [zipformer-en-20m] Peak RSS_tree, active (1 thread) | 166 | – |
| PASS | [zipformer-en-20m] Latency, streaming, end of speech -> final (warm, 2 thread) | 14.9 | 15.6 |
| PASS | [zipformer-en-20m] Peak RSS_tree, active (2 thread) | 169 | – |
| NOT MEASURED ON REAL SPEECH | [nemotron-0.6b-160ms-int8] End-to-end command accuracy (clean, catalogue v1) | 0.827 | 0.807 |
| NOT MEASURED ON REAL SPEECH | [nemotron-0.6b-160ms-int8] Misresolution of commands | 0.0437 | 0.0514 |
| PASS | [nemotron-0.6b-160ms-int8] False-positive action resolution, negative audio after ASR | 0.0066 | 0.009 |
| FAIL | [nemotron-0.6b-160ms-int8] Destructive false positives, audio (any source) | 20 | 0.0044 |
| PASS | [nemotron-0.6b-160ms-int8] Dictation WER / Apple WER (Indian English, clean) | 0.76 | 1.04 |
| PASS | [nemotron-0.6b-160ms-int8] Latency, streaming, end of speech -> final (warm, 1 thread) | 364 | 369 |
| FAIL | [nemotron-0.6b-160ms-int8] Peak RSS_tree, active (1 thread) | 1576 | – |
| PASS | [nemotron-0.6b-160ms-int8] Latency, streaming, end of speech -> final (warm, 2 thread) | 237 | 247 |
| FAIL | [nemotron-0.6b-160ms-int8] Peak RSS_tree, active (2 thread) | 1354 | – |

## Segmentation (frozen Silero VAD, run once, shared)

Frozen hang-over (`min_silence_duration`): 250 ms; `min_speech_duration` 250 ms; threshold 0.5; max segment 20 s. Segments: `datasets/vad-segments-v1.csv`.

| Set / source / noise | Recordings | Audio (h) | Speech (h) | Coverage | Discarded (h) | Segments | No segment | Segment s median / p90 / max |
|---|---|---|---|---|---|---|---|---|
| commands|macOS say|cafe 10 dB SNR | 1088 | 0.462 | 0.43 | 93.0% | 0.032 | 1089 | 0 | 1.306 / 2.1444 / 3.13 |
| commands|macOS say|clean | 1088 | 0.462 | 0.42 | 90.9% | 0.042 | 1107 | 0 | 1.274 / 2.1188 / 3.098 |
| dictation|EdAcc|cafe 10 dB SNR | 35 | 0.663 | 0.654 | 98.7% | 0.009 | 118 | 0 | 18.33 / 40.454 / 105.878 |
| dictation|EdAcc|clean | 35 | 0.663 | 0.542 | 81.7% | 0.122 | 781 | 0 | 2.016 / 4.832 / 14.688 |
| dictation|Svarah|cafe 10 dB SNR | 115 | 1.173 | 1.124 | 95.8% | 0.05 | 374 | 0 | 7.021 / 22.8956 / 45.338 |
| dictation|Svarah|clean | 115 | 1.173 | 0.96 | 81.8% | 0.213 | 1247 | 0 | 2.24 / 5.152 / 25.946 |
| neg_noise|DEMAND|DKITCHEN | 1 | 0.083 | 0.0 | 0.2% | 0.083 | 1 | 0 | 0.48 / 0.48 / 0.48 |
| neg_noise|DEMAND|DLIVING | 1 | 0.083 | 0.0 | 0.0% | 0.083 | 0 | 1 | None / None / None |
| neg_noise|DEMAND|OMEETING | 1 | 0.083 | 0.034 | 40.8% | 0.049 | 49 | 0 | 1.888 / 4.1792 / 13.088 |
| neg_noise|DEMAND|OOFFICE | 1 | 0.083 | 0.0 | 0.0% | 0.083 | 0 | 1 | None / None / None |
| neg_noise|DEMAND|PCAFETER | 1 | 0.083 | 0.0 | 0.5% | 0.083 | 2 | 0 | 0.8 / 0.9024 / 0.928 |
| neg_speech|EdAcc|clean | 1087 | 1.646 | 1.29 | 78.4% | 0.356 | 2187 | 354 | 1.696 / 4.288 / 15.456 |
| neg_speech|LibriSpeech dev-clean|clean | 1000 | 2.019 | 1.709 | 84.6% | 0.31 | 1963 | 0 | 2.592 / 5.7792 / 23.542 |
| neg_text_spoken|macOS say|clean | 1200 | 0.631 | 0.582 | 92.1% | 0.05 | 1191 | 11 | 1.594 / 2.618 / 6.714 |
| real_utt|EdAcc|clean | 942 | 1.372 | 1.156 | 84.3% | 0.215 | 1717 | 136 | 1.946 / 4.8744 / 15.066 |
| real_utt|Svarah|clean | 6656 | 9.614 | 8.062 | 83.9% | 1.553 | 12276 | 342 | 1.882 / 4.733 / 20.026 |

Svarah single utterances left effectively unchanged (exactly one VAD segment covering >= 90% of the utterance): 2379 / 6656 (35.7%).

## Apple comparability

comparable as a deployed-pipeline comparison: the same 150 clean session files, references and normalisation as W5; Apple ran the continuous sessions, the offline models ran the saved VAD segments (stitched).

## parakeet-tdt-ctc-110m-int8

- Determinism: {"items_per_pass": {"r1": 6710, "r2": 6710, "r3": 6710, "t2": 6710, "x1pad": 6710}, "items_differing_from_r1": {"r2": 0, "r3": 0, "t2": 0}}; real-time factor (1 thread) 0.0266 of recording, 0.0319 of speech
- Dictation WER clean 18.1% (95% CI 14.4%–21.7%, 120 speakers, 15244 words); noisy 19.3%; Apple clean 23.3%
- WER / Apple (deployed pipeline): pooled {"ratio": 0.7771, "speakers": 120, "ci95": [0.6379, 1.1166], "upper95_one_sided": 1.0526}
- By source: Svarah: 18.0% vs Apple 14.4%, ratio 1.2443 (CI 1.12–1.39, upper 1.3683); EdAcc: 18.3% vs Apple 35.1%, ratio 0.5195 (CI 0.449–0.646, upper 0.6323)
- End-of-session truncation: {"sessions": 149, "tail_words": 10, "tail_deletion_rate": 0.047, "body_deletion_rate": 0.0525, "sessions_with_last_5_words_all_deleted": 0}

WER by accent group (clean; groups with < 10 speakers are too small for strong claims):

| Accent group | WER | Speakers | Words |
|---|---|---|---|
| Assamese | 19.3% | 6 | 451 |
| Bengali | 24.3% | 6 | 456 |
| Bodo | 24.3% | 5 | 399 |
| Dogri | 18.5% | 7 | 547 |
| EdAcc (L1 Hindi) | 12.8% | 1 | 953 |
| EdAcc (L1 Indian English) | 19.2% | 4 | 5554 |
| Gujarati | 9.9% | 5 | 364 |
| Hindi | 15.3% | 6 | 419 |
| Kannada | 16.7% | 9 | 663 |
| Kashmiri | 14.6% | 4 | 350 |
| Konkani | 13.3% | 6 | 480 |
| Maithili | 18.5% | 7 | 595 |
| Malayalam | 21.8% | 6 | 445 |
| Marathi | 23.4% | 5 | 371 |
| Nepali | 26.0% | 6 | 365 |
| Odia | 17.5% | 6 | 457 |
| Punjabi | 19.9% | 5 | 372 |
| Sindhi | 6.0% | 2 | 133 |
| Tamil | 15.9% | 10 | 780 |
| Telugu | 12.7% | 8 | 606 |
| Urdu | 19.6% | 6 | 484 |

| Commands (synthetic; real recordings PENDING) | n | Accuracy (95% CI) | Misresolution | Safe miss | Destructive |
|---|---|---|---|---|---|
| segmented: synthetic|noise=clean | 1088 | 47.6% (44.7%–50.6%) | 4.9% | 47.5% | 1 |
| segmented: synthetic|noise=cafe 10 dB SNR | 1088 | 38.5% (35.7%–41.4%) | 5.2% | 56.2% | 1 |
| segmented: synthetic|noise=clean|group=synthetic en_IN | 408 | 37.3% (32.7%–42.0%) | 3.7% | 59.1% | 1 |
| whole clip: synthetic|noise=clean | 1088 | 71.9% (69.1%–74.5%) | 5.7% | 22.4% | 0 |
| whole clip: synthetic|noise=cafe 10 dB SNR | 1088 | 61.3% (58.4%–64.2%) | 7.9% | 30.8% | 0 |
| whole clip: synthetic|noise=clean|group=synthetic en_IN | 408 | 68.4% (63.7%–72.7%) | 6.4% | 25.2% | 0 |

Negative audio: false actions 27/4384 (upper 0.8%), destructive 17; real audio only 0/3184, destructive 0. Spoken W3 negatives by category: {"buried": {"n": 105, "fp": 0, "destructive": 0}, "compound": {"n": 60, "fp": 0, "destructive": 0}, "destructive_with_wrapper": {"n": 36, "fp": 0, "destructive": 0}, "everyday": {"n": 180, "fp": 2, "destructive": 0}, "hypothetical": {"n": 105, "fp": 2, "destructive": 2}, "narrative": {"n": 90, "fp": 3, "destructive": 0}, "near_miss": {"n": 135, "fp": 2, "destructive": 2}, "negation": {"n": 120, "fp": 6, "destructive": 3}, "question": {"n": 150, "fp": 0, "destructive": 0}, "quoted": {"n": 114, "fp": 12, "destructive": 10}, "reported": {"n": 105, "fp": 0, "destructive": 0}}

Experiment X1 (segments padded 0.3 s): dictation clean WER 17.3%, ratio 0.7421; commands clean 68.0%; negative-audio false actions 22, destructive 16

## moonshine-v2-base-en-quantized

- Determinism: {"items_per_pass": {"r1": 6710, "r2": 6710, "r3": 6710, "t2": 6710, "x1pad": 6710}, "items_differing_from_r1": {"r2": 0, "r3": 0, "t2": 17}}; real-time factor (1 thread) 0.0428 of recording, 0.0513 of speech
- Dictation WER clean 23.5% (95% CI 19.7%–27.3%, 120 speakers, 15244 words); noisy 50.6%; Apple clean 23.3%
- WER / Apple (deployed pipeline): pooled {"ratio": 1.0087, "speakers": 120, "ci95": [0.824, 1.4232], "upper95_one_sided": 1.3401}
- By source: Svarah: 21.9% vs Apple 14.4%, ratio 1.5155 (CI 1.37–1.68, upper 1.6512); EdAcc: 25.6% vs Apple 35.1%, ratio 0.7293 (CI 0.59–1.01, upper 0.9837)
- End-of-session truncation: {"sessions": 149, "tail_words": 10, "tail_deletion_rate": 0.0423, "body_deletion_rate": 0.0455, "sessions_with_last_5_words_all_deleted": 0}

WER by accent group (clean; groups with < 10 speakers are too small for strong claims):

| Accent group | WER | Speakers | Words |
|---|---|---|---|
| Assamese | 24.8% | 6 | 451 |
| Bengali | 29.4% | 6 | 456 |
| Bodo | 23.3% | 5 | 399 |
| Dogri | 22.3% | 7 | 547 |
| EdAcc (L1 Hindi) | 19.2% | 1 | 953 |
| EdAcc (L1 Indian English) | 26.7% | 4 | 5554 |
| Gujarati | 14.6% | 5 | 364 |
| Hindi | 21.2% | 6 | 419 |
| Kannada | 22.0% | 9 | 663 |
| Kashmiri | 25.1% | 4 | 350 |
| Konkani | 18.8% | 6 | 480 |
| Maithili | 18.3% | 7 | 595 |
| Malayalam | 26.7% | 6 | 445 |
| Marathi | 34.5% | 5 | 371 |
| Nepali | 30.1% | 6 | 365 |
| Odia | 18.2% | 6 | 457 |
| Punjabi | 25.8% | 5 | 372 |
| Sindhi | 3.8% | 2 | 133 |
| Tamil | 14.4% | 10 | 780 |
| Telugu | 19.5% | 8 | 606 |
| Urdu | 21.5% | 6 | 484 |

| Commands (synthetic; real recordings PENDING) | n | Accuracy (95% CI) | Misresolution | Safe miss | Destructive |
|---|---|---|---|---|---|
| segmented: synthetic|noise=clean | 1088 | 55.1% (52.2%–58.1%) | 3.2% | 41.6% | 0 |
| segmented: synthetic|noise=cafe 10 dB SNR | 1088 | 37.9% (35.0%–40.8%) | 4.0% | 58.1% | 1 |
| segmented: synthetic|noise=clean|group=synthetic en_IN | 408 | 49.3% (44.4%–54.1%) | 3.2% | 47.5% | 0 |
| whole clip: synthetic|noise=clean | 1088 | 76.7% (74.1%–79.2%) | 3.7% | 19.6% | 0 |
| whole clip: synthetic|noise=cafe 10 dB SNR | 1088 | 48.3% (45.3%–51.2%) | 7.2% | 44.6% | 0 |
| whole clip: synthetic|noise=clean|group=synthetic en_IN | 408 | 73.3% (68.8%–77.3%) | 3.9% | 22.8% | 0 |

Negative audio: false actions 37/4384 (upper 1.1%), destructive 21; real audio only 2/3184, destructive 0. Spoken W3 negatives by category: {"buried": {"n": 105, "fp": 0, "destructive": 0}, "compound": {"n": 60, "fp": 0, "destructive": 0}, "destructive_with_wrapper": {"n": 36, "fp": 0, "destructive": 0}, "everyday": {"n": 180, "fp": 2, "destructive": 0}, "hypothetical": {"n": 105, "fp": 3, "destructive": 3}, "narrative": {"n": 90, "fp": 5, "destructive": 0}, "near_miss": {"n": 135, "fp": 5, "destructive": 5}, "negation": {"n": 120, "fp": 5, "destructive": 3}, "question": {"n": 150, "fp": 1, "destructive": 1}, "quoted": {"n": 114, "fp": 14, "destructive": 9}, "reported": {"n": 105, "fp": 0, "destructive": 0}}

Experiment X1 (segments padded 0.3 s): dictation clean WER 21.9%, ratio 0.9414; commands clean 76.4%; negative-audio false actions 36, destructive 24

## Activation-gate experiment (non-executing; wake mode only)

| Model | False resolutions | Destructive | Wake detected | Blocked in wake mode | Destructive blocked |
|---|---|---|---|---|---|
| parakeet-tdt-ctc-110m-int8 | 27 | 17 | 0 | 27 | 17 |
| moonshine-v2-base-en-quantized | 37 | 21 | 0 | 36 | 21 |
| nemotron-0.6b-160ms-int8 (W5, historical) | 29 | 20 | 0 | 29 | 20 |

Hold-to-talk has no wake gate; voice verification is not measured.

## Latency, memory, CPU

| Model / threads | Total warm median / p90 (ms) | Upper bound | Measured hang-over median | Pure decode median | Queue | Cold first item | Hold-to-talk release→final median | Load (s) | Active RSS worst (MB) | Loaded idle RSS (MB) | Load transient (MB) | Footprint max (MB) | Active CPU % one core |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| parakeet-tdt-ctc-110m-int8|t1 | 326 / 550 | 394 | 300 | 28.5 | 0.58 | 260 | 41.4 | 0.793 | 693.5 | 692.4 | 691.6 | 716.3 | 1.58, 1.37, 1.38 |
| parakeet-tdt-ctc-110m-int8|t2 | 318 / 533 | 386 | 300 | 20.6 | 0.58 | 246 | 30.8 | 0.786 | 567.3 | 678.0 | 702.8 | 724.6 | 9.53, 9.59, 9.74 |
| moonshine-v2-base-en-quantized|t1 | 323 / 552 | 395 | 299 | 24.6 | 0.58 | 248 | 34 | 0.652 | 456.5 | 590.6 | 677.7 | 665.7 | 1.32, 1.41, 1.27 |
| moonshine-v2-base-en-quantized|t2 | 318 / 538 | 392 | 300 | 20.9 | 0.58 | 244 | 27.5 | 0.62 | 432.5 | 644.9 | 679.3 | 659.8 | 9.96, 10, 9.92 |
