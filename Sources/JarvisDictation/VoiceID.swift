import AVFoundation
import CSherpaOnnx
import Foundation
import JarvisCore

/// Turns a clip of speech into a voiceprint (speaker embedding) using the bundled
/// CAM++ model through sherpa-onnx. Runs fully on-device.
public final class SpeakerEmbedder {
    public static let shared: SpeakerEmbedder? = {
        guard let url = Bundle.main.url(forResource: "voiceid", withExtension: "onnx") else {
            NSLog("Jarvis: voice-ID model missing from the app bundle")
            return nil
        }
        return SpeakerEmbedder(modelPath: url.path)
    }()

    private let extractor: OpaquePointer
    private let lock = NSLock()
    public let dimension: Int

    init?(modelPath: String) {
        var config = SherpaOnnxSpeakerEmbeddingExtractorConfig()
        let model = strdup(modelPath)
        let provider = strdup("cpu")
        defer { free(model); free(provider) }
        config.model = UnsafePointer(model)
        config.provider = UnsafePointer(provider)
        config.num_threads = 2
        config.debug = 0
        guard let ex = SherpaOnnxCreateSpeakerEmbeddingExtractor(&config) else { return nil }
        extractor = ex
        dimension = Int(SherpaOnnxSpeakerEmbeddingExtractorDim(ex))
    }

    deinit { SherpaOnnxDestroySpeakerEmbeddingExtractor(extractor) }

    /// Voiceprint of `samples` (mono, -1…1). Returns nil if the clip is too short.
    public func embed(_ samples: [Float], sampleRate: Double) -> [Float]? {
        guard samples.count > Int(sampleRate * 0.3) else { return nil }
        lock.lock()
        defer { lock.unlock() }
        guard let stream = SherpaOnnxSpeakerEmbeddingExtractorCreateStream(extractor) else { return nil }
        defer { SherpaOnnxDestroyOnlineStream(stream) }
        samples.withUnsafeBufferPointer { p in
            SherpaOnnxOnlineStreamAcceptWaveform(stream, Int32(sampleRate), p.baseAddress, Int32(p.count))
        }
        SherpaOnnxOnlineStreamInputFinished(stream)
        guard SherpaOnnxSpeakerEmbeddingExtractorIsReady(extractor, stream) == 1,
              let v = SherpaOnnxSpeakerEmbeddingExtractorComputeEmbedding(extractor, stream) else { return nil }
        defer { SherpaOnnxSpeakerEmbeddingExtractorDestroyEmbedding(v) }
        return Array(UnsafeBufferPointer(start: v, count: dimension))
    }
}

/// The owner's enrolled voice: several voiceprints of them saying "Hey Jarvis".
public struct VoiceProfile: Codable {
    /// From the voice setup ("say Hey Jarvis five times").
    public var embeddings: [[Float]]
    public var created = Date()
    public init(embeddings: [[Float]], created: Date = Date(), learned: [[Float]]? = nil) {
        self.embeddings = embeddings; self.created = created; self.learned = learned
    }
    /// Voiceprints of real "Hey Jarvis" that clearly passed the check, newest last.
    /// People say it more casually in daily use than in setup; learning from those
    /// keeps the match high (tested: 5/16 → 16/16 of the owner's real tries passing,
    /// other voices unchanged). Only these numbers are kept, never audio.
    public var learned: [[Float]]?

    /// How many learned voiceprints to keep (the oldest are dropped).
    static let maxLearned = 20
    /// Only a "Hey Jarvis" scoring at least this well is learned from. Other voices
    /// score around 0.0–0.3, so they never get in.
    static let learnThreshold: Float = 0.50

    public var centroid: [Float] { VoiceMatch.centroid(embeddings + (learned ?? [])) }

    public mutating func learn(_ embedding: [Float]) {
        var all = learned ?? []
        all.append(embedding)
        if all.count > Self.maxLearned { all.removeFirst(all.count - Self.maxLearned) }
        learned = all
    }

    /// Similarity of a new voiceprint to the owner (−1…1, higher = more alike).
    public func score(_ embedding: [Float]) -> Float {
        VoiceMatch.cosine(centroid, embedding)
    }

    // MARK: Storage (~/Library/Application Support/<identity.supportFolder>/voiceprint.json)
    // Each app keeps its own voiceprint: "Jarvis" for Jarvis Dictate (where it has always been),
    // "Jarvis Control" for Jarvis Control.

    static func url(for identity: AppIdentity) -> URL {
        let dir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent(identity.supportFolder, isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("voiceprint.json")
    }

    public static func load(for identity: AppIdentity) -> VoiceProfile? {
        guard let data = try? Data(contentsOf: url(for: identity)) else { return nil }
        return try? JSONDecoder().decode(VoiceProfile.self, from: data)
    }

    public func save(for identity: AppIdentity) throws {
        try JSONEncoder().encode(self).write(to: Self.url(for: identity), options: .atomic)
    }

    static func delete(for identity: AppIdentity) {
        try? FileManager.default.removeItem(at: url(for: identity))
    }
}

/// Records short clips from the microphone for voice enrollment and testing.
final class ClipRecorder {
    static let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000, channels: 1, interleaved: false)!
    private let capture = AudioCapture()

