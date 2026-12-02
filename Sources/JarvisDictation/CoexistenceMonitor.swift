import AppKit
import JarvisCore

/// Watches for Jarvis Control starting and quitting, and says when this app should step
/// aside (`Coexistence.shouldBeDormant`). Evaluates once at start (Control may already be
/// running at login), then on every app launch or quit. `onChange` fires on the first
/// evaluation and after that only when the answer changes.
@MainActor
public final class CoexistenceMonitor {
    private let identity: AppIdentity
    private let onChange: (Bool) -> Void
    private var last: Bool?
    private var observers: [NSObjectProtocol] = []

    public init(identity: AppIdentity, onChange: @escaping (Bool) -> Void) {
        self.identity = identity
        self.onChange = onChange
        let center = NSWorkspace.shared.notificationCenter
        for name in [NSWorkspace.didLaunchApplicationNotification, NSWorkspace.didTerminateApplicationNotification] {
            observers.append(center.addObserver(forName: name, object: nil, queue: .main) { [weak self] note in
                // On quit, runningApplications can still list the app for a moment: drop it by name too.
                let gone = name == NSWorkspace.didTerminateApplicationNotification
                    ? (note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication)?.bundleIdentifier : nil
                MainActor.assumeIsolated { self?.evaluate(excluding: gone) }
            })
        }
        evaluate()
    }

    private func evaluate(excluding gone: String? = nil) {
        var running = Set(NSWorkspace.shared.runningApplications.filter { !$0.isTerminated }.compactMap(\.bundleIdentifier))
        if let gone { running.remove(gone) }
        let dormant = Coexistence.shouldBeDormant(identity, runningBundleIDs: running)
        guard dormant != last else { return }
        last = dormant
        onChange(dormant)
    }

    deinit {
        let center = NSWorkspace.shared.notificationCenter
        observers.forEach { center.removeObserver($0) }
    }
}
