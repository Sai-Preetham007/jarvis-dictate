import Foundation

/// Detects a double tap of a modifier key. A tap counts only if it was clean (nothing else
/// happened while the key was down) and short. Two counted taps close together fire.
public struct DoubleTap: Sendable {
    private let maxTap: TimeInterval
    private let maxGap: TimeInterval
    private var downAt: TimeInterval?
    private var clean = true
    private var lastTap: TimeInterval?

    public init(maxTap: TimeInterval = 0.3, maxGap: TimeInterval = 0.45) {
        self.maxTap = maxTap
        self.maxGap = maxGap
    }

    public mutating func down(at time: TimeInterval) {
        downAt = time
        clean = true
    }

    /// Another key or a click happened while the modifier was down: this is a shortcut, not a tap.
    public mutating func interrupt() { clean = false }

    /// Returns true when this release completes a double tap.
    public mutating func up(at time: TimeInterval) -> Bool {
        defer { downAt = nil }
        guard clean, let down = downAt, time - down < maxTap else {
            lastTap = nil
            return false
        }
        if let last = lastTap, time - last < maxGap {
            lastTap = nil
            return true
        }
        lastTap = time
        return false
    }
}
