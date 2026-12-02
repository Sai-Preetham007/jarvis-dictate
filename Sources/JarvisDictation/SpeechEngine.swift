import AVFoundation
import CoreMedia
import JarvisCore
import Speech

/// Streaming, on-device speech-to-text using Apple's SpeechAnalyzer + DictationTranscriber.
///
/// Audio chunks go in while you talk. Volatile (interim) results come back almost
/// immediately and are later replaced by final results. Everything runs locally,
/// with no account, subscription or network needed after the one-time model download.
public final class SpeechEngine {
    /// (text, isFinal, words with their audio timestamps). Delivered on the main actor.
    public var onResult: ((String, Bool, [TimedWord]) -> Void)?
    var onLevel: ((Float) -> Void)?
    /// Microphone sessions cancel the Mac's own sound (AppSettings.echoCancellation). Read at each start.
    var echoCancellation = false

    public init() {}

    private let audio = AudioCapture()
    private var analyzer: SpeechAnalyzer?
    private var input: AsyncStream<AnalyzerInput>.Continuation?
    private var resultsTask: Task<Void, Never>?
    private var readyLocales = Set<String>()
    /// The last 10 s of exactly what the recognizer heard this session, on its own
    /// timeline, so the "Hey Jarvis" audio can be cut out and checked against the
    /// owner's voice.
    public private(set) var recentAudio: AudioRing?

    private func makeTranscriber(_ locale: Locale) -> DictationTranscriber {
        DictationTranscriber(
            locale: locale,
            contentHints: [],
            transcriptionOptions: [.punctuation],
            reportingOptions: [.volatileResults, .frequentFinalization],
            attributeOptions: [.audioTimeRange]
        )
    }

    /// Makes sure the on-device model for `locale` is installed. Downloads it from
    /// Apple once if needed (free); after that it works offline.
    func prepare(locale requested: Locale, progress: ((Double) -> Void)? = nil) async throws -> Locale {
        guard let locale = await DictationTranscriber.supportedLocale(equivalentTo: requested) else {
            throw JarvisError.unsupportedLocale(requested.identifier)
        }
        if readyLocales.contains(locale.identifier) { return locale }
        let transcriber = makeTranscriber(locale)
        if let request = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
            let observer = request.progress.observe(\.fractionCompleted) { p, _ in progress?(p.fractionCompleted) }
            defer { observer.invalidate() }
            try await request.downloadAndInstall()
        }
        readyLocales.insert(locale.identifier)
        return locale
    }

    public enum Source {
        case microphone
        /// Debug/testing: stream a recording at real-time speed, as if it were spoken.
        case file(URL)
    }

    public func start(locale requested: Locale, source: Source = .microphone) async throws {
        let locale = try await prepare(locale: requested)
        let transcriber = makeTranscriber(locale)
        guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [transcriber]) else {
            throw JarvisError.audioFormat
        }

        let (stream, continuation) = AsyncStream.makeStream(of: AnalyzerInput.self, bufferingPolicy: .unbounded)
        input = continuation
        // The analyzer treats the input as one continuous recording starting at 0 s,
        // and so does the ring: sample n of the ring is at n / sampleRate seconds.
        let ring = AudioRing(sampleRate: format.sampleRate)
        recentAudio = ring
        let feed: (AVAudioPCMBuffer) -> Void = { buffer in
            ring.append(buffer)
            continuation.yield(AnalyzerInput(buffer: buffer))
        }

        // Start the audio first. It's buffered in the stream while the model
        // loads, so the first words aren't lost.
        switch source {
        case .microphone:
            audio.onLevel = { [weak self] level in
                Task { @MainActor in self?.onLevel?(level) }
            }
            try audio.start(targetFormat: format, echoCancellation: echoCancellation, onBuffer: feed)
        case .file(let url):
            try FileFeeder.stream(url, as: format, onBuffer: feed)
        }

        let deliver = onResult
        resultsTask = Task {
            do {
                for try await result in transcriber.results {
                    let text = String(result.text.characters)
                    let isFinal = result.isFinal
                    let words = Self.timedWords(in: result.text)
                    await MainActor.run { deliver?(text, isFinal, words) }
                }
            } catch {
                NSLog("Jarvis: results stream ended with error: \(error)")
            }
        }

        let analyzer = SpeechAnalyzer(modules: [transcriber])
        self.analyzer = analyzer
        do {
            try await analyzer.prepareToAnalyze(in: format)
            try await analyzer.start(inputSequence: stream)
        } catch {
            await cancel()
            throw error
        }
    }

    /// Each run of text that carries an audio time range (usually one word).
    private static func timedWords(in text: AttributedString) -> [TimedWord] {
        text.runs.compactMap { run in
            guard let r = run.audioTimeRange else { return nil }
            let word = String(text[run.range].characters).trimmingCharacters(in: .whitespacesAndNewlines)
            guard !word.isEmpty, r.start.isNumeric, r.end.isNumeric else { return nil }
            return TimedWord(text: word, start: r.start.seconds, end: r.end.seconds)
        }
    }

    /// Stop listening, let the model finish the last words, and wait for the final text.
    public func stop() async {
        audio.stop()
        input?.finish()
        input = nil
        if let analyzer {
            do { try await analyzer.finalizeAndFinishThroughEndOfInput() }
            catch { NSLog("Jarvis: finalize failed: \(error)") }
        }
        await resultsTask?.value
        resultsTask = nil
        analyzer = nil
    }

    /// Stop immediately and throw away anything pending.
    func cancel() async {
        audio.stop()
        input?.finish()
        input = nil
        await analyzer?.cancelAndFinishNow()
        resultsTask?.cancel()
        resultsTask = nil
        analyzer = nil
    }
}

/// Feeds an audio file into the recognizer in 100 ms chunks at real-time pace.
/// Used by `Jarvis --transcribe-file <path>` to test streaming without a microphone.
public enum FileFeeder {
    static func stream(_ url: URL, as format: AVAudioFormat, onBuffer: @escaping (AVAudioPCMBuffer) -> Void) throws {
        let file = try AVAudioFile(forReading: url)
        let inFormat = file.processingFormat
        guard let converter = AVAudioConverter(from: inFormat, to: format) else { throw JarvisError.audioFormat }
        let chunk = AVAudioFrameCount(inFormat.sampleRate / 10)

        Thread.detachNewThread {
            while true {
                guard let inBuf = AVAudioPCMBuffer(pcmFormat: inFormat, frameCapacity: chunk),
                      (try? file.read(into: inBuf, frameCount: chunk)) != nil, inBuf.frameLength > 0 else { break }
                let cap = AVAudioFrameCount(Double(inBuf.frameLength) * format.sampleRate / inFormat.sampleRate) + 64
                guard let out = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: cap) else { break }
                var fed = false
                converter.convert(to: out, error: nil) { _, status in
                    if fed { status.pointee = .noDataNow; return nil }
                    fed = true; status.pointee = .haveData; return inBuf
                }
                if out.frameLength > 0 { onBuffer(out) }
                Thread.sleep(forTimeInterval: 0.1)
            }
        }
    }

    /// Seconds of audio in a file.
    public static func duration(_ url: URL) -> Double {
        guard let f = try? AVAudioFile(forReading: url) else { return 0 }
        return Double(f.length) / f.processingFormat.sampleRate
    }
}
