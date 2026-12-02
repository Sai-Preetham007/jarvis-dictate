// W0 extra coverage: about 2,000 generated cases run through the same recording
// stand-in, so the trace holds the real 1.1 outputs. This is extra coverage, not a
// substitute for the recorded JarvisCoreChecks run. Deterministic: the same build
// always writes the same trace.
import Foundation
import JarvisCore

/// Small deterministic generator (64-bit LCG), so runs are reproducible.
struct Rng {
    var state: UInt64
    mutating func next() -> UInt64 {
        state = state &* 6364136223846793005 &+ 1442695040888963407
        return state >> 11
    }
    mutating func int(_ n: Int) -> Int { Int(next() % UInt64(n)) }
    mutating func pick<T>(_ xs: [T]) -> T { xs[int(xs.count)] }
    mutating func chance(_ p: Double) -> Bool { Double(next() % 1_000_000) / 1_000_000 < p }
    mutating func unit() -> Double { Double(next() % 1_000_000) / 1_000_000 }
}

var rng = Rng(state: 0x4A41_5256_2026)

// Text pieces that stress grapheme, Unicode-equivalence and regex differences.
let pieces = [
    "hello", "world", " ", "  ", ",", ".", "!", "?", "the quick", "brown fox",
    "café", "cafe\u{301}", "naïve", "Straße", "ß", "İstanbul", "ǆemal", "ﬁle",
    "👍", "👍🏽", "👨‍👩‍👧", "🇮🇳", "🎉", "𝒜", "日本語", "한국어", "नमस्ते", "مرحبا",
    "\u{301}", "\t", "’", "'", ")", ";", ":", "-", "...",
]

func randomText(_ maxPieces: Int) -> String {
    (0..<rng.int(maxPieces + 1)).map { _ in rng.pick(pieces) }.joined()
}

// MARK: TextDiff (~600)
for _ in 0..<450 {
    let a = randomText(6)
    var b = a
    switch rng.int(4) {
    case 0: b = a + randomText(3)
    case 1: b = String(a.dropLast(rng.int(4))) + randomText(2)
    case 2: b = randomText(6)
    default: b = String(a.prefix(rng.int(a.count + 1)))
    }
    _ = TextDiff.edit(from: a, to: b)
}
// Canonical equivalence and grapheme edge cases, both directions.
let equivalencePairs = [
    ("café", "cafe\u{301}"), ("e\u{301}", "é"), ("👍", "👍🏽"), ("👨‍👩‍👧", "👨‍👩"),
    ("🇮🇳", "🇮"), ("a\u{301}\u{302}", "a\u{302}\u{301}"), ("Å", "A\u{30A}"), ("ﬁ", "fi"),
    ("\r\n", "\n"), ("नमस्ते", "नमस"), ("", ""), ("x", ""), ("", "👍🏽"),
]
for (a, b) in equivalencePairs {
    _ = TextDiff.edit(from: a, to: b)
    _ = TextDiff.edit(from: b, to: a)
    _ = TextDiff.edit(from: "prefix " + a, to: "prefix " + b)
}
// Replay streams: the screen must always end up equal to each partial.
for _ in 0..<30 {
    var screen = ""
    for _ in 0..<5 {
        let next = randomText(5)
        let e = TextDiff.edit(from: screen, to: next)
        screen.removeLast(min(e.backspaces, screen.count))
        screen += e.insert
    }
}

// MARK: Transcript (~100 sequences)
let segments = ["hello", "hello there", "Hello there.", " How are you?", ", indeed", "  Hi", "",
                " ", "yes", "no.", ")", "’s", "café", "👍🏽 great", "\tTab", "नमस्ते", "!", "and then"]
for _ in 0..<100 {
    var t = Transcript()
    for _ in 0..<(1 + rng.int(6)) {
        t.apply(rng.pick(segments) + (rng.chance(0.3) ? randomText(2) : ""), isFinal: rng.chance(0.5))
        _ = t.text
    }
    _ = t.finalized
    _ = t.volatile
}

// MARK: HotkeyGesture (~100 event sequences)
for n in 0..<100 {
    var g = n % 5 == 0 ? HotkeyGesture(holdThreshold: [0.1, 0.3, 0.5, 1.0][n % 4]) : HotkeyGesture()
    var t = 0.0
    for _ in 0..<(2 + rng.int(9)) {
        t += [0.0, 0.05, 0.1, 0.29, 0.3, 0.31, 0.5, 2.0][rng.int(8)]
        switch rng.int(5) {
        case 0, 1: _ = g.keyDown(at: t)
        case 2, 3: _ = g.keyUp(at: t)
        default: if rng.chance(0.7) { _ = g.otherKeyPressed() } else { g.reset() }
        }
        _ = g.isRecording
    }
}

