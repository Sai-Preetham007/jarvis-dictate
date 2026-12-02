# Split Jarvis into jarvis-dictate and jarvis-control: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Two public repos, each building its own app. `jarvis-dictate` publishes the dictation engine (Swift library `JarvisDictation` + Rust crate `jarvis-core`). `jarvis-control` builds Jarvis Control on top of that engine, with its commands (Swift) and command router (Rust crate `jarvis-commands`). The old `jarvis` repo is archived and redirects to both.

**Architecture:** Work happens in two new local folders cloned from the existing repo: `~/Documents/Personal Projects/jarvis-dictate` (from `main`) and `~/Documents/Personal Projects/jarvis-control` (from `control`). Dictate is restructured first (engine library + thin app + extension points), then published and tagged `v1.3.0`. Control then replaces its copied engine with that dependency and moves its extras onto the extension points. Last, both apps are installed and verified, and the old repo is retired.

**Tech Stack:** Swift 6.4 (tools 6.0, language mode 5), SwiftPM with Command Line Tools only (no Xcode), AppKit/SwiftUI, Speech/AVFoundation, sherpa-onnx C API (dylibs), Rust 1.99 / cargo workspace, `gh` CLI, `git filter-repo`, GitHub Pages (`main:/docs`), Python 3 (`scripts/build-site.py`).

**Spec:** `specs/2026-12-02-split-dictate-control-design.md`

## Global Constraints

- Platform `macOS("26.0")`, `swift-tools-version: 6.0`, `swiftLanguageModes: [.v5]`. Builds must work with only the Command Line Tools (`xcodebuild` is not available).
- Bundle IDs are unchanged: Dictate `com.jarvis.dictation`, Control `com.jarvis.control`.
- Support folders are unchanged: Dictate `~/Library/Application Support/Jarvis`, Control `~/Library/Application Support/Jarvis Control`.
- UserDefaults keys and their defaults are unchanged in both apps.
- Signing stays as each Makefile does it today (`Jarvis Local Signing` if present, else ad hoc).
- Module and target names must be unique across the package graph:
  - Dictate: `JarvisCore`, `JarvisDictation`, `JarvisDictateApp`, `JarvisCoreChecks`.
  - Control: `ControlLogic`, `JarvisControlApp`, `JarvisControlChecks`.
- Products: Dictate libraries `JarvisDictation` (targets `JarvisDictation`, `JarvisCore`) and `JarvisCore` (pure logic only), and executable `JarvisDictate`. Control: executable `JarvisControl`.
- Engine version: Dictate tag `v1.3.0`. Control uses `.package(url: "https://github.com/Sai-Preetham007/jarvis-dictate.git", from: "1.3.0")`, and in Rust `jarvis-core = { git = "https://github.com/Sai-Preetham007/jarvis-dictate.git", tag = "v1.3.0" }`.
- Repos: `github.com/Sai-Preetham007/jarvis-dictate` and `github.com/Sai-Preetham007/jarvis-control`, both **public**. Pages from `main:/docs` at `sai-preetham007.github.io/jarvis-dictate/` and `…/jarvis-control/`.
- No behaviour changes and no new permissions, except Dictate going dormant while Control runs (spec: *Both apps on one Mac*).
- Never commit `vendor/`, `Frameworks/`, `build/`, `.build/`, `bench/.venv/`, `target/`.
- Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. PR bodies end with `🤖 Generated with [Claude Code](https://claude.com/claude-code)`.
- The old repo `Sai-Preetham007/jarvis` is never deleted and never force-pushed. Its only changes are the redirect commit in Task 15, then archiving it.

## Review Focus

1. **Existing users keep their voice and settings.** After the restructure, Dictate must still read `~/Library/Application Support/Jarvis/voiceprint.json`. Today Control derives its folder from the display name, and "Jarvis Dictate" would silently miss it. *(Test in Task 2: `AppIdentity` values. Manual check in Task 14.)*
2. **Control's settings survive.** The keys `wakeRunsCommands`, `duckWhileListening`, `followUpSeconds` and `echoCancellation` keep their exact names and defaults (`true`, `true`, `120`, `false`). *(Test in Task 10: `ControlDefaults`.)*
3. **Shift + hotkey in Dictate still types.** Shift reporting moves into the engine, but with no delegate every session is dictation. *(Manual step in Task 4, repeated in Task 14.)*
4. **Dictate comes back when Control quits.** The hotkey tap is re-attached and "Hey Jarvis" re-arms. A mute Dictate looks like a broken app. *(Test in Task 2: `Coexistence` both ways. Manual check in Task 14.)*
5. **⌥-shortcuts never pause Jarvis.** A long hold, or a key or click during the press, is not a tap. Only two quick, clean taps within the gap count. *(Test in Task 2: `DoubleTap`.)*

---

## Phase 1: jarvis-dictate

### Task 1: Working copy and dictation fixes that exist only on `control`

**Files:**
- Create: `~/Documents/Personal Projects/jarvis-dictate/` (clone)
- Create: `specs/2026-12-03-control-diff-inventory.md`
- Modify: `Sources/Jarvis/DictationController.swift` (the `injector.onHold` closure)

**Interfaces:**
- Produces: a branch `split` in `jarvis-dictate`. The inventory file lists every non-command hunk of `git diff main control -- Sources/Jarvis`, each marked **fix-now**, **engine (Task 4)** or **control-only (Task 11)**.

