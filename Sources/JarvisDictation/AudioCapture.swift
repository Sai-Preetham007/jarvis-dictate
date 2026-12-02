import AVFoundation

/// Captures microphone audio and hands it out in small converted chunks.
/// That's what makes the recognition streaming instead of batch.
final class AudioCapture {
    private let engine = AVAudioEngine()
    private var running = false
    private var voiceProcessing = false

    /// Called on the audio thread with a 0...1 loudness value, for the level meter.
    var onLevel: ((Float) -> Void)?

    /// `echoCancellation` (AppSettings): use Apple's voice processing, so what the Mac's own
    /// speakers play is subtracted from the microphone and music no longer drowns out your voice.
    /// Falls back to the plain microphone where it isn't available.
    func start(targetFormat: AVAudioFormat, echoCancellation: Bool = false,
               onBuffer: @escaping (AVAudioPCMBuffer) -> Void) throws {
        let input = engine.inputNode
        if echoCancellation {
            do {
                try input.setVoiceProcessingEnabled(true)
                input.voiceProcessingOtherAudioDuckingConfiguration =
                    AVAudioVoiceProcessingOtherAudioDuckingConfiguration(enableAdvancedDucking: false, duckingLevel: .min)
                voiceProcessing = true
            } catch {
                NSLog("Jarvis: echo cancellation unavailable: \(error.localizedDescription)")
            }
        }
        var inFormat = input.outputFormat(forBus: 0)
        var made = AVAudioConverter(from: inFormat, to: targetFormat)
        if voiceProcessing, inFormat.sampleRate <= 0 || inFormat.channelCount == 0 || made == nil {
            // This Mac's voice-processing format can't be used: go back to the plain microphone.
            try? input.setVoiceProcessingEnabled(false)
            voiceProcessing = false
            inFormat = input.outputFormat(forBus: 0)
            made = AVAudioConverter(from: inFormat, to: targetFormat)
        }
        guard inFormat.sampleRate > 0, inFormat.channelCount > 0 else {
            throw JarvisError.noMicrophone
        }
        guard let converter = made else {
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

    func stop() {
        guard running else { return }
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        if voiceProcessing {
            try? engine.inputNode.setVoiceProcessingEnabled(false)
            voiceProcessing = false
        }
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
