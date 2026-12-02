#!/bin/sh
# Download the W4 candidate models (plus the W4 addendum: Parakeet, Moonshine v2, Kroko) into bench/models/ (git-ignored) and verify
# them. Archives are kept only until extracted; nothing here is committed.
#
#   bench/tools/fetch_models.sh            # download + verify + extract
#   bench/tools/fetch_models.sh --record   # print SHA-256 of what was downloaded
#
# SHA-256 values are pinned below (W4: recorded on first download, 2026-11-30;
# W4 addendum: the GitHub release's published asset digests, checked on download). A
# mismatch stops the script.
set -eu
cd "$(dirname "$0")/.."
mkdir -p models
BASE=https://github.com/k2-fsa/sherpa-onnx/releases/download

# name | url | sha256 (empty = record mode only)
MODELS="
zipformer-en-20m|$BASE/asr-models/sherpa-onnx-streaming-zipformer-en-20M-2023-02-17.tar.bz2|9c559283e8498d3fe95913c79ca1cb454bb26281ac2b102b41306c7d752765d9
nemo-ctc-80ms-int8|$BASE/asr-models/sherpa-onnx-nemo-streaming-fast-conformer-ctc-en-80ms-int8.tar.bz2|479759fbd5c69c909e7175d7773105a1bfabf82fa533de68c546c89d85f234e8
nemotron-0.6b-160ms-int8|$BASE/asr-models/sherpa-onnx-nemotron-speech-streaming-en-0.6b-160ms-int8-2026-04-25.tar.bz2|0ae73a41cd51599dc7cac9ac083d9d35de53d762ca45923505fde47a3751814b
kws-gigaspeech-3.3m|$BASE/kws-models/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01.tar.bz2|f170013b4716e41b62b9bfd809687c207cef798ef9bc6534d524e17af9b6561a
silero-vad|$BASE/asr-models/silero_vad.onnx|9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6
parakeet-tdt-ctc-110m-int8|$BASE/asr-models/sherpa-onnx-nemo-parakeet_tdt_ctc_110m-en-36000-int8.tar.bz2|17f945007b52ccd8b7200ffc7c5652e9e8e961dfdf479cefcabd06cf5703630b
moonshine-v2-base-en-quantized|$BASE/asr-models/sherpa-onnx-moonshine-base-en-quantized-2026-02-27.tar.bz2|43232c1d13013d37317163baec3135bd771a186a4356f28c889bab453bb0e891
kroko-en-2025-08-06|$BASE/asr-models/sherpa-onnx-streaming-zipformer-en-kroko-2025-08-06.tar.bz2|c8676e5ff9ac2a85296e53ee0fd4d5fb1db6770e7a7647166eeafe349ade6834
"

total=$(echo "$MODELS" | grep -c '|')
n=0
echo "$MODELS" | grep '|' | while IFS='|' read -r name url sha; do
  n=$((n + 1))
  file="models/$(basename "$url")"
  [ -x "$HOME/.claude/bin/progress.sh" ] && "$HOME/.claude/bin/progress.sh" "$((n - 1))" "$total" "downloading $name" >> "${PROGRESS_LOG:-/dev/null}"
  if [ ! -s "$file" ] && [ ! -e "models/$name.done" ]; then
    curl -fL --retry 3 -o "$file.part" "$url"
    mv "$file.part" "$file"
  fi
  if [ -s "$file" ]; then
    got=$(shasum -a 256 "$file" | cut -d' ' -f1)
    size=$(stat -f%z "$file" 2>/dev/null || stat -c%s "$file")
    echo "$name $got $size $(basename "$url")" >> models/downloaded.txt
    if [ -n "$sha" ] && [ "$got" != "$sha" ]; then
      echo "❌ SHA-256 mismatch for $name: $got (expected $sha)"; exit 1
    fi
    case "$file" in
      *.tar.bz2) tar -xjf "$file" -C models && rm "$file" ;;  # keep only the extracted model
    esac
    touch "models/$name.done"
  fi
done
[ -x "$HOME/.claude/bin/progress.sh" ] && "$HOME/.claude/bin/progress.sh" "$total" "$total" "models downloaded" >> "${PROGRESS_LOG:-/dev/null}"
echo "✅ models ready in bench/models/"
