//! Deterministic controller scenarios: fake clock, scripted hotkey input, scripted recognizer,
//! a fake text box. These mirror what `DictationController.swift` does (it has no Mac test of
//! its own; the gesture and stop-phrase rules it relies on are covered in jarvis-core).

use jarvis_dictation::testing::*;
use jarvis_dictation::{
    Controller, Dictation, Effect, InputKind::*, InsertMode, Settings, State, Trigger,
};

type Rig = Dictation<
    WavAudio,
    ScreenSink,
    FakeClock,
    ScriptedEvents,
    ScriptedRecognizer,
    RecordingOverlay,
>;

struct Handles {
    screen: ScreenSink,
    events: ScriptedEvents,
    rec: ScriptedRecognizer,
    overlay: RecordingOverlay,
}

const STEP: f64 = 0.1;

fn rig_with(settings: Settings) -> (Rig, Handles) {
    let clock = FakeClock::default();
    let (screen, events, rec, overlay) = (
        ScreenSink::default(),
        ScriptedEvents::new(&clock),
        ScriptedRecognizer::default(),
        RecordingOverlay::default(),
    );
    // 60 s of silence, 0.1 s per read: the recognizer script decides what was "said".
    let audio = WavAudio::new(vec![0.0; 16_000], STEP, 59.0);
    let d = Dictation::new(
        settings,
        audio,
        screen.clone(),
        clock.clone(),
        events.clone(),
        rec.clone(),
        overlay.clone(),
    );
    (
        d,
        Handles {
            screen,
            events,
            rec,
            overlay,
        },
    )
}

fn rig() -> (Rig, Handles) {
    rig_with(Settings::default())
}

fn paste_settings() -> Settings {
    Settings {
        insert_mode: InsertMode::PasteWhenDone,
        ..Settings::default()
    }
}

#[test]
fn hold_types_live_and_corrects_in_place() {
    let (mut d, h) = rig();
    h.events.at(0.05, HotkeyDown).at(1.55, HotkeyUp);
    h.rec
        .say(0.35, "hello wor", false)
        .say(0.75, "hello world", false)
        .say(1.25, "hello world, how are", false)
        .say(1.45, "Hello world, how are you?", true);
    run_for(&mut d, 3.0, STEP);

    assert_eq!(h.screen.text(), "Hello world, how are you?");
    assert!(!h.screen.over_deleted());
    assert_eq!(d.controller.state(), State::Idle);
    // Growing guesses are only extended, never retyped.
    let log = h.screen.log();
    assert_eq!(
        log[0],
        Typed::Edit {
            backspaces: 0,
            insert: "hello wor".into()
        }
    );
    assert_eq!(
        log[1],
        Typed::Edit {
            backspaces: 0,
            insert: "ld".into()
        }
    );
    assert_eq!(
        log[2],
        Typed::Edit {
            backspaces: 0,
            insert: ", how are".into()
        }
    );
    assert_eq!(
        *h.overlay.states.borrow(),
        [
            State::Starting,
            State::Listening,
            State::Finishing,
            State::Idle
        ]
    );
}

#[test]
fn a_correction_deletes_only_the_part_that_changed() {
    let (mut d, h) = rig();
    h.events.at(0.05, HotkeyDown).at(1.55, HotkeyUp);
    h.rec
        .say(0.35, "I scream", false)
        .say(0.75, "ice cream", true);
    run_for(&mut d, 2.0, STEP);
    assert_eq!(h.screen.text(), "ice cream");
    // "I scream" -> "ice cream": the shared "cream"... only the common prefix is kept (none here).
    assert_eq!(h.screen.backspaces(), "I scream".len());
}

#[test]
fn tap_toggles_on_then_off() {
    let (mut d, h) = rig();
    h.events
        .at(0.05, HotkeyDown)
        .at(0.15, HotkeyUp)
        .at(2.05, HotkeyDown)
        .at(2.15, HotkeyUp);
    h.rec
        .say(0.55, "tap to talk", false)
        .say(1.35, "Tap to talk.", true);
    run_for(&mut d, 1.8, STEP);
    assert_eq!(
        d.controller.state(),
        State::Listening,
        "a tap leaves dictation on"
    );
    assert_eq!(h.screen.text(), "Tap to talk.");
    run_for(&mut d, 0.6, STEP);
    assert_eq!(d.controller.state(), State::Idle, "the second tap stops it");
    assert_eq!(h.screen.text(), "Tap to talk.");
}