- [ ] **Step 1:** `git clone "/Users/saipreetham/Documents/Personal Projects/jarvis" jarvis-dictate && cd jarvis-dictate && git remote remove origin && git switch -c split`. Copy `specs/2026-12-02-split-dictate-control-design.md` and this plan into `specs/` (they are untracked in the old repo).
- [ ] **Step 2:** Run `git fetch "/Users/saipreetham/Documents/Personal Projects/jarvis" control:control`, then `git diff main control -- Sources/Jarvis ':!Sources/Jarvis/VoiceCommands.swift' ':!Sources/Jarvis/ScreenClick.swift' ':!Sources/Jarvis/PageVideos.swift'`. Write the inventory. Known entries:
  - `onHold` prefix "Click into a text box" → **fix-now**.
  - Shift/pause/mouse in `HotkeyMonitor`, echo cancellation in `AudioCapture`, `checkUtterance` in `VoiceID`, support folder in `Brand` → **engine**.
  - Command session, follow-ups, ducking, `feedback`, pause menu, command settings → **control-only**.
- [ ] **Step 3:** Apply every **fix-now** hunk. For `onHold`, also clear the status when it starts with `"Click into a text box"`.
- [ ] **Step 4:** Run `make test` (expected: `✔ all 97 checks passed`) and `swift build --product Jarvis` (expected: `Build complete!`).
- [ ] **Step 5:** Commit: `git add specs Sources && git commit -m "Bring Control-only dictation fixes into Dictate; add split design, plan and inventory"`.

### Task 2: Pure logic for the new engine features (TDD in `JarvisCore`)

**Files:**
- Create: `Sources/JarvisCore/Session.swift` (`SessionMode`, `SessionTrigger`, `SessionTiming`)
- Create: `Sources/JarvisCore/AppIdentity.swift` (`AppIdentity`, `Coexistence`)
- Create: `Sources/JarvisCore/DoubleTap.swift`
- Test: `Sources/JarvisCoreChecks/main.swift` (new suites registered in `suites`)

**Interfaces:**
- Produces:
  - `public enum SessionMode: Sendable, Equatable { case dictation, command }`
  - `public enum SessionTrigger: Sendable, Equatable { case hotkey, voice }`. This replaces `DictationController.Trigger`.
  - `public enum SessionTiming { static func silenceToStop(base: TimeInterval, mode: SessionMode) -> TimeInterval }`. Command mode returns `min(base, 1.5)`.
  - `public struct AppIdentity: Sendable, Equatable { let bundleID: String; let supportFolder: String; static let dictate; static let control }`
  - `public enum Coexistence { static func shouldBeDormant(_ me: AppIdentity, runningBundleIDs: Set<String>) -> Bool }`
  - `public struct DoubleTap: Sendable { init(maxTap: TimeInterval = 0.3, maxGap: TimeInterval = 0.45); mutating func down(at: TimeInterval); mutating func up(at: TimeInterval) -> Bool; mutating func interrupt() }`. `up` returns `true` when the second clean tap completes. The thresholds are copied from `control:Sources/Jarvis/HotkeyMonitor.swift` (`trackRightOption`).

- [ ] **Step 1: Write the failing checks**

```swift
enum SessionTests {
    static func commandStopsSooner() {
        expect(SessionTiming.silenceToStop(base: 2.0, mode: .command) == 1.5)
        expect(SessionTiming.silenceToStop(base: 1.0, mode: .command) == 1.0)
        expect(SessionTiming.silenceToStop(base: 2.0, mode: .dictation) == 2.0)
    }
}
enum IdentityTests {
    static func foldersAndIDsNeverChange() {
        expect(AppIdentity.dictate == AppIdentity(bundleID: "com.jarvis.dictation", supportFolder: "Jarvis"))
        expect(AppIdentity.control == AppIdentity(bundleID: "com.jarvis.control", supportFolder: "Jarvis Control"))
    }
    static func dictateStepsAsideForControl() {
        expect(Coexistence.shouldBeDormant(.dictate, runningBundleIDs: ["com.jarvis.control"]))
        expect(!Coexistence.shouldBeDormant(.dictate, runningBundleIDs: []))            // Control quit → back on
        expect(!Coexistence.shouldBeDormant(.dictate, runningBundleIDs: ["com.jarvis.dictation"]))
        expect(!Coexistence.shouldBeDormant(.control, runningBundleIDs: ["com.jarvis.dictation"]))
    }
}
enum DoubleTapTests {
    static func twoQuickTapsFire() {
        var t = DoubleTap()
        t.down(at: 0); expect(!t.up(at: 0.1))
        t.down(at: 0.3); expect(t.up(at: 0.4))
    }
    static func holdsAndShortcutsDontCount() {
        var t = DoubleTap()
        t.down(at: 0); expect(!t.up(at: 0.35))                 // held too long
        t.down(at: 0.5); expect(!t.up(at: 0.55))
        t.down(at: 0.6); t.interrupt(); expect(!t.up(at: 0.65)) // ⌥ + key/click
        var slow = DoubleTap()
        slow.down(at: 0); _ = slow.up(at: 0.1)
        slow.down(at: 0.6); expect(!slow.up(at: 0.7))          // gap 0.6 s > 0.45 s
    }
}
```

