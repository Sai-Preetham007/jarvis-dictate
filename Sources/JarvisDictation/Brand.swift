import AppKit
import SwiftUI

/// Product name, copy and visual style shared by the welcome guide, Settings and overlay.
public enum Brand {
    /// "Jarvis Dictate" (from Info.plist); the voice-control app is a separate product, "Jarvis Control".
    public static let name = Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String ?? "Jarvis Dictate"
    public static let tagline = "Talk. It types."
    public static let pitch = "Real-time voice dictation for every app on your Mac. Private, offline, and tuned to your voice."

    // Colors from the app icon: lavender glow and blue-violet on a deep blue-violet night.
    public static let lavender = Color(red: 0xB6 / 255, green: 0x8F / 255, blue: 0xF6 / 255)
    public static let iris = Color(red: 0x8C / 255, green: 0x86 / 255, blue: 1)
    public static let night = Color(red: 0x0E / 255, green: 0x0D / 255, blue: 0x24 / 255)
    public static let indigo = Color(red: 0x1C / 255, green: 0x18 / 255, blue: 0x46 / 255)
    public static let purple = Color(red: 0x3E / 255, green: 0x2A / 255, blue: 0x78 / 255)
    public static let success = Color(red: 0x3D / 255, green: 0xDC / 255, blue: 0x97 / 255)

    public static var accent: LinearGradient {
        LinearGradient(colors: [lavender, iris], startPoint: .leading, endPoint: .trailing)
    }
    public static var background: LinearGradient {
        LinearGradient(colors: [night, indigo, purple], startPoint: .topLeading, endPoint: .bottomTrailing)
    }

    public static var version: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0"
    }

    /// The three promises, used on the welcome screen and in About.
    public static let features: [(icon: String, title: String, detail: String)] = [
        ("waveform", "Words appear as you speak",
         "Streaming dictation into any app: email, Slack, docs, notes, code and the terminal."),
        ("person.wave.2.fill", "Hands-free with “Hey Jarvis”",
         "Start by voice and finish with “Thanks Jarvis”. Or just hold a key."),
        ("lock.shield.fill", "Private by design",
         "Runs entirely on your Mac. No account, no cloud. Your voice never leaves this Mac."),
    ]
}

/// The app icon at any size.
public struct AppIconView: View {
    var size: CGFloat
    public init(size: CGFloat) { self.size = size }
    public var body: some View {
        Image(nsImage: NSApp.applicationIconImage)
            .resizable()
            .interpolation(.high)
            .frame(width: size, height: size)
    }
}

/// Text filled with the lavender → blue-violet accent.
public struct GradientText: View {
    let text: String
    let font: Font
    public init(_ text: String, font: Font) { self.text = text; self.font = font }
    public var body: some View {
        Text(text).font(font).foregroundStyle(Brand.accent)
    }
}

public struct PrimaryButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var enabled
    public init() {}
    public func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 14, weight: .semibold))
            .foregroundStyle(Brand.night)
            .padding(.horizontal, 22)
            .padding(.vertical, 10)
            .background(Capsule().fill(Brand.accent))
            .opacity(enabled ? (configuration.isPressed ? 0.8 : 1) : 0.4)
            .contentShape(Capsule())
    }
}

public struct SecondaryButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var enabled
    public init() {}
    public func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 14, weight: .medium))
            .foregroundStyle(.white.opacity(0.9))
            .padding(.horizontal, 18)
            .padding(.vertical, 10)
            .background(Capsule().fill(.white.opacity(configuration.isPressed ? 0.16 : 0.08)))
            .overlay(Capsule().strokeBorder(.white.opacity(0.14)))
            .opacity(enabled ? 1 : 0.4)
            .contentShape(Capsule())
    }
}

/// Rounded tile with a gradient SF Symbol, used for feature and permission rows.
public struct IconTile: View {
    let symbol: String
    var size: CGFloat = 40
    public init(symbol: String, size: CGFloat = 40) { self.symbol = symbol; self.size = size }
    public var body: some View {
        RoundedRectangle(cornerRadius: size * 0.28, style: .continuous)
            .fill(LinearGradient(colors: [Brand.lavender.opacity(0.22), Brand.iris.opacity(0.22)],
                                 startPoint: .topLeading, endPoint: .bottomTrailing))
            .overlay(RoundedRectangle(cornerRadius: size * 0.28, style: .continuous).strokeBorder(.white.opacity(0.12)))
            .overlay(Image(systemName: symbol)
                .font(.system(size: size * 0.45, weight: .semibold))
                .foregroundStyle(Brand.accent))
            .frame(width: size, height: size)
    }
}

/// A keyboard key drawn as a keycap ("Right ⌥").
public struct Keycap: View {
    let label: String
    public init(label: String) { self.label = label }
    public var body: some View {
        Text(label)
            .font(.system(size: 12, weight: .semibold, design: .rounded))
            .foregroundStyle(.white)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(.white.opacity(0.12)))
            .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(.white.opacity(0.22)))
    }
}

/// A dark card on the brand background.
public struct Card<Content: View>: View {
    /// Stretch to the full height offered (for equal-height cards in a row).
    var fill = false
    @ViewBuilder var content: Content
    public init(fill: Bool = false, @ViewBuilder content: () -> Content) { self.fill = fill; self.content = content() }
    public var body: some View {
        content
            .padding(16)
            .frame(maxWidth: .infinity, maxHeight: fill ? .infinity : nil, alignment: .topLeading)
            .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(.white.opacity(0.06)))
            .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(.white.opacity(0.10)))
    }
}

extension HotkeyChoice {
    /// Short keycap label: "Right ⌥", "fn".
    public var keycap: String {
        switch self {
        case .rightOption: return "Right ⌥"
        case .rightCommand: return "Right ⌘"
        case .rightControl: return "Right ⌃"
        case .fn: return "fn"
        }
    }
}

/// A mutable value owned by a view. Used instead of `@State`, whose macro plugin
/// isn't available when building with only the Command Line Tools.
public final class ViewState<Value>: ObservableObject {
    @Published public var value: Value
    public init(_ value: Value) { self.value = value }
}
