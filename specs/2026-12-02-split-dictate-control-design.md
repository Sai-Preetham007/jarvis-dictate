# Split Jarvis into two repos: Jarvis Dictate and Jarvis Control

Status: draft for approval · 2026-12-03 (owner's answers folded in)

## Intent and why

Jarvis is two products today, built from one repo:

- **Jarvis Dictate**: the basic app. You hold a key (or say "Hey Jarvis") and it types what you say into any app.
- **Jarvis Control**: the upgrade. Everything Dictate does, plus running the Mac by voice (open/switch apps, volume, search, click what's on screen, play videos).

Most people install one or the other, never both, so Control must contain all of Dictate's features.

The owner wants **one repo per product** so each is easy to maintain, and so it is always obvious which app a change lands in. Today that is unclear: both apps live in one repo on two long-lived branches, they share most of their code by copy, and fixes made to one silently miss the other. The Mail-delete safety fix had to be ported by hand to Control after it shipped in Dictate.

## How it works today

- One public GitHub repo, `Sai-Preetham007/jarvis`.
  - `main` = Jarvis Dictate (bundle ID `com.jarvis.dictation`, v1.2.0).
  - `control` = Jarvis Control (bundle ID `com.jarvis.control`, v1.0.0). It forked from `main` at `b4be72a` and has 47 commits of its own, including the Phase 0 speech-model research (`phase0` branch), the Rust command router (`core/`, built into the `jarvis-route` helper), benchmarks (`bench/`, `baseline/`) and spikes (`spikes/`).
  - Other branches (`dictate-1.2`, `mac-commands`, `phase0`) are already merged into one of the two.
  - Tags: `v1.1.0`, `dictate-v1.2.0` (Dictate), `control-v1.0.0` (Control).
- The website (landing page plus a Dictate page and a Control page, `sai-preetham007.github.io/jarvis/`) is built from `website/` by `scripts/build-site.py` into `docs/` on `main`, and served by GitHub Pages from `main:/docs`.
- Both apps are one Swift package with an executable target (`Jarvis`), a pure-logic target (`JarvisCore`, checked by `make test`), and a system library (`CSherpaOnnx`) for on-device voice ID, linked from `vendor/` (git-ignored, fetched by `scripts/fetch-voiceid.sh`).
- Control's additions inside shared files (measured with `git diff main control`):
  - `DictationController`: command sessions (`isCommand`, Shift + hotkey, "Hey Jarvis runs commands"), follow-up commands without "Hey Jarvis", pause/resume, lowering music while a command is spoken, shorter silence timeout for commands, `feedback` text for the overlay.
  - `HotkeyMonitor`: reports whether Shift was held; pause gesture (double-tap Right ⌥, ⌃⌥P); watches mouse clicks so ⌥-click isn't a tap.
  - `AudioCapture`: optional echo cancellation (Apple voice processing).
  - `VoiceID`: a whole-sentence voice check (`checkUtterance`) for follow-up commands; per-app support folder.
  - `Settings` / `SettingsView` / `main.swift` / `OverlayPanel` / `Brand`: command settings, pause menu item, feedback in the overlay, app name.
  - `TextInjector`: `tapKey` and `pasteToFrontApp` for commands.
  - Control-only files: `VoiceCommands.swift`, `ScreenClick.swift`, `PageVideos.swift`, plus `core/` (Rust).
- When both apps run at once they both grab Right ⌥ and both type every word (seen on 2026-12-02).

## Goals

1. Two GitHub repos, `jarvis-dictate` and `jarvis-control`, each building and installing its own app.
2. Dictation code lives in **one** place, the Dictate repo. Control uses it and adds commands on top. A typing fix is made once, in Dictate, and reaches Control by moving Control to the new Dictate version.
3. It is obvious from the repo which app a change affects: typing/listening → Dictate repo; commands/clicking/system control → Control repo.
4. Git history is kept: Dictate's history in the Dictate repo, Control's history in the Control repo.
5. Installed apps keep their bundle IDs, permissions, settings and saved voiceprints.
6. Both apps keep working exactly as they do today from the user's point of view (no feature lost, no new permission asked for).

## Non-goals

- New features in either app.
- A third shared repo (option 3, rejected below).
- CI, notarization or an auto-updater (can come later).
- Changing how Control's commands behave.

## Anti-goals (would make this a failure even if it builds)

- A dictation fix that has to be made twice, or that Control can silently miss.
- Both apps typing at once on a Mac that has both installed.
- Users losing permissions, settings or their voiceprint after updating.
- Control's command code, or Control-only settings, leaking into the Dictate app.

## Constraints

- **SwiftPM forbids `unsafeFlags` in a package used as a dependency.** Today's `-L vendor/sherpa/lib` linker flag, and `vendor/` being git-ignored, both break when Control depends on the Dictate package by URL. The sherpa-onnx library has to reach Control another way (see Packaging).
- macOS 26, Swift tools 6.0, language mode 5; Command Line Tools only (no Xcode required for `make test`).
- The Rust `jarvis-route` helper is built by `cargo` from `core/` and copied into Control's app bundle.
- `core/jarvis-core` is one Rust crate holding two things: a golden-parity port of the Swift typing logic (`voice/`, `text/`, `hotkey/`, proven by `tests/golden_replay.rs` and `spikes/golden`, which reads `../../Sources/JarvisCore`), and the command router (`router/`, `commands/`, `bin/jarvis-route.rs`). The router uses the crate's text helpers (`icu`, `unicode`) but none of the typing logic.
- The repo is public, and GitHub Pages serves the website from it.

## Approaches

1. **Two independent copies.** Each repo has its own copy of the dictation code. Fastest to set up, each repo fully standalone, but every dictation fix must be copied into Control by hand and the two drift (this is the problem today).
2. **Control builds on Dictate.** *(Chosen.)* The Dictate repo publishes the dictation engine as a Swift library. The Control repo depends on it by version and adds commands. Matches the product model (basic + upgrade); typing fixes happen once. Costs a one-time cleanup so Control's extras plug into the engine instead of being edited into it.
3. **Third shared repo (`jarvis-kit`).** Cleanest separation, but three repos to maintain instead of two.

The owner picked **2** on 2026-12-02.

## Design

### Repos and what goes where

| | `jarvis-dictate` | `jarvis-control` |
|---|---|---|
| History | today's `main` history | today's `control` history |
| App | Jarvis Dictate (`com.jarvis.dictation`) | Jarvis Control (`com.jarvis.control`) |
| Swift products | library **`JarvisDictation`** (the engine) + app **Jarvis Dictate** | app **Jarvis Control**, depends on `JarvisDictation` |
| Owns | audio, speech, wake word, voice ID, hotkey, typing, transcript logic (`JarvisCore`), overlay, shared settings, `make test` checks; the **Rust typing core** (`core/jarvis-core`: `voice/`, `text/`, `hotkey/`, `icu`, `unicode`, golden tests); the speech research (`bench/`, `baseline/`, Phase 0 notes) and `spikes/` (golden, uniffi-swift) | `VoiceCommands`, `ScreenClick`, `PageVideos`, command settings, command log; the **Rust command router** (new crate `jarvis-commands`: `router/`, `commands/`, catalogue, `jarvis-route` binary and its tests) |
| Rust | crate `jarvis-core` (the future shared engine) | crate `jarvis-commands`, depends on `jarvis-core` from `jarvis-dictate` by git tag |
| Website | landing page + Dictate page, `sai-preetham007.github.io/jarvis-dictate/` | Control page + command list, `sai-preetham007.github.io/jarvis-control/` |
| Visibility | public (required: Control downloads from it) | public |
| Tags | `v1.x.y` (continues from 1.2.0) | `v1.x.y` (continues from 1.0.0) |

### The engine boundary

`JarvisDictation` contains everything both apps need identically. The rule for any file: **if Dictate needs it, it is in the engine; if only Control needs it, it is in Control.**

Control's extras become documented extension points on the engine, not edits to it:

- **Session mode.** When a listening session starts, the engine asks a delegate whether it's dictation or a command. Inputs: how it started (hotkey or "Hey Jarvis") and whether Shift was held. Dictate's default answer is always "dictation". In command mode the engine types nothing, uses the shorter silence timeout, and hands the finished sentence to the delegate.
- **Armed sentences.** While listening for "Hey Jarvis", a finished sentence with no wake phrase is offered to the delegate first (Control uses this for follow-up commands). Default: ignore it, as Dictate does today.
- **Session start/end hooks.** Control lowers and restores the music here.
- **Pause.** Pause/resume is an engine state, so "Hey Jarvis" listening stops while paused. The pause gestures (double-tap Right ⌥, ⌃⌥P) are an opt-in hotkey feature; Dictate leaves it off.
- **Hotkey.** The engine's hotkey monitor reports whether Shift was held and watches mouse clicks; both are harmless for Dictate.
- **Feedback text.** The engine exposes a short message for the overlay ("Opening Spotify"); Control sets it.
- **Echo cancellation** and the **whole-sentence voice check** move into the engine as general capabilities (off / unused in Dictate).
- **App identity.** The app passes its name and support folder to the engine. Dictate keeps the folder `Jarvis` (where its voiceprint is today); Control keeps `Jarvis Control`.
- **Command typing.** `tapKey` and `pasteToFrontApp` become public engine API for explicit commands; dictation keeps the target lock and text-box guard.

Each app owns its own shell: `main.swift` (menu bar, menu items), onboarding, the settings window, branding and `Info.plist`. The engine supplies the shared settings sections and the overlay so the shells stay small. Control adds its own settings section (commands, echo cancellation, music ducking, follow-up time) and its pause menu item.

### The Rust core

The owner's direction is that **the Rust core is the future engine** that will replace the Swift typing logic in both apps. That replacement is *not* part of this split. The split just puts each piece of Rust where it belongs, so the future step needs no further moves:

- `jarvis-core` (typing logic and text helpers) moves to `jarvis-dictate`, next to the Swift engine it mirrors. Its golden parity tests keep working there, because `spikes/golden` finds `Sources/JarvisCore` in the same repo. `make test` in Dictate also runs `cargo test` for it.
- The router, command types, catalogue and `jarvis-route` move out of `jarvis-core` into a new crate, `jarvis-commands`, in `jarvis-control`. It depends on `jarvis-core` through a cargo git dependency pinned to a Dictate tag, the same way the Swift side pins `JarvisDictation`.
- When Phase 1 wires the Rust core into the apps, it happens in `jarvis-dictate`, and Control gets it by moving to the new Dictate version.

### Packaging the voice-ID library

The engine uses sherpa-onnx through a SwiftPM **binary target** (an XCFramework) instead of `vendor/` + `unsafeFlags`. The Dictate repo builds the XCFramework from the pinned sherpa-onnx release with a script, and publishes it as a GitHub release asset referenced by URL and checksum. Both apps then build without `vendor/`. The ONNX voice model file is still copied into each app bundle by each repo's Makefile.

This Mac has only the Command Line Tools (no `xcodebuild -create-xcframework`), so the script assembles the XCFramework layout by hand (framework bundle plus `Info.plist`). That's the builder's to solve.

The Dictate repo must be **public**, because Control downloads the engine and the XCFramework without signing in. The Control repo can be public or private, since nothing depends on it.

### Website

Split by product, matching the code:

- `jarvis-dictate` hosts the landing page (both products) and the Dictate page at `sai-preetham007.github.io/jarvis-dictate/`.
- `jarvis-control` hosts the Control page and its command list (`commands.json`) at `sai-preetham007.github.io/jarvis-control/`.
- The site template, fonts, images and `build-site.py` are copied into both repos. Website look is allowed to drift, unlike code.
- Download links (`website/apps.json`, README) point at each new repo's own releases.
- The old address `sai-preetham007.github.io/jarvis/` keeps working: before the old repo is archived, its `docs/` is replaced with small redirect pages to the new addresses. Archived repos keep serving Pages, so the redirects stay up *(builder's call; to verify)*.

### Working across the two repos

- A dictation fix: change and test it in `jarvis-dictate`, tag a release, then bump the version in `jarvis-control` and rebuild.
- Developing both at once: `jarvis-control` can point at a local Dictate checkout with `swift package edit JarvisDictation --path ../jarvis-dictate`, then go back to the tagged version before committing.
- Each repo's README says in its first lines what the app is, what belongs in this repo, and what belongs in the other.

### Both apps on one Mac

*(Builder's call, open to the owner's correction.)* Control is the superset, so **Dictate always steps aside for Control**, with no prompts:

- While Jarvis Control is running, Jarvis Dictate is *dormant*: no hotkey event tap, no "Hey Jarvis" listening, microphone closed. Its menu shows "Off while Jarvis Control is running".
- Dictate watches app launches and quits (by bundle ID `com.jarvis.control`). It goes dormant when Control starts, and wakes up again when Control quits.
- Control never needs to check for Dictate. Both apps starting at login therefore resolves itself, with no race and no double prompt.

The dormant state lives in the engine (generic "another app owns the microphone and hotkey"), and only Dictate's shell turns it on.

### Migration outline

0. Bring dictation fixes that exist only on `control` into `main` first. Go through `git diff main control -- Sources` and move every change that isn't about commands. A known example: Control's `onHold` also clears the "Click into a text box…" status, and `main`'s doesn't. Otherwise Control would lose those fixes when it switches to the engine.
1. In this repo, on `main`: extract the engine into the `JarvisDictation` library and the binary target, without changing behaviour. Dictate builds, `make test` passes, and the app behaves as before.
2. Create the new public repo `jarvis-dictate` with full `main` history and Dictate's tags. Move the Rust typing core, the research and the spikes into it from `control`. Keep their history if practical, otherwise copy them with a commit that names the source commit. Publish the XCFramework release asset and tag a Dictate release.
3. Create the new public repo `jarvis-control` from the `control` branch history with Control's tag. Replace its copied engine files with the `JarvisDictation` dependency, move Control's extras onto the extension points, split the router out into `jarvis-commands`, and remove the files that now live in Dictate.
4. Re-create the releases in the new repos and re-upload their DMGs: Dictate `v1.2.0` from `dictate-v1.2.0` / `v1.1.0`, and Control `v1.0.0` from `control-v1.0.0`. Then publish each repo's website.
5. Build, test and install both apps from fresh clones. Check that bundle IDs, permissions, settings and voiceprints carry over.
6. Retire `Sai-Preetham007/jarvis`. Point its README and website at the two new repos (redirect pages), then archive it (read-only). Nothing is deleted.

### Verification

- `make test` passes in both repos (the checks for `JarvisCore`, `SwitchPhrase` etc. live in Dictate; Control adds its own checks for command parsing where they exist).
- Both apps build from a fresh clone with no `vendor/` folder.
- `cargo test` passes for `jarvis-core` (Dictate, including the golden replay) and for `jarvis-commands` (Control, the router tests).
- Both websites load, and the old `/jarvis/` address redirects.
- Manual check on the owner's Mac: Dictate types, holds words when you switch apps, and handles "switch typing to …". Control does all of that plus Shift + hotkey commands, "Hey Jarvis, open Spotify", follow-ups, "go to Brave and play music", and refuses to click Delete. Running both at once triggers the "only one Jarvis" prompt.

## Decided by the owner (2026-12-03)

- Approach 2: Control builds on Dictate.
- The Rust core is the future engine: it lives in `jarvis-dictate`, and Control's router depends on it.
- Two **new** repos, `jarvis-dictate` and `jarvis-control`. The old `jarvis` repo is archived, not renamed or deleted.
- Website split by product.
- Both repos public.

## Left to the builder

- Exact Swift API shape of the extension points (protocol vs closures).
- File-by-file split between engine and shell, following the rule above.
- How to rewrite history for the new repos (fresh push of the branch vs filter), as long as each repo keeps its product's commits.
- Whether files moving from `control` to `jarvis-dictate` (Rust core, research, spikes) keep their history or arrive as a labelled copy.
- How to assemble the XCFramework with only the Command Line Tools.
- Whether `jarvis-core`'s public API needs widening so `jarvis-commands` can use `icu` / `unicode`.
