#!/bin/bash
# CI (windows-latest): renders the pages with headless Edge, the Chromium engine WebView2 uses,
# into windows/preview/out/. Same pages and demo data as render-mac.sh.
set -euo pipefail
cd "$(dirname "$0")"
EDGE="/c/Program Files (x86)/Microsoft/Edge/Application/msedge.exe"
UI="file:///$(cygpath -m "$(cd ../ui && pwd)")"
mkdir -p out
OUT="$(cygpath -m "$(pwd)/out")"
# A fresh profile and no first-run screens, or Edge can wait forever on the runner.
PROFILE="$(cygpath -m "${RUNNER_TEMP:-$TEMP}/edge-screenshots")"
snap() {
  timeout 60 "$EDGE" --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=2 \
    --no-first-run --no-default-browser-check --disable-extensions --user-data-dir="$PROFILE" \
    --window-size="$3,$4" --screenshot="$OUT/$2" "$UI/$1" >"out/$2.log" 2>&1 || true
  if test -s "out/$2"; then echo "out/$2"; rm -f "out/$2.log"; else echo "FAILED: $2" >&2; cat "out/$2.log" >&2; return 1; fi
}
snap "settings.html?demo" settings.png 600 1240
snap "settings.html?demo&micblocked" settings-mic-blocked.png 600 300
snap "overlay.html?demo&state=listening&text=Remind%20me%20to%20call%20the%20dentist%20on%20Thursday&level=0.7" overlay-listening.png 640 160
snap "overlay.html?demo&state=starting&level=0" overlay-starting.png 640 160
snap "overlay.html?demo&state=idle&message=Can%27t%20type%20into%20taskmgr.exe%3A%20it%20runs%20as%20administrator.%20Your%20words%20are%20kept%3B%20switch%20to%20another%20app." overlay-message.png 640 160
snap "welcome.html?demo&page=welcome" welcome-1-welcome.png 780 600
snap "welcome.html?demo&page=mic" welcome-2-mic.png 780 600
snap "welcome.html?demo&page=try" welcome-3-try.png 780 600
snap "welcome.html?demo&page=voice" welcome-4-voice.png 780 600
snap "welcome.html?demo&page=done" welcome-5-done.png 780 600
snap "welcome.html?demo&page=mic&micblocked" welcome-2-mic-blocked.png 780 600