// MARK: WakePhrase / StopPhrase (~600)
let wakeLeads = ["", "so ", "I said ", "anyway, ", "they ", "OK so ", "👍 ", "café ", "hey ", "Hey, "]
let wakes = ["hey jarvis", "Hey Jarvis", "HEY JARVIS", "hi jarvis", "Hi, Jarvis!", "hay jarvis", "ok jarvis",
             "okay jarvis", "OKAY JARVIS,", "hey jervis", "hey jarvas", "hey jarvi", "hey jarvisville",
             "they jarvis", "heyjarvis", "hey  jarvis", "hey\tjarvis", "hey—jarvis", "hey…jarvis", "hey, jarvis:"]
let tails = ["", " remind me to buy milk", ", write a note", "! how do you do?", " ß is a letter",
             " ǆ test", " ﬁle it", " 👍🏽 thumbs", " ... nothing", " - dash", " ; semi", " éclair", " 日本語",
             " hey jarvis again", " ok jarvis twice"]
for _ in 0..<220 {
    let text = rng.pick(wakeLeads) + rng.pick(wakes) + rng.pick(tails) + (rng.chance(0.2) ? " " + rng.pick(wakes) : "")
    _ = WakePhrase.contains(text)
    _ = WakePhrase.count(in: text)
    _ = WakePhrase.textAfterWake(in: text)
    _ = WakePhrase.textAfterWake(in: text, occurrence: rng.int(4))
    _ = WakePhrase.tail(text)
    _ = WakePhrase.tail(text, words: rng.int(5))
}
let stops = ["stop jarvis", "Stop Jarvis.", "thanks jarvis", "Thanks, Jarvis.", "thank you jarvis",
             "okay stop jarvis", "OK stop Jarvis!", "stop jervis", "thanks jarvas", "stop jarvi",
             "stop jarvisville", "bus stop jarvis from", "stop, jarvis", "Thank  you   Jarvis",
             "cancel jarvis", "stop jarvis 👍"]
for _ in 0..<150 {
    let text = rng.pick(["", "Buy milk tomorrow ", "Send it. ", "café ", "Note: ", "日本語 "]) + rng.pick(stops)
        + (rng.chance(0.2) ? rng.pick(["", " ", ".", " please", "?"]) : "")
    _ = StopPhrase.textBeforeStop(in: text)
}

// MARK: WakePhrase.timeRange (~180): UTF-16 position rule + word lists
func w(_ t: String, _ a: Double, _ b: Double) -> TimedWord { TimedWord(text: t, start: a, end: b) }
// Required: interim one-word-run cases with emoji / non-BMP characters before the
// name, between words inside the run, and after the name; accents and combining
// marks; greeting/punctuation runs with emoji (testing `norm`).
let interimRuns = [
    "So anyway, hey Jarvis", "hey Jarvis remind me", "👍🏽 hey Jarvis", "🎉🎉 hey Jarvis now",
    "𝒜𝒜𝒜 hey Jarvis", "hey 👍 Jarvis there", "hey Jarvis 👍🏽👍🏽👍🏽", "hey Jarvis 𝒜 after",
    "👨‍👩‍👧 so hey Jarvis 🇮🇳 go", "café hey Jarvis", "cafe\u{301} hey Jarvis", "naïve 日本語 hey Jarvis",
    "hey Jarvis and hey Jarvis 👍", "JARVIS JARVIS", "hello there", "hey jervis 🎉", "𝒜 jarvas 𝒜",
]
for (n, text) in interimRuns.enumerated() {
    _ = WakePhrase.timeRange(in: [w(text, 0, 2.0 + Double(n) * 0.1)])
    _ = WakePhrase.timeRange(in: [w("earlier", 0, 0.5), w(text, 0.5, 3.0)])
    _ = WakePhrase.timeRange(in: [w(text, 1.0, 1.6)], window: 0.4)
}
let wordSets: [[TimedWord]] = [
    [w("hey", 0.5, 0.8), w(",", 0.8, 0.8), w("Jarvis", 0.8, 1.3)],
    [w("👍", 0.0, 0.2), w("hey", 0.2, 0.5), w("Jarvis", 0.5, 1.0)],
    [w("hey👍", 0.2, 0.5), w("Jarvis", 0.5, 1.0)],
    [w("Hé", 0.2, 0.5), w("Jarvis", 0.5, 1.0)],
    [w("okay", 0.0, 0.4), w("…", 0.4, 0.4), w("Jarvis", 0.4, 0.9)],
    [w("hey", 0.0, 0.3), w("🎉", 0.3, 0.3), w("Jarvis", 0.3, 0.8)],
    [w("hey", 0.0, 0.3), w("Jarvis", 1.4, 1.9)],
    [w("Jarvis", 3.0, 3.5)],
    [w("Jarvis", 0.2, 0.5)],
    [w("hi", 0.0, 0.2), w("there", 0.2, 0.5), w("Jarvis", 0.5, 0.9), w("Jarvis", 1.0, 1.4)],
    [w("hello", 0, 1)],
    [],
]
for words in wordSets {
    _ = WakePhrase.timeRange(in: words)
    _ = WakePhrase.timeRange(in: words, window: 0.5)
}
for _ in 0..<60 {
    var t = 0.0
    let words = (0..<(1 + rng.int(6))).map { _ -> TimedWord in
        let text = rng.pick(["hey", "Hey,", "jarvis", "Jarvis", "jervis", ",", "so", "👍", "ok", "okay", "hi", "remind", "𝒜", "é"])
        let start = t
        t += rng.pick([0.0, 0.2, 0.33, 0.6, 1.2])
        return w(text, start, t)
    }
    _ = WakePhrase.timeRange(in: words)
}

