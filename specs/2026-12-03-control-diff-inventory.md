# Inventory: `git diff main control -- Sources/Jarvis` (command files excluded)

Excluded as command-only files: `VoiceCommands.swift`, `ScreenClick.swift`, `PageVideos.swift`.
Classes: **fix-now** (bug fix both apps need, applied in Task 1), **engine (Task 4)** (shared capability to port into the Dictate engine), **control-only (Task 11)**.

## AudioCapture.swift
- Echo cancellation via Apple voice processing, with fallback to the plain mic and teardown in `stop()` (3 hunks): **engine (Task 4)**. It is a new capability, read from the `echoCancellation` default.

## Brand.swift
- Default name changed to "Jarvis"; new `supportFolderName` for per-app support folder: **engine (Task 4)**. Dictate must pick its own name and folder; the "Jarvis" default itself is control branding.

## DictationController.swift
- `isCommand` and `feedback` published properties: **control-only (Task 11)**.
- `commands` (VoiceCommands), `shiftAtPress`, `feedbackTask`, `userPaused`, `followUpUntil` properties: **control-only (Task 11)**.
- Doc comment on `consumed` reworded: **control-only (Task 11)**. Comment only, no behaviour; not worth carrying.
- `onHold` closure removed from its old spot and re-added later, with the "Click into a text box" prefix cleared: **fix-now**. Only the prefix change is a fix; the move is incidental.
- `hotkey.onDown` takes a `shift` argument and sets `shiftAtPress`; `onPauseKey` wired: **control-only (Task 11)** (needs the Task 4 HotkeyMonitor change in the engine first).
- `commands.onFeedback`, `commands.onPause`, `showFeedback`: **control-only (Task 11)**.
- `togglePause()` (pause/resume listening): **control-only (Task 11)**.
- `isOwnersSentence` (voice check on follow-up commands): **control-only (Task 11)**; uses the engine's `checkUtterance`.
- Music ducking (`duckMusic`, `restoreMusic`, volume helpers): **control-only (Task 11)**.
- `rearmIfNeeded` guard adds `!userPaused`: **control-only (Task 11)**.
- Follow-up command window in `handle(...)`: **control-only (Task 11)**.
- `isCommand = settings.wakeRunsCommands` at wake start and `duckMusic()` call: **control-only (Task 11)**.
- `checkSilence` shorter silence for commands: **control-only (Task 11)**.
- `toggleFromMenu` resets `shiftAtPress`: **control-only (Task 11)**.
- `start()` sets `isCommand = shiftAtPress`: **control-only (Task 11)**.
- `stop()` calls `restoreMusic()`: **control-only (Task 11)**.
- `cancel()` restores music, skips clearing text for commands, resets `isCommand`: **control-only (Task 11)**.
- Switch commands only when `!isCommand`: **control-only (Task 11)**.
- `output()` returns the whole sentence for commands; doc comment reflowed: **control-only (Task 11)**.
- "Switch apps by voice (dictation only)" mark comment and removed inline comment in `applySwitchCommands`: **control-only (Task 11)**. Comment only.
- `typeCurrent()` skips typing for commands: **control-only (Task 11)**.
- `commit()` runs the command and sets follow-up: **control-only (Task 11)**.

## HotkeyMonitor.swift
- `onDown` passes a Shift flag; `shiftAtDown` tracking and ignoring Shift changes mid-press: **engine (Task 4)**.
- `onPauseKey` callback, double-tap Right Option tracking (`trackRightOption`), Control+Option+P detection: **engine (Task 4)**.
- Mouse-down events added to the tap mask; `cmdClean` resets on click and key: **engine (Task 4)**.

## OverlayPanel.swift
- Caption shows `feedback`, "Say a command…" and "Command" hint: **control-only (Task 11)**.

## Settings.swift
- `wakeRunsCommands`, `duckWhileListening`, `followUpSeconds` settings: **control-only (Task 11)**.
- `echoCancellation` setting: **engine (Task 4)** (goes with the AudioCapture change).

## SettingsView.swift
- Toggle "Hear me over music (experimental: cancel the Mac’s own sound)": **engine (Task 4)**.
- Toggles for command wake, ducking, follow-up picker, "Commands:" help text: **control-only (Task 11)**.

## TextInjector.swift
- New `pasteToFrontApp(_:)` for voice commands: **engine (Task 4)**. The design spec makes it public engine API for explicit commands.
- `tapKey` changed from private to internal for commands: **engine (Task 4)**. Same reason: public engine API per the design spec (The engine boundary).

## VoiceID.swift
- `VoiceProfile.url` uses `Brand.supportFolderName`: **engine (Task 4)**.
- `VoiceGate.utteranceClip` and `checkUtterance`: **engine (Task 4)**. Only used today by Control's follow-up check; unsure whether Dictate needs it, so kept with the engine.

## main.swift
- `--list-videos` diagnostic (uses PageVideos): **control-only (Task 11)**.
- `$feedback` subscription, `overlayActive`/`feedback`/`updateOverlay()` overlay logic: **control-only (Task 11)**.
- `pauseItem` menu item, `togglePauseFromMenu`, title toggling in `menuWillOpen`: **control-only (Task 11)** (depends on the engine pause key from Task 4).
- Menu header hard-coded to "Jarvis" instead of `Brand.name`: **control-only (Task 11)**. Do not carry; Dictate keeps `Brand.name`.
- Menu hint text mentions "⇧ Shift + it for a command" and drops "tap to toggle": **control-only (Task 11)**.
