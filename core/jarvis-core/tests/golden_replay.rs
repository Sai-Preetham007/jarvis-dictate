//! Golden parity: replay the recording of the *unchanged* Jarvis 1.1 Swift code
//! (`tests/golden/`, made by `spikes/golden`) against this Rust port.
//!
//! - `checks_trace_sequential` / `extra_trace_sequential`: every recorded call, in
//!   order, with each stateful instance (Transcript, HotkeyGesture) rebuilt step by
//!   step; every result must equal the Swift result.
//! - `checks_assertion_level`: for each of the 79 assertions, start from fresh
//!   instances and replay only that assertion's linked calls (full instance
//!   history + setup calls + calls inside the condition) from
//!   `checks.coverage.json`; every result must match and the recorded outcome must
//!   be `true`.
//!
//! Floats are compared **exactly** (tolerance table below is all zero). Numbers are
//! parsed from the recorded text (serde_json `arbitrary_precision`), so a Swift
//! `Float` prints and parses back to the identical `f32`.
//!
//! Run with `cargo test --test golden_replay -- --nocapture` to see the summary.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::PathBuf;

use jarvis_core::*;
use serde_json::{json, Value};

/// Allowed absolute difference for floats, per type. All zero: results must be
/// bit-identical (same IEEE 754 operations in the same order as Swift).
const TOLERANCE_F32: f32 = 0.0;
const TOLERANCE_F64: f64 = 0.0;

fn golden(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name)
}

fn load_trace(name: &str) -> Vec<Value> {
    fs::read_to_string(golden(name))
        .unwrap_or_else(|e| panic!("read {name}: {e}"))
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("trace line is JSON"))
        .collect()
}

// ---------------------------------------------------------------- value helpers

fn f32_of(v: &Value) -> f32 {
    v.as_number()
        .expect("number")
        .to_string()
        .parse()
        .expect("f32")
}

fn f64_of(v: &Value) -> f64 {
    v.as_number()
        .expect("number")
        .to_string()
        .parse()
        .expect("f64")
}

fn i64_of(v: &Value) -> i64 {
    v.as_number()
        .expect("number")
        .to_string()
        .parse()
        .expect("integer")
}

fn str_of(v: &Value) -> &str {
    v.as_str().expect("string")
}

fn opt_str(v: &Value) -> Option<&str> {
    if v.is_null() {
        None
    } else {
        Some(str_of(v))
    }
}

fn floats(v: &Value) -> Vec<f32> {
    v.as_array().expect("array").iter().map(f32_of).collect()
}

fn words(v: &Value) -> Vec<TimedWord> {
    v.as_array()
        .expect("array")
        .iter()
        .map(|w| TimedWord::new(str_of(&w["text"]), f64_of(&w["start"]), f64_of(&w["end"])))
        .collect()
}

fn action_name(a: Action) -> &'static str {
    match a {
        Action::None => "none",
        Action::Start => "start",
        Action::Stop => "stop",
        Action::Cancel => "cancel",
    }
}

fn eq_f32(a: f32, b: f32) -> bool {
    a == b || (a - b).abs() <= TOLERANCE_F32
}

fn eq_f64(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= TOLERANCE_F64
}

fn eq_floats(expected: &Value, actual: &[f32]) -> bool {
    let e = floats(expected);
    e.len() == actual.len() && e.iter().zip(actual).all(|(x, y)| eq_f32(*x, *y))
}

fn eq_opt_str(expected: &Value, actual: Option<&str>) -> bool {
    opt_str(expected) == actual
}

// ---------------------------------------------------------------- replay engine

#[derive(Default)]
struct Replay {
    transcripts: HashMap<i64, Transcript>,
    gestures: HashMap<i64, HotkeyGesture>,
}

/// Outcome of replaying one call: Ok, or a description of the mismatch.
type Outcome = Result<(), String>;

fn mismatch(expected: &Value, actual: impl std::fmt::Debug) -> Outcome {
    Err(format!("expected {expected}, got {actual:?}"))
}

impl Replay {
    fn transcript(&mut self, id: i64) -> &mut Transcript {
        self.transcripts
            .get_mut(&id)
            .expect("Transcript instance initialised earlier")
    }

    fn gesture(&mut self, id: i64) -> &mut HotkeyGesture {
        self.gestures
            .get_mut(&id)
            .expect("HotkeyGesture instance initialised earlier")
    }

    fn gesture_step(&mut self, id: i64, expected: &Value, action: Option<Action>) -> Outcome {
        let recording = self.gesture(id).is_recording();
        let ok_action = match action {
            Some(a) => str_of(&expected["action"]) == action_name(a),
            None => expected.get("action").is_none(),
        };
        if ok_action && expected["isRecording"].as_bool() == Some(recording) {
            Ok(())
        } else {
            mismatch(expected, (action.map(action_name), recording))
        }
    }