// MARK: VoiceMatch (~120)
func vector(_ n: Int) -> [Float] { (0..<n).map { _ in Float(rng.unit() * 2 - 1) } }
for _ in 0..<40 {
    let n = 1 + rng.int(8)
    _ = VoiceMatch.normalized(vector(n))
    _ = VoiceMatch.cosine(vector(n), vector(n))
    _ = VoiceMatch.centroid((0..<(1 + rng.int(4))).map { _ in vector(n) })
}
_ = VoiceMatch.normalized([0, 0, 0])
_ = VoiceMatch.cosine([0, 0], [0, 0])
_ = VoiceMatch.cosine([], [])
_ = VoiceMatch.cosine([1, 2], [1, 2, 3])
_ = VoiceMatch.centroid([])
_ = VoiceMatch.centroid([[1, 0], [0, 1, 0]])
_ = VoiceMatch.centroid([[0, 0], [0, 0]])
// trimSilence: short signals (kept small so the trace stays a few MB at most).
func signal(_ quiet: Int, _ loud: Int, _ after: Int, level: Float, noise: Float) -> [Float] {
    let q = (0..<quiet).map { _ in Float(rng.unit() * 2 - 1) * noise }
    let l = (0..<loud).map { i in Float(sin(Double(i) * 0.3)) * level }
    let a = (0..<after).map { _ in Float(rng.unit() * 2 - 1) * noise }
    return q + l + a
}
let trimCases: [(Int, Int, Int, Float, Float, Double, Double?)] = [
    (800, 1600, 800, 0.5, 0.001, 16_000, nil),
    (800, 1600, 800, 0.5, 0.001, 16_000, 0.02),
    (400, 400, 400, 0.004, 0.001, 16_000, nil),   // peak below 0.005: no speech
    (800, 1600, 800, 0.01, 0.004, 16_000, nil),   // peak not 4x the floor
    (0, 1600, 0, 0.5, 0.0, 16_000, nil),
    (2400, 800, 0, 0.3, 0.002, 48_000, nil),
    (100, 100, 100, 0.5, 0.001, 16_000, nil),
    (10, 0, 0, 0.0, 0.001, 16_000, nil),           // shorter than one frame
    (1200, 1200, 1200, 0.2, 0.01, 16_000, 0.0),
    (600, 2000, 600, 0.8, 0.0005, 8_000, 0.08),
]
for (quiet, loud, after, level, noise, rate, pad) in trimCases {
    let s = signal(quiet, loud, after, level: level, noise: noise)
    if let pad { _ = VoiceMatch.trimSilence(s, sampleRate: rate, pad: pad) } else { _ = VoiceMatch.trimSilence(s, sampleRate: rate) }
}

// MARK: Added after mutation testing (gaps the first recording didn't pin down)

// 1. ICU `\s` is [\t\n\f\r\p{Z}]: U+000B and U+0085 are NOT spaces to ICU, while
//    U+00A0, U+2009, U+2028 and U+3000 are. Use each as the separator.
let separators = ["\u{000B}", "\u{0085}", "\u{000C}", "\u{00A0}", "\u{2009}", "\u{2028}", "\u{3000}", "\u{200B}", "\r\n"]
for sep in separators {
    for text in ["hey\(sep)jarvis\(sep)open notes", "so\(sep)hey jarvis\(sep)", "hey jarvis,\(sep)go"] {
        _ = WakePhrase.contains(text)
        _ = WakePhrase.count(in: text)
        _ = WakePhrase.textAfterWake(in: text)
        _ = WakePhrase.tail(text)
    }
    for text in ["Buy milk stop\(sep)jarvis", "Buy milk\(sep)stop jarvis\(sep)", "Send it thank\(sep)you jarvis", "ok\(sep)stop jarvis"] {
        _ = StopPhrase.textBeforeStop(in: text)
    }
    var t = Transcript()
    t.apply("Hi", isFinal: true)
    t.apply("\(sep)there", isFinal: true)
    _ = t.text
    _ = WakePhrase.timeRange(in: [w("so\(sep)hey jarvis\(sep)go", 0, 2)])
}

