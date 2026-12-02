//! Port of `WakePhrase.swift` (and its `timeRange` extension in `VoiceMatch.swift`):
//! finds the "Hey Jarvis" wake phrase in a running transcript.

use std::sync::LazyLock;

use regex::Regex;

use super::{TimedWord, NAME, NAMES};
use crate::icu::{is_space, literal, positions, run, word_boundary};
use crate::unicode::{
    graphemes, is_letter, is_one_of, is_whitespace, lowercased, split_whitespace, uppercased,
    utf16_len,
};

/// Swift default for `textAfterWake(in:occurrence:)` is 0 (see [`text_after_wake`]).
/// Swift default for `tail(_:words:)`.
pub const DEFAULT_TAIL_WORDS: usize = 2;
/// Swift default for `timeRange(in:window:)`, in seconds.
pub const DEFAULT_WINDOW: f64 = 1.1;

/// Swift `namePattern` (no word boundaries, so the regex crate matches it exactly).
static NAME_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("(?i){NAME}")).expect("name pattern"));

/// "hey jarvis", "Hi, Jarvis!", "okay jarvis" … case- and punctuation-insensitive.
///
/// Swift pattern (ICU): `\b(?:hey|hi|hay|ok|okay)[\s,.!?]+(?:jarvis|jarvas|jervis|jarvi)\b[\s,.!?:;-]*`.
/// Matched by hand (see `crate::icu`) so `\b` behaves exactly as ICU's does. The
/// greedy `[\s,.!?]+` can't usefully backtrack (the name starts with a letter), so
/// only its longest run is tried; the name alternatives are tried in order, which
/// reproduces ICU backtracking from "jarvis" to "jarvi" when `\b` fails.
fn match_at(text: &str, p: usize) -> Option<usize> {
    let is_sep = |c: char| is_space(c) || ",.!?".contains(c);
    let is_trail = |c: char| is_space(c) || ",.!?:;-".contains(c);
    if !word_boundary(text, p) {
        return None;
    }
    for greeting in ["hey", "hi", "hay", "ok", "okay"] {
        let Some(g) = literal(text, p, greeting) else {
            continue;
        };
        let sep_end = run(text, g, is_sep);
        if sep_end == g {
            continue;
        }
        for name in NAMES {
            if let Some(n) = literal(text, sep_end, name) {
                if word_boundary(text, n) {
                    return Some(run(text, n, is_trail));
                }
            }
        }
    }
    None
}

/// All non-overlapping matches, left to right, as `NSRegularExpression.matches`.
fn find_all(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some((start, end)) = positions(text)
        .filter(|&p| p >= from)
        .find_map(|p| match_at(text, p).map(|e| (p, e)))
    {
        found.push((start, end));
        from = end;
    }
    found
}

pub fn contains(text: &str) -> bool {
    positions(text).any(|p| match_at(text, p).is_some())
}

/// How many times the wake phrase appears ("hey Jarvis … hey Jarvis" → 2).
pub fn count(text: &str) -> usize {
    find_all(text).len()
}

/// Text spoken after the first wake phrase (Swift default `occurrence: 0`).
pub fn text_after_wake(text: &str) -> Option<String> {
    text_after_wake_at(text, 0)
}

/// Text spoken after a wake phrase, tidied up to start a sentence. `occurrence`
/// picks which one (0 = the first); if the text now has fewer, the last is used.
/// `None` if there is no wake phrase; `""` if nothing has been said after it yet.
pub fn text_after_wake_at(text: &str, occurrence: usize) -> Option<String> {
    let matches = find_all(text);
    let &(_, end) = matches.get(occurrence).or(matches.last())?;
    let rest = &text[end..];
    let chars = graphemes(rest);
    let skip = chars
        .iter()
        .take_while(|g| is_whitespace(g) || is_one_of(g, ",.!?:;-"))
        .count();
    let Some(first) = chars.get(skip) else {
        return Some(String::new());
    };
    Some(uppercased(first) + &chars[skip + 1..].concat())
}

/// The last `count` words of `text`. Kept between wake-listening segments so a
/// phrase split across two segments ("hey" | "Jarvis") is still caught.
pub fn tail(text: &str, count: usize) -> String {
    let words = split_whitespace(text);
    words[words.len().saturating_sub(count)..].join(" ")
}

/// Where "Hey Jarvis" was spoken, so exactly that audio can be checked against the
/// owner's voiceprint.
///
/// Final results time every word, so the greeting + name are used directly.
/// Interim results come as one run spanning everything heard so far; then the end
/// of the name is placed by its position in the text, measured in **UTF-16 code
/// units** exactly as the Swift original does with `NSString`, and the phrase is
/// taken as the `window` seconds before it.
pub fn time_range(words: &[TimedWord], window: f64) -> Option<(f64, f64)> {
    fn norm(s: &str) -> String {
        graphemes(&lowercased(s))
            .into_iter()
            .filter(|g| is_letter(g))
            .collect()
    }
    let greetings = ["hey", "hi", "hay", "ok", "okay"];
    let is_greeting = |w: &TimedWord| greetings.contains(&norm(&w.text).as_str());

    let j = words.iter().rposition(|w| NAME_PATTERN.is_match(&w.text))?;
    let run = &words[j];
    let is_one_word = split_whitespace(&run.text).len() == 1;

    if !is_one_word {
        let total = utf16_len(&run.text);
        let last = NAME_PATTERN.find_iter(&run.text).last()?;
        if total == 0 {
            return None;
        }
        let fraction = utf16_len(&run.text[..last.end()]) as f64 / total as f64;
        let end = run.start + (run.end - run.start) * fraction;
        return Some((run.start.max(end - window), end));
    }
    if j > 0 && is_greeting(&words[j - 1]) && run.start - words[j - 1].end < 1.0 {
        return Some((words[j - 1].start, run.end));
    }
    // Punctuation runs ("," at 0.96–0.96) may sit between greeting and name.
    if j > 1 && norm(&words[j - 1].text).is_empty() && is_greeting(&words[j - 2]) {
        return Some((words[j - 2].start, run.end));
    }
    Some((0f64.max(run.start - 0.6), run.end))
}
