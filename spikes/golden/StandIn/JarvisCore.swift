// Recording stand-in for the module `JarvisCore`.
//
// It mirrors the public API of Sources/JarvisCore exactly, forwards every call to
// the unchanged real code (compiled as `JarvisCoreReal`), and records each call,
// property read and state change with its real inputs and real outputs.
//
// Optional parameters that the real API defaults are `nil` here and are left out of
// the real call, so the real default is used. The trace records `null` for them,
// which means "the API's default": a port must reproduce that default too.
// Each method also takes a trailing `line: UInt = #line` so the trace knows the
// call site; callers never pass it.
import Foundation
import JarvisCoreReal

public typealias TextEdit = JarvisCoreReal.TextEdit
public typealias TimedWord = JarvisCoreReal.TimedWord

// MARK: - Value encoders

func j(_ e: TextEdit) -> J { .obj([("backspaces", .i(e.backspaces)), ("insert", .s(e.insert))]) }

func j(_ w: TimedWord) -> J { .obj([("text", .s(w.text)), ("start", .d(w.start)), ("end", .d(w.end))]) }

func j(_ a: JarvisCoreReal.HotkeyGesture.Action) -> J {
    switch a {
    case .none: return .s("none")
    case .start: return .s("start")
    case .stop: return .s("stop")
    case .cancel: return .s("cancel")
    }
}

func j(_ r: (start: Double, end: Double)?) -> J {
    guard let r else { return .null }
    return .obj([("start", .d(r.start)), ("end", .d(r.end))])
}

// MARK: - TextDiff

public enum TextDiff {
    public static func edit(from old: String, to new: String, line: UInt = #line) -> TextEdit {
        let r = JarvisCoreReal.TextDiff.edit(from: old, to: new)
        __JarvisTrace.call("TextDiff.edit", line: line, args: [("from", .s(old)), ("to", .s(new))], result: j(r))
        return r
    }
}

// MARK: - Transcript (stateful: every instance has an id)

public struct Transcript {
    var real = JarvisCoreReal.Transcript()
    let id: Int

    public init(line: UInt = #line) {
        id = __JarvisTrace.newInstance()
        __JarvisTrace.call("Transcript.init", instance: id, line: line, result: state)
    }

    var state: J { .obj([("finalized", .s(real.finalized)), ("volatile", .s(real.volatile))]) }

    public var finalized: String {
        let r = real.finalized
        __JarvisTrace.call("Transcript.finalized", instance: id, result: .s(r))
        return r
    }

    public var volatile: String {
        let r = real.volatile
        __JarvisTrace.call("Transcript.volatile", instance: id, result: .s(r))
        return r
    }

    public var text: String {
        let r = real.text
        __JarvisTrace.call("Transcript.text", instance: id, result: .s(r))
        return r
    }

    /// Records the state after the change, so every transition is in the trace.
    public mutating func apply(_ segment: String, isFinal: Bool, line: UInt = #line) {
        real.apply(segment, isFinal: isFinal)
        __JarvisTrace.call("Transcript.apply", instance: id, line: line,
                           args: [("segment", .s(segment)), ("isFinal", .b(isFinal))], result: state)
    }
}

// MARK: - HotkeyGesture (stateful)

public struct HotkeyGesture {
    public typealias Action = JarvisCoreReal.HotkeyGesture.Action
    var real: JarvisCoreReal.HotkeyGesture
    let id: Int

    public init(holdThreshold: TimeInterval? = nil, line: UInt = #line) {
        real = holdThreshold.map { JarvisCoreReal.HotkeyGesture(holdThreshold: $0) } ?? JarvisCoreReal.HotkeyGesture()
        id = __JarvisTrace.newInstance()
        __JarvisTrace.call("HotkeyGesture.init", instance: id, line: line,
                           args: [("holdThreshold", holdThreshold.map { .d($0) } ?? .null)],
                           result: .obj([("holdThreshold", .d(real.holdThreshold)), ("isRecording", .b(real.isRecording))]))
    }

    public var holdThreshold: TimeInterval {
        get {
            let r = real.holdThreshold
            __JarvisTrace.call("HotkeyGesture.holdThreshold.get", instance: id, result: .d(r))
            return r
        }
        set {
            real.holdThreshold = newValue
            __JarvisTrace.call("HotkeyGesture.holdThreshold.set", instance: id, args: [("value", .d(newValue))], result: .null)
        }
    }

    public var isRecording: Bool {
        let r = real.isRecording
        __JarvisTrace.call("HotkeyGesture.isRecording", instance: id, result: .b(r))
        return r
    }

    /// Records the returned action plus the observable state after the step.
    private func step(_ op: String, _ line: UInt, _ args: [(String, J)], _ action: Action?) {
        var result: [(String, J)] = []
        if let action { result.append(("action", j(action))) }
        result.append(("isRecording", .b(real.isRecording)))
        __JarvisTrace.call(op, instance: id, line: line, args: args, result: .obj(result))
    }

