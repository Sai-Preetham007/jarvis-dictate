import Foundation
import JarvisCore

/// `Jarvis --debug-wake`: prints a timestamped trace of wake listening to stdout:
/// what the recognizer heard and when, whether "Hey Jarvis" matched, the voice-match
/// score and how loud the microphone signal was. For diagnosing a wake phrase that
/// doesn't trigger. Prints nothing (and costs nothing) unless that flag is given.
public enum WakeDebug {
    static let enabled = CommandLine.arguments.contains("--debug-wake")
    private static let start = Date()

    static func log(_ message: @autoclosure () -> String) {
        guard enabled else { return }
        print(String(format: "%7.2fs  ", Date().timeIntervalSince(start)) + message())
        fflush(stdout)
    }

    /// Loudness of some audio, in dB below full scale (0 dB is the loudest possible).
    static func level(_ samples: [Float]) -> String {
        guard !samples.isEmpty else { return "no audio" }
        var sum: Float = 0, peak: Float = 0
        for x in samples { sum += x * x; peak = max(peak, abs(x)) }
        let rms = (sum / Float(samples.count)).squareRoot()
        func db(_ v: Float) -> String { v > 0 ? String(format: "%.0f dB", 20 * log10(v)) : "silent" }
        return "rms \(db(rms)), peak \(db(peak))"
    }

    /// The last few words of what was heard (the log shouldn't keep whole conversations).
    static func lastWords(_ text: String, _ n: Int = 4) -> String {
        text.split(whereSeparator: \.isWhitespace).suffix(n).joined(separator: " ")
    }

    /// `--debug-wake-save <dir>`: also save the audio around each "Hey Jarvis" (the
    /// recognizer's last 10 s, with word timings) so the voice check can be re-scored
    /// offline with `Jarvis --wake-eval <dir>`.
    static let saveDir: URL? = {
        guard enabled, let i = CommandLine.arguments.firstIndex(of: "--debug-wake-save"),
              i + 1 < CommandLine.arguments.count else { return nil }
        let url = URL(fileURLWithPath: CommandLine.arguments[i + 1], isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }()
    private static var saved = 0

    public struct SavedWake: Codable {
        public var ringStart: Double
        public var sampleRate: Double
        public var isFinal: Bool
        public var words: [Word]
        public struct Word: Codable { public var text: String; public var start: Double; public var end: Double }
    }

    static func saveWake(ring: AudioRing, words: [TimedWord], isFinal: Bool) {
        guard let dir = saveDir else { return }
        saved += 1
        let name = String(format: "wake-%02d-%@", saved, isFinal ? "final" : "interim")
        let (start, samples) = ring.snapshot()
        let meta = SavedWake(ringStart: start, sampleRate: ring.sampleRate, isFinal: isFinal,
                             words: words.map { .init(text: $0.text, start: $0.start, end: $0.end) })
        samples.withUnsafeBufferPointer { try? Data(buffer: $0).write(to: dir.appendingPathComponent(name + ".f32")) }
        try? JSONEncoder().encode(meta).write(to: dir.appendingPathComponent(name + ".json"))
        log("  saved \(name)")
    }

    static func words(_ words: [TimedWord]) -> String {
        words.map { String(format: "[%@ %.2f–%.2f]", $0.text, $0.start, $0.end) }.joined(separator: " ")
    }
}