#[test]
fn hotkey_used_with_another_key_cancels_and_erases() {
    let (mut d, h) = rig();
    h.events
        .at(0.05, HotkeyDown)
        .at(0.65, OtherKey)
        .at(1.2, HotkeyUp);
    h.rec
        .say(0.35, "hello there", false)
        .say(1.0, "Hello there.", true);
    run_for(&mut d, 2.0, STEP);
    assert_eq!(h.screen.text(), "", "what was typed is erased");
    assert!(!h.screen.over_deleted());
    assert_eq!(d.controller.state(), State::Idle);
    assert!(
        !h.screen.everything_typed().contains("Hello there."),
        "results after the cancel are dropped"
    );
}

#[test]
fn return_ends_the_session_and_nothing_more_is_typed() {
    let (mut d, h) = rig();
    h.events
        .at(0.05, HotkeyDown)
        .at(0.85, Return)
        .at(2.0, HotkeyUp);
    h.rec
        .say(0.35, "send this", false)
        .say(1.05, "send this message", false)
        .on_finish("send this message now", true);
    run_for(&mut d, 3.0, STEP);
    assert_eq!(h.screen.text(), "send this");
    assert_eq!(d.controller.state(), State::Idle);
}

#[test]
fn return_is_ignored_in_paste_mode_and_the_words_are_pasted_at_the_end() {
    let (mut d, h) = rig_with(paste_settings());
    h.events
        .at(0.05, HotkeyDown)
        .at(0.85, Return)
        .at(1.55, HotkeyUp);
    h.rec
        .say(0.35, "send this", false)
        .say(1.05, "Send this message.", true);
    run_for(&mut d, 2.5, STEP);
    assert_eq!(h.screen.log(), [Typed::Paste("Send this message.".into())]);
}

#[test]
fn stop_phrase_is_never_left_in_the_text() {
    let (mut d, h) = rig();
    h.events.at(0.05, HotkeyDown).at(3.0, HotkeyUp); // key is still down when the phrase stops it
    h.rec
        .say(0.35, "buy milk", false)
        .say(0.75, "buy milk stop", false)
        .say(1.15, "buy milk stop Jarvis", false);
    run_for(&mut d, 2.0, STEP);
    assert_eq!(h.screen.text(), "buy milk");
    assert_eq!(d.controller.state(), State::Idle);
    assert!(!h.screen.text().contains("Jarvis"));
    // The guess "stop" was shown for one result, then erased when "Jarvis" completed the phrase.
    assert_eq!(h.screen.backspaces(), " stop".len());
    run_for(&mut d, 2.0, STEP);
    assert_eq!(
        d.controller.state(),
        State::Idle,
        "releasing the key afterwards starts nothing"
    );
}

#[test]
fn thanks_jarvis_with_punctuation_keeps_the_sentence() {
    let (mut d, h) = rig();
    h.events.at(0.05, HotkeyDown);
    h.rec
        .say(0.35, "Buy milk tomorrow.", true)
        .say(0.85, "Thanks, Jarvis.", true);
    run_for(&mut d, 1.5, STEP);
    assert_eq!(h.screen.text(), "Buy milk tomorrow.");
    assert_eq!(d.controller.state(), State::Idle);
}

#[test]
fn stop_inside_a_sentence_does_not_end_the_session() {
    let (mut d, h) = rig();
    h.events.at(0.05, HotkeyDown);
    h.rec
        .say(0.35, "tell him to stop Jarvis from crashing", true);
    run_for(&mut d, 1.0, STEP);
    assert_eq!(d.controller.state(), State::Listening);
    assert_eq!(h.screen.text(), "tell him to stop Jarvis from crashing");
}

#[test]
fn voice_sessions_end_after_the_silence_timeout() {
    let (mut d, h) = rig();
    d.controller.start_voice(0.0);
    d.process();
    h.rec
        .say(0.45, "remind me", false)
        .say(1.05, "remind me to call mom", true);
    run_for(&mut d, 3.9, STEP); // last words at ~1.1 s; 3 s of quiet reaches ~4.1 s
    assert_eq!(d.controller.state(), State::Listening);
    run_for(&mut d, 0.8, STEP);
    assert_eq!(d.controller.state(), State::Idle);
    assert_eq!(h.screen.text(), "remind me to call mom");
}

#[test]
fn hotkey_sessions_never_time_out() {
    let (mut d, h) = rig();
    h.events.at(0.05, HotkeyDown).at(0.15, HotkeyUp); // tap: latched
    h.rec.say(0.45, "hello", true);
    run_for(&mut d, 30.0, STEP);
    assert_eq!(d.controller.state(), State::Listening);
}

