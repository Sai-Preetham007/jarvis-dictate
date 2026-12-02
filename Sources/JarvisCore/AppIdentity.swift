import Foundation

/// Who an app is on disk and to the system. These values never change between releases,
/// so existing settings, voice profiles and permissions keep working.
public struct AppIdentity: Sendable, Equatable {
    public let bundleID: String
    public let supportFolder: String

    public init(bundleID: String, supportFolder: String) {
        self.bundleID = bundleID
        self.supportFolder = supportFolder
    }

    public static let dictate = AppIdentity(bundleID: "com.jarvis.dictation", supportFolder: "Jarvis")
    public static let control = AppIdentity(bundleID: "com.jarvis.control", supportFolder: "Jarvis Control")
}

public enum Coexistence {
    /// Jarvis Dictate steps aside while Jarvis Control is running, so the two never fight
    /// over the hotkey or the microphone.
    public static func shouldBeDormant(_ me: AppIdentity, runningBundleIDs: Set<String>) -> Bool {
        me == .dictate && runningBundleIDs.contains(AppIdentity.control.bundleID)
    }
}
