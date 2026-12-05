#!/bin/sh
# Renders the Settings, overlay and welcome pages (demo data) to windows/preview/out/ with WebKit.
set -e
cd "$(dirname "$0")"
UI="file://$(cd ../ui && pwd)"
mkdir -p out
snap() { swift snapshot.swift "$UI/$1" "out/$2" "$3" "$4"; echo "out/$2"; }
snap "settings.html?demo" settings.png 600 1560
snap "settings.html?demo&micblocked" settings-mic-blocked.png 600 300
snap "overlay.html?demo&state=listening&text=Remind%20me%20to%20call%20the%20dentist%20on%20Thursday&level=0.7" overlay-listening.png 560 72
snap "overlay.html?demo&state=starting&level=0" overlay-starting.png 560 72
snap "overlay.html?demo&state=idle&message=Can%27t%20type%20into%20taskmgr.exe%3A%20it%20runs%20as%20administrator.%20Your%20words%20are%20kept%3B%20switch%20to%20another%20app." overlay-message.png 560 72
snap "welcome.html?demo&page=welcome" welcome-1-welcome.png 780 600
snap "welcome.html?demo&page=mic" welcome-2-mic.png 780 600
snap "welcome.html?demo&page=try" welcome-3-try.png 780 600
snap "welcome.html?demo&page=voice" welcome-4-voice.png 780 600
snap "welcome.html?demo&page=done" welcome-5-done.png 780 600
snap "welcome.html?demo&page=mic&micblocked" welcome-2-mic-blocked.png 780 600
