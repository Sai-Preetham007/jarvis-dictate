import Foundation
import JarvisCore

/// Records the owner saying "Hey Jarvis" a few times and saves their voiceprint.
/// Also runs a quick "is this me?" test against the saved voiceprint.
@MainActor
public final class VoiceEnrollment: ObservableObject {
    enum Phase: Equatable {
        case idle
        case recording(take: Int)  // 1-based
        case testing
    }

    public static let takes = 5
    private static let clipSeconds = 2.5

    @Published private(set) var phase: Phase = .idle
    /// Instruction or result line shown under the buttons.
    @Published public private(set) var message = ""
    /// Microphone loudness 0…1 while recording, for the animated mic.
    @Published public private(set) var level: Float = 0
    /// Takes recorded so far in the current setup (0…takes).
    @Published public private(set) var completedTakes = 0
    /// True right after a successful setup.
    @Published public private(set) var justSaved = false

    private let controller: DictationController
    private let recorder = ClipRecorder()

    public init(controller: DictationController) {
        self.controller = controller
    }

    public var isBusy: Bool { phase != .idle }

    public func enroll() {
        guard !isBusy else { return }
        guard let embedder = SpeakerEmbedder.shared else {
            message = "The voice-ID model is missing from the app. Rebuild with `make install`."
            return
        }
        justSaved = false
        completedTakes = 0
        Task {
            await controller.pauseWakeListening()
            defer { controller.resumeWakeListening(); phase = .idle; level = 0 }
            var prints: [[Float]] = []
            var misses = 0
            while prints.count < Self.takes {
                phase = .recording(take: prints.count + 1)
                message = "Say “Hey Jarvis” now (\(prints.count + 1) of \(Self.takes))…"
                guard let clip = await record() else { return }
                let speech = VoiceMatch.trimSilence(clip, sampleRate: 16_000)
                if speech.count < 8_000 / 2 { // under 0.25 s of clear speech
                    misses += 1
                    if misses >= 4 {
                        message = "Couldn't hear you clearly. Check the microphone, then try again."
                        return
                    }
                    message = "Didn't catch that. Say “Hey Jarvis” again a little louder."
                    try? await Task.sleep(for: .seconds(1.2))
                    continue
                }
                guard let e = embedder.embed(speech, sampleRate: 16_000) else { continue }
                prints.append(e)
                completedTakes = prints.count
                if prints.count < Self.takes {
                    message = "Got it."
                    try? await Task.sleep(for: .seconds(0.6))
                }
            }
            let profile = VoiceProfile(embeddings: prints)
            controller.setVoiceProfile(profile)
            justSaved = true
            let weakest = prints.map { profile.score($0) }.min() ?? 0
            message = weakest < 0.5
                ? "Saved. Some takes sounded different from the others; if Jarvis ignores you, record again in your usual voice."
                : "Saved. “Hey Jarvis” now only works for your voice. Try Test to check it."
        }
    }

    public func test() {
        guard !isBusy else { return }
        guard let profile = controller.voiceProfile, let embedder = SpeakerEmbedder.shared else { return }
        Task {
            await controller.pauseWakeListening()
            defer { controller.resumeWakeListening(); phase = .idle; level = 0 }
            phase = .testing
            message = "Say “Hey Jarvis” now…"
            guard let clip = await record() else { return }
            let speech = VoiceMatch.trimSilence(clip, sampleRate: 16_000)
            guard speech.count >= 4_000, let e = embedder.embed(speech, sampleRate: 16_000) else {
                message = "Didn't hear anything. Try again."
                return
            }
            let score = profile.score(e)
            let needed = controller.settings.voiceStrictness.threshold
            message = score >= needed
                ? String(format: "Match %.2f: that's you ✓ (needs %.2f)", score, needed)
                : String(format: "Match %.2f: would be ignored (needs %.2f). Try Relaxed, or record your voice again.", score, needed)
        }
    }

    public func remove() {
        controller.setVoiceProfile(nil)
        justSaved = false
        completedTakes = 0
        message = "Voice removed. Anyone saying “Hey Jarvis” can start dictation."
    }

    private func record() async -> [Float]? {
        do {
            // Same microphone processing as "Hey Jarvis" listening, so the voiceprints compare like for like.
            return try await recorder.record(seconds: Self.clipSeconds,
                                             echoCancellation: controller.settings.echoCancellation) { [weak self] l in
                Task { @MainActor in if self?.isBusy == true { self?.level = l } }
            }
        } catch {
            message = "Microphone error: \(error.localizedDescription)"
            return nil
        }
    }
}
