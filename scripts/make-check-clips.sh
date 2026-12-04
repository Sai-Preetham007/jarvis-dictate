#!/bin/sh
# The 20 clips bundled in the Windows check kit (Round 1): synthetic speech from macOS `say`
# (no personal recordings), converted to 16 kHz mono 16-bit WAV in core/jarvis-engine/check-clips/.
# The first three are the benchmark reference clips (bench/tools/make_reference_clips.sh).
# The WAVs are committed (CI runners have no `say`); rerun this only to change the set.
set -eu
cd "$(dirname "$0")/.."
OUT=core/jarvis-engine/check-clips
mkdir -p "$OUT"
n=0
make_clip() { # voice, text
  n=$((n + 1))
  name=$(printf '%02d' "$n")
  say -v "$1" -o "$OUT/$name.aiff" "$2"
  afconvert -f WAVE -d LEI16@16000 -c 1 "$OUT/$name.aiff" "$OUT/$name.wav"
  rm "$OUT/$name.aiff"
}
make_clip Samantha "Hey Jarvis, open Spotify."
make_clip Samantha "Search Google for Python tutorials."
make_clip Samantha "I will finish the assignment tomorrow and send it to the professor."
make_clip Samantha "Please remind me to call the dentist at four thirty on Thursday."
make_clip Samantha "The quarterly report is attached, and I would like your feedback before the end of the week."
make_clip Daniel "Could you move the meeting to Wednesday morning? Nine o'clock works better for me."
make_clip Daniel "Thank you for your email. I will look into the issue and get back to you shortly."
make_clip Daniel "The train to Edinburgh leaves at seven fifteen from platform nine."
make_clip Karen "We need to order more printer paper, two boxes of pens, and a new projector cable."
make_clip Karen "Good morning everyone. Let's start with a quick update on last week's progress."
make_clip Karen "Dear Sarah, I hope this message finds you well."
make_clip Moira "I think the best approach is to test it on a small group first and then roll it out to everyone."
make_clip Moira "Please send the invoice to the accounts team by Friday."
make_clip Rishi "Can you share the presentation slides with the whole team before the call?"
make_clip Rishi "The new feature should be available on all devices by the end of next month."
make_clip Rishi "Let me know if you have any questions, and I will be happy to help."
make_clip Tessa "Remember to water the plants, lock the back door, and turn off the lights when you leave."
make_clip Tessa "I am writing to confirm our appointment on the twelfth of March at two in the afternoon."
make_clip Samantha "It is certainly a beautiful day, and the whole family is going to the park for a picnic, so please bring some sandwiches, a blanket, and plenty of cold water."
make_clip Daniel "Okay, that sounds good."
ls "$OUT"/*.wav | wc -l
