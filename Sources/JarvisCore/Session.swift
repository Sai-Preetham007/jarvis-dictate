import Foundation

/// What a listening session does with the words it hears.
public enum SessionMode: Sendable, Equatable {
    case dictation
    case command
}

/// How a session was started.
public enum SessionTrigger: Sendable, Equatable {
    case hotkey
    case voice
}

public enum SessionTiming {
    /// Silence needed before a session ends on its own. Commands are short, so they stop sooner.
    public static func silenceToStop(base: TimeInterval, mode: SessionMode) -> TimeInterval {
        switch mode {
        case .dictation: return base
        case .command: return min(base, 1.5)
        }
    }
}
