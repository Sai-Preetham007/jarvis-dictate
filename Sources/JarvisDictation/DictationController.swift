import AppKit
import JarvisCore

/// The heart of Jarvis: (hotkey | "Hey Jarvis") → microphone → streaming recognizer → typed text.
@MainActor
public final class DictationController: ObservableObject {
    public enum State: Equatable {
        case idle
        /// Mic on, listening only for "Hey Jarvis". Nothing is typed.
        case armed
        case starting
        case listening
        case finishing
    }

    /// What started the current dictation; it decides how the dictation ends.
    enum Trigger { case hotkey, voice }

    @Published public private(set) var state: State = .idle
    @Published private(set) var transcript = Transcript()
    @Published public private(set) var level: Float = 0
    @Published public var status: String = ""
    /// Whether the global hotkey is currently being received.
    @Published public private(set) var hotkeyActive = false
    /// The owner's enrolled voice ("only my voice"). nil = not set up.
    @Published public private(set) var voiceProfile = VoiceProfile.load()
    /// The latest "Hey Jarvis" voice check, for Settings (e.g. "Ignored: not your voice (0.21)").
    @Published public private(set) var lastVoiceCheck = ""

    let settings: AppSettings
    private let engine = SpeechEngine()
    private let injector = TextInjector()
    private let hotkey = HotkeyMonitor()
    private var gesture = HotkeyGesture()
    private var trigger: Trigger = .hotkey
    private var stopRequested = false
    private var cancelRequested = false
    private var lastSpeechAt: TimeInterval = 0
    private var dictationStartedAt: TimeInterval = 0
    private var armTask: Task<Void, Never>?
    /// Set when "Stop Jarvis" / "Thanks Jarvis" is heard: the final text to keep.
    private var stopPhraseOutput: String?
    /// Wake phrases in the current segment that failed the voice check. A later
    /// "Hey Jarvis" in the same segment is still checked (saying it again works).
    private var rejectedWakes = 0
    /// The last rejection was judged on an interim result, whose word timing is only
    /// estimated: check once more when the segment's final result (exact timing) arrives.
    private var recheckOnFinal = false
    /// Which "Hey Jarvis" in the transcript started dictation (0 = the first).
    private var wakeOccurrence = 0
    /// --debug-wake-save: also save the exactly-timed final result of an accepted wake.
    private var debugSaveNextFinal = false
    /// Wake listening is paused (the mic is being used to record the owner's voice).
    private var wakePaused = false
    /// How many characters at the start of the dictation text already belong to earlier
    /// segments (before a "switch typing to …" command), so the new app gets only what follows.
    private var consumed = 0

    /// Voice-started dictation ends after this much silence (Settings)…
    private var silenceToStop: TimeInterval { settings.silenceSeconds }
    /// …or this long if nothing at all is said after "Hey Jarvis".
    private let nothingSaidTimeout: TimeInterval = 6.0

