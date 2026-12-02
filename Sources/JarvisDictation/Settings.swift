import Foundation
import ServiceManagement

public enum InsertMode: String, CaseIterable, Identifiable {
    /// Text appears as you speak and corrects itself in place (like Claude Code).
    case live
    /// Text is pasted in one go when you stop. For apps that dislike synthetic typing.
    case pasteWhenDone

    public var id: String { rawValue }
    public var title: String {
        switch self {
        case .live: return "Live typing (streams as you speak)"
        case .pasteWhenDone: return "Paste when done"
        }
    }
}

public final class AppSettings: ObservableObject {
    private let d = UserDefaults.standard

    @Published public var hotkey: HotkeyChoice { didSet { d.set(hotkey.rawValue, forKey: "hotkey") } }
    @Published public var insertMode: InsertMode { didSet { d.set(insertMode.rawValue, forKey: "insertMode") } }
    @Published public var localeID: String { didSet { d.set(localeID, forKey: "localeID") } }
    @Published public var playSounds: Bool { didSet { d.set(playSounds, forKey: "playSounds") } }
    @Published public var showOverlay: Bool { didSet { d.set(showOverlay, forKey: "showOverlay") } }
    /// Listen for "Hey Jarvis" to start dictation hands-free (keeps the mic on).
    /// Off by default: the mic stays closed until you press the hotkey.
    @Published public var wakeWord: Bool { didSet { d.set(wakeWord, forKey: "wakeWord") } }
    /// Subtract the Mac's own speaker sound from the microphone (Apple voice processing), so music
    /// and videos don't drown out your voice. Read at the start of each listening session.
    /// Off by default; Jarvis Dictate has no switch for it.
    @Published public var echoCancellation: Bool { didSet { d.set(echoCancellation, forKey: "echoCancellation") } }
    /// After "Hey Jarvis", stop once you've been quiet this long.
    @Published public var silenceSeconds: Double { didSet { d.set(silenceSeconds, forKey: "silenceSeconds") } }
    /// Only the enrolled owner's voice can start dictation with "Hey Jarvis".
    @Published public var voiceLock: Bool { didSet { d.set(voiceLock, forKey: "voiceLock") } }
    @Published public var voiceStrictness: VoiceStrictness { didSet { d.set(voiceStrictness.rawValue, forKey: "voiceStrictness") } }
    /// The first-launch welcome guide has been completed (or closed).
    @Published public var onboardingDone: Bool { didSet { d.set(onboardingDone, forKey: "onboardingDone") } }
    @Published public var launchAtLogin: Bool {
        didSet {
            do {
                if launchAtLogin { try SMAppService.mainApp.register() }
                else { try SMAppService.mainApp.unregister() }
            } catch {
                NSLog("Jarvis: launch-at-login change failed: \(error)")
            }
        }
    }

    public init() {
        hotkey = HotkeyChoice(rawValue: d.string(forKey: "hotkey") ?? "") ?? .rightOption
        insertMode = InsertMode(rawValue: d.string(forKey: "insertMode") ?? "") ?? .live
        // "en_US@rg=inzzzz" → "en_US": the region override isn't a language.
        localeID = String((d.string(forKey: "localeID") ?? Locale.current.identifier).split(separator: "@").first ?? "en_US")
        playSounds = d.object(forKey: "playSounds") as? Bool ?? true
        showOverlay = d.object(forKey: "showOverlay") as? Bool ?? true
        wakeWord = d.object(forKey: "wakeWord") as? Bool ?? false
        echoCancellation = d.object(forKey: "echoCancellation") as? Bool ?? false
        silenceSeconds = d.object(forKey: "silenceSeconds") as? Double ?? 3
        voiceLock = d.object(forKey: "voiceLock") as? Bool ?? true
        voiceStrictness = VoiceStrictness(rawValue: d.string(forKey: "voiceStrictness") ?? "") ?? .balanced
        onboardingDone = d.bool(forKey: "onboardingDone")
        launchAtLogin = SMAppService.mainApp.status == .enabled
    }

    public var locale: Locale { Locale(identifier: localeID) }
}
