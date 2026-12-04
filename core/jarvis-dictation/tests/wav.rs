//! End-to-end: real speech (WAV files made with `say`) through the real engine (Silero VAD +
//! Parakeet) and the controller, typed into a fake text box. Needs the sherpa-onnx libraries and
//! models (`make fetch-engine`); like the engine tests, a missing file is a failure when
//! `JARVIS_REQUIRE_ENGINE` is set (CI) and a notice otherwise.

use jarvis_core::Transcript;
use jarvis_dictation::testing::*;
use jarvis_dictation::Recognizer;
use jarvis_dictation::{
    Dictation, EngineRecognizer, InputKind::*, InsertMode, NoOverlay, PreviewConfig,
    RecognizerStats, Settings, State,
};
use jarvis_engine::{
    default_lib_dir, default_models_dir, read_wav_16k_mono, Engine, ModelFiles, OfflineConfig,
    OfflineRecognizer, Vad, VadConfig,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const STEP: f64 = 0.1;

fn required() -> bool {
    std::env::var_os("JARVIS_REQUIRE_ENGINE").is_some_and(|v| !v.is_empty())
}

struct Env {
    engine: Arc<Engine>,
    models: PathBuf,
}

fn env() -> Option<Env> {
    let (lib, models) = (default_lib_dir(), default_models_dir());
    for p in [&lib, &models] {
        if !p.exists() {
            let msg = format!("{} missing", p.display());
            assert!(!required(), "{msg} (JARVIS_REQUIRE_ENGINE is set)");
            eprintln!("SKIPPED: {msg}. Run `make fetch-engine`.");
            return None;
        }
    }
    Some(Env {
        engine: Engine::load(&lib).expect("engine loads"),
        models,
    })
}

fn clip(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

impl Env {
    fn samples(&self, path: &Path) -> Vec<f32> {
        // Half a second of quiet first, as when you press the key before you speak.
        let mut s = vec![0.0; 8_000];
        s.extend(read_wav_16k_mono(&self.engine, path).expect("clip reads"));
        s
    }

    fn asr(&self) -> OfflineRecognizer {
        OfflineRecognizer::new(
            &self.engine,
            &OfflineConfig {
                model: ModelFiles::parakeet(&self.models),
                num_threads: 1,
            },
        )
        .unwrap()
    }

    fn vad(&self) -> Vad {
        Vad::new(
            &self.engine,
            &ModelFiles::vad(&self.models),
            &VadConfig::default(),
        )
        .unwrap()
    }

    /// What the dictation should type for `samples`: the final segment texts of the same
    /// recognizer with live preview off (no controller, no clock), joined the way the
    /// controller joins them.
    fn expected(&self, samples: &[f32]) -> String {
        let cfg = PreviewConfig {
            enabled: false,
            ..PreviewConfig::default()
        };
        let mut rec = EngineRecognizer::new(self.vad(), self.asr(), cfg);
        let mut updates = Vec::new();
        for chunk in samples.chunks(1_600) {
            updates.extend(rec.accept(chunk));
        }
        updates.extend(rec.finish());
        let mut tr = Transcript::new();
        for u in updates {
            assert!(u.is_final);
            tr.apply(&u.text, true);
        }
        tr.text()
    }
}

type Wav = Dictation<WavAudio, ScreenSink, FakeClock, ScriptedEvents, EngineRecognizer, NoOverlay>;

struct Run {
    d: Wav,
    screen: ScreenSink,
    events: ScriptedEvents,
    clip_seconds: f64,
}

fn setup(
    env: &Env,
    samples: Vec<f32>,
    trailing_silence: f64,
    settings: Settings,
    preview: PreviewConfig,
) -> Run {
    let clock = FakeClock::default();
    let (screen, events) = (ScreenSink::default(), ScriptedEvents::new(&clock));
    let audio = WavAudio::new(samples, STEP, trailing_silence);
    let clip_seconds = audio.total_seconds() - trailing_silence;
    let rec = EngineRecognizer::new(env.vad(), env.asr(), preview);
    let d = Dictation::new(
        settings,
        audio,
        screen.clone(),
        clock,
        events.clone(),
        rec,
        NoOverlay,
    );
    Run {
        d,
        screen,
        events,
        clip_seconds,
    }
}

fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn sample_clip() -> PathBuf {
    default_models_dir()
        .join("sherpa-onnx-nemo-parakeet_tdt_ctc_110m-en-36000-int8/test_wavs/0.wav")
}

fn stats_of(run: &Run) -> RecognizerStats {
    run.d.recognizer.stats()
}

#[test]
fn hold_types_what_was_said_with_and_without_live_preview() {
    let Some(env) = env() else { return };
    let samples = env.samples(&sample_clip());
    let expected = env.expected(&samples);
    assert!(
        expected.contains("old portrait"),
        "unexpected reference text: {expected}"
    );

    let mut results = Vec::new();
    for preview in [false, true] {
        let cfg = PreviewConfig {
            enabled: preview,
            ..PreviewConfig::default()
        };
        let mut run = setup(&env, samples.clone(), 0.0, Settings::default(), cfg);
        run.events
            .at(0.05, HotkeyDown)
            .at(run.clip_seconds + 0.3, HotkeyUp);
        run_for(&mut run.d, run.clip_seconds + 1.5, STEP);
        assert_eq!(run.d.controller.state(), State::Idle);
        assert_eq!(run.screen.text(), expected, "preview={preview}");
        assert!(!run.screen.over_deleted());
        results.push((run.screen.log().len(), stats_of(&run)));
    }
    let (no_preview, with_preview) = (&results[0], &results[1]);
    assert_eq!(no_preview.1.preview_decodes, 0);
    assert!(
        with_preview.1.preview_decodes >= 3,
        "live preview never ran: {:?}",
        with_preview.1
    );
    assert!(
        with_preview.0 > no_preview.0,
        "preview should add in-place edits"
    );
}

#[test]
fn live_preview_shows_words_before_the_segment_ends() {
    let Some(env) = env() else { return };
    let samples = env.samples(&sample_clip());
    let mut run = setup(
        &env,
        samples,
        0.0,
        Settings::default(),
        PreviewConfig::default(),
    );
    run.events
        .at(0.05, HotkeyDown)
        .at(run.clip_seconds + 0.3, HotkeyUp);
    // 2.5 s in, the first sentence (to ~3.5 s with the lead-in) is still being spoken.
    run_for(&mut run.d, 2.5, STEP);
    assert!(
        run.screen.text().to_lowercase().contains("wish"),
        "nothing typed yet: {:?}",
        run.screen.text()
    );
    assert!(run.d.controller.state() == State::Listening);
}

#[test]
fn tap_to_toggle_dictation() {
    let Some(env) = env() else { return };
    let samples = env.samples(&clip("tests/clips/thanks-jarvis.wav"));
    let reference = env.expected(&samples);
    // Say the sentence and finish by tapping, not by saying the stop phrase: cut the clip before it.
    let cut: Vec<f32> = samples[..(2.1 * 16_000.0) as usize].to_vec();
    let expected = env.expected(&cut);
    assert!(
        norm(&expected).contains("send the report to anna"),
        "reference: {reference} / {expected}"
    );
    let mut run = setup(
        &env,
        cut,
        0.0,
        Settings::default(),
        PreviewConfig::default(),
    );
    run.events
        .at(0.05, HotkeyDown)
        .at(0.15, HotkeyUp)
        .at(run.clip_seconds + 0.5, HotkeyDown)
        .at(run.clip_seconds + 0.6, HotkeyUp);
    run_for(&mut run.d, run.clip_seconds + 0.4, STEP);
    assert_eq!(
        run.d.controller.state(),
        State::Listening,
        "still listening after the first tap"
    );
    run_for(&mut run.d, 1.5, STEP);
    assert_eq!(run.d.controller.state(), State::Idle);
    assert_eq!(run.screen.text(), expected);
}

#[test]
fn stop_jarvis_ends_the_session_and_is_never_typed() {
    let Some(env) = env() else { return };
    let samples = env.samples(&clip("tests/clips/stop-jarvis.wav"));
    let mut run = setup(
        &env,
        samples,
        2.0,
        Settings::default(),
        PreviewConfig::default(),
    );
    run.events.at(0.05, HotkeyDown); // key stays down: only the phrase can end it
    run_for(&mut run.d, run.clip_seconds + 1.5, STEP);
    assert_eq!(
        run.d.controller.state(),
        State::Idle,
        "the stop phrase should have ended it"
    );
    assert_eq!(norm(&run.screen.text()), "remind me to buy milk tomorrow");
    assert!(!run.screen.text().to_lowercase().contains("jarvis"));
    assert!(!run.screen.over_deleted());
}

#[test]
fn thanks_jarvis_keeps_the_sentence_before_it() {
    let Some(env) = env() else { return };
    let samples = env.samples(&clip("tests/clips/thanks-jarvis.wav"));
    let mut run = setup(
        &env,
        samples,
        2.0,
        Settings::default(),
        PreviewConfig::default(),
    );
    run.events.at(0.05, HotkeyDown);
    run_for(&mut run.d, run.clip_seconds + 1.5, STEP);
    assert_eq!(run.d.controller.state(), State::Idle);
    assert_eq!(norm(&run.screen.text()), "please send the report to anna");
}

#[test]
fn return_mid_dictation_freezes_the_text() {
    let Some(env) = env() else { return };
    let samples = env.samples(&sample_clip());
    let mut run = setup(
        &env,
        samples,
        0.0,
        Settings::default(),
        PreviewConfig::default(),
    );
    run.events.at(0.05, HotkeyDown).at(4.2, Return); // after the first sentence, before the last
    run_for(&mut run.d, run.clip_seconds + 1.0, STEP);
    assert_eq!(run.d.controller.state(), State::Idle);
    let typed = run.screen.text().to_lowercase();
    assert!(
        typed.contains("wish to see it"),
        "first sentence missing: {typed}"
    );
    assert!(
        !typed.contains("old portrait"),
        "typed after Return: {typed}"
    );
}

#[test]
fn another_key_while_held_cancels_and_erases() {
    let Some(env) = env() else { return };
    let samples = env.samples(&sample_clip());
    let mut run = setup(
        &env,
        samples,
        0.0,
        Settings::default(),
        PreviewConfig::default(),
    );
    run.events.at(0.05, HotkeyDown).at(3.0, OtherKey);
    run_for(&mut run.d, 5.0, STEP);
    assert!(
        !run.screen.everything_typed().is_empty(),
        "something should have been typed before the cancel"
    );
    assert_eq!(run.screen.text(), "");
    assert!(!run.screen.over_deleted());
    assert_eq!(run.d.controller.state(), State::Idle);
}

#[test]
fn paste_when_done_pastes_once_at_the_end() {
    let Some(env) = env() else { return };
    let samples = env.samples(&sample_clip());
    let expected = env.expected(&samples);
    let settings = Settings {
        insert_mode: InsertMode::PasteWhenDone,
        ..Settings::default()
    };
    let mut run = setup(&env, samples, 0.0, settings, PreviewConfig::default());
    run.events
        .at(0.05, HotkeyDown)
        .at(run.clip_seconds + 0.3, HotkeyUp);
    run_for(&mut run.d, run.clip_seconds + 1.5, STEP);
    assert_eq!(run.screen.log(), [Typed::Paste(expected)]);
}

#[test]
fn a_voice_session_ends_after_the_silence_that_follows_speech() {
    let Some(env) = env() else { return };
    let samples = env.samples(&clip("tests/clips/thanks-jarvis.wav"));
    let cut: Vec<f32> = samples[..(2.1 * 16_000.0) as usize].to_vec();
    let expected = env.expected(&cut);
    let mut run = setup(
        &env,
        cut,
        6.0,
        Settings::default(),
        PreviewConfig::default(),
    );
    run.d.controller.start_voice(0.0);
    run.d.process();
    run_for(&mut run.d, run.clip_seconds + 2.0, STEP);
    assert_eq!(
        run.d.controller.state(),
        State::Listening,
        "3 s of silence have not passed yet"
    );
    run_for(&mut run.d, 2.5, STEP);
    assert_eq!(run.d.controller.state(), State::Idle);
    assert_eq!(run.screen.text(), expected);
}

/// What live preview costs: CPU seconds spent decoding per second of audio, on a 20 s dictation.
#[test]
fn live_preview_cost_is_reported_and_bounded() {
    let Some(env) = env() else { return };
    let mut samples = vec![0.0; 8_000];
    for name in ["19.wav", "05.wav", "09.wav"] {
        samples.extend(
            read_wav_16k_mono(
                &env.engine,
                &clip(&format!("../jarvis-engine/check-clips/{name}")),
            )
            .unwrap(),
        );
        samples.extend(vec![0.0; 6_400]); // a short pause between sentences
    }
    let mut cost = Vec::new();
    for preview in [false, true] {
        let cfg = PreviewConfig {
            enabled: preview,
            ..PreviewConfig::default()
        };
        let mut run = setup(&env, samples.clone(), 0.0, Settings::default(), cfg);
        run.events
            .at(0.05, HotkeyDown)
            .at(run.clip_seconds + 0.3, HotkeyUp);
        run_for(&mut run.d, run.clip_seconds + 1.5, STEP);
        let s = stats_of(&run);
        let decode = s.preview_decode_seconds + s.final_decode_seconds;
        eprintln!(
            "preview={preview}: {:.1} s of audio, {} final decodes {:.2} s, {} preview decodes {:.2} s => {:.1}% of one core when run in real time",
            s.audio_seconds, s.final_decodes, s.final_decode_seconds, s.preview_decodes, s.preview_decode_seconds,
            decode / s.audio_seconds * 100.0
        );
        cost.push(decode / s.audio_seconds);
    }
    assert!(cost[1] > cost[0], "preview should cost something");
    // A generous ceiling that catches a runaway loop, not a benchmark (CI runners are slow and noisy).
    assert!(
        cost[1] < 1.0,
        "live preview needs more than a whole core to keep up: {:.0}%",
        cost[1] * 100.0
    );
}
