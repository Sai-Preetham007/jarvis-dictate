//! Ports of `WakePhrase.swift`, `StopPhrase.swift` and `VoiceMatch.swift`, plus the
//! new `CancelPhrase` matcher.

pub mod cancel_phrase;
pub mod stop_phrase;
pub mod voice_match;
pub mod wake_phrase;

/// A recognized word with where it was spoken on the audio timeline (seconds).
#[derive(Debug, Clone, PartialEq)]
pub struct TimedWord {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

impl TimedWord {
    pub fn new(text: impl Into<String>, start: f64, end: f64) -> Self {
        Self {
            text: text.into(),
            start,
            end,
        }
    }
}

/// The name as the recognizer hears it: "Jarvis" plus common mis-hearings, in the
/// Swift pattern's alternation order.
pub(crate) const NAMES: [&str; 4] = ["jarvis", "jarvas", "jervis", "jarvi"];

/// The same alternation as a regex (no `\b`, so the regex crate matches it exactly
/// as ICU does).
pub(crate) const NAME: &str = "(?:jarvis|jarvas|jervis|jarvi)";
