//! 1:1 port of `Sources/JarvisCoreChecks/main.swift` (Jarvis 1.1): the same 25 check
//! functions with the same 79 assertions (75 `expect` lines; line 39 runs 5 times).
//!
//! Each `expect(..., line)` names the Swift line it ports. Every function counts the
//! assertions it ran and checks the count against the original, so none can be
//! silently dropped; `assertion_table_totals_79` checks the total.

use jarvis_core::*;

/// Counts and checks assertions, like the Swift harness's `expect`.
struct Checks {
    name: &'static str,
    ran: usize,
}

impl Checks {
    fn new(name: &'static str) -> Self {
        Self { name, ran: 0 }
    }

    #[track_caller]
    fn expect(&mut self, ok: bool, swift_line: u32) {
        self.ran += 1;
        assert!(
            ok,
            "{}: check ported from JarvisCoreChecks/main.swift:{swift_line} failed",
            self.name
        );
    }

    fn done(self, expected: usize) {
        assert_eq!(
            self.ran, expected,
            "{}: ran {} assertions, the Swift original has {expected}",
            self.name, self.ran
        );
    }
}

/// (Swift function, assertions it performs). Sum must be 79.
const TABLE: &[(&str, usize)] = &[
    ("correctsTailOnly", 3),
    ("appendAndClear", 3),
    ("countsGraphemesNotBytes", 1),
    ("replayReproducesTarget", 5),
    ("volatileReplacesFinalAppends", 5),
    ("noSpaceBeforePunctuation", 1),
    ("trimsLeadingSpace", 1),
    ("holdIsPushToTalk", 4),
    ("tapTogglesOnThenOff", 7),
    ("modifierUseCancels", 3),
    ("typingWhileLatchedDoesNotCancel", 2),
    ("resetWhileHeldWaitsForRelease", 3),
    ("findsWakeAndRemainder", 5),
    ("ignoresNonWake", 4),
    ("usesFirstWakeOnly", 1),
    ("countsAndPicksOccurrence", 5),
    ("tailKeepsLastWords", 3),
    ("stripsTrailingStop", 5),
    ("realRecognizerOutput", 2),
    ("onlyAtTheEnd", 3),
    ("perWord", 3),
    ("singleRun", 2),
    ("noName", 2),
    ("cosineAndCentroid", 4),
    ("trimsSilence", 2),
];

fn expected(name: &str) -> usize {
    TABLE
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, c)| *c)
        .expect("in table")
}

#[test]
fn assertion_table_totals_79() {
    assert_eq!(TABLE.len(), 25, "25 check functions");
    assert_eq!(
        TABLE.iter().map(|(_, c)| c).sum::<usize>(),
        79,
        "79 assertions"
    );
}

fn te(backspaces: usize, insert: &str) -> TextEdit {
    TextEdit {
        backspaces,
        insert: insert.to_string(),
    }
}

// ---------------------------------------------------------------- TextDiff

#[test]
fn corrects_tail_only() {
    let mut c = Checks::new("correctsTailOnly");
    c.expect(edit("hello word", "hello world") == te(1, "ld"), 16);
    c.expect(edit("hello world", "hello word") == te(2, "d"), 17);
    c.expect(edit("I scream", "ice cream") == te(8, "ice cream"), 18);
    c.done(expected("correctsTailOnly"));
}

#[test]
fn append_and_clear() {
    let mut c = Checks::new("appendAndClear");
    c.expect(edit("", "hi") == te(0, "hi"), 22);
    c.expect(edit("hi", "") == te(2, ""), 23);
    c.expect(edit("same", "same").is_empty(), 24);
    c.done(expected("appendAndClear"));
}

#[test]
fn counts_graphemes_not_bytes() {
    let mut c = Checks::new("countsGraphemesNotBytes");
    c.expect(edit("café 👍🏽", "café") == te(2, ""), 28);
    c.done(expected("countsGraphemesNotBytes"));
}

#[test]
fn replay_reproduces_target() {
    // Simulate typing a stream of partials and check the screen ends up correct.
    let mut c = Checks::new("replayReproducesTarget");
    let partials = [
        "the",
        "the quick",
        "the quack",
        "the quick brown",
        "The quick brown fox.",
    ];
    let mut screen = String::new();
    for p in partials {
        let e = edit(&screen, p);
        // Swift `screen.removeLast(e.backspaces)` removes characters (graphemes).
        let keep: usize = jarvis_core::unicode::graphemes(&screen)
            .iter()
            .rev()
            .skip(e.backspaces)
            .map(|g| g.len())
            .sum();
        screen.truncate(keep);
        screen += &e.insert;
        c.expect(screen == p, 39);
    }
    c.done(expected("replayReproducesTarget"));
}