- [ ] **Step 2:** Run `make test`. Expected: compile error (the types don't exist yet).
- [ ] **Step 3:** Implement the three files. `Coexistence`: dormant iff `me == .dictate` and `runningBundleIDs` contains `AppIdentity.control.bundleID`. `DoubleTap` follows `trackRightOption`'s rules: a tap counts only if clean and shorter than `maxTap`, and fires when two counted taps' key-ups are less than `maxGap` apart.
- [ ] **Step 4:** Run `make test`. Expected: `✔ all … checks passed`, including suites `Session`, `Identity` and `DoubleTap`.
- [ ] **Step 5:** Commit: `git commit -m "JarvisCore: session mode, app identity, coexistence rule, double-tap gesture"`.

### Task 3: Restructure the package into engine + app (no behaviour change)

**Files:**
- Modify: `Package.swift`, `Makefile`
- Move to `Sources/JarvisDictation/`: `AudioCapture`, `AudioRing`, `SpeechEngine`, `TextInjector`, `HotkeyMonitor`, `DictationController`, `VoiceID`, `VoiceEnrollment`, `WakeDebug`, `Permissions`, `Settings`, `OverlayPanel`, `Brand`.
- Move to `Sources/JarvisDictateApp/`: `main.swift`, `Onboarding.swift`, `SettingsView.swift`, `Snapshots.swift`.

**Interfaces:**
- Produces: `import JarvisDictation` exposes, as `public`, everything the Dictate shell uses. That includes `DictationController` (its `@Published` state and the actions the menu, onboarding and settings call), `AppSettings` (all properties), `HotkeyChoice`, `InsertMode`, `OverlayPanel`, `Permissions`, `VoiceEnrollment`, `VoiceProfile`, `VoiceGate`, `WakeDebug`, `Brand` and `TextInjector.Target`. Make public only what the compiler asks for.

- [ ] **Step 1:** `git mv` the files as listed. In `Package.swift`:
  - library products `JarvisDictation` (targets `["JarvisDictation", "JarvisCore"]`) and `JarvisCore` (target `JarvisCore`);
  - executable product `JarvisDictate` with target `JarvisDictateApp` (depends on `JarvisDictation`);
  - `JarvisDictation` depends on `JarvisCore` and `CSherpaOnnx`, and keeps today's `linkerSettings`;
  - `JarvisDictateApp` gets the `-rpath @executable_path/../Frameworks` linker flag.
- [ ] **Step 2:** Run `swift build --product JarvisDictate`. Fix access-control errors by adding `public` (and `public init`) where the shell needs it. Expected end state: `Build complete!`.
- [ ] **Step 3:** In `Makefile`, change `cp .build/release/Jarvis` to `cp .build/release/JarvisDictate`, and change `swift build -c release --product Jarvis` to `--product JarvisDictate`.
- [ ] **Step 4:** Run `make test` and `make app`. Expected: all checks pass, and `Built build/JarvisDictate.app`.
- [ ] **Step 5:** Smoke check that the binary starts and links, using the existing snapshot mode: `build/JarvisDictate.app/Contents/MacOS/JarvisDictate --snapshot "$(mktemp -d)" --fresh; echo $?`. Expected: `0`, with PNGs written.
- [ ] **Step 6:** Commit: `git commit -m "Split into JarvisDictation engine library and JarvisDictateApp (no behaviour change)"`.

### Task 4: Engine extension points (ported from `control`, Dictate unchanged)

**Files:**
- Modify: `Sources/JarvisDictation/DictationController.swift`, `HotkeyMonitor.swift`, `AudioCapture.swift`, `VoiceID.swift`, `Settings.swift`, `TextInjector.swift`, `OverlayPanel.swift`, `Brand.swift`
- Create: `Sources/JarvisDictation/DictationDelegate.swift`
- Modify: `Sources/JarvisDictateApp/main.swift` (pass the identity)

**Interfaces:**
- Consumes: `SessionMode`, `SessionTrigger`, `SessionTiming`, `AppIdentity`, `DoubleTap` (Task 2).
- Produces:
```swift
@MainActor public protocol DictationDelegate: AnyObject {
    func sessionMode(trigger: SessionTrigger, shiftHeld: Bool) -> SessionMode
    /// While armed, a finished sentence with no wake phrase. Return true if handled (transcript is then cleared).
    func armedSentence(_ sentence: String, words: [TimedWord]) -> Bool
    func runCommand(_ sentence: String, trigger: SessionTrigger)
    func sessionWillStart(mode: SessionMode, trigger: SessionTrigger)
    func sessionDidEnd(mode: SessionMode, trigger: SessionTrigger)
}
// DictationController
public init(settings: AppSettings, identity: AppIdentity)
public weak var delegate: DictationDelegate?
@Published public private(set) var mode: SessionMode            // replaces Control's isCommand
@Published public private(set) var feedback: String
public func showFeedback(_ message: String)                      // clears after 2.5 s
@Published public private(set) var userPaused: Bool
public func togglePause()
public var pauseGestureEnabled: Bool                             // default false; Control sets true
public func ownerCheck(sentenceWords: [TimedWord]) -> VoiceGate.Verdict   // threshold = strictness − 0.10
public var injector: TextInjector { get }
// TextInjector
public func tapKey(_ code: CGKeyCode, flags: CGEventFlags = [])
public func pasteToFrontApp(_ text: String)
// AppSettings
public var echoCancellation: Bool                                // key "echoCancellation", default false
// VoiceGate
public static func checkUtterance(ring: AudioRing?, words: [TimedWord], profile: VoiceProfile, threshold: Float) -> Verdict
```

- [ ] **Step 1:** Port these from `control` (read them with `git show control:Sources/Jarvis/<file>`), behind the interfaces above:
  - Shift reporting, mouse-click tracking, the `⌃⌥P` shortcut and the double-tap pause, rebuilt on `DoubleTap` and active only when `pauseGestureEnabled`.
  - Echo cancellation, reading `AppSettings.echoCancellation`.
  - `checkUtterance`.
  - `feedback`, `showFeedback`, `togglePause` and `userPaused`. Pausing blocks re-arming, as `rearmIfNeeded` does on `control`.
  - Session mode via the delegate. With no delegate, mode is `.dictation`. Command mode types nothing, uses `SessionTiming.silenceToStop`, skips switch commands and hands the sentence to `runCommand` at commit.
  - `armedSentence` in `handleArmed`, called when there is no wake phrase and the result is final.
  - `sessionWillStart` / `sessionDidEnd` around every session, including cancel.
  - The overlay reads `mode` and `feedback`.
- [ ] **Step 2:** `VoiceProfile` / `VoiceID` storage uses `identity.supportFolder` instead of the hard-coded `"Jarvis"`. `main.swift` passes `.dictate`.
- [ ] **Step 3:** Run `make test` and `make app`. Expected: all pass and build.
- [ ] **Step 4 (Review Focus 3):** Run `make run`. In TextEdit: hold Right ⌥ and speak, and words appear. Hold Shift + Right ⌥ and speak, and words still appear (no command mode). Double-tap Right ⌥: nothing happens (pause is off in Dictate). Check that the voice lock still recognises you (Settings → voice), which shows the voiceprint loaded from `Jarvis/`.
- [ ] **Step 5:** Commit: `git commit -m "Engine: delegate, session mode, pause, feedback, echo cancellation, sentence voice check"`.

### Task 5: Dictate steps aside for Control

**Files:**
- Create: `Sources/JarvisDictation/CoexistenceMonitor.swift`
- Modify: `Sources/JarvisDictation/DictationController.swift`, `Sources/JarvisDictateApp/main.swift`

**Interfaces:**
- Consumes: `Coexistence.shouldBeDormant`, `AppIdentity` (Task 2).
- Produces:
  - `@MainActor public final class CoexistenceMonitor { public init(identity: AppIdentity, onChange: @escaping (Bool) -> Void) }`. It evaluates once at start, then on every `NSWorkspace` `didLaunchApplication` / `didTerminateApplication` notification.
  - `DictationController`: `@Published public private(set) var dormant: Bool` and `public func setDormant(_ on: Bool)`. On: stop any session (cancel), disarm, `hotkey.stop()`. Off: `restartHotkeyMonitor()` and `rearmIfNeeded()`. The 2-second timer must not re-attach the tap while dormant.

- [ ] **Step 1:** Implement both. In `main.swift`, create the monitor with `.dictate`. The menu's status line reads "Off while Jarvis Control is running" while `dormant`.
- [ ] **Step 2:** Run `make test` and `make app`.
- [ ] **Step 3 (Review Focus 4):** Run `make run`, then `open "/Applications/Jarvis Control.app"`. Expected: Dictate's menu shows the "Off…" line, and holding Right ⌥ types only once (Control's typing). Run `osascript -e 'quit app "Jarvis Control"'`. Expected: within 2 s, Dictate types again, and "Hey Jarvis" works if it's enabled.
- [ ] **Step 4:** Commit: `git commit -m "Dictate goes dormant while Jarvis Control runs, and resumes when it quits"`.

