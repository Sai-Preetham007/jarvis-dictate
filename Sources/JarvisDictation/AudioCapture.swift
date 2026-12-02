import AVFoundation

/// Captures microphone audio and hands it out in small converted chunks.
/// That's what makes the recognition streaming instead of batch.
final class AudioCapture {
    private let engine = AVAudioEngine()
    private var running = false

    /// Called on the audio thread with a 0...1 loudness value, for the level meter.
    var onLevel: ((Float) -> Void)?

    public func start(targetFormat: AVAudioFormat, onBuffer: @escaping (AVAudioPCMBuffer) -> Void) throws {
        let input = engine.inputNode
        let inFormat = input.outputFormat(forBus: 0)
        guard inFormat.sampleRate > 0, inFormat.channelCount > 0 else {
            throw JarvisError.noMicrophone
        }
        guard let converter = AVAudioConverter(from: inFormat, to: targetFormat) else {
            throw JarvisError.audioFormat
        }

        input.installTap(onBus: 0, bufferSize: 1024, format: inFormat) { [weak self] buffer, _ in
            self?.onLevel?(Self.level(of: buffer))

            let ratio = targetFormat.sampleRate / inFormat.sampleRate
            let capacity = AVAudioFrameCount(Double(buffer.frameLength) * ratio) + 64
            guard let out = AVAudioPCMBuffer(pcmFormat: targetFormat, frameCapacity: capacity) else { return }

            var fed = false
            var error: NSError?
            converter.convert(to: out, error: &error) { _, status in
                if fed {
                    status.pointee = .noDataNow
                    return nil
                }
                fed = true
                status.pointee = .haveData
                return buffer
            }
            if error == nil, out.frameLength > 0 { onBuffer(out) }
        }

        engine.prepare()
        try engine.start()
        running = true
    }

    public func stop() {
        guard running else { return }
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        running = false
    }

    private static func level(of buffer: AVAudioPCMBuffer) -> Float {
        guard let data = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return 0 }
        let n = Int(buffer.frameLength)
        var sum: Float = 0
        for i in 0..<n { sum += data[i] * data[i] }
        let rms = (sum / Float(n)).squareRoot()
        // Map roughly -50 dB...0 dB onto 0...1.
        let db = 20 * log10(max(rms, 1e-6))
        return max(0, min(1, (db + 50) / 50))
    }
}

enum JarvisError: LocalizedError {
    case noMicrophone
    case audioFormat
    case unsupportedLocale(String)
    case notAuthorized(String)

    var errorDescription: String? {
        switch self {
        case .noMicrophone: return "No microphone input is available."
        case .audioFormat: return "Couldn't set up audio conversion for the speech model."
        case .unsupportedLocale(let id): return "On-device dictation doesn't support the language “\(id)”."
        case .notAuthorized(let what): return "\(what) permission is missing. Open Jarvis → Permissions."
        }
    }
}