#[test]
fn silence_timeout_follows_the_setting() {
    let (mut d, h) = rig_with(Settings {
        silence_seconds: 1.0,
        ..Settings::default()
    });
    d.controller.start_voice(0.0);
    d.process();
    h.rec.say(0.45, "hi", true);
    run_for(&mut d, 2.2, STEP);
    assert_eq!(d.controller.state(), State::Idle);
}

#[test]
fn nothing_said_after_the_wake_phrase_times_out() {
    let (mut d, _h) = rig();
    d.controller.start_voice(0.0);
    d.process();
    run_for(&mut d, 5.8, STEP);
    assert_eq!(d.controller.state(), State::Listening);
    run_for(&mut d, 0.9, STEP);
    assert_eq!(d.controller.state(), State::Idle);
}

#[test]
fn a_tap_during_a_voice_session_ends_it() {
    let (mut d, h) = rig();
    d.controller.start_voice(0.0);
    d.process();
    h.events.at(1.05, HotkeyDown).at(1.15, HotkeyUp);
    h.rec.say(0.45, "dictating by voice", true);
    run_for(&mut d, 2.0, STEP);
    assert_eq!(d.controller.state(), State::Idle);
    assert_eq!(h.screen.text(), "dictating by voice");
}

#[test]
fn paste_mode_types_nothing_until_done() {
    let (mut d, h) = rig_with(paste_settings());
    h.events.at(0.05, HotkeyDown).at(1.55, HotkeyUp);
    h.rec
        .say(0.35, "hello wor", false)
        .say(0.75, "Hello world", true);
    run_for(&mut d, 1.2, STEP);
    assert!(h.screen.log().is_empty(), "nothing typed while speaking");
    run_for(&mut d, 1.5, STEP);
    assert_eq!(h.screen.log(), [Typed::Paste("Hello world".into())]);
}

#[test]
fn paste_mode_with_no_words_pastes_nothing_and_cancel_leaves_the_app_alone() {
    let (mut d, h) = rig_with(paste_settings());
    h.events.at(0.05, HotkeyDown).at(1.0, HotkeyUp);
    run_for(&mut d, 2.0, STEP);
    assert!(h.screen.log().is_empty());

    h.events.at(2.05, HotkeyDown).at(2.35, OtherKey);
    h.rec.say(0.15, "this is dropped", true);
    run_for(&mut d, 1.0, STEP);
    assert!(h.screen.log().is_empty());
    assert_eq!(d.controller.state(), State::Idle);
}

#[test]
fn words_delivered_while_finishing_are_still_typed() {
    let (mut d, h) = rig();
    h.events.at(0.05, HotkeyDown).at(1.05, HotkeyUp);
    h.rec
        .say(0.35, "hello", false)
        .on_finish("hello world", true);
    run_for(&mut d, 2.0, STEP);
    assert_eq!(h.screen.text(), "hello world");
}

#[test]
fn menu_toggle_starts_and_stops() {
    let (mut d, h) = rig();
    h.events.at(0.05, MenuToggle).at(1.5, MenuToggle);
    h.rec.say(0.45, "from the tray", true);
    run_for(&mut d, 1.3, STEP);
    assert_eq!(d.controller.state(), State::Listening);
    run_for(&mut d, 0.5, STEP);
    assert_eq!(d.controller.state(), State::Idle);
    assert_eq!(h.screen.text(), "from the tray");
}

#[test]
fn a_new_session_starts_from_an_empty_transcript() {
    let (mut d, h) = rig();
    h.events
        .at(0.05, HotkeyDown)
        .at(1.05, HotkeyUp)
        .at(2.05, HotkeyDown)
        .at(3.05, HotkeyUp);
    h.rec.say(0.35, "first", true);
    run_for(&mut d, 2.0, STEP);
    assert_eq!(h.screen.text(), "first");
    h.rec.clear().say(0.35, "second", true); // the second session's recognizer timeline restarts at 0
    run_for(&mut d, 2.0, STEP);
    // Each session types only its own words; the first session's text is not retyped or erased.
    assert_eq!(h.screen.text(), "firstsecond");
    assert!(!h.screen.over_deleted());
}

