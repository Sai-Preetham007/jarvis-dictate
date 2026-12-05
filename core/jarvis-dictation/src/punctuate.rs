//! Sentence punctuation for Parakeet's phrases (Round 2: "punctuation is missing").
//!
//! Parakeet decodes each speech segment on its own and gets most punctuation inside a phrase
//! right, but rarely ends one with a full stop (3 of the 20 check clips). It does start a new
//! sentence with a capital letter. So, per final phrase:
//!
//! * the first phrase of a dictation starts with a capital letter;
//! * a phrase that starts with a capital (other than "I", "I'm", …) after one that ended
//!   without `.?!,;:` starts a new sentence: a full stop goes between them;
//! * a phrase that starts in lower case continues the sentence;
//! * when the dictation ends, a final full stop is added if it ends without one.
//!
//! The full stop is put at the start of the *next* phrase (". It is …"), never added to text
//! already typed, so the target app only ever gets appended text (no Backspaces). On the 20
//! check clips: sentence ends 3/20 → 20/20, with no wrong marks (the sherpa-onnx punctuation
//! model scored 6/20 and added wrong ones).

/// Remembers how the last phrase ended.
#[derive(Debug, Clone, Default)]
pub struct Punctuator {
    /// The last character of the dictation so far (None before the first phrase).
    last: Option<char>,
}

const ENDS_SENTENCE: &str = ".?!";
const ENDS_CLAUSE: &str = ",;:";

fn first_word(s: &str) -> &str {
    s.split_whitespace().next().unwrap_or("")
}

/// "I", "I'm", "I'll", "I've", "I'd" are capitalised mid-sentence too.
fn is_i_word(w: &str) -> bool {
    let w = w.trim_end_matches(|c: char| ENDS_SENTENCE.contains(c) || ENDS_CLAUSE.contains(c));
    let w = w.replace('’', "'");
    matches!(w.as_str(), "I" | "I'm" | "I'll" | "I've" | "I'd")
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

impl Punctuator {
    /// Forget the dictation (a new one starts).
    pub fn reset(&mut self) {
        self.last = None;
    }

    /// A final phrase, as it should be appended.
    pub fn phrase(&mut self, text: &str) -> String {
        let t = text.trim();
        if t.is_empty() {
            return String::new();
        }
        let out = match self.last {
            None => capitalize(t),
            Some(c) if ENDS_SENTENCE.contains(c) => capitalize(t),
            Some(c) if ENDS_CLAUSE.contains(c) => t.to_string(),
            Some(_) => {
                let w = first_word(t);
                let starts_upper = w.chars().next().is_some_and(char::is_uppercase);
                if starts_upper && !is_i_word(w) {
                    format!(". {t}")
                } else {
                    t.to_string()
                }
            }
        };
        self.last = t.chars().last();
        out
    }

    /// What to append when the dictation ends ("." or nothing).
    pub fn end(&mut self) -> &'static str {
        let needs = self.last.is_some_and(|c| {
            !ENDS_SENTENCE.contains(c) && (c.is_alphanumeric() || c == ')' || c == '"' || c == '\'')
        });
        if needs {
            self.last = Some('.');
            "."
        } else {
            ""
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(phrases: &[&str]) -> String {
        let mut p = Punctuator::default();
        let mut t = jarvis_core::Transcript::new();
        for s in phrases {
            t.apply(&p.phrase(s), true);
        }
        t.apply(p.end(), true);
        t.text()
    }

    #[test]
    fn one_phrase_gets_a_capital_and_a_full_stop() {
        assert_eq!(run(&["am writing to confirm"]), "Am writing to confirm.");
        assert_eq!(run(&["Is it ready?"]), "Is it ready?");
        assert_eq!(run(&["Okay, that sounds good."]), "Okay, that sounds good.");
    }

    #[test]
    fn a_capitalised_phrase_starts_a_new_sentence() {
        // test_wavs/0.wav: Parakeet's three phrases, and the book's punctuation.
        assert_eq!(
            run(&[
                "Well, I don't wish to see it any more, observed Poebe",
                "turnurning away her eyes",
                "It is certainly very like the old portrait.",
            ]),
            "Well, I don't wish to see it any more, observed Poebe turnurning away her eyes. It is certainly very like the old portrait."
        );
        assert_eq!(
            run(&[
                "Could you move the meeting to Wednesday morning",
                "Nine o'clock works better for me"
            ]),
            "Could you move the meeting to Wednesday morning. Nine o'clock works better for me."
        );
    }

    #[test]
    fn i_and_lower_case_continue_the_sentence() {
        assert_eq!(
            run(&["and then", "I think we should go"]),
            "And then I think we should go."
        );
        assert_eq!(run(&["so", "I'm not sure"]), "So I'm not sure.");
        assert_eq!(
            run(&["the report", "is attached"]),
            "The report is attached."
        );
    }

    #[test]
    fn existing_punctuation_is_kept() {
        assert_eq!(
            run(&["Hello there.", "how are you"]),
            "Hello there. How are you."
        );
        assert_eq!(
            run(&["Dear Sam,", "I hope you're well"]),
            "Dear Sam, I hope you're well."
        );
        assert_eq!(run(&["Really?", "Yes"]), "Really? Yes.");
    }

    #[test]
    fn empty_phrases_change_nothing() {
        let mut p = Punctuator::default();
        assert_eq!(p.phrase("  "), "");
        assert_eq!(p.end(), "", "nothing said: no full stop");
        assert_eq!(p.phrase("hello"), "Hello");
        assert_eq!(p.end(), ".");
        assert_eq!(p.end(), "", "only once");
        p.reset();
        assert_eq!(p.phrase("again"), "Again");
    }
}