### Task 6: Voice-ID library as a SwiftPM binary target

**Files:**
- Create: `scripts/make-sherpa-xcframework.sh`
- Modify: `Package.swift`, `Makefile`, `.gitignore` (add `Frameworks/`)
- Delete: `Sources/CSherpaOnnx/`

**Interfaces:**
- Produces:
  - Binary target `SherpaOnnx`, imported as `import SherpaOnnx` (rename the `CSherpaOnnx` imports).
  - The script writes `Frameworks/SherpaOnnx.xcframework` and `build/SherpaOnnx.xcframework.zip`, and prints the zip's `swift package compute-checksum`.
  - `Package.swift` uses `.binaryTarget(name: "SherpaOnnx", path: "Frameworks/SherpaOnnx.xcframework")` when the environment variable `JARVIS_LOCAL_SHERPA=1` is set. Otherwise it uses `.binaryTarget(name: "SherpaOnnx", url: "https://github.com/Sai-Preetham007/jarvis-dictate/releases/download/v1.3.0/SherpaOnnx.xcframework.zip", checksum: "<from script>")`.
  - No `unsafeFlags` remain in `JarvisDictation`.

- [ ] **Step 1:** Write the script. It takes `libsherpa-onnx-c-api.dylib` and `libonnxruntime.dylib` (both `@rpath/…`; the C API library depends on onnxruntime) plus `c-api.h` from `vendor/sherpa`, and assembles the XCFramework by hand with an `Info.plist` and a `macos-arm64` slice. Try in this order, and keep the first that passes Step 3:
  - (a) A library-type XCFramework containing the C API dylib with `Headers/` and a `module.modulemap`, with onnxruntime shipped beside it.
  - (b) Each dylib wrapped as a `.framework` (`install_name_tool -id @rpath/<Name>.framework/<Name>`, `-change` for the onnxruntime reference, then `codesign -s -`), inside an XCFramework, with two binary targets if needed.

  Record which variant worked in a comment at the top of the script.