// ---------------------------------------------------------------- Transcript

#[test]
fn volatile_replaces_final_appends() {
    let mut c = Checks::new("volatileReplacesFinalAppends");
    let mut t = Transcript::new();
    t.apply("hello", false);
    c.expect(t.text() == "hello", 48);
    t.apply("hello there", false);
    c.expect(t.text() == "hello there", 50);
    t.apply("Hello there.", true);
    c.expect(t.text() == "Hello there.", 52);
    t.apply("how are", false);
    c.expect(t.text() == "Hello there. how are", 54);
    t.apply(" How are you?", true);
    c.expect(t.text() == "Hello there. How are you?", 56);
    c.done(expected("volatileReplacesFinalAppends"));
}

#[test]
fn no_space_before_punctuation() {
    let mut c = Checks::new("noSpaceBeforePunctuation");
    let mut t = Transcript::new();
    t.apply("Yes", true);
    t.apply(", indeed", true);
    c.expect(t.text() == "Yes, indeed", 63);
    c.done(expected("noSpaceBeforePunctuation"));
}

#[test]
fn trims_leading_space() {
    let mut c = Checks::new("trimsLeadingSpace");
    let mut t = Transcript::new();
    t.apply("  Hi", false);
    c.expect(t.text() == "Hi", 69);
    c.done(expected("trimsLeadingSpace"));
}

// ---------------------------------------------------------------- HotkeyGesture

#[test]
fn hold_is_push_to_talk() {
    let mut c = Checks::new("holdIsPushToTalk");
    let mut g = HotkeyGesture::default();
    c.expect(g.key_down(0.0) == Action::Start, 76);
    c.expect(g.is_recording(), 77);
    c.expect(g.key_up(2.0) == Action::Stop, 78);
    c.expect(!g.is_recording(), 79);
    c.done(expected("holdIsPushToTalk"));
}

#[test]
fn tap_toggles_on_then_off() {
    let mut c = Checks::new("tapTogglesOnThenOff");
    let mut g = HotkeyGesture::default();
    c.expect(g.key_down(0.0) == Action::Start, 84);
    c.expect(g.key_up(0.1) == Action::None, 85);
    c.expect(g.is_recording(), 86);
    c.expect(g.key_down(5.0) == Action::Stop, 87);
    c.expect(g.key_up(5.1) == Action::None, 88);
    c.expect(!g.is_recording(), 89);
    c.expect(g.key_down(6.0) == Action::Start, 90); // ready again
    c.done(expected("tapTogglesOnThenOff"));
}

#[test]
fn modifier_use_cancels() {
    let mut c = Checks::new("modifierUseCancels");
    let mut g = HotkeyGesture::default();
    let _ = g.key_down(0.0);
    c.expect(g.other_key_pressed() == Action::Cancel, 96);
    c.expect(g.key_up(0.5) == Action::None, 97);
    c.expect(!g.is_recording(), 98);
    c.done(expected("modifierUseCancels"));
}

#[test]
fn typing_while_latched_does_not_cancel() {
    let mut c = Checks::new("typingWhileLatchedDoesNotCancel");
    let mut g = HotkeyGesture::default();
    let _ = g.key_down(0.0);
    let _ = g.key_up(0.1);
    c.expect(g.other_key_pressed() == Action::None, 105);
    c.expect(g.is_recording(), 106);
    c.done(expected("typingWhileLatchedDoesNotCancel"));
}

#[test]
fn reset_while_held_waits_for_release() {
    let mut c = Checks::new("resetWhileHeldWaitsForRelease");
    let mut g = HotkeyGesture::default();
    let _ = g.key_down(0.0);
    g.reset();
    c.expect(g.key_down(0.5) == Action::None, 113); // repeat while still held
    c.expect(g.key_up(1.0) == Action::None, 114);
    c.expect(g.key_down(2.0) == Action::Start, 115);
    c.done(expected("resetWhileHeldWaitsForRelease"));
}

// ---------------------------------------------------------------- WakePhrase

fn s(v: &str) -> Option<String> {
    Some(v.to_string())
}