    public init(settings: AppSettings) {
        self.settings = settings

        engine.onResult = { [weak self] text, isFinal, words in self?.handle(text: text, isFinal: isFinal, words: words) }
        engine.onLevel = { [weak self] l in self?.level = l }
        injector.onHold = { [weak self] message in
            guard let self else { return }
            if let message { status = message }
            else if status.hasPrefix("Holding your words") || status.hasPrefix("Click into a text box") { status = "" }
        }

        hotkey.choice = settings.hotkey
        // The event tap delivers on the main run loop.
        hotkey.onDown = { [weak self] in MainActor.assumeIsolated { self?.apply(self?.gesture.keyDown(at: Self.now)) } }
        hotkey.onUp = { [weak self] in MainActor.assumeIsolated { self?.apply(self?.gesture.keyUp(at: Self.now)) } }
        hotkey.onOtherKey = { [weak self] in MainActor.assumeIsolated { self?.apply(self?.gesture.otherKeyPressed()) } }
        restartHotkeyMonitor()

        // Every 2 s: retry the hotkey tap until permission is granted, and make sure
        // "Hey Jarvis" listening is running when it should be.
        Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.restartHotkeyMonitor()
                self?.rearmIfNeeded()
            }
        }
        // Silence detection for voice-started dictation.
        Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.checkSilence() }
        }
    }

    /// True while dictating (red mic, overlay visible). Not true while just armed.
    public var isActive: Bool {
        switch state {
        case .starting, .listening, .finishing: return true
        case .idle, .armed: return false
        }
    }

    public func setHotkey(_ choice: HotkeyChoice) {
        hotkey.choice = choice
        gesture = HotkeyGesture()
    }

    /// Attach the keyboard tap if it isn't already (no-op when it's running).
    public func restartHotkeyMonitor() {
        let active = hotkey.ensureRunning()
        if active != hotkeyActive { hotkeyActive = active }
    }

    /// Download the speech model now, so the first dictation starts instantly.
    public func warmUp() {
        Task {
            do {
                _ = try await engine.prepare(locale: settings.locale) { p in
                    Task { @MainActor in self.status = String(format: "Downloading speech model… %.0f%%", p * 100) }
                }
                status = ""
                rearmIfNeeded()
            } catch {
                status = error.localizedDescription
            }
        }
    }

    // MARK: "Hey Jarvis" wake word

    /// Turn wake listening on or off after the setting changes.
    public func wakeWordSettingChanged() {
        if settings.wakeWord { rearmIfNeeded() } else { disarm() }
    }

    private func rearmIfNeeded() {
        guard settings.wakeWord, !wakePaused, state == .idle, armTask == nil, Permissions.allGranted else { return }
        state = .armed
        transcript = Transcript()
        cancelRequested = false
        rejectedWakes = 0
        recheckOnFinal = false
        WakeDebug.log("ARMED: wake listening starting")
        armTask = Task {
            do {
                try await engine.start(locale: settings.locale)
                WakeDebug.log("wake listening engine running")
            } catch {
                status = "Hey Jarvis: \(error.localizedDescription)"
                WakeDebug.log("wake listening FAILED: \(error.localizedDescription)")
                if state == .armed { state = .idle }
            }
            armTask = nil
        }
    }

    /// Stop wake listening (frees the mic). Waits until the engine has stopped.
    private func disarm() {
        guard state == .armed else { return }
        state = .idle
        Task { await armTask?.value; await engine.cancel() }
    }

    /// Called while armed: look for the wake phrase in what's been heard.
    private func handleArmed(text: String, isFinal: Bool, words: [TimedWord]) {
        WakeDebug.log("heard \(isFinal ? "✓ final" : "~ interim"): “…\(WakeDebug.lastWords(text))”  mic last 1s: \(WakeDebug.level(engine.recentAudio?.last(1) ?? []))")
        transcript.apply(text, isFinal: isFinal)
        let wakes = WakePhrase.count(in: transcript.text)
        if wakes > rejectedWakes {
            // A "Hey Jarvis" not checked yet (the newest one).
            WakeDebug.log("  WAKE PHRASE #\(wakes) heard  words: \(WakeDebug.words(words))")
            if isOwnersVoice(words: words, isFinal: isFinal) { startVoiceDictation(occurrence: wakes - 1); return }
            rejectedWakes = wakes
            recheckOnFinal = !isFinal
        } else if isFinal, recheckOnFinal, wakes > 0 {
            // Rejected on an estimate: decide again now that every word is timed.
            WakeDebug.log("  re-checking the rejected wake phrase with exact word timing  words: \(WakeDebug.words(words))")
            recheckOnFinal = false
            if isOwnersVoice(words: words, isFinal: true) { startVoiceDictation(occurrence: wakes - 1); return }
        }
        guard isFinal else { return }
        // Segment over. Throw away chatter (and rejected wake phrases), but keep the
        // last words in case the phrase was split across segments ("… hey" | "Jarvis …").
        WakeDebug.log(wakes == 0 ? "  no wake phrase in this segment" : "  segment ended, listening again")
        let tail = wakes == 0 ? WakePhrase.tail(transcript.text) : ""
        transcript = Transcript()
        if !tail.isEmpty { transcript.apply(tail, isFinal: true) }
        rejectedWakes = 0
        recheckOnFinal = false
    }

    /// Switch the *same* running session into dictation. Words said right after
    /// "Hey Jarvis" ("Hey Jarvis, remind me to…") are already flowing in.
    private func startVoiceDictation(occurrence: Int) {
        wakeOccurrence = occurrence
        rejectedWakes = 0
        recheckOnFinal = false
        trigger = .voice
        state = .listening
        stopRequested = false
        stopPhraseOutput = nil
        consumed = 0
        injector.begin(target: TextInjector.frontmostTarget())
        dictationStartedAt = Self.now
        lastSpeechAt = Self.now
        sound("Tink")
        WakeDebug.log("  → DICTATION STARTED")
        debugSaveNextFinal = WakeDebug.saveDir != nil
        typeCurrent()
    }

    /// "Only my voice": compare the audio of "Hey Jarvis" with the enrolled voiceprint.
    /// Always true when the lock is off or no voice has been enrolled.
    private func isOwnersVoice(words: [TimedWord], isFinal: Bool) -> Bool {
        guard settings.voiceLock, let profile = voiceProfile else {
            WakeDebug.log("  voice check: off (voice lock \(settings.voiceLock ? "on, no voice set up" : "off"))")
            return true
        }
        if WakeDebug.enabled, let ring = engine.recentAudio {
            let range = WakePhrase.timeRange(in: words).map { String(format: "%.2f–%.2fs", $0.start, $0.end) } ?? "no timing, using last 1.8s"
            let clip = VoiceGate.wakeClip(ring: ring, words: words)
            WakeDebug.log(String(format: "  voice clip %@ → %.2fs of audio, ", range, Double(clip.count) / ring.sampleRate) + WakeDebug.level(clip))
            WakeDebug.saveWake(ring: ring, words: words, isFinal: isFinal)
        }
        let t0 = Date()
        let (verdict, embedding) = VoiceGate.checkAndEmbed(ring: engine.recentAudio, words: words, profile: profile,
                                                           threshold: settings.voiceStrictness.threshold)
        let ms = Date().timeIntervalSince(t0) * 1000
        switch verdict {
        case .owner(let s):
            lastVoiceCheck = String(format: "Last “Hey Jarvis”: your voice ✓ (match %.2f)", s)
            NSLog("Jarvis: wake accepted, voice match %.3f (%.0f ms)", s, ms)
            WakeDebug.log(String(format: "  voice check: YOUR VOICE, match %.2f (needs %.2f)", s, settings.voiceStrictness.threshold))
            if s >= VoiceProfile.learnThreshold, let embedding { learnVoice(embedding) }
            return true
        case .stranger(let s):
            lastVoiceCheck = String(format: "Last “Hey Jarvis”: ignored, not your voice (match %.2f)", s)
            NSLog("Jarvis: wake ignored, voice match %.3f below %.2f (%.0f ms)", s, settings.voiceStrictness.threshold, ms)
            WakeDebug.log(String(format: "  voice check: REJECTED as not your voice, match %.2f (needs %.2f)", s, settings.voiceStrictness.threshold))
            return false
        case .unchecked(let why):
            lastVoiceCheck = "Last “Hey Jarvis”: couldn't check voice (\(why)), allowed"
            NSLog("Jarvis: wake voice check skipped: \(why)")
            WakeDebug.log("  voice check: skipped (\(why)), allowed")
            return true
        }
    }

    // MARK: Voice enrollment

    /// Free the microphone from wake listening (for recording the owner's voice).
    func pauseWakeListening() async {
        wakePaused = true
        guard state == .armed else { return }
        state = .idle
        await armTask?.value
        await engine.cancel()
    }

    func resumeWakeListening() {
        wakePaused = false
        rearmIfNeeded()
    }

    /// Snapshots only (`--snapshot <dir> --fresh`): show the app the way a new user sees it,
    /// with no voice set up. Only the in-memory copy is cleared; the saved voiceprint stays on disk.
    public func hideVoiceProfileForSnapshot() {
        voiceProfile = nil
        lastVoiceCheck = ""
    }

    /// Add a clearly-passing "Hey Jarvis" to the voiceprint, so it keeps up with how the
    /// owner actually sounds day to day (see VoiceProfile.learned).
    private func learnVoice(_ embedding: [Float]) {
        guard var profile = voiceProfile else { return }
        profile.learn(embedding)
        try? profile.save()
        voiceProfile = profile
        WakeDebug.log("  learned from this one (\(profile.learned?.count ?? 0) real “Hey Jarvis” kept)")
    }

    func setVoiceProfile(_ profile: VoiceProfile?) {
        if let profile { try? profile.save() } else { VoiceProfile.delete() }
        voiceProfile = profile
        lastVoiceCheck = ""
    }

    private func checkSilence() {
        guard state == .listening, trigger == .voice else { return }
        let said = !output().isEmpty
        let now = Self.now
        if said, now - lastSpeechAt > silenceToStop { stop() }
        else if !said, now - dictationStartedAt > nothingSaidTimeout { stop() }
    }

    // MARK: Menu actions

    public func toggleFromMenu() {
        if isActive { stop() } else { start() }
        gesture.reset()
    }

    // MARK: Hotkey gesture → actions

    private static var now: TimeInterval { ProcessInfo.processInfo.systemUptime }

    private func apply(_ action: HotkeyGesture.Action?) {
        switch action {
        case .start?:
            if state == .listening, trigger == .voice {
                // A tap during voice dictation ends it.
                gesture.reset()
                stop()
            } else {
                start()
            }
        case .stop?: stop()
        case .cancel?: cancel()
        default: break
        }
    }

    // MARK: Dictation lifecycle

    func start() {
        if state == .armed {
            // Hotkey pressed while listening for "Hey Jarvis": restart as a normal
            // hotkey session. The armed session is cancelled first to free the mic.
            // .starting (not .idle) so the re-arm timer can't grab the mic in between;
            // cancelRequested drops wake-session results still in flight.
            state = .starting
            cancelRequested = true
            stopRequested = false
            Task {
                await armTask?.value
                await engine.cancel()
                let releasedAlready = stopRequested // quick push-to-talk during the switch
                state = .idle
                start()
                if releasedAlready { stopRequested = true }
            }
            return
        }
        guard state == .idle else { return }
        guard Permissions.allGranted else {
            gesture.reset()
            Task { await Permissions.requestAll() }
            status = "Grant Microphone, Speech Recognition and Accessibility, then try again."
            NotificationCenter.default.post(name: .jarvisNeedsPermissions, object: nil)
            return
        }
        state = .starting
        trigger = .hotkey
        stopRequested = false
        stopPhraseOutput = nil
        cancelRequested = false
        transcript = Transcript()
        consumed = 0
        injector.begin(target: TextInjector.frontmostTarget())
        status = ""
        sound("Tink")

        Task {
            do {
                try await engine.start(locale: settings.locale)
                state = .listening
                if cancelRequested { cancel() } else if stopRequested { stop() }
            } catch {
                status = error.localizedDescription
                state = .idle
                gesture.reset()
                sound("Basso")
            }
        }
    }

    func stop() {
        switch state {
        case .starting: stopRequested = true; return
        case .listening: break
        default: return
        }
        state = .finishing
        Task {
            await engine.stop()
            commit()
            state = .idle
            level = 0
            gesture.reset()
            sound("Pop")
            rearmIfNeeded()
        }
    }

    /// The hotkey was used as an ordinary modifier: abandon, and erase anything typed.
    private func cancel() {
        switch state {
        case .starting: cancelRequested = true; return
        case .listening: break
        default: return
        }
        cancelRequested = true // ignore any results still in flight
        state = .finishing
        Task {
            await engine.cancel()
            if settings.insertMode == .live { injector.update(to: "") }
            transcript = Transcript()
            state = .idle
            level = 0
            rearmIfNeeded()
        }
    }

    // MARK: Results

    private func handle(text: String, isFinal: Bool, words: [TimedWord]) {
        guard !cancelRequested else { return }
        switch state {
        case .armed:
            handleArmed(text: text, isFinal: isFinal, words: words)
        case .starting, .listening, .finishing:
            if debugSaveNextFinal, isFinal, let ring = engine.recentAudio {
                debugSaveNextFinal = false
                WakeDebug.saveWake(ring: ring, words: words, isFinal: true)
            }
            let before = output()
            transcript.apply(text, isFinal: isFinal)
            if output() != before { lastSpeechAt = Self.now }
            // "Switch typing to Slack": send what came before to the old app, then move on.
            if stopPhraseOutput == nil { applySwitchCommands(isFinal: isFinal) }
            // "Stop Jarvis" / "Thanks Jarvis": freeze the text before it and stop now.
            if stopPhraseOutput == nil, let kept = StopPhrase.textBeforeStop(in: remainder()) {
                stopPhraseOutput = kept
                typeCurrent()
                stop()
                return
            }
            typeCurrent()
        case .idle:
            break
        }
    }

    /// The text that should end up in the target app. A "switch typing to …" command that
    /// is still being spoken (or not confirmed yet) is held back, never typed.
    private func output() -> String {
        SwitchPhrase.visible(in: stopPhraseOutput ?? remainder())
    }

    /// Everything dictated so far (after "Hey Jarvis" for voice dictation).
    private func dictated() -> String {
        switch trigger {
        case .hotkey: return transcript.text
        case .voice: return WakePhrase.textAfterWake(in: transcript.text, occurrence: wakeOccurrence) ?? ""
        }
    }

    /// What's been said for the current target: the dictation minus earlier segments.
    private func remainder() -> String {
        let all = dictated()
        return consumed > 0 ? String(all.dropFirst(consumed)) : all
    }

    // MARK: Switching apps by voice

    private static func runningAppNames() -> [String] {
        NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular }
            .compactMap(\.localizedName)
    }

    /// Carries out any complete "switch typing to <app>" commands in the dictation.
    private func applySwitchCommands(isFinal: Bool) {
        // More than one command can arrive in a single result.
        for _ in 0..<3 {
            let text = remainder()
            switch SwitchPhrase.find(in: text, apps: isFinal ? Self.runningAppNames() : [], isFinal: isFinal) {
            case .none, .pending:
                return
            case .switchTo(let before, let appName, let after):
                deliverSegment(before)
                consumed += max(0, text.count - after.count)
                guard let app = NSWorkspace.shared.runningApplications.first(where: {
                    $0.activationPolicy == .regular && $0.localizedName == appName
                }) else { return }
                injector.begin(target: TextInjector.Target(pid: app.processIdentifier, name: appName))
                // Bring it forward: typing only ever goes to the front app, and you asked to move there.
                app.activate()
                status = "Typing to \(appName)"
                sound("Tink")
            case .unknownApp(let before, let spoken, let after):
                deliverSegment(before)
                consumed += max(0, text.count - after.count)
                let still = injector.currentTarget?.name ?? "the same app"
                status = "No running app called “\(spoken)”. Still typing to \(still)."
                sound("Basso")
            }
        }
    }

    /// Finish the text for the app being left (or kept, for an unknown name).
    private func deliverSegment(_ text: String) {
        switch settings.insertMode {
        case .live: injector.update(to: text)
        case .pasteWhenDone: injector.paste(text)
        }
    }

    private func typeCurrent() {
        if settings.insertMode == .live { injector.update(to: output()) }
    }

    private func commit() {
        let text = output()
        switch settings.insertMode {
        case .live: injector.update(to: text)
        case .pasteWhenDone: injector.paste(text)
        }
    }

    private func sound(_ name: String) {
        guard settings.playSounds else { return }
        NSSound(named: NSSound.Name(name))?.play()
    }
}

extension Notification.Name {
    public static let jarvisNeedsPermissions = Notification.Name("jarvisNeedsPermissions")
}