    /// Execute one recorded call against the Rust port and compare the result.
    fn call(&mut self, e: &Value) -> Outcome {
        let op = str_of(&e["op"]);
        let a = &e["args"];
        let r = &e["result"];
        let inst = e["instance"].as_i64();
        match op {
            "TextDiff.edit" => {
                let got = edit(str_of(&a["from"]), str_of(&a["to"]));
                if i64_of(&r["backspaces"]) == got.backspaces as i64
                    && str_of(&r["insert"]) == got.insert
                {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "Transcript.init" | "Transcript.apply" => {
                let id = inst.expect("instance");
                if op == "Transcript.init" {
                    self.transcripts.insert(id, Transcript::new());
                } else {
                    self.transcript(id)
                        .apply(str_of(&a["segment"]), a["isFinal"].as_bool().expect("bool"));
                }
                let t = self.transcript(id);
                if str_of(&r["finalized"]) == t.finalized()
                    && str_of(&r["volatile"]) == t.volatile()
                {
                    Ok(())
                } else {
                    mismatch(r, (t.finalized().to_string(), t.volatile().to_string()))
                }
            }
            "Transcript.text" | "Transcript.finalized" | "Transcript.volatile" => {
                let t = self.transcript(inst.expect("instance"));
                let got = match op {
                    "Transcript.text" => t.text(),
                    "Transcript.finalized" => t.finalized().to_string(),
                    _ => t.volatile().to_string(),
                };
                if str_of(r) == got {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "HotkeyGesture.init" => {
                let id = inst.expect("instance");
                let g = if a["holdThreshold"].is_null() {
                    HotkeyGesture::default()
                } else {
                    HotkeyGesture::new(f64_of(&a["holdThreshold"]))
                };
                let ok = eq_f64(f64_of(&r["holdThreshold"]), g.hold_threshold)
                    && r["isRecording"].as_bool() == Some(g.is_recording());
                let got = (g.hold_threshold, g.is_recording());
                self.gestures.insert(id, g);
                if ok {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "HotkeyGesture.holdThreshold.get" => {
                let got = self.gesture(inst.expect("instance")).hold_threshold;
                if eq_f64(f64_of(r), got) {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "HotkeyGesture.holdThreshold.set" => {
                self.gesture(inst.expect("instance")).hold_threshold = f64_of(&a["value"]);
                Ok(())
            }
            "HotkeyGesture.isRecording" => {
                let got = self.gesture(inst.expect("instance")).is_recording();
                if r.as_bool() == Some(got) {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "HotkeyGesture.keyDown" | "HotkeyGesture.keyUp" | "HotkeyGesture.otherKeyPressed" => {
                let id = inst.expect("instance");
                let g = self.gesture(id);
                let action = match op {
                    "HotkeyGesture.keyDown" => g.key_down(f64_of(&a["at"])),
                    "HotkeyGesture.keyUp" => g.key_up(f64_of(&a["at"])),
                    _ => g.other_key_pressed(),
                };
                self.gesture_step(id, r, Some(action))
            }
            "HotkeyGesture.reset" => {
                let id = inst.expect("instance");
                self.gesture(id).reset();
                self.gesture_step(id, r, None)
            }
            "WakePhrase.contains" => {
                let got = contains(str_of(&a["text"]));
                if r.as_bool() == Some(got) {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "WakePhrase.count" => {
                let got = count(str_of(&a["text"]));
                if i64_of(r) == got as i64 {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "WakePhrase.textAfterWake" => {
                let text = str_of(&a["text"]);
                let got = if a["occurrence"].is_null() {
                    text_after_wake(text)
                } else {
                    text_after_wake_at(text, i64_of(&a["occurrence"]) as usize)
                };
                if eq_opt_str(r, got.as_deref()) {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "WakePhrase.tail" => {
                let n = if a["words"].is_null() {
                    DEFAULT_TAIL_WORDS
                } else {
                    i64_of(&a["words"]) as usize
                };
                let got = tail(str_of(&a["text"]), n);
                if str_of(r) == got {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "WakePhrase.timeRange" => {
                let window = if a["window"].is_null() {
                    DEFAULT_WINDOW
                } else {
                    f64_of(&a["window"])
                };
                let got = time_range(&words(&a["words"]), window);
                let ok = match got {
                    None => r.is_null(),
                    Some((s, e)) => {
                        !r.is_null()
                            && eq_f64(f64_of(&r["start"]), s)
                            && eq_f64(f64_of(&r["end"]), e)
                    }
                };
                if ok {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "StopPhrase.textBeforeStop" => {
                let got = text_before_stop(str_of(&a["text"]));
                if eq_opt_str(r, got.as_deref()) {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "VoiceMatch.normalized" => {
                let got = normalized(&floats(&a["v"]));
                if eq_floats(r, &got) {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "VoiceMatch.cosine" => {
                let got = cosine(&floats(&a["a"]), &floats(&a["b"]));
                if eq_f32(f32_of(r), got) {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "VoiceMatch.centroid" => {
                let vs: Vec<Vec<f32>> = a["vs"]
                    .as_array()
                    .expect("array")
                    .iter()
                    .map(floats)
                    .collect();
                let got = centroid(&vs);
                if eq_floats(r, &got) {
                    Ok(())
                } else {
                    mismatch(r, got)
                }
            }
            "VoiceMatch.trimSilence" => {
                let pad = if a["pad"].is_null() {
                    DEFAULT_PAD
                } else {
                    f64_of(&a["pad"])
                };
                let got = trim_silence(&floats(&a["s"]), f64_of(&a["sampleRate"]), pad);
                if eq_floats(r, &got) {
                    Ok(())
                } else {
                    Err(format!(
                        "trimSilence: expected {} samples, got {}",
                        floats(r).len(),
                        got.len()
                    ))
                }
            }
            other => Err(format!("unknown op {other}")),
        }
    }
}

struct Summary {
    calls: usize,
    mismatches: Vec<String>,
}

fn replay_sequential(events: &[Value]) -> Summary {
    let mut replay = Replay::default();
    let mut summary = Summary {
        calls: 0,
        mismatches: Vec::new(),
    };
    for e in events.iter().filter(|e| e["kind"] == "call") {
        summary.calls += 1;
        if let Err(why) = replay.call(e) {
            summary.mismatches.push(format!(
                "seq {} {} args {}: {why}",
                e["seq"], e["op"], e["args"]
            ));
        }
    }
    summary
}

fn report(name: &str, s: &Summary) {
    eprintln!(
        "{name}: {} calls replayed, {} mismatches",
        s.calls,
        s.mismatches.len()
    );
    for m in s.mismatches.iter().take(25) {
        eprintln!("  ✘ {m}");
    }
}

#[test]
fn checks_trace_sequential() {
    let events = load_trace("checks.trace.jsonl");
    let s = replay_sequential(&events);
    report("checks.trace.jsonl", &s);
    assert_eq!(s.calls, 103, "recorded calls in the checks trace");
    assert!(s.mismatches.is_empty(), "{} mismatches", s.mismatches.len());
}

#[test]
fn extra_trace_sequential() {
    let events = load_trace("extra.trace.jsonl");
    let s = replay_sequential(&events);
    report("extra.trace.jsonl", &s);
    // 4,643 original extra calls + 239 added after mutation testing (ICU spaces,
    // combining marks next to \b, trimSilence threshold ramps and floor steps).
    assert_eq!(s.calls, 4882, "recorded calls in the extra trace");
    assert!(s.mismatches.is_empty(), "{} mismatches", s.mismatches.len());
}

/// Each assertion on its own: fresh instances, only its linked calls.
#[test]
fn checks_assertion_level() {
    let events = load_trace("checks.trace.jsonl");
    let by_seq: HashMap<i64, &Value> = events.iter().map(|e| (i64_of(&e["seq"]), e)).collect();
    let coverage: Value = serde_json::from_str(
        &fs::read_to_string(golden("checks.coverage.json")).expect("coverage"),
    )
    .expect("json");
    let asserts = coverage["asserts"].as_array().expect("asserts");
    assert_eq!(asserts.len(), 79, "assertion events");
    assert_eq!(i64_of(&coverage["expect_sites"]), 75, "expect call sites");

    let mut failed = Vec::new();
    let mut lines = BTreeSet::new();
    for a in asserts {
        let line = i64_of(&a["line"]);
        lines.insert(line);
        if a["result"] != json!(true) {
            failed.push(format!("line {line}: recorded outcome is not true"));
            continue;
        }
        let seqs: BTreeSet<i64> = ["history", "context", "inner"]
            .iter()
            .flat_map(|k| a[*k].as_array().expect("seq list").iter().map(i64_of))
            .collect();
        if seqs.is_empty() {
            failed.push(format!("line {line}: no linked calls"));
            continue;
        }
        let mut replay = Replay::default();
        for seq in seqs {
            let e = by_seq[&seq];
            if let Err(why) = replay.call(e) {
                failed.push(format!(
                    "line {line} ({}): seq {seq} {}: {why}",
                    a["function"], e["op"]
                ));
            }
        }
    }
    eprintln!(
        "checks.coverage.json: {} assertions on {} expect lines replayed independently, {} failures",
        asserts.len(),
        lines.len(),
        failed.len()
    );
    for f in failed.iter().take(25) {
        eprintln!("  ✘ {f}");
    }
    assert_eq!(lines.len(), 75, "distinct expect lines");
    assert!(
        failed.is_empty(),
        "{} assertion-level failures",
        failed.len()
    );
}