// 2. ICU `\b` ignores combining marks; a mark right next to the phrase tests how
//    word boundaries are decided.
for text in ["\u{301}hey jarvis go", "a\u{301}hey jarvis go", "e\u{301} hey jarvis go", "hey\u{301} jarvis go",
             "hey jarvis\u{301} go", "hey jarvi\u{301}s go", "x\u{301}hey\u{301} jarvis\u{301}", "hey jarvis\u{301}"] {
    _ = WakePhrase.contains(text)
    _ = WakePhrase.count(in: text)
    _ = WakePhrase.textAfterWake(in: text)
}
for text in ["\u{301}stop jarvis", "x\u{301}stop jarvis", "buy milk stop jarvis\u{301}", "buy milk stop\u{301} jarvis",
             "buy milk e\u{301} stop jarvis", "thanks jarvis\u{301}."] {
    _ = StopPhrase.textBeforeStop(in: text)
}

// 3. trimSilence near its thresholds: slow ramps up and down, so the frames that
//    cross `max(floor * 3, peak * 0.12)` decide the cut. Several floors and peaks.
func ramp(_ quiet: Int, _ up: Int, _ hold: Int, _ down: Int, peak: Float, noise: Float) -> [Float] {
    let q = (0..<quiet).map { _ in Float(rng.unit() * 2 - 1) * noise }
    let u = (0..<up).map { i in Float(sin(Double(i) * 0.3)) * peak * Float(i) / Float(up) }
    let h = (0..<hold).map { i in Float(sin(Double(i) * 0.3)) * peak }
    let d = (0..<down).map { i in Float(sin(Double(i) * 0.3)) * peak * Float(down - i) / Float(down) }
    let a = (0..<quiet).map { _ in Float(rng.unit() * 2 - 1) * noise }
    return q + u + h + d + a
}
let rampCases: [(Int, Int, Int, Int, Float, Float, Double, Double?)] = [
    (1600, 3200, 1600, 3200, 0.5, 0.001, 16_000, 0.0),
    (1600, 3200, 1600, 3200, 0.5, 0.001, 16_000, nil),
    (1600, 6400, 0, 6400, 0.3, 0.002, 16_000, 0.0),
    (800, 2400, 800, 4800, 0.8, 0.0005, 16_000, 0.01),
    (1600, 3200, 1600, 3200, 0.05, 0.004, 16_000, 0.0),   // floor * 3 decides
    (1600, 3200, 1600, 3200, 0.02, 0.003, 16_000, 0.0),   // floor * 3 vs peak * 0.12, close
    (4800, 9600, 4800, 9600, 0.5, 0.001, 48_000, 0.0),
    (800, 1600, 800, 1600, 0.4, 0.001, 8_000, 0.0),
]
for (quiet, up, hold, down, peak, noise, rate, pad) in rampCases {
    let s = ramp(quiet, up, hold, down, peak: peak, noise: noise)
    if let pad { _ = VoiceMatch.trimSilence(s, sampleRate: rate, pad: pad) } else { _ = VoiceMatch.trimSilence(s, sampleRate: rate) }
}

// 4. The noise-floor percentile (`sorted[count / 10]`): frames with exact, stepped
//    levels (±level alternating, so each frame's RMS is exactly `level`), where the
//    10th-percentile frame and its neighbours differ, and a speech frame sits
//    between the thresholds they produce.
func steppedFrames(_ levels: [Float], frame: Int) -> [Float] {
    levels.flatMap { level in (0..<frame).map { i in i % 2 == 0 ? level : -level } }
}
for frameCount in [45, 90, 120] {
    let noiseFrames = frameCount - 10
    let noise = (0..<noiseFrames).map { k in Float(0.002) + Float(k) * 0.0005 / Float(noiseFrames / 35 + 1) }
    let speech: [Float] = [0.0125, 0.013, 0.0133, 0.02, 0.05, 0.05, 0.02, 0.0133, 0.013, 0.0125]
    for pad in [0.0, 0.005] {
        _ = VoiceMatch.trimSilence(steppedFrames(noise + speech, frame: 320), sampleRate: 16_000, pad: pad)
        _ = VoiceMatch.trimSilence(steppedFrames(Array(noise.prefix(noiseFrames / 2)) + speech + Array(noise.suffix(noiseFrames / 2)), frame: 320), sampleRate: 16_000, pad: pad)
    }
}
print("extra trace written")