    public mutating func keyDown(at t: TimeInterval, line: UInt = #line) -> Action {
        let r = real.keyDown(at: t)
        step("HotkeyGesture.keyDown", line, [("at", .d(t))], r)
        return r
    }

    public mutating func keyUp(at t: TimeInterval, line: UInt = #line) -> Action {
        let r = real.keyUp(at: t)
        step("HotkeyGesture.keyUp", line, [("at", .d(t))], r)
        return r
    }

    public mutating func otherKeyPressed(line: UInt = #line) -> Action {
        let r = real.otherKeyPressed()
        step("HotkeyGesture.otherKeyPressed", line, [], r)
        return r
    }

    public mutating func reset(line: UInt = #line) {
        real.reset()
        step("HotkeyGesture.reset", line, [], nil)
    }
}

// MARK: - WakePhrase

public enum WakePhrase {
    public static func contains(_ text: String, line: UInt = #line) -> Bool {
        let r = JarvisCoreReal.WakePhrase.contains(text)
        __JarvisTrace.call("WakePhrase.contains", line: line, args: [("text", .s(text))], result: .b(r))
        return r
    }

    public static func count(in text: String, line: UInt = #line) -> Int {
        let r = JarvisCoreReal.WakePhrase.count(in: text)
        __JarvisTrace.call("WakePhrase.count", line: line, args: [("text", .s(text))], result: .i(r))
        return r
    }

    public static func textAfterWake(in text: String, occurrence: Int? = nil, line: UInt = #line) -> String? {
        let r = occurrence.map { JarvisCoreReal.WakePhrase.textAfterWake(in: text, occurrence: $0) }
            ?? JarvisCoreReal.WakePhrase.textAfterWake(in: text)
        __JarvisTrace.call("WakePhrase.textAfterWake", line: line,
                           args: [("text", .s(text)), ("occurrence", occurrence.map { .i($0) } ?? .null)], result: .str(r))
        return r
    }

    public static func tail(_ text: String, words count: Int? = nil, line: UInt = #line) -> String {
        let r = count.map { JarvisCoreReal.WakePhrase.tail(text, words: $0) } ?? JarvisCoreReal.WakePhrase.tail(text)
        __JarvisTrace.call("WakePhrase.tail", line: line,
                           args: [("text", .s(text)), ("words", count.map { .i($0) } ?? .null)], result: .s(r))
        return r
    }

    public static func timeRange(in words: [TimedWord], window: Double? = nil, line: UInt = #line) -> (start: Double, end: Double)? {
        let r = window.map { JarvisCoreReal.WakePhrase.timeRange(in: words, window: $0) }
            ?? JarvisCoreReal.WakePhrase.timeRange(in: words)
        __JarvisTrace.call("WakePhrase.timeRange", line: line,
                           args: [("words", .arr(words.map(j))), ("window", window.map { .d($0) } ?? .null)], result: j(r))
        return r
    }
}

// MARK: - StopPhrase

public enum StopPhrase {
    public static func textBeforeStop(in text: String, line: UInt = #line) -> String? {
        let r = JarvisCoreReal.StopPhrase.textBeforeStop(in: text)
        __JarvisTrace.call("StopPhrase.textBeforeStop", line: line, args: [("text", .s(text))], result: .str(r))
        return r
    }
}

// MARK: - VoiceMatch

public enum VoiceMatch {
    public static func normalized(_ v: [Float], line: UInt = #line) -> [Float] {
        let r = JarvisCoreReal.VoiceMatch.normalized(v)
        __JarvisTrace.call("VoiceMatch.normalized", line: line, args: [("v", .floats(v))], result: .floats(r))
        return r
    }

    public static func cosine(_ a: [Float], _ b: [Float], line: UInt = #line) -> Float {
        let r = JarvisCoreReal.VoiceMatch.cosine(a, b)
        __JarvisTrace.call("VoiceMatch.cosine", line: line, args: [("a", .floats(a)), ("b", .floats(b))], result: .f(r))
        return r
    }

    public static func centroid(_ vs: [[Float]], line: UInt = #line) -> [Float] {
        let r = JarvisCoreReal.VoiceMatch.centroid(vs)
        __JarvisTrace.call("VoiceMatch.centroid", line: line, args: [("vs", .arr(vs.map(J.floats)))], result: .floats(r))
        return r
    }

    public static func trimSilence(_ s: [Float], sampleRate: Double, pad: Double? = nil, line: UInt = #line) -> [Float] {
        let r = pad.map { JarvisCoreReal.VoiceMatch.trimSilence(s, sampleRate: sampleRate, pad: $0) }
            ?? JarvisCoreReal.VoiceMatch.trimSilence(s, sampleRate: sampleRate)
        __JarvisTrace.call("VoiceMatch.trimSilence", line: line,
                           args: [("s", .floats(s)), ("sampleRate", .d(sampleRate)), ("pad", pad.map { .d($0) } ?? .null)],
                           result: .floats(r))
        return r
    }
}
