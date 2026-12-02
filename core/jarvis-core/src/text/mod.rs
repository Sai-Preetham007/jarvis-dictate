//! Port of `TextDiff.swift` and `Transcript.swift`.

use crate::unicode::{char_eq, graphemes, is_one_of, is_whitespace, trim_leading_whitespace};

/// The keystrokes needed to turn text already typed on screen into new text:
/// press Backspace `backspaces` times, then type `insert`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub backspaces: usize,
    pub insert: String,
}

impl TextEdit {
    pub fn is_empty(&self) -> bool {
        self.backspaces == 0 && self.insert.is_empty()
    }
}

/// Smallest "delete the tail, retype the tail" edit from `old` to `new`.
///
/// Works on characters (grapheme clusters) because one Backspace deletes one
/// user-visible character; characters compare by canonical equivalence, as in Swift.
pub fn edit(old: &str, new: &str) -> TextEdit {
    let o = graphemes(old);
    let n = graphemes(new);
    let mut i = 0;
    while i < o.len() && i < n.len() && char_eq(o[i], n[i]) {
        i += 1;
    }
    TextEdit {
        backspaces: o.len() - i,
        insert: n[i..].concat(),
    }
}

/// Builds the running transcript from streaming recognizer results.
/// Volatile (interim) results replace each other; final results are appended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Transcript {
    finalized: String,
    volatile: String,
}

impl Transcript {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn finalized(&self) -> &str {
        &self.finalized
    }

    pub fn volatile(&self) -> &str {
        &self.volatile
    }

    /// Everything to show right now: locked text followed by the current guess.
    pub fn text(&self) -> String {
        join(&self.finalized, &self.volatile)
    }

    pub fn apply(&mut self, segment: &str, is_final: bool) {
        if is_final {
            self.finalized = join(&self.finalized, segment);
            self.volatile.clear();
        } else {
            self.volatile = segment.to_string();
        }
    }
}

/// Joins two segments with exactly one space between words, and no space before
/// punctuation.
fn join(a: &str, b: &str) -> String {
    let a = trim_leading_whitespace(a);
    if a.is_empty() {
        return trim_leading_whitespace(b).to_string();
    }
    if b.is_empty() {
        return a.to_string();
    }
    let last_a = *graphemes(a).last().expect("a is not empty");
    let first_b = *graphemes(b).first().expect("b is not empty");
    if is_whitespace(last_a) || is_whitespace(first_b) {
        return format!("{a}{b}");
    }
    if is_one_of(first_b, ",.;:!?)'’") {
        return format!("{a}{b}");
    }
    format!("{a} {b}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_equivalence_counts_as_same_character() {
        assert_eq!(
            edit("café", "cafe\u{301}"),
            TextEdit {
                backspaces: 0,
                insert: String::new()
            }
        );
    }

    #[test]
    fn join_does_not_split_a_trailing_combining_space() {
        let mut t = Transcript::new();
        t.apply("Yes", true);
        t.apply(" \u{301}x", true);
        assert_eq!(t.text(), "Yes \u{301}x");
    }
}