- [ ] **Step 2:** Update `Package.swift` as above. In the Makefile's `app` recipe, copy the libraries from the binary target's build output into `Contents/Frameworks` instead of from `vendor/`.
- [ ] **Step 3:** Run `JARVIS_LOCAL_SHERPA=1 make app`, then `build/JarvisDictate.app/Contents/MacOS/JarvisDictate --snapshot "$(mktemp -d)" --fresh; echo $?`. Expected: `0`, and no `Library not loaded` from dyld. `otool -L` on the binary shows only `@rpath` sherpa/onnxruntime entries.
- [ ] **Step 4:** Commit the script, `Package.swift` (with the checksum still a placeholder until Task 8), `Makefile` and `.gitignore`: `git commit -m "Voice ID through a SwiftPM binary target instead of vendor/ + unsafeFlags"`.

> From here until the `v1.3.0` release exists (Task 8, Step 5), SwiftPM can't resolve the URL variant. Run **every** `swift` / `make` command with `JARVIS_LOCAL_SHERPA=1`.

### Task 7: Rust typing core, research and spikes move into Dictate

**Files:**
- Create (copied from `control`): `core/` (only `jarvis-core`), `bench/`, `baseline/`, `spikes/`
- Modify: `core/jarvis-core/src/lib.rs`, `core/Cargo.toml`, `Makefile` (`test:`), `.gitignore`
- Delete (in the copy): `core/jarvis-core/src/router/`, `src/commands/`, `src/bin/`, `catalogue/`, `tests/router.rs`, `tests/router_props.rs`, `tests/fixtures/`

**Interfaces:**
- Produces: crate `jarvis-core` without `router` or `commands`. `pub mod icu` and `pub mod unicode` stay public, because Control's router uses them. The `pub use router::…` / `commands::…` re-exports are removed.

- [ ] **Step 1:** `git archive control core bench baseline spikes | tar -x`. This copies only tracked files, so no `.venv` or `target/`. Delete the router/command files listed above. Add `.gitignore` entries for `core/target/`, `spikes/**/target/`, `spikes/**/build/` and `bench/.venv/`.
- [ ] **Step 2:** Run `cargo test --manifest-path core/Cargo.toml`. Expected: `checks` and `golden_replay` pass. If something in `voice/`, `text/` or `hotkey/` used `commands`, move that type into the module that uses it, with no behaviour change.
- [ ] **Step 3:** Run `make -C spikes/golden` (or its documented target). Expected: the parity check passes against `../../Sources/JarvisCore`, which now exists here.
- [ ] **Step 4:** Extend `make test` to also run `cargo test --manifest-path core/Cargo.toml`. Run `make test`. Expected: Swift checks and cargo tests pass.
- [ ] **Step 5:** Commit with the source named: `git commit -m "Add Rust typing core, speech research and spikes from jarvis@<control SHA> (full history in the archived Sai-Preetham007/jarvis)"`.

### Task 8: Dictate README, website, and publishing `jarvis-dictate`

**Files:**
- Modify: `README.md`, `website/apps.json`, `website/landing.html`, `scripts/build-site.py`, `Resources/Info.plist` (`CFBundleShortVersionString` `1.3.0`, `CFBundleVersion` `4`), `Package.swift` (checksum)
- Delete: `website/control.html`, `website/commands.json`
- Regenerate: `docs/`

**Interfaces:**
- Produces:
  - `website/apps.json` with per-app repo URLs: `{"dictate": {"repo": "https://github.com/Sai-Preetham007/jarvis-dictate", "tag": "v1.3.0", …}, "control": {"repo": "https://github.com/Sai-Preetham007/jarvis-control", "tag": "v1.1.0", "page": "https://sai-preetham007.github.io/jarvis-control/", …}}`. `fill()` reads the repo per app.
  - `build-site.py` writes only `docs/index.html` (landing) and `docs/dictate/`. The landing page's Control links point to `control.page`.
  - GitHub repo `Sai-Preetham007/jarvis-dictate` (public) with tags `v1.1.0`, `v1.2.0`, `v1.3.0` and releases.

- [ ] **Step 1:** In the README, the first lines say: "Jarvis Dictate: voice typing for Mac. This repo also publishes the dictation engine (`JarvisDictation`, Rust `jarvis-core`) that Jarvis Control builds on. Commands, clicking and system control belong in jarvis-control." Then update the build steps (`make app`, `JARVIS_LOCAL_SHERPA=1` for engine work) and the release/download links.
- [ ] **Step 2:** Update the website files as above. Run `python3 scripts/build-site.py`. Expected: it prints `docs/: … files` with no `control/` directory.
- [ ] **Step 3:** Run `scripts/make-sherpa-xcframework.sh` and put the printed checksum into `Package.swift`. Merge `split` into `main` locally (`git switch main && git merge --no-ff split`).
- [ ] **Step 4:** Create and push: `gh repo create Sai-Preetham007/jarvis-dictate --public --description "Jarvis Dictate: free, offline voice typing for Mac. Also the engine Jarvis Control builds on." --source . --push`. Tags in the clone: keep `v1.1.0`, rename `dictate-v1.2.0` to `v1.2.0` (`git tag v1.2.0 dictate-v1.2.0 && git tag -d dictate-v1.2.0`), delete `control-v1.0.0`, then `git tag v1.3.0` and `git push origin --tags`.
- [ ] **Step 5:** Releases:
  - `v1.1.0` and `v1.2.0`: `gh release download <old tag> -R Sai-Preetham007/jarvis -D build/rel-<tag>`, then `gh release create v1.x.0 build/rel-<tag>/* -R Sai-Preetham007/jarvis-dictate --notes-from-tag`.
  - `v1.3.0`: `make dmg`, then `gh release create v1.3.0 build/JarvisDictate.dmg build/SherpaOnnx.xcframework.zip -R Sai-Preetham007/jarvis-dictate --title "Jarvis Dictate 1.3.0" --notes "Engine library for Jarvis Control; Dictate steps aside while Control runs."`.