#[test]
fn a_microphone_failure_returns_to_idle_with_a_message() {
    let clock = FakeClock::default();
    let (screen, events, rec, overlay) = (
        ScreenSink::default(),
        ScriptedEvents::new(&clock),
        ScriptedRecognizer::default(),
        RecordingOverlay::default(),
    );
    let audio = FakeAudio::default();
    audio.fail_to_start("Microphone is blocked in Windows settings");
    events.at(0.05, HotkeyDown).at(0.15, HotkeyUp);
    let mut d = Dictation::new(
        Settings::default(),
        audio.clone(),
        screen.clone(),
        clock.clone(),
        events,
        rec,
        overlay.clone(),
    );
    run_for(&mut d, 1.0, STEP);
    assert_eq!(d.controller.state(), State::Idle);
    assert!(overlay
        .statuses
        .borrow()
        .iter()
        .any(|m| m.contains("blocked")));
    assert!(!audio.is_running());
    assert!(screen.log().is_empty());
}

// ---------------------------------------------------------------- sans-IO controller

fn effects(c: &mut Controller) -> Vec<Effect> {
    c.take_effects()
        .into_iter()
        .filter(|e| !matches!(e, Effect::Status(_)))
        .collect()
}

#[test]
fn releasing_before_the_audio_is_ready_stops_as_soon_as_it_is() {
    let mut c = Controller::new(Settings::default());
    c.key_down(0.0);
    assert_eq!(
        effects(&mut c),
        [Effect::StateChanged(State::Starting), Effect::StartAudio]
    );
    c.key_up(0.5); // a hold, released while still starting
    assert_eq!(c.state(), State::Starting);
    assert!(effects(&mut c).is_empty());
    c.audio_started(0.6);
    assert_eq!(
        effects(&mut c),
        [
            Effect::StateChanged(State::Listening),
            Effect::StateChanged(State::Finishing),
            Effect::StopAudio
        ]
    );
    c.finished();
    assert_eq!(c.state(), State::Idle);
}

#[test]
fn cancelling_while_starting_cancels_once_the_audio_is_ready() {
    let mut c = Controller::new(Settings::default());
    c.key_down(0.0);
    c.take_effects();
    c.other_key(0.2);
    assert_eq!(c.state(), State::Starting);
    c.audio_started(0.3);
    let e = effects(&mut c);
    assert!(e.contains(&Effect::CancelAudio));
    c.finished();
    assert_eq!(c.state(), State::Idle);
}

#[test]
fn return_pressed_while_starting_also_freezes_typing() {
    let mut c = Controller::new(Settings::default());
    c.key_down(0.0);
    c.take_effects();
    c.return_pressed();
    c.audio_started(0.2);
    c.result("late words", false, 0.3);
    c.finished();
    assert!(effects(&mut c)
        .iter()
        .all(|e| !matches!(e, Effect::Edit(_) | Effect::Paste(_))));
}

#[test]
fn input_while_idle_or_finishing_is_ignored() {
    let mut c = Controller::new(Settings::default());
    c.result("stray", false, 0.0);
    c.return_pressed();
    c.finished();
    c.audio_started(0.0);
    c.tick(10.0);
    assert!(c.take_effects().is_empty());
    assert_eq!(c.state(), State::Idle);
    assert_eq!(c.output(), "");
    // start_voice only works from idle.
    c.start_voice(0.0);
    c.take_effects();
    c.start_voice(1.0);
    assert!(c.take_effects().is_empty());
    let _ = Trigger::Voice;
}

// ---------------------------------------------------------------- finals-only typing (Round 2)

fn finals_only() -> Settings {
    Settings {
        type_interim: false,
        ..Settings::default()
    }
}

#[test]
fn finals_only_types_each_phrase_once_with_no_backspaces() {
    let (mut d, h) = rig_with(finals_only());
    h.events.at(0.05, HotkeyDown).at(3.05, HotkeyUp);
    h.rec
        .say(0.35, "hello wor", false)
        .say(0.55, "hello world", false)
        .say(0.75, "Hello world.", true)
        .say(1.25, "how are", false)
        .say(1.45, "who are you", false)
        .say(1.65, "How are you?", true)
        .say(2.35, "see you", false)
        .say(2.55, "See you soon.", true);
    run_for(&mut d, 4.0, STEP);

    assert_eq!(h.screen.text(), "Hello world. How are you? See you soon.");
    assert_eq!(
        h.screen.backspaces(),
        0,
        "the app only ever gets appended text"
    );
    assert_eq!(
        h.screen.log(),
        [
            Typed::Edit {
                backspaces: 0,
                insert: "Hello world.".into()
            },
            Typed::Edit {
                backspaces: 0,
                insert: " How are you?".into()
            },
            Typed::Edit {
                backspaces: 0,
                insert: " See you soon.".into()
            },
        ]
    );
}

