<p align="center"><img src="website/img/logo-loop.webp" width="160" alt="Jarvis logo"></p>

# Jarvis Dictate

Jarvis Dictate: voice typing for Mac. This repo also publishes the dictation engine (`JarvisDictation`, Rust `jarvis-core`) that Jarvis Control builds on. Commands, clicking and system control belong in [jarvis-control](https://github.com/Sai-Preetham007/jarvis-control).

**Free, offline, streaming voice dictation for macOS.** Hold a key, talk, and the words appear
*while you're speaking*, correcting themselves as you go. It works the same way as Claude
Code's voice dictation, but in every app, with no subscription, account, API key or internet.

## Download

**[⬇ Download Jarvis Dictate for Mac (free)](https://github.com/Sai-Preetham007/jarvis-dictate/releases/latest/download/JarvisDictate.dmg)**
· Version 1.3 · 40 MB · [Release notes](https://github.com/Sai-Preetham007/jarvis-dictate/releases/latest) · [Website](https://sai-preetham007.github.io/jarvis-dictate/)

Requires a Mac with Apple silicon (M1 or later) and macOS 26 or later.

1. Open **JarvisDictate.dmg** and drag **Jarvis** into **Applications**.
2. Open Jarvis. **The first time**, macOS may say *"Apple could not verify Jarvis"*. Jarvis
   isn't registered with Apple yet, so confirm once: click **Done**, open **System Settings →
   Privacy & Security**, scroll down, click **Open Anyway** and confirm.
3. The welcome guide walks you through permissions, teaching Jarvis your voice, and a quick test.

## Features

- **Streaming (real-time) transcription.** Interim results show up as you talk and are
  rewritten in place until they're final.
- **Hold to talk** (push-to-talk): hold **Right ⌥ Option**, speak, then release.
- **Tap to toggle:** tap Right ⌥ once to start and tap again to stop.
- **"Hey Jarvis" wake word:** say *"Hey Jarvis, …"* and whatever follows is typed. Say
  **"Stop Jarvis"** or **"Thanks Jarvis"** to finish (the phrase isn't typed), press
  **Return**, or just stop talking. It ends after the silence time set in Settings (default 3 s).
- **Only your voice:** record yourself saying "Hey Jarvis" five times during setup, and the
  wake word ignores everyone else. This is on-device speaker verification.
- **Types into any app:** Terminal, Claude Code, VS Code, browsers, Slack, Notes and so on.
- **Fully on-device:** Apple's `SpeechAnalyzer` + `DictationTranscriber` (macOS 26+), with
  automatic punctuation and no time limit.
- **Menu-bar app:** a mic icon (red while listening) and a floating level meter with the live
  transcript.
- **Few dependencies:** plain Swift, AppKit and SwiftUI. It builds with just the Xcode
  Command Line Tools. The one add-on is the voice-ID engine: [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx)
  and a 28 MB CAM++ speaker model, both Apache-2.0. `make app` downloads the model once into `vendor/`;
  the engine library comes from the `SherpaOnnx` XCFramework attached to each release.

## Build from source

Requirements:

- macOS 26 (Tahoe) or later on Apple silicon
- Xcode Command Line Tools (`xcode-select --install`). The full Xcode app isn't needed.

```sh
git clone https://github.com/Sai-Preetham007/jarvis-dictate.git && cd jarvis-dictate
make cert      # one time: local code-signing cert so macOS remembers permissions
make app       # builds build/JarvisDictate.app
make test      # unit checks
make install   # builds, copies to /Applications, launches
make dmg       # optional: build/JarvisDictate.dmg installer, as published in Releases
```

SwiftPM downloads the voice-ID XCFramework from the `v1.3.0` release. For engine work before
that release exists, set `JARVIS_LOCAL_SHERPA=1` (for example `JARVIS_LOCAL_SHERPA=1 make test`):
it builds the XCFramework from `vendor/` with `scripts/make-sherpa-xcframework.sh` instead.

On first launch, grant three permissions (Jarvis → **Settings…** shows their status):

| Permission | Why |
|---|---|
| Microphone | to hear you |
| Speech Recognition | Apple's on-device recognizer |
| Accessibility | to see the hotkey system-wide and type into other apps |

The first time, macOS downloads the on-device speech model for your language once (free,
from Apple). After that, Jarvis works with Wi-Fi off.

## First launch

Each person who installs Jarvis gets a short **welcome guide**. Nothing is preset for
anyone:

1. **Meet Jarvis:** what it does.
2. **Permissions:** Microphone, Speech Recognition and Accessibility, each with an Allow button
   and live status.
3. **Teach Jarvis your voice:** say "Hey Jarvis" five times. This saves *their* voiceprint
   for *their* macOS account. It can be skipped, and then anyone can use the wake word.
4. **Try it now:** a text box to dictate into, plus a shortcut-key picker.
5. **All set:** open at login, and listen for "Hey Jarvis".

Reopen it any time from the menu (**Welcome Guide…**) or Settings → About. The voiceprint lives
in each user's `~/Library/Application Support/Jarvis/`, so two people on one Mac each have
their own.

## Use

| Action | What happens |
|---|---|
| **Hold** Right ⌥ (> 0.3 s) | records while held; release stops and finalizes |
| **Tap** Right ⌥ | starts recording (hands-free); tap again to stop |
| Right ⌥ + another key | treated as a normal ⌥ shortcut; dictation is cancelled |
| Say **"Hey Jarvis, …"** | starts dictation hands-free |
| Say **"Stop Jarvis"** / **"Thanks Jarvis"** | ends dictation now; the phrase isn't typed (works in hotkey mode too) |
| Press **Return** / **Enter** | ends dictation (live typing): the Return goes to the app as usual (sends the message, new line) and nothing more is typed after it. Paste-when-done mode ignores it. Start again with Right ⌥ or "Hey Jarvis" |
| Say **"Switch typing to Slack"** | dictation is locked to the app it started in, even if you click away; this moves it to another running app (and brings it forward). The phrase isn't typed. While the locked app isn't in front, your words wait and are typed when you return to it |
| Stay quiet | voice-started dictation ends after the silence time (Settings: 2–12 s, default 3 s) |
| Menu-bar mic → Start/Stop | same as tapping |

**Menu-bar icon:** 🎤 idle · 〰️ listening for "Hey Jarvis" · 🔴 dictating.

**About the wake word:** to hear "Hey Jarvis", the mic stays on while Jarvis runs, so macOS
shows its orange mic dot. Audio is processed on-device and nothing is typed until the
phrase is heard. Turn it off in Settings → *Say "Hey Jarvis" to start*.

**Only my voice:** open Settings → *Only my voice* → **Set up my voice…** and say "Hey Jarvis"
when asked, five times. Jarvis saves a voiceprint (a list of numbers, not audio) to
`~/Library/Application Support/Jarvis/voiceprint.json`. Each time it hears "Hey Jarvis", it
compares the audio of just those words with your voiceprint, which takes about 10 ms on-device.
If they don't match, it ignores the request. **Test** shows your match score. *Strictness*
sets the bar: Relaxed 0.40, Balanced 0.50, or Strict 0.60. Settings also shows the last
check, for example "ignored, not your voice (0.21)". The hotkey always works for anyone at
the keyboard.

**Settings:** hotkey (Right ⌥ / Right ⌘ / Right ⌃ / fn), insert mode, language
(`en_US`, `en_IN`, `en_GB`, …), sounds, overlay, launch at login.

**Insert modes**
- *Live typing* (default): streams text into the focused app and fixes it in place with the
  minimal backspaces.
- *Paste when done*: pastes the final text through the clipboard once you stop (then restores
  your clipboard). Use this for apps that handle synthetic typing badly.

## Develop

```sh
make test     # unit checks for diffing / transcript / hotkey / voice logic
make icon     # rebuild the app icon and website icons from the Violet logo video (VIDEO=path.mp4)
make run      # build + launch from ./build
build/JarvisDictate.app/Contents/MacOS/JarvisDictate --transcribe-file speech.aiff   # test streaming without a mic
build/JarvisDictate.app/Contents/MacOS/JarvisDictate --transcribe-file wake.aiff --enroll me1.aiff,me2.aiff   # + voice check
build/JarvisDictate.app/Contents/MacOS/JarvisDictate --voice-score me1.aiff,me2.aiff other.aiff …            # raw match scores
build/JarvisDictate.app/Contents/MacOS/JarvisDictate --snapshot shots/   # PNG of every welcome page, Settings tab and the overlay
```

Make a test file with `say -o speech.aiff "hello jarvis, this is a test"`. The debug mode
prints each interim (`~`) and final (`✓`) result with timestamps.

```
Sources/
  JarvisCore/            pure logic (tested)
    TextDiff.swift         minimal backspace+type edit → live self-correction
    Transcript.swift       volatile vs final result assembly
    HotkeyGesture.swift    tap-to-toggle vs hold-to-talk state machine
    WakePhrase.swift       "Hey Jarvis" detection + text after it
    StopPhrase.swift       "Stop Jarvis" / "Thanks Jarvis"
    SwitchPhrase.swift     "Switch typing to <app>"
    VoiceMatch.swift       voiceprint math + where "Hey Jarvis" was spoken
  JarvisDictation/       the dictation engine (a library product; speech, audio, typing, voice ID)
  JarvisDictateApp/      the app: main, welcome guide, settings, snapshots
  JarvisCoreChecks/      `make test` runner
core/                    Rust `jarvis-core`
bench/  baseline/  spikes/  specs/   benchmarks, baselines, experiments and design notes
scripts/                 build helpers (site, icon, voice-ID model, XCFramework)
website/  docs/          website sources, and the generated GitHub Pages site
```

## Building on the engine

Jarvis Control uses this repo as a Swift package. Add it with
`.package(url: "https://github.com/Sai-Preetham007/jarvis-dictate.git", from: "1.4.0")`
and depend on the `JarvisDictation` product.

## How it works

1. Holding the hotkey starts `AVAudioEngine`. Mic audio is converted to the model's format
   and streamed to `SpeechAnalyzer` in ~20 ms chunks.
2. `DictationTranscriber` (with `volatileResults`) sends back a best guess for the words
   so far, many times a second, and later a **final** result.
3. `Transcript` keeps finalized text plus the current volatile guess.
4. `TextDiff` compares that to what has already been typed and sends only the needed
   backspaces and characters. That's why "hello word" turns into "hello world" in place.

## Troubleshooting

- **Hotkey does nothing:** check Accessibility in System Settings → Privacy & Security. After
  a rebuild *without* `make cert`, remove Jarvis there and add it again.
- **"fn" hotkey opens the emoji picker:** set System Settings → Keyboard → "Press 🌐 key to"
  → *Do Nothing*, or use Right ⌥.
- **Some app ignores typed text:** switch Insert mode to *Paste when done*.
- **Reset all permissions:** `make uninstall`.

## License

MIT
