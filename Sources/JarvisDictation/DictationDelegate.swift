import JarvisCore

/// How an app adds to the dictation engine without editing it (Jarvis Control's voice commands).
/// Jarvis Dictate sets no delegate: every session is dictation and nothing else changes.
@MainActor public protocol DictationDelegate: AnyObject {
    /// Asked once as each listening session starts. `.command`: nothing is typed, the session
    /// ends after a shorter silence, and the finished sentence goes to `runCommand`.
    func sessionMode(trigger: SessionTrigger, shiftHeld: Bool) -> SessionMode
    /// While armed, a finished sentence with no wake phrase. Return true if handled (transcript is then cleared).
    func armedSentence(_ sentence: String, words: [TimedWord]) -> Bool
    /// A command session finished: everything said (after "Hey Jarvis" for voice sessions).
    /// It can be empty if nothing was said.
    func runCommand(_ sentence: String, trigger: SessionTrigger)
    /// A session is starting (its mode is already decided). Always followed by `sessionDidEnd`.
    func sessionWillStart(mode: SessionMode, trigger: SessionTrigger)
    /// The session that `sessionWillStart` announced is over: finished, cancelled or failed to start.
    func sessionDidEnd(mode: SessionMode, trigger: SessionTrigger)
}
