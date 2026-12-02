//! Matching primitives that reproduce ICU / `NSRegularExpression` behaviour for the
//! Jarvis 1.1 wake and stop patterns. Determined from the recorded Swift run
//! (`tests/golden/extra.trace.jsonl`), not just from ICU's documentation:
//!
//! - **`\s`** matches every Unicode White_Space character, including U+000B and
//!   U+0085 (the same set as Rust's `char::is_whitespace`).
//! - **`\b`** differs from the Rust `regex` crate: a position is never a boundary
//!   when the character at it is a combining mark (Grapheme_Extend) or a format
//!   character (Cf, e.g. U+200B); and the character *before* the position is found
//!   by skipping back over such characters. Word characters are
//!   `[\p{Alphabetic}\p{M}\p{Nd}\p{Pc}‌‍]`.
//! - **Case-insensitive** literals compare per character with simple case folding.
//!
//! The Rust `regex` crate can't change how `\b` works, so the two patterns that use
//! `\b` (wake phrase, stop phrase) are matched by hand in `voice::*` with these
//! primitives, keeping the original alternation order and greedy behaviour.

use std::sync::LazyLock;

use regex::Regex;

static WORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\A[\p{Alphabetic}\p{M}\p{Nd}\p{Pc}\x{200C}\x{200D}]\z").expect("word class")
});
static IGNORED_FOR_BOUNDARY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\A[\p{Grapheme_Extend}\p{Cf}]\z").expect("ignored class"));

fn char_in(c: char, re: &Regex) -> bool {
    let mut buf = [0u8; 4];
    re.is_match(c.encode_utf8(&mut buf))
}

fn is_word(c: char) -> bool {
    char_in(c, &WORD)
}

fn ignored(c: char) -> bool {
    char_in(c, &IGNORED_FOR_BOUNDARY)
}

/// ICU `\b` at byte offset `pos` (which must be a char boundary).
pub fn word_boundary(text: &str, pos: usize) -> bool {
    let current_is_word = match text[pos..].chars().next() {
        None => false,
        Some(c) if ignored(c) => return false,
        Some(c) => is_word(c),
    };
    let previous_is_word = text[..pos]
        .chars()
        .rev()
        .find(|&c| !ignored(c))
        .is_some_and(is_word);
    current_is_word != previous_is_word
}

/// ICU `\s`: Unicode White_Space.
pub fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// Simple case folding of one character, for comparing against ASCII lowercase.
fn fold(c: char) -> char {
    match c {
        '\u{017F}' => 's', // LATIN SMALL LETTER LONG S
        '\u{212A}' => 'k', // KELVIN SIGN
        _ => {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(l), None) => l,
                _ => c,
            }
        }
    }
}

/// Case-insensitive literal (`word` is ASCII lowercase) starting at `pos`; returns
/// the byte offset just after it.
pub fn literal(text: &str, pos: usize, word: &str) -> Option<usize> {
    let mut chars = text[pos..].char_indices();
    for w in word.chars() {
        let (_, c) = chars.next()?;
        if fold(c) != w {
            return None;
        }
    }
    Some(chars.next().map_or(text.len(), |(i, _)| pos + i))
}

/// Greedy run of characters satisfying `pred` from `pos`; returns its end.
pub fn run(text: &str, pos: usize, pred: impl Fn(char) -> bool) -> usize {
    text[pos..]
        .char_indices()
        .find(|&(_, c)| !pred(c))
        .map_or(text.len(), |(i, _)| pos + i)
}

/// Byte offsets of every char boundary in `text`, including the end.
pub fn positions(text: &str) -> impl Iterator<Item = usize> + '_ {
    text.char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundaries_ignore_marks_and_format_characters() {
        assert!(word_boundary("hey", 0));
        assert!(
            word_boundary("\u{301}hey", 2),
            "a leading combining mark is skipped"
        );
        assert!(
            !word_boundary("\u{301}hey", 0),
            "never a boundary on a mark"
        );
        assert!(
            !word_boundary("so\u{200B}hey", 5),
            "ZWSP is skipped, so 'o' precedes 'h'"
        );
        assert!(word_boundary("so hey", 3));
        assert!(word_boundary("hey", 3), "end after a word character");
    }

    #[test]
    fn literals_fold_case() {
        assert_eq!(literal("HEY there", 0, "hey"), Some(3));
        assert_eq!(literal("Jarvi\u{017F}", 0, "jarvis"), Some(7));
        assert_eq!(literal("he", 0, "hey"), None);
    }
}
