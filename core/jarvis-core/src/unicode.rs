//! Swift `String` / `Character` semantics, reproduced in Rust.

use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

/// The string's characters, as Swift sees them: extended grapheme clusters.
pub fn graphemes(s: &str) -> Vec<&str> {
    s.graphemes(true).collect()
}

/// Swift `Character ==`: canonical equivalence (`"é" == "e\u{301}"`).
pub fn char_eq(a: &str, b: &str) -> bool {
    a == b || a.nfc().eq(b.nfc())
}

/// Swift `Character.isWhitespace`: the cluster's first scalar has White_Space.
pub fn is_whitespace(g: &str) -> bool {
    g.chars().next().is_some_and(char::is_whitespace)
}

/// Swift `Character.isLetter`: the cluster's first scalar is Alphabetic.
pub fn is_letter(g: &str) -> bool {
    g.chars().next().is_some_and(char::is_alphabetic)
}

/// Swift `set.contains(character)` for a set of single characters.
pub fn is_one_of(g: &str, set: &str) -> bool {
    set.chars().any(|c| {
        let mut buf = [0u8; 4];
        char_eq(g, c.encode_utf8(&mut buf))
    })
}

/// Swift `String.drop(while: { $0.isWhitespace })`.
pub fn trim_leading_whitespace(s: &str) -> &str {
    let mut offset = 0;
    for g in s.graphemes(true) {
        if !is_whitespace(g) {
            break;
        }
        offset += g.len();
    }
    &s[offset..]
}

/// Swift `text.split(whereSeparator: \.isWhitespace)` (empty pieces omitted).
pub fn split_whitespace(s: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for g in s.graphemes(true) {
        if is_whitespace(g) {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
        } else {
            current.push_str(g);
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// Swift `String.lowercased()`: each scalar's full lowercase mapping, without the
/// context rules Rust's `str::to_lowercase` adds (Greek final sigma).
pub fn lowercased(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

/// Swift `String.uppercased()`: each scalar's full uppercase mapping ("ß" → "SS").
pub fn uppercased(s: &str) -> String {
    s.chars().flat_map(char::to_uppercase).collect()
}

/// `NSString.length` / NSRange units: UTF-16 code units.
pub fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swift_character_rules() {
        assert_eq!(graphemes("café 👍🏽").len(), 6);
        assert!(char_eq("é", "e\u{301}"));
        assert!(is_whitespace("\t"));
        assert!(is_whitespace(" \u{301}"), "first scalar decides");
        assert!(!is_letter("👍"));
        assert_eq!(trim_leading_whitespace("  \tHi"), "Hi");
        assert_eq!(
            split_whitespace(" so  I said hey "),
            vec!["so", "I", "said", "hey"]
        );
        assert_eq!(uppercased("ß"), "SS");
        assert_eq!(lowercased("ΑΣ"), "ασ");
        assert_eq!(utf16_len("𝒜"), 2);
    }
}
