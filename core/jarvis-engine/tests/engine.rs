//! Integration tests for jarvis-engine.
//!
//! Tests that need the native libraries and models run when `scripts/fetch-sherpa.py` and
//! `scripts/fetch-models.py` have been run. If they haven't, those tests print a notice and
//! pass, so a plain `cargo test` works on a fresh checkout. When `JARVIS_REQUIRE_ENGINE` is
//! set (CI does this) a missing file or reference is a **failure**, so "passed" can never
//! mean "silently skipped".

use jarvis_engine::{
    default_lib_dir, default_models_dir, read_wav_16k_mono, transcribe, Engine, Error, Model,
    ModelFiles, OfflineConfig, OfflineRecognizer, Vad, VadConfig,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn required() -> bool {
    std::env::var_os("JARVIS_REQUIRE_ENGINE").is_some_and(|v| !v.is_empty())
}

/// `None` (skip) or panic when something the test needs is missing.
fn need(what: &str, path: &Path) -> Option<()> {
    if path.exists() {
        return Some(());
    }
    let msg = format!("{what} missing: {}", path.display());
    if required() {
        panic!("{msg} (JARVIS_REQUIRE_ENGINE is set)");
    }
    eprintln!("SKIPPED: {msg}. Run scripts/fetch-sherpa.py and scripts/fetch-models.py.");
    None
}

fn engine() -> Option<Arc<Engine>> {
    let lib = default_lib_dir();
    need("sherpa-onnx library directory", &lib)?;
    Some(Engine::load(&lib).expect("sherpa-onnx loads"))
}

fn models() -> Option<PathBuf> {
    let dir = default_models_dir();
    need("models directory", &dir)?;
    Some(dir)
}

fn model_for(name: &str, models: &Path) -> Model {
    match name {
        "parakeet" => ModelFiles::parakeet(models),
        "moonshine" => ModelFiles::moonshine(models),
        other => panic!("unknown engine {other}"),
    }
}

fn transcribe_clip(engine: &Arc<Engine>, models: &Path, which: &str, wav: &Path) -> String {
    let samples = read_wav_16k_mono(engine, wav).expect("clip reads");
    let rec = OfflineRecognizer::new(
        engine,
        &OfflineConfig {
            model: model_for(which, models),
            num_threads: 1,
        },
    )
    .expect("recognizer");
    let mut vad = Vad::new(engine, &ModelFiles::vad(models), &VadConfig::default()).expect("vad");
    transcribe(&mut vad, &rec, &samples)
        .expect("transcribes")
        .text
}

#[test]
fn vad_defaults_are_the_benchmarked_ones() {
    let c = VadConfig::default();
    assert_eq!(c.threshold, 0.5);
    assert_eq!(c.min_silence_duration, 0.25); // 250 ms hang-over
    assert_eq!(c.min_speech_duration, 0.25);
    assert_eq!(c.max_speech_duration, 20.0);
    assert_eq!(c.window_size, 512);
    assert_eq!(c.buffer_seconds, 30.0);
    assert_eq!(c.num_threads, 1);
}

#[test]
fn missing_library_directory_says_how_to_fix_it() {
    match Engine::load(Path::new("/definitely/not/here")) {
        Err(Error::Load(m)) => assert!(m.contains("fetch-sherpa.py"), "unhelpful message: {m}"),
        Err(e) => panic!("wrong error: {e}"),
        Ok(_) => panic!("loaded from a directory that does not exist"),
    }
}

#[test]
fn loads_exactly_sherpa_onnx_2_0_3() {
    let Some(e) = engine() else { return };
    assert_eq!(e.version(), "2.0.3");
    assert_eq!(e.git_sha1(), "38016c6e");
}

#[test]
fn transcribes_the_parakeet_sample_clip() {
    let (Some(e), Some(m)) = (engine(), models()) else {
        return;
    };
    let wav = ModelFiles::parakeet_test_wav(&m, "0.wav");
    need("sample clip", &wav).expect("checked above when required");
    let text = transcribe_clip(&e, &m, "parakeet", &wav).to_lowercase();
    // The clip is "…I don't wish to see it anymore… It is certainly very like the old portrait".
    for phrase in ["wish to see it anymore", "very like the old portrait"] {
        assert!(text.contains(phrase), "expected '{phrase}' in: {text}");
    }
}

#[test]
fn silence_gives_no_segments_and_the_vad_can_be_reused() {
    let (Some(e), Some(m)) = (engine(), models()) else {
        return;
    };
    let rec = OfflineRecognizer::new(
        &e,
        &OfflineConfig {
            model: ModelFiles::parakeet(&m),
            num_threads: 1,
        },
    )
    .unwrap();
    let mut vad = Vad::new(&e, &ModelFiles::vad(&m), &VadConfig::default()).unwrap();
    let silence = vec![0.0f32; 16_000 * 2];
    for _ in 0..2 {
        let t = transcribe(&mut vad, &rec, &silence).unwrap();
        assert!(t.segments.is_empty() && t.text.is_empty());
    }
}

#[test]
fn rejects_audio_that_is_not_16k_mono() {
    let Some(e) = engine() else { return };
    let dir = std::env::temp_dir().join(format!("jarvis-engine-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("stereo44k.wav");
    let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes()); // stereo
    b.extend_from_slice(&44_100u32.to_le_bytes());
    b.extend_from_slice(&[0; 8]);
    b.extend_from_slice(b"data\0\0\0\0");
    std::fs::write(&wav, b).unwrap();
    let err = read_wav_16k_mono(&e, &wav).unwrap_err().to_string();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(err.contains("16 kHz mono"), "unexpected error: {err}");
}

/// The Rust engine's text must equal the sherpa-onnx Python wheel's, clip by clip, when
/// both run the same pipeline on this machine. `JARVIS_PARITY_REFERENCE` points at the JSON
/// written by `tools/python_reference.py`.
#[test]
fn text_matches_the_python_wheel() {
    let Some(reference) = std::env::var_os("JARVIS_PARITY_REFERENCE").filter(|v| !v.is_empty())
    else {
        assert!(
            !required(),
            "JARVIS_PARITY_REFERENCE must be set when JARVIS_REQUIRE_ENGINE is"
        );
        eprintln!(
            "SKIPPED: JARVIS_PARITY_REFERENCE not set (run tools/python_reference.py first)."
        );
        return;
    };
    let (Some(e), Some(m)) = (engine(), models()) else {
        return;
    };
    let reference = PathBuf::from(reference);
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&reference).expect("reference file reads"))
            .expect("reference is JSON");
    assert_eq!(
        json["sherpa_onnx_version"], "2.0.3",
        "reference was made with the wrong wheel"
    );
    let which = json["engine"].as_str().expect("engine");
    let clips = json["clips"].as_object().expect("clips");
    assert!(!clips.is_empty(), "reference has no clips");
    let mut mismatches = Vec::new();
    for (wav, expected) in clips {
        let expected = expected.as_str().expect("text");
        let got = transcribe_clip(&e, &m, which, Path::new(wav));
        if got != expected {
            mismatches.push(format!("{wav}\n  python: {expected}\n  rust:   {got}"));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} of {} clips differ:\n{}",
        mismatches.len(),
        clips.len(),
        mismatches.join("\n")
    );
    eprintln!("parity: {} clips identical ({which})", clips.len());
}