#[test]
fn finds_wake_and_remainder() {
    let mut c = Checks::new("findsWakeAndRemainder");
    c.expect(
        text_after_wake("I was just talking about lunch hey Jarvis remind me to buy milk")
            == s("Remind me to buy milk"),
        121,
    );
    c.expect(
        text_after_wake("Hi, Jarvis! how do you do?") == s("How do you do?"),
        122,
    );
    c.expect(
        text_after_wake("OKAY JARVIS, write a note") == s("Write a note"),
        123,
    );
    c.expect(text_after_wake("hey Jarvis") == s(""), 124);
    c.expect(text_after_wake("hey jarvis,") == s(""), 125);
    c.done(expected("findsWakeAndRemainder"));
}

#[test]
fn ignores_non_wake() {
    let mut c = Checks::new("ignoresNonWake");
    c.expect(text_after_wake("I watched a Jarvis movie").is_none(), 129);
    c.expect(text_after_wake("hey there").is_none(), 130);
    c.expect(!contains("they jarvis"), 131); // "hey" must be its own word
    c.expect(contains("so hey jarvis"), 132);
    c.done(expected("ignoresNonWake"));
}

#[test]
fn uses_first_wake_only() {
    // Saying "hey Jarvis" again inside the dictation must not cut it off.
    let mut c = Checks::new("usesFirstWakeOnly");
    c.expect(
        text_after_wake("hey jarvis tell them I said hey Jarvis")
            == s("Tell them I said hey Jarvis"),
        137,
    );
    c.done(expected("usesFirstWakeOnly"));
}

#[test]
fn counts_and_picks_occurrence() {
    // A rejected "hey Jarvis" (someone else) followed by the owner's own.
    let mut c = Checks::new("countsAndPicksOccurrence");
    let heard = "hey Jarvis what's up, hey Jarvis remind me to call mom";
    c.expect(count(heard) == 2, 143);
    c.expect(count("nothing here") == 0, 144);
    c.expect(
        text_after_wake_at(heard, 1) == s("Remind me to call mom"),
        145,
    );
    c.expect(
        text_after_wake_at(heard, 0) == s("What's up, hey Jarvis remind me to call mom"),
        146,
    );
    // The recognizer revised one away: fall back to the last one there is.
    c.expect(
        text_after_wake_at("hey Jarvis note this", 3) == s("Note this"),
        148,
    );
    c.done(expected("countsAndPicksOccurrence"));
}

#[test]
fn tail_keeps_last_words() {
    let mut c = Checks::new("tailKeepsLastWords");
    c.expect(tail("so I said hey", DEFAULT_TAIL_WORDS) == "said hey", 152);
    c.expect(
        contains(&(tail("blah blah hey", DEFAULT_TAIL_WORDS) + " Jarvis open notes")),
        153,
    );
    c.expect(tail("", DEFAULT_TAIL_WORDS).is_empty(), 154);
    c.done(expected("tailKeepsLastWords"));
}

// ---------------------------------------------------------------- StopPhrase

#[test]
fn strips_trailing_stop() {
    let mut c = Checks::new("stripsTrailingStop");
    c.expect(
        text_before_stop("Buy milk tomorrow stop Jarvis") == s("Buy milk tomorrow"),
        160,
    );
    c.expect(
        text_before_stop("Buy milk tomorrow. Thanks, Jarvis.") == s("Buy milk tomorrow."),
        161,
    );
    c.expect(
        text_before_stop("Send it thank you Jarvis") == s("Send it"),
        162,
    );
    c.expect(text_before_stop("okay stop Jarvis") == s(""), 163);
    c.expect(text_before_stop("Stop Jarvis") == s(""), 164);
    c.done(expected("stripsTrailingStop"));
}

#[test]
fn real_recognizer_output() {
    // Exact strings the on-device recognizer produced for spoken test audio.
    let mut c = Checks::new("realRecognizerOutput");
    let run = |heard: &str| text_after_wake(heard).and_then(|t| text_before_stop(&t));
    c.expect(
        run("Hey Jarvis, remind me to call mom tonight. Stop Jarvis.")
            == s("Remind me to call mom tonight."),
        172,
    );
    c.expect(
        run("Hey Jarvis book the meeting room for Friday thanks, Jarvis")
            == s("Book the meeting room for Friday"),
        173,
    );
    c.done(expected("realRecognizerOutput"));
}

