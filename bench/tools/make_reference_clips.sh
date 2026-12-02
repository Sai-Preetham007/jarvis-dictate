#!/bin/sh
# W4 reference clips: three synthetic utterances (macOS `say`, no personal voices),
# converted to 16 kHz mono 16-bit PCM WAV in bench/audio/reference/ (git-ignored).
# Their SHA-256 values are pinned in bench/configs/*.json; regenerate them on the
# machine that runs the comparison and the harness checks the hashes.
set -eu
cd "$(dirname "$0")/.."
OUT=audio/reference
mkdir -p "$OUT"
make_clip() { # name, text
  say -v Samantha -o "$OUT/$1.aiff" "$2"
  afconvert -f WAVE -d LEI16@16000 -c 1 "$OUT/$1.aiff" "$OUT/$1.wav"
  rm "$OUT/$1.aiff"
  printf '%s  %s\n' "$(shasum -a 256 "$OUT/$1.wav" | cut -d' ' -f1)" "$OUT/$1.wav"
}
make_clip ref-1-wake "Hey Jarvis, open Spotify."
make_clip ref-2-search "Search Google for Python tutorials."
make_clip ref-3-dictation "I will finish the assignment tomorrow and send it to the professor."