    func record(seconds: Double, echoCancellation: Bool = false, onLevel: ((Float) -> Void)? = nil) async throws -> [Float] {
        let collected = SampleBox()
        capture.onLevel = onLevel
        try capture.start(targetFormat: Self.format, echoCancellation: echoCancellation) { buf in
            guard let p = buf.floatChannelData?[0] else { return }
            collected.append(UnsafeBufferPointer(start: p, count: Int(buf.frameLength)))
        }
        try await Task.sleep(for: .seconds(seconds))
        capture.stop()
        return collected.samples
    }

    private final class SampleBox: @unchecked Sendable {
        private let lock = NSLock()
        private var data: [Float] = []
        func append(_ p: UnsafeBufferPointer<Float>) { lock.lock(); data += p; lock.unlock() }
        var samples: [Float] { lock.lock(); defer { lock.unlock() }; return data }
    }
}

/// Reads an audio file as 16 kHz mono floats (for the command-line voice tests).
public enum AudioFileReader {
    public static func samples(_ url: URL) throws -> [Float] {
        let file = try AVAudioFile(forReading: url)
        let target = ClipRecorder.format
        guard let converter = AVAudioConverter(from: file.processingFormat, to: target),
              let inBuf = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length)) else {
            throw JarvisError.audioFormat
        }
        try file.read(into: inBuf)
        let cap = AVAudioFrameCount(Double(inBuf.frameLength) * target.sampleRate / file.processingFormat.sampleRate) + 1024
        guard let out = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: cap) else { throw JarvisError.audioFormat }
        var fed = false
        converter.convert(to: out, error: nil) { _, status in
            if fed { status.pointee = .endOfStream; return nil }
            fed = true; status.pointee = .haveData; return inBuf
        }
        return Array(UnsafeBufferPointer(start: out.floatChannelData![0], count: Int(out.frameLength)))
    }
}

/// Decides whether a "Hey Jarvis" was said by the owner, from the audio of just
/// those words.
public enum VoiceGate {
    public enum Verdict {
        case owner(Float)
        case stranger(Float)
        /// Couldn't check (no clear audio, or the model is missing): let it through.
        case unchecked(String)
    }

    /// The audio of the wake phrase: by word timestamps when available, otherwise
    /// the last moment before it was recognized.
    public static func wakeClip(ring: AudioRing, words: [TimedWord], window: Double = 1.1) -> [Float] {
        let clip: [Float]
        if let r = WakePhrase.timeRange(in: words, window: window), r.end > r.start {
            clip = ring.slice(from: r.start - 0.15, to: r.end + 0.15)
        } else {
            clip = ring.last(1.8)
        }
        let trimmed = VoiceMatch.trimSilence(clip, sampleRate: ring.sampleRate)
        return trimmed.count > Int(ring.sampleRate * 0.3) ? trimmed : clip
    }

    /// The audio of one spoken sentence (first word → last word, at most 6 s), for checking who said it.
    static func utteranceClip(ring: AudioRing, words: [TimedWord]) -> [Float] {
        guard let a = words.first?.start, let b = words.last?.end, b > a else { return [] }
        let clip = ring.slice(from: a - 0.1, to: min(b + 0.1, a + 6))
        let trimmed = VoiceMatch.trimSilence(clip, sampleRate: ring.sampleRate)
        return trimmed.count > Int(ring.sampleRate * 0.3) ? trimmed : clip
    }

    /// Is this whole sentence in the owner's voice? Too-short clips can't be judged: `.unchecked`.
    public static func checkUtterance(ring: AudioRing?, words: [TimedWord], profile: VoiceProfile, threshold: Float) -> Verdict {
        guard let embedder = SpeakerEmbedder.shared else { return .unchecked("voice model missing") }
        guard let ring else { return .unchecked("no audio") }
        let clip = utteranceClip(ring: ring, words: words)
        guard clip.count >= Int(ring.sampleRate * 1.0) else { return .unchecked("too short to tell") }
        guard let e = embedder.embed(clip, sampleRate: ring.sampleRate) else { return .unchecked("clip too short") }
        let score = profile.score(e)
        return score >= threshold ? .owner(score) : .stranger(score)
    }

    public static func check(ring: AudioRing?, words: [TimedWord], profile: VoiceProfile, threshold: Float) -> Verdict {
        checkAndEmbed(ring: ring, words: words, profile: profile, threshold: threshold).verdict
    }

    /// The verdict plus the voiceprint of the wake phrase (to learn from when it passes).
    static func checkAndEmbed(ring: AudioRing?, words: [TimedWord], profile: VoiceProfile,
                              threshold: Float) -> (verdict: Verdict, embedding: [Float]?) {
        guard let embedder = SpeakerEmbedder.shared else { return (.unchecked("voice model missing"), nil) }
        guard let ring else { return (.unchecked("no audio"), nil) }
        let clip = wakeClip(ring: ring, words: words)
        guard let e = embedder.embed(clip, sampleRate: ring.sampleRate) else { return (.unchecked("clip too short"), nil) }
        let score = profile.score(e)
        return (score >= threshold ? .owner(score) : .stranger(score), e)
    }
}

/// How sure Jarvis must be that it's you before "Hey Jarvis" starts dictation.
public enum VoiceStrictness: String, CaseIterable, Identifiable {
    case relaxed, balanced, strict
    public var id: String { rawValue }
    public var title: String {
        switch self {
        case .relaxed: return "Relaxed"
        case .balanced: return "Balanced"
        case .strict: return "Strict"
        }
    }
    /// Minimum similarity to the owner's voiceprint (cosine, 0…1).
    public var threshold: Float {
        switch self {
        case .relaxed: return 0.40
        case .balanced: return 0.50
        case .strict: return 0.60
        }
    }
}