#[test]
fn only_at_the_end() {
    // Mid-sentence mentions keep going: only a phrase at the very end stops.
    let mut c = Checks::new("onlyAtTheEnd");
    c.expect(
        text_before_stop("tell him to stop Jarvis from crashing").is_none(),
        178,
    );
    c.expect(text_before_stop("Buy milk tomorrow").is_none(), 179);
    c.expect(text_before_stop("the bus stop Jarvisville").is_none(), 180);
    c.done(expected("onlyAtTheEnd"));
}

// ---------------------------------------------------------------- WakeTiming

fn w(t: &str, a: f64, b: f64) -> TimedWord {
    TimedWord::new(t, a, b)
}

fn near(r: Option<(f64, f64)>, a: f64, b: f64) -> bool {
    r.is_some_and(|(start, end)| (start - a).abs() < 0.01 && (end - b).abs() < 0.01)
}

/// Final results: one run per word (real recognizer output).
#[test]
fn per_word() {
    let mut c = Checks::new("perWord");
    let words = [
        w("So", 0.0, 0.33),
        w("anyway", 0.33, 0.96),
        w(",", 0.96, 0.96),
        w("hey", 0.96, 1.26),
        w("Jarvis", 1.26, 1.92),
        w(",", 1.92, 1.92),
        w("remind", 1.92, 2.46),
    ];
    c.expect(near(time_range(&words, DEFAULT_WINDOW), 0.96, 1.92), 195);
    c.expect(
        near(
            time_range(
                &[w("hey", 0.5, 0.8), w(",", 0.8, 0.8), w("Jarvis", 0.8, 1.3)],
                DEFAULT_WINDOW,
            ),
            0.5,
            1.3,
        ),
        196,
    );
    c.expect(
        near(
            time_range(&[w("Jarvis", 3.0, 3.5)], DEFAULT_WINDOW),
            2.4,
            3.5,
        ),
        197,
    );
    c.done(expected("perWord"));
}

/// Interim results: a single run spanning everything heard so far.
#[test]
fn single_run() {
    let mut c = Checks::new("singleRun");
    c.expect(
        near(
            time_range(&[w("So anyway, hey Jarvis", 0.0, 2.16)], DEFAULT_WINDOW),
            1.06,
            2.16,
        ),
        202,
    );
    // "Jarvis" ends at character 10 of 20 → halfway through the run.
    c.expect(
        near(
            time_range(&[w("hey Jarvis remind me", 0.0, 2.0)], DEFAULT_WINDOW),
            0.0,
            1.0,
        ),
        204,
    );
    c.done(expected("singleRun"));
}

#[test]
fn no_name() {
    let mut c = Checks::new("noName");
    c.expect(
        time_range(&[w("hello there", 0.0, 1.0)], DEFAULT_WINDOW).is_none(),
        208,
    );
    c.expect(time_range(&[], DEFAULT_WINDOW).is_none(), 209);
    c.done(expected("noName"));
}

// ---------------------------------------------------------------- VoiceMatch

#[test]
fn cosine_and_centroid() {
    let mut c = Checks::new("cosineAndCentroid");
    c.expect((cosine(&[1.0, 0.0], &[1.0, 0.0]) - 1.0).abs() < 1e-6, 215);
    c.expect(cosine(&[1.0, 0.0], &[0.0, 1.0]).abs() < 1e-6, 216);
    c.expect(cosine(&[1.0, 0.0], &[1.0, 0.0, 0.0]) == 0.0, 217);
    let v = centroid(&[vec![2.0, 0.0], vec![0.0, 2.0]]);
    c.expect(
        (v[0] - v[1]).abs() < 1e-6 && (v[0] * v[0] + v[1] * v[1] - 1.0).abs() < 1e-5,
        219,
    );
    c.done(expected("cosineAndCentroid"));
}

#[test]
fn trims_silence() {
    let mut c = Checks::new("trimsSilence");
    let rate = 16_000.0;
    let quiet = vec![0.001f32; 8000];
    let loud: Vec<f32> = (0..8000)
        .map(|i| ((i as f64 * 0.3).sin() as f32) * 0.5)
        .collect();
    let input: Vec<f32> = quiet.iter().chain(&loud).chain(&quiet).copied().collect();
    let trimmed = trim_silence(&input, rate, DEFAULT_PAD);
    c.expect(trimmed.len() > 7000 && trimmed.len() < 8000 + 2 * 1300, 227);
    let silence: Vec<f32> = quiet.iter().chain(&quiet).copied().collect();
    c.expect(trim_silence(&silence, rate, DEFAULT_PAD).is_empty(), 228);
    c.done(expected("trimsSilence"));
}