#[test]
fn finals_only_still_shows_the_guess_in_the_overlay_text() {
    let (mut d, h) = rig_with(finals_only());
    h.events.at(0.05, HotkeyDown);
    h.rec
        .say(0.35, "Buy milk.", true)
        .say(0.75, "and eggs", false);
    run_for(&mut d, 1.0, STEP);
    assert_eq!(d.controller.output(), "Buy milk. and eggs");
    assert_eq!(d.controller.typed_output(), "Buy milk.");
    assert_eq!(h.screen.text(), "Buy milk.");
}

#[test]
fn finals_only_types_the_last_words_when_the_session_ends() {
    let (mut d, h) = rig_with(finals_only());
    h.events.at(0.05, HotkeyDown).at(1.05, HotkeyUp);
    h.rec
        .say(0.35, "remind me", false)
        .on_finish("Remind me to call Sam.", true);
    run_for(&mut d, 2.0, STEP);
    assert_eq!(h.screen.text(), "Remind me to call Sam.");
    assert_eq!(h.screen.backspaces(), 0);
}

#[test]
fn finals_only_stop_phrase_keeps_earlier_phrases_and_types_nothing_of_it() {
    let (mut d, h) = rig_with(finals_only());
    h.events.at(0.05, HotkeyDown);
    h.rec
        .say(0.35, "Buy milk tomorrow.", true)
        .say(0.75, "and stop", false)
        .say(0.95, "and stop Jarvis", false);
    run_for(&mut d, 1.5, STEP);
    assert_eq!(h.screen.text(), "Buy milk tomorrow. and");
    assert_eq!(h.screen.backspaces(), 0);
    assert_eq!(d.controller.state(), State::Idle);
}

#[test]
fn finals_only_cancel_erases_only_what_was_typed() {
    let (mut d, h) = rig_with(finals_only());
    h.events
        .at(0.05, HotkeyDown)
        .at(0.95, OtherKey)
        .at(1.05, HotkeyUp);
    h.rec
        .say(0.35, "Hello there.", true)
        .say(0.65, "general", false);
    run_for(&mut d, 2.0, STEP);
    assert_eq!(h.screen.text(), "");
    assert_eq!(h.screen.backspaces(), "Hello there.".len());
}

#[test]
fn finals_only_return_drops_words_not_yet_final() {
    let (mut d, h) = rig_with(finals_only());
    h.events
        .at(0.05, HotkeyDown)
        .at(0.85, Return)
        .at(2.0, HotkeyUp);
    h.rec
        .say(0.35, "Send this.", true)
        .say(0.65, "and that", false)
        .on_finish("and that too", true);
    run_for(&mut d, 3.0, STEP);
    assert_eq!(h.screen.text(), "Send this.");
}

#[test]
fn finals_only_leaves_paste_mode_unchanged() {
    let (mut d, h) = rig_with(Settings {
        type_interim: false,
        ..paste_settings()
    });
    h.events.at(0.05, HotkeyDown).at(1.55, HotkeyUp);
    h.rec.say(0.35, "Send this.", true).say(1.05, "Now.", true);
    run_for(&mut d, 2.5, STEP);
    assert_eq!(h.screen.log(), [Typed::Paste("Send this. Now.".into())]);
}

#[test]
fn last_result_is_what_the_session_left_in_the_app() {
    let (mut d, h) = rig_with(finals_only());
    h.events.at(0.05, HotkeyDown).at(1.05, HotkeyUp);
    h.rec.say(0.35, "Hello there.", true);
    run_for(&mut d, 2.0, STEP);
    assert_eq!(d.controller.last_result(), "Hello there.");

    let (mut d, h) = rig_with(finals_only());
    h.events
        .at(0.05, HotkeyDown)
        .at(0.95, OtherKey)
        .at(1.05, HotkeyUp);
    h.rec.say(0.35, "Hello there.", true);
    run_for(&mut d, 2.0, STEP);
    assert_eq!(d.controller.last_result(), "", "cancelled: erased");

    let (mut d, h) = rig_with(paste_settings());
    h.events.at(0.05, HotkeyDown).at(1.05, HotkeyUp);
    h.rec.say(0.35, "Send this.", true);
    run_for(&mut d, 2.0, STEP);
    assert_eq!(d.controller.last_result(), "Send this.");
}
