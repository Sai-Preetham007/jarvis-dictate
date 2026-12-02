# Recording kit: real speakers for the pending W5 rows

These recordings turn the W5 rows marked **NOT MEASURED ON REAL SPEECH** (command accuracy, misresolution and wake misses) into real measurements.

**Recordings never go into git.** They stay in `bench/audio/` (git-ignored). Only the consent log (pseudonymous IDs, no names) and the numbers are committed.

## What to record

| Set | Prompts | Target |
|---|---|---|
| Commands | `bench/datasets/commands-spoken-v1.json` (the catalogue-v1 spoken prompts) | ≥ 5 Indian-English speakers (several regions, including you) × 2 mics, ≈ 300 clips in all; each speaker reads a share of the list |
| Wake phrase | `bench/datasets/wake-positives-v1.json` ("Hey Jarvis …") | ≥ 100 clips across the speakers |

**Mics:** use two different ones per speaker, for example the laptop's built-in mic and a headset or earphone mic. **Record in a normal room**, not a studio. Leave about half a second of silence before and after each prompt.

## Steps

1. **Consent first.** Each speaker reads and agrees to `consent.md`, and you add a row to its log: a pseudonymous ID (`S01`, `S02`, …), never a name.
2. **Record each prompt as its own WAV file** (any sample rate, mono or stereo), named `<speaker>_<mic>_<promptid>.wav`:
   - `speaker`: the pseudonymous ID, e.g. `S03`
   - `mic`: `laptop`, `headset` or `phone`
   - `promptid`: the `id` from the prompt list, e.g. `cmd017` or `wake04`

   For example: `S03_laptop_cmd017.wav`, `S03_headset_wake04.wav`.
3. **Describe each speaker** in a local `speakers.csv` (kept with the recordings, never committed): `speaker,accent_group`, e.g. `S03,Tamil` (their first language or region).
4. **Import:**

   ```bash
   bench/.venv/bin/python bench/recording/import.py /path/to/recordings /path/to/speakers.csv
   ```

   This converts every file to 16 kHz mono WAV in `bench/audio/w5/recorded/`, checks the names against the prompt lists, and appends `source=recorded` rows to `bench/manifest.csv`.
5. **Re-run W5** (`bench/run.py`). The scorer then judges the command and wake rows on the recorded clips; the synthetic clips stay as a reference.