- [ ] **Step 6:** Enable Pages: `gh api -X POST repos/Sai-Preetham007/jarvis-dictate/pages -f "source[branch]=main" -f "source[path]=/docs"`.
- [ ] **Step 7 (verify the published engine):** In an empty temp folder, `git clone https://github.com/Sai-Preetham007/jarvis-dictate.git && cd jarvis-dictate && make test && make app`. There is no `vendor/` and no env var, so the XCFramework downloads by URL. Expected: checks pass and the app builds. `curl -sI https://sai-preetham007.github.io/jarvis-dictate/` returns `200` (allow a few minutes for Pages).

## Phase 2: jarvis-control

### Task 9: Working copy and Control history

**Files:**
- Create: `~/Documents/Personal Projects/jarvis-control/` (clone of `control`)

- [ ] **Step 1:** `git clone -b control "/Users/saipreetham/Documents/Personal Projects/jarvis" jarvis-control && cd jarvis-control && git remote remove origin && git branch -m control main && git switch -c split`. Delete every local tag except `control-v1.0.0`, then rename that one: `git tag v1.0.0 control-v1.0.0 && git tag -d control-v1.0.0`.
- [ ] **Step 2:** No build yet. Commit nothing (history only).

### Task 10: Control's pure logic (TDD in `ControlLogic`)

**Files:**
- Create: `Sources/ControlLogic/ControlModePolicy.swift`, `FollowUpWindow.swift`, `ControlDefaults.swift`
- Create: `Sources/JarvisControlChecks/main.swift` (same `expect` harness style as `JarvisCoreChecks`)
- Modify: `Package.swift`: add `.package(url: "https://github.com/Sai-Preetham007/jarvis-dictate.git", from: "1.3.0")`; add targets `ControlLogic` (depends on `.product(name: "JarvisCore", package: "jarvis-dictate")`) and `JarvisControlChecks` (depends on `ControlLogic`, `JarvisCore`)
- Delete: `Sources/JarvisCore/`, `Sources/JarvisCoreChecks/` and their targets. They would clash with Dictate's module of the same name. The old `Jarvis` app target now depends on `.product(name: "JarvisCore", package: "jarvis-dictate")`. It may not build until Task 11; this task builds only `JarvisControlChecks`.

**Interfaces:**
- Consumes: `SessionMode`, `SessionTrigger` (JarvisCore, Task 2).
- Produces:
  - `public enum ControlModePolicy { static func mode(trigger: SessionTrigger, shiftHeld: Bool, wakeRunsCommands: Bool) -> SessionMode }`
  - `public struct FollowUpWindow { mutating func open(now: TimeInterval, seconds: TimeInterval); mutating func close(); func isOpen(now: TimeInterval) -> Bool }`. `seconds == 0` means never open.
  - `public enum ControlDefaults { static let wakeRunsCommands = ("wakeRunsCommands", true); static let duckWhileListening = ("duckWhileListening", true); static let followUpSeconds = ("followUpSeconds", 120.0); static let echoCancellation = ("echoCancellation", false) }`

- [ ] **Step 1: Write the failing checks**

```swift
enum ModeTests {
    static func shiftOrWakeMeansCommand() {
        expect(ControlModePolicy.mode(trigger: .hotkey, shiftHeld: true,  wakeRunsCommands: false) == .command)
        expect(ControlModePolicy.mode(trigger: .hotkey, shiftHeld: false, wakeRunsCommands: true)  == .dictation)
        expect(ControlModePolicy.mode(trigger: .voice,  shiftHeld: false, wakeRunsCommands: true)  == .command)
        expect(ControlModePolicy.mode(trigger: .voice,  shiftHeld: false, wakeRunsCommands: false) == .dictation)
    }
}
enum FollowUpTests {
    static func opensForItsTime() {
        var w = FollowUpWindow()
        w.open(now: 0, seconds: 120); expect(w.isOpen(now: 119)); expect(!w.isOpen(now: 121))
        w.close(); expect(!w.isOpen(now: 1))
        w.open(now: 0, seconds: 0); expect(!w.isOpen(now: 0.1))
    }
}
enum DefaultsTests {   // Review Focus 2
    static func keysAndDefaultsNeverChange() {
        expect(ControlDefaults.wakeRunsCommands == ("wakeRunsCommands", true))
        expect(ControlDefaults.duckWhileListening == ("duckWhileListening", true))
        expect(ControlDefaults.followUpSeconds == ("followUpSeconds", 120.0))
        expect(ControlDefaults.echoCancellation == ("echoCancellation", false))
    }
}
```

- [ ] **Step 2:** Run `swift run JarvisControlChecks`. Expected: compile error.
- [ ] **Step 3:** Implement. The rules are copied from `control:Sources/Jarvis/DictationController.swift`: `isCommand = shiftAtPress` for the hotkey, and `isCommand = settings.wakeRunsCommands` for voice.
- [ ] **Step 4:** Run `swift run JarvisControlChecks`. Expected: all pass.
- [ ] **Step 5:** Commit: `git commit -m "ControlLogic: command-mode rule, follow-up window, settings keys"`.

