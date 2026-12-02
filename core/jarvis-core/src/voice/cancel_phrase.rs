//! `CancelPhrase` (new in Jarvis 2.0): spoken phrases that cancel a running
//! command or routine.
//!
//! Decided rule (Phase 0 plan, 2026-11-29):
//! - **Dictation:** never a cancel. "Stop Jarvis" / "Thanks Jarvis" keep *finishing*
//!   dictation and keeping the text, exactly as in 1.1 (see `stop_phrase`).
//! - **Command or routine:** "Cancel Jarvis" and "Stop Jarvis" (optionally "OK" /
//!   "Okay" first) cancel.
//!
//! Like `StopPhrase`, only a phrase at the very **end** of what was heard counts, so
//! "tell him to stop Jarvis from crashing" is not a cancel. It uses the same
//! ICU-faithful matching (word boundaries, separators, mis-heard names) so "Stop
//! Jarvis" is recognised identically by both. Cancelling is the safe direction (it
//! stops actions, never starts one), so negation isn't interpreted: "don't cancel
//! Jarvis" still cancels.
//!
//! Pure matcher: nothing calls it yet (wired in during Phase 1).

use super::NAMES;
use crate::icu::{is_space, literal, positions, run, word_boundary};

/// What Jarvis is doing when the phrase is heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionMode {
    Dictation,
    Command,
    Routine,
}

fn is_lead(c: char) -> bool {
    is_space(c) || c == ','
}

fn is_sep(c: char) -> bool {
    is_space(c) || ",.!?".contains(c)
}

/// `\b(?:ok(?:ay)?[\s,]+)?(?:cancel|stop)[\s,.!?]+NAME\b[\s,.!?]*$` at `p`.
fn matches_at(text: &str, p: usize) -> bool {
    if !word_boundary(text, p) {
        return false;
    }
    let mut verb_starts = vec![p];
    if let Some(ok_end) = literal(text, p, "ok") {
        for group_end in [literal(text, ok_end, "ay"), Some(ok_end)]
            .into_iter()
            .flatten()
        {
            let sep_end = run(text, group_end, is_lead);
            if sep_end > group_end {
                verb_starts.push(sep_end);
            }
        }
    }
    for start in verb_starts {
        for verb in ["cancel", "stop"] {
            let Some(verb_end) = literal(text, start, verb) else {
                continue;
            };
            let sep_end = run(text, verb_end, is_sep);
            if sep_end == verb_end {
                continue;
            }
            for name in NAMES {
                if let Some(name_end) = literal(text, sep_end, name) {
                    if word_boundary(text, name_end) && run(text, name_end, is_sep) == text.len() {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// True if `text` ends with a cancel phrase and Jarvis is in a mode where that
/// phrase cancels.
pub fn is_cancel(text: &str, mode: InteractionMode) -> bool {
    match mode {
        InteractionMode::Dictation => false,
        InteractionMode::Command | InteractionMode::Routine => {
            positions(text).any(|p| matches_at(text, p))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::InteractionMode::{Command, Dictation, Routine};
    use super::*;

    #[test]
    fn cancels_commands_and_routines() {
        for text in [
            "Cancel Jarvis",
            "cancel jarvis.",
            "Stop Jarvis!",
            "stop, Jarvis",
            "OK stop Jarvis",
            "okay, cancel Jarvis",
            "Cancel Jervis",
            "stop jarvas",
            "cancel jarvi",
            "open notion cancel Jarvis",
            "start study mode. Stop Jarvis.",
            "CANCEL\tJARVIS",
            "cancel\u{00A0}jarvis",
            "\u{301}cancel jarvis", // a stray combining mark is skipped, as ICU \b does
        ] {
            assert!(is_cancel(text, Command), "command: {text:?}");
            assert!(is_cancel(text, Routine), "routine: {text:?}");
        }
    }

    #[test]
    fn never_cancels_dictation() {
        for text in [
            "Cancel Jarvis",
            "Stop Jarvis",
            "OK stop Jarvis",
            "thanks jarvis",
        ] {
            assert!(!is_cancel(text, Dictation), "{text:?}");
        }
    }

    #[test]
    fn only_at_the_end() {
        for text in [
            "tell him to stop Jarvis from crashing",
            "cancel Jarvis subscription",
            "stop Jarvisville",
            "the bus stop Jarvisville",
            "cancellation Jarvis",
            "nonstop jarvis",
            "uncancel jarvis",
            "stopjarvis",
            "so\u{200B}stop jarvis", // ZWSP is skipped: "so" + "stop" is one word to ICU
            "cancel",
            "jarvis",
            "",
        ] {
            assert!(!is_cancel(text, Command), "{text:?}");
        }
    }

    #[test]
    fn thanks_is_not_a_cancel() {
        // "Thanks Jarvis" finishes; it never cancels, in any mode.
        for text in ["thanks jarvis", "thank you Jarvis", "Thanks, Jarvis."] {
            assert!(!is_cancel(text, Command), "{text:?}");
            assert!(!is_cancel(text, Routine), "{text:?}");
        }
    }

    #[test]
    fn separators_follow_the_stop_phrase_rules() {
        // Same separators as the 1.1 stop phrase (Unicode White_Space, incl. U+000B
        // and U+0085, as the recorded ICU behaviour shows).
        assert!(is_cancel("cancel\u{000B}jarvis", Command));
        assert!(is_cancel("cancel\u{0085}jarvis", Command));
        assert!(
            !is_cancel("cancel\u{200B}jarvis", Command),
            "ZWSP is not a space"
        );
    }
}
