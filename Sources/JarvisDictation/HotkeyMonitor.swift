import AppKit
import CoreGraphics

/// Which key triggers dictation. Modifier-only keys work well: you can hold them
/// without typing anything, like Claude Code's hold-to-talk.
public enum HotkeyChoice: String, CaseIterable, Identifiable {
    case rightOption, rightCommand, rightControl, fn

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .rightOption: return "Right ⌥ Option"
        case .rightCommand: return "Right ⌘ Command"
        case .rightControl: return "Right ⌃ Control"
        case .fn: return "fn / 🌐 Globe"
        }
    }

    var keyCode: Int64 {
        switch self {
        case .rightOption: return 61
        case .rightCommand: return 54
        case .rightControl: return 62
        case .fn: return 63
        }
    }

    /// Device-specific flag bits, so the left and right keys are told apart.
    var flagMask: UInt64 {
        switch self {
        case .rightOption: return 0x40      // NX_DEVICERALTKEYMASK
        case .rightCommand: return 0x10     // NX_DEVICERCMDKEYMASK
        case .rightControl: return 0x2000   // NX_DEVICERCTLKEYMASK
        case .fn: return CGEventFlags.maskSecondaryFn.rawValue
        }
    }
}

/// Watches the keyboard system-wide for the hotkey going down and up, using a
/// listen-only CGEvent tap (it observes and never blocks or changes your typing).
///
/// The tap can only be created once Accessibility is granted. `ensureRunning()` is
/// called periodically, so the hotkey starts working as soon as permission appears,
/// with no relaunch needed.
final class HotkeyMonitor {
    var choice: HotkeyChoice = .rightOption { didSet { isDown = false } }
    var onDown: (() -> Void)?
    var onUp: (() -> Void)?
    var onOtherKey: (() -> Void)?

    private var tap: CFMachPort?
    private var source: CFRunLoopSource?
    private var isDown = false

    var isActive: Bool { tap.map { CGEvent.tapIsEnabled(tap: $0) } ?? false }

    /// Creates the tap if it isn't running yet. Returns whether the hotkey is live.
    @discardableResult
    func ensureRunning() -> Bool {
        if let tap {
            if !CGEvent.tapIsEnabled(tap: tap) { CGEvent.tapEnable(tap: tap, enable: true) }
            return CGEvent.tapIsEnabled(tap: tap)
        }
        let mask = (1 << CGEventType.flagsChanged.rawValue) | (1 << CGEventType.keyDown.rawValue)
        let callback: CGEventTapCallBack = { _, type, event, refcon in
            if let refcon {
                Unmanaged<HotkeyMonitor>.fromOpaque(refcon).takeUnretainedValue().handle(type, event)
            }
            return Unmanaged.passUnretained(event)
        }
        guard let newTap = CGEvent.tapCreate(
            tap: .cgSessionEventTap,
            place: .headInsertEventTap,
            options: .listenOnly,
            eventsOfInterest: CGEventMask(mask),
            callback: callback,
            userInfo: Unmanaged.passUnretained(self).toOpaque()
        ) else {
            return false // not permitted yet (Accessibility / Input Monitoring)
        }
        tap = newTap
        source = CFMachPortCreateRunLoopSource(nil, newTap, 0)
        CFRunLoopAddSource(CFRunLoopGetMain(), source, .commonModes)
        CGEvent.tapEnable(tap: newTap, enable: true)
        NSLog("Jarvis: hotkey tap active (\(choice.title))")
        return true
    }

    func stop() {
        if let tap { CGEvent.tapEnable(tap: tap, enable: false) }
        if let source { CFRunLoopRemoveSource(CFRunLoopGetMain(), source, .commonModes) }
        tap = nil
        source = nil
        isDown = false
    }

    private func handle(_ type: CGEventType, _ event: CGEvent) {
        switch type {
        case .tapDisabledByTimeout, .tapDisabledByUserInput:
            if let tap { CGEvent.tapEnable(tap: tap, enable: true) }
        case .keyDown:
            if event.getIntegerValueField(.eventSourceUserData) == TextInjector.eventMarker { return }
            if isDown { onOtherKey?() }
        case .flagsChanged:
            let code = event.getIntegerValueField(.keyboardEventKeycode)
            guard code == choice.keyCode else {
                // Another modifier pressed alongside ours (e.g. ⌥⇧) → it's a shortcut.
                if isDown { onOtherKey?() }
                return
            }
            let pressed = (event.flags.rawValue & choice.flagMask) != 0
            guard pressed != isDown else { return }
            isDown = pressed
            pressed ? onDown?() : onUp?()
        default:
            break
        }
    }
}