### Task 11: Jarvis Control on the engine

**Files:**
- Delete: every Swift file now in `JarvisDictation` (the Task 3 list), `Sources/CSherpaOnnx/`, `bench/`, `baseline/`, `spikes/`
- Move to `Sources/JarvisControlApp/`: `main.swift`, `Onboarding.swift`, `SettingsView.swift`, `Snapshots.swift`, `VoiceCommands.swift`, `ScreenClick.swift`, `PageVideos.swift`
- Create: `Sources/JarvisControlApp/ControlSession.swift`, `ControlSettings.swift`, `MusicDucker.swift`
- Modify: `Package.swift`, `Makefile`, `Resources/Info.plist` (`com.jarvis.control`, name/display name "Jarvis Control", executable `JarvisControl`, version `1.1.0`, build `2`)

**Interfaces:**
- Consumes: `DictationDelegate`, `DictationController` API, `TextInjector.tapKey` / `pasteToFrontApp`, `VoiceGate.Verdict` (Task 4); `AppIdentity.control` (Task 2); `ControlModePolicy`, `FollowUpWindow`, `ControlDefaults` (Task 10).
- Produces:
  - `@MainActor final class ControlSession: DictationDelegate`, `init(controller: DictationController, settings: ControlSettings, commands: VoiceCommands)`. It implements the five delegate methods. `sessionMode` uses `ControlModePolicy`. `armedSentence` runs follow-ups while `FollowUpWindow.isOpen`, after `controller.ownerCheck` passes; a stranger's sentence is logged `IGNORED` to `CommandLog`. `runCommand` calls `commands.run` and opens the window for `.voice` when not paused. Start/end duck and restore the music for command sessions.
  - `ControlSettings: ObservableObject` with the four `ControlDefaults` keys.
  - `MusicDucker` with `duck()` and `restore()`, moved from Control's `DictationController` unchanged (25 s safety restore).

- [ ] **Step 1:** Delete and move the files as listed. `VoiceCommands` takes `controller.injector`. `main.swift` creates `DictationController(settings:identity: .control)`, sets `pauseGestureEnabled = true`, keeps a strong reference to `ControlSession`, keeps the pause menu item, and shows `controller.feedback`. The settings window adds Control's section, bound to `ControlSettings`. Echo cancellation binds to `AppSettings.echoCancellation`.
- [ ] **Step 2:** `Package.swift`: executable product `JarvisControl` with target `JarvisControlApp`, depending on `.product(name: "JarvisDictation", package: "jarvis-dictate")` and `ControlLogic`, with the `-rpath @executable_path/../Frameworks` linker flag. Remove `unsafeFlags`.
- [ ] **Step 3:** `Makefile`: one app, `build/Jarvis Control.app`. Build with `--product JarvisControl` and `cargo build -p jarvis-commands --bin jarvis-route` (Task 12). Copy the sherpa libraries from the build output, as in Dictate's Task 6. Install to `/Applications/Jarvis Control.app`. `test:` runs `swift run JarvisControlChecks` and `cargo test --manifest-path core/Cargo.toml`. Remove the Dictate targets.
- [ ] **Step 4:** Run `swift build --product JarvisControl`. Expected: `Build complete!`.
- [ ] **Step 5:** Commit: `git commit -m "Jarvis Control builds on JarvisDictation: ControlSession delegate, settings, music ducking"`.

### Task 12: Rust command router as `jarvis-commands`

**Files:**
- Create: `core/jarvis-commands/` (`Cargo.toml`, `src/lib.rs`, `src/router/`, `src/commands/`, `src/bin/jarvis-route.rs`, `catalogue/`, `tests/router.rs`, `tests/router_props.rs`, `tests/fixtures/`), moved with `git mv` from `core/jarvis-core/`
- Delete: the rest of `core/jarvis-core/`
- Modify: `core/Cargo.toml` (`members = ["jarvis-commands"]`)

**Interfaces:**
- Consumes: `jarvis_core::icu`, `jarvis_core::unicode` (Task 7, by git tag `v1.3.0`).
- Produces: binary `jarvis-route` with the same CLI (`--apps`, `--routines`, text → JSON `resolution`), and the same `Router` / `Resolution` types in `jarvis_commands`.

- [ ] **Step 1:** `git mv` the files listed. Rewrite `crate::icu` / `crate::unicode` as `jarvis_core::icu` / `jarvis_core::unicode`. In `jarvis-commands/Cargo.toml`, add `jarvis-core = { git = "https://github.com/Sai-Preetham007/jarvis-dictate.git", tag = "v1.3.0" }` plus the crate's existing dependencies (`serde`, `unicode-normalization`, …).
- [ ] **Step 2:** Run `cargo test --manifest-path core/Cargo.toml`. Expected: `router` and `router_props` pass.
- [ ] **Step 3:** Run `make app`. Then `"build/Jarvis Control.app/Contents/MacOS/jarvis-route" --apps "Safari,Brave Browser" --routines "" "switch to brave"`. Expected: JSON with `"SwitchApp"` and `"name":"Brave Browser"`.
- [ ] **Step 4:** Run `make test`. Expected: Control checks and cargo tests pass. Then `"build/Jarvis Control.app/Contents/MacOS/JarvisControl" --snapshot "$(mktemp -d)" --fresh; echo $?`. Expected: `0`.
- [ ] **Step 5:** Commit: `git commit -m "Rust: command router as jarvis-commands, using jarvis-core from jarvis-dictate"`.

