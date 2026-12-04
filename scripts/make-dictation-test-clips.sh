#!/bin/sh
# Clips for core/jarvis-dictation/tests/wav.rs: synthetic speech from macOS `say` (no personal
# recordings), 16 kHz mono 16-bit WAV, committed because CI runners have no `say`.
set -eu
cd "$(dirname "$0")/.."
OUT=core/jarvis-dictation/tests/clips
mkdir -p "$OUT"
make_clip() { # name, voice, text
  say -v "$2" -o "$OUT/$1.aiff" "$3"
  afconvert -f WAVE -d LEI16@16000 -c 1 "$OUT/$1.aiff" "$OUT/$1.wav"
  rm "$OUT/$1.aiff"
}
make_clip stop-jarvis Samantha "Remind me to buy milk tomorrow. Stop Jarvis."
make_clip thanks-jarvis Samantha "Please send the report to Anna. Thanks Jarvis."
ls "$OUT"
