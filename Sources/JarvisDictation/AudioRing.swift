import AVFoundation

/// Keeps the last few seconds of the exact audio sent to the recognizer, indexed on
/// the recognizer's own timeline (seconds since the session started). When "Hey
/// Jarvis" is heard, the clip of just those words can be cut out by its timestamps.
/// Thread-safe: written from the audio thread, read from the main thread.
public final class AudioRing {
    let sampleRate: Double
    private let capacity: Int
    private var buffer: [Float]
    private var written: Int = 0 // total samples ever appended
    private let lock = NSLock()

    init(sampleRate: Double, seconds: Double = 10) {
        self.sampleRate = sampleRate
        capacity = Int(sampleRate * seconds)
        buffer = [Float](repeating: 0, count: capacity)
    }

    /// For re-scoring saved audio: a ring whose timeline starts at `startTime`.
    public convenience init(sampleRate: Double, seconds: Double = 10, startTime: Double, samples: [Float]) {
        self.init(sampleRate: sampleRate, seconds: seconds)
        written = Int((startTime * sampleRate).rounded())
        for x in samples.suffix(capacity) {
            buffer[written % capacity] = x
            written += 1
        }
    }

    func append(_ pcm: AVAudioPCMBuffer) {
        let n = Int(pcm.frameLength)
        guard n > 0 else { return }
        var samples = [Float](repeating: 0, count: n)
        if let f = pcm.floatChannelData?[0] {
            for i in 0..<n { samples[i] = f[i] }
        } else if let s = pcm.int16ChannelData?[0] {
            for i in 0..<n { samples[i] = Float(s[i]) / 32768 }
        } else if let s = pcm.int32ChannelData?[0] {
            for i in 0..<n { samples[i] = Float(s[i]) / 2_147_483_648 }
        } else {
            return
        }
        lock.lock()
        for x in samples {
            buffer[written % capacity] = x
            written += 1
        }
        lock.unlock()
    }

    /// Audio between two times on the session timeline (clamped to what's kept).
    public func slice(from t0: Double, to t1: Double) -> [Float] {
        lock.lock()
        defer { lock.unlock() }
        let oldest = max(0, written - capacity)
        let a = max(oldest, min(written, Int(t0 * sampleRate)))
        let b = max(a, min(written, Int(t1 * sampleRate)))
        return (a..<b).map { buffer[$0 % capacity] }
    }

    /// Everything kept, and where it starts on the session timeline (seconds).
    func snapshot() -> (start: Double, samples: [Float]) {
        lock.lock()
        let end = Double(written) / sampleRate
        let kept = Double(min(written, capacity)) / sampleRate
        lock.unlock()
        return (end - kept, slice(from: end - kept, to: end))
    }

    /// The most recent `seconds` of audio.
    func last(_ seconds: Double) -> [Float] {
        lock.lock()
        let end = Double(written) / sampleRate
        lock.unlock()
        return slice(from: end - seconds, to: end)
    }
}
