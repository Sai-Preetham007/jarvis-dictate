import AppKit
import ImageIO
import SwiftUI

/// The floating "listening" pill near the bottom of the screen. It never takes focus,
/// so your keystrokes keep going to the app you're dictating into.
public final class OverlayPanel: NSPanel {
    public init(controller: DictationController) {
        super.init(
            contentRect: NSRect(x: 0, y: 0, width: 540, height: 70),
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        isFloatingPanel = true
        level = .statusBar
        backgroundColor = .clear
        isOpaque = false
        hasShadow = true
        ignoresMouseEvents = true
        hidesOnDeactivate = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        contentView = NSHostingView(rootView: OverlayView(controller: controller))
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public func showAtBottomCenter() {
        let screen = NSScreen.screens.first { $0.frame.contains(NSEvent.mouseLocation) } ?? NSScreen.main
        guard let vf = screen?.visibleFrame else { return }
        setFrameOrigin(NSPoint(x: vf.midX - frame.width / 2, y: vf.minY + 48))
        orderFrontRegardless()
    }
}

private struct OverlayView: View {
    @ObservedObject var controller: DictationController

    var body: some View {
        HStack(spacing: 14) {
            HStack(spacing: 10) {
                AnimatedLogo(playing: controller.state != .idle)
                    .frame(width: 38, height: 38)
                    .shadow(color: Brand.lavender.opacity(0.45), radius: 6)
                LevelBars(level: controller.level, active: controller.state == .listening)
                    .frame(width: 26, height: 20)
            }
            Text(caption)
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(controller.transcript.text.isEmpty ? .white.opacity(0.6) : .white)
                .lineLimit(1)
                .truncationMode(.head)
                .frame(maxWidth: .infinity, alignment: .leading)
            Text(hint)
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(.white.opacity(0.45))
        }
        .padding(.leading, 6)
        .padding(.trailing, 18)
        .frame(width: 520, height: 50)
        .background(Capsule().fill(Brand.night.opacity(0.92)))
        .overlay(Capsule().strokeBorder(Brand.accent.opacity(0.55), lineWidth: 1))
        .shadow(color: Brand.lavender.opacity(0.25), radius: 14)
        .padding(10)
    }

    private var caption: String {
        if !controller.feedback.isEmpty, controller.state == .idle || controller.state == .armed { return controller.feedback }
        let t = controller.transcript.text
        if !t.isEmpty { return t }
        switch controller.state {
        case .starting: return "Starting…"
        case .finishing: return "Finishing…"
        default: return controller.mode == .command ? "Say a command…" : "Listening… start talking"
        }
    }

    private var hint: String {
        if !controller.feedback.isEmpty || controller.state == .finishing { return "" }
        return controller.mode == .command ? "Command" : "“Thanks Jarvis” to finish"
    }
}

private struct LevelBars: View {
    var level: Float
    var active: Bool
    private let weights: [Float] = [0.55, 0.85, 1.0, 0.75, 0.5]

    var body: some View {
        HStack(alignment: .center, spacing: 2.5) {
            ForEach(weights.indices, id: \.self) { i in
                Capsule()
                    .fill(active ? AnyShapeStyle(LinearGradient(colors: [Brand.lavender, Brand.iris], startPoint: .top, endPoint: .bottom))
                                 : AnyShapeStyle(Color.gray))
                    .frame(width: 3.5, height: max(4, CGFloat(level * weights[i]) * 20))
            }
        }
        .animation(.easeOut(duration: 0.08), value: level)
    }
}

/// The animated Jarvis logo: Resources/LogoLoop.webp, the same transparent loop the
/// website uses, decoded once at overlay size.
public enum LogoLoop {
    public static let fps = 30.0
    public static let frames = load(maxPixelSize: 112) // 38 pt on a 2x/3x display

    /// Every `step`-th frame of the loop, scaled down to `maxPixelSize`.
    public static func load(maxPixelSize: Int, step: Int = 1) -> [CGImage] {
        guard let url = Bundle.main.url(forResource: "LogoLoop", withExtension: "webp"),
              let src = CGImageSourceCreateWithURL(url as CFURL, nil) else { return [] }
        let opts: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
            kCGImageSourceShouldCacheImmediately: true,
        ]
        return stride(from: 0, to: CGImageSourceGetCount(src), by: step).compactMap {
            CGImageSourceCreateThumbnailAtIndex(src, $0, opts as CFDictionary)
        }
    }
}

/// Plays the logo loop while `playing`; otherwise (and under Reduce Motion) shows the first frame.
private struct AnimatedLogo: View {
    var playing: Bool
    private var animate: Bool { playing && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }

    var body: some View {
        let frames = LogoLoop.frames
        if frames.isEmpty {
            Image(nsImage: NSApp.applicationIconImage).resizable()
        } else {
            TimelineView(.animation(minimumInterval: 1 / LogoLoop.fps, paused: !animate)) { ctx in
                let i = animate ? Int(ctx.date.timeIntervalSinceReferenceDate * LogoLoop.fps) % frames.count : 0
                Image(decorative: frames[i], scale: 1).resizable().interpolation(.high)
            }
        }
    }
}