### Task 13: Control README, website, and publishing `jarvis-control`

**Files:**
- Create (copied from the old repo's `main`, since the `control` branch has no website): `git -C "/Users/saipreetham/Documents/Personal Projects/jarvis" archive main website scripts/build-site.py | tar -x`
- Modify: `README.md`, `scripts/build-site.py`, `website/apps.json`
- Delete: `website/landing.html`, and the Dictate-only content in `website/page.html` (keep the shared template pieces)
- Regenerate: `docs/`

- [ ] **Step 1:** In the README, the first lines say: "Jarvis Control: run your Mac by voice. Includes everything in Jarvis Dictate. Typing and listening live in jarvis-dictate (the engine); commands, clicking and the command router live here." Then: build steps, how to try an engine change locally (`swift package edit JarvisDictation --path ../jarvis-dictate`, and `swift package unedit` before committing), and download links.
- [ ] **Step 2:** `build-site.py` writes `docs/index.html` (the Control page) and `docs/commands.html` from `commands.json`. The links to Dictate point to `https://sai-preetham007.github.io/jarvis-dictate/`. Run `python3 scripts/build-site.py`.
- [ ] **Step 3:** `git switch main && git merge --no-ff split`. Then `gh repo create Sai-Preetham007/jarvis-control --public --description "Jarvis Control: run your Mac by voice. Built on Jarvis Dictate." --source . --push`. Tag `v1.1.0` and run `git push origin --tags`.
- [ ] **Step 4:** Releases:
  - `v1.0.0`: `gh release download control-v1.0.0 -R Sai-Preetham007/jarvis -D build/rel-1.0`, then `gh release create v1.0.0 build/rel-1.0/* -R Sai-Preetham007/jarvis-control --notes-from-tag`.
  - `v1.1.0`: build the DMG (the existing `dmg-control` recipe, renamed `dmg`), then `gh release create v1.1.0 build/JarvisControl.dmg -R Sai-Preetham007/jarvis-control --title "Jarvis Control 1.1.0" --notes "Now built on Jarvis Dictate's engine; never types into lists; clicks only in the app you switched to."`.
- [ ] **Step 5:** Enable Pages (`main:/docs`), as in Task 8.
- [ ] **Step 6 (verify):** In a fresh temp clone, run `make test && make app`. Expected: pass and build, with no `vendor/` and no local Dictate. `curl -sI https://sai-preetham007.github.io/jarvis-control/` returns `200`.

## Phase 3: Live on this Mac, and the old repo

### Task 14: Install both and check end to end

- [ ] **Step 1:** In `jarvis-dictate`, run `make install`. In `jarvis-control`, run `make install`. Check that both `/Applications/Jarvis Dictate.app` and `/Applications/Jarvis Control.app` exist and are signed by `Jarvis Local Signing` (`codesign -dv`).
- [ ] **Step 2 (Review Focus 1):** No permission prompts appear for either app on first launch. In each app's Settings, the voice lock shows the saved voice. Control's settings show the previous values.
- [ ] **Step 3 (Review Focus 3, 4):** With both running, Dictate's menu shows "Off while Jarvis Control is running", and dictating in TextEdit types each word once. Quit Control: Dictate types again within 2 s.
- [ ] **Step 4 (spec Verification):**
  - **Dictate alone:** types, holds words when you switch apps, and "switch typing to Notes" works.
  - **Control alone:** does all of the above, plus Shift + Right ⌥ "open Safari", "Hey Jarvis, open Spotify", a follow-up without "Hey Jarvis", "go to Brave and play music", and "click delete" is refused. With a message selected in Mail's list, dictation doesn't delete it.
- [ ] **Step 5:** Ask the owner to confirm Step 4 on their own voice before Task 15.

### Task 15: Retire `Sai-Preetham007/jarvis`

**Files (old repo, `main`):**
- Modify: `README.md` (top notice), `docs/index.html`, `docs/dictate/index.html`, `docs/control/index.html`, `docs/control/commands.html`

- [ ] **Step 1:** Replace each of those `docs/` pages with a minimal redirect page (`<meta http-equiv="refresh" content="0; url=…">`, `<link rel="canonical">`, and a visible link):
  - `/` → `https://sai-preetham007.github.io/jarvis-dictate/`
  - `/dictate/` → `…/jarvis-dictate/dictate/`
  - `/control/` → `https://sai-preetham007.github.io/jarvis-control/`
  - `/control/commands.html` → `…/jarvis-control/commands.html`

  The README starts with: "This repo is archived. Jarvis Dictate → github.com/Sai-Preetham007/jarvis-dictate · Jarvis Control → github.com/Sai-Preetham007/jarvis-control."
- [ ] **Step 2:** Commit on a branch, open a PR, and merge it (as with PRs #5/#6).
- [ ] **Step 3:** Run `gh repo archive Sai-Preetham007/jarvis --yes`.
- [ ] **Step 4 (verify):** `curl -s https://sai-preetham007.github.io/jarvis/control/ | grep -o 'jarvis-control[^"]*'` prints the new address. If Pages stopped serving after archiving, say so to the owner (the redirects then need unarchive → keep, or accept the old links breaking).
- [ ] **Step 5:** Local tidy-up, only with the owner's OK: the old folder `~/Documents/Personal Projects/jarvis` can be renamed `jarvis-archived` so new work never lands there.
