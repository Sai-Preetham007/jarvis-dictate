//! Port of `StopPhrase.swift`: spoken phrases that end dictation, "Stop Jarvis" and
//! "Thanks Jarvis" ("Thank you Jarvis", "OK stop Jarvis" …). The phrase itself is
//! never typed. In dictation these *finish and keep* the text (Jarvis 1.1).
//!
//! Swift pattern (case-insensitive, ICU):
//! `[\s,]*\b(?:(?:ok(?:ay)?[\s,]+)?stop|thanks|thank\s+you)[\s,.!?]+(?:jarvis|jarvas|jervis|jarvi)\b[\s,.!?]*$`
//!
//! Matched by hand (see `crate::icu`) so `\b` behaves exactly as ICU's does.

use super::NAMES;
use crate::icu::{is_space, literal, positions, run, word_boundary};

fn is_lead(c: char) -> bool {
    is_space(c) || c == ','
}

fn is_sep(c: char) -> bool {
    is_space(c) || ",.!?".contains(c)
}

/// `(?:(?:ok(?:ay)?[\s,]+)?stop|thanks|thank\s+you)` at `pos`: the ends of every way
/// it can match, in ICU's preference order.
fn core_ends(text: &str, pos: usize) -> Vec<usize> {
    let mut ends = Vec::new();
    // Alternative 1: optional "ok"/"okay" + separators, then "stop". The optional
    // group is greedy: tried with it first ("okay" before "ok"), then without.
    if let Some(ok_end) = literal(text, pos, "ok") {
        for with_ay in [true, false] {
            let group_end = if with_ay {
                literal(text, ok_end, "ay")
            } else {
                Some(ok_end)
            };
            if let Some(g) = group_end {
                let sep_end = run(text, g, is_lead);
                if sep_end > g {
                    if let Some(e) = literal(text, sep_end, "stop") {
                        ends.push(e);
                    }
                }
            }
        }
    }
    if let Some(e) = literal(text, pos, "stop") {
        ends.push(e);
    }
    // Alternative 2: "thanks".
    if let Some(e) = literal(text, pos, "thanks") {
        ends.push(e);
    }
    // Alternative 3: "thank" + whitespace + "you".
    if let Some(t) = literal(text, pos, "thank") {
        let sp = run(text, t, is_space);
        if sp > t {
            if let Some(e) = literal(text, sp, "you") {
                ends.push(e);
            }
        }
    }
    ends
}

/// Does the whole pattern match starting exactly at `p`?
fn matches_at(text: &str, p: usize) -> bool {
    let lead_end = run(text, p, is_lead);
    // `[\s,]*` is greedy; backtrack from its longest run down to empty.
    let leads: Vec<usize> = positions(&text[p..lead_end]).map(|i| p + i).collect();
    for &q in leads.iter().rev() {
        if !word_boundary(text, q) {
            continue;
        }
        for core_end in core_ends(text, q) {
            let sep_end = run(text, core_end, is_sep);
            if sep_end == core_end {
                continue; // `[\s,.!?]+` needs at least one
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

/// If `text` ends with a stop phrase, the text before it (the dictation to keep).
pub fn text_before_stop(text: &str) -> Option<String> {
    positions(text)
        .find(|&p| matches_at(text, p))
        .map(|p| text[..p].to_string())
}
