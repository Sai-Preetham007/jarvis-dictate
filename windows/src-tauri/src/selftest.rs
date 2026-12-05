//! `jarvis-dictate.exe --self-test`: loads the speech engine and models the way the app does,
//! transcribes the short clip shipped with the installer (a synthetic voice saying "Please send
//! the invoice to the accounts team by Friday") and exits 0 if the words come out. The result
//! is in the log, since a release build has no console. Used by CI on the installed app, and
//! useful to check an installation by hand.

use crate::logs::log;
use jarvis_engine::{
    default_lib_dir, default_models_dir, read_wav_16k_mono, transcribe, Engine, ModelFiles,
    OfflineConfig, OfflineRecognizer, Vad, VadConfig,
};
use std::path::PathBuf;

const EXPECTED_WORD: &str = "invoice";

/// The clip the installer puts next to the app.
fn shipped_clip() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("selftest.wav"))
}

fn heard_it(text: &str) -> bool {
    text.to_lowercase().contains(EXPECTED_WORD)
}

fn transcribe_clip(clip: Option<PathBuf>) -> Result<String, String> {
    let clip = clip.or_else(shipped_clip).ok_or("no clip")?;
    let lib_dir = default_lib_dir();
    let models = default_models_dir();
    log(&format!(
        "self-test: engine libraries {}",
        lib_dir.display()
    ));
    log(&format!("self-test: models {}", models.display()));
    let engine = Engine::load(&lib_dir).map_err(|e| e.to_string())?;
    let asr = OfflineRecognizer::new(
        &engine,
        &OfflineConfig {
            model: ModelFiles::parakeet(&models),
            num_threads: 2,
        },
    )
    .map_err(|e| e.to_string())?;
    let mut vad = Vad::new(&engine, &ModelFiles::vad(&models), &VadConfig::default())
        .map_err(|e| e.to_string())?;
    let samples = read_wav_16k_mono(&engine, &clip).map_err(|e| e.to_string())?;
    let t = transcribe(&mut vad, &asr, &samples).map_err(|e| e.to_string())?;
    Ok(t.text)
}

/// The process exit code.
pub fn run(clip: Option<PathBuf>) -> i32 {
    match transcribe_clip(clip) {
        // The clip is a fixed synthetic sentence, not anything the user said.
        Ok(text) if heard_it(&text) => {
            log(&format!("self-test passed: \"{text}\""));
            0
        }
        Ok(text) => {
            log(&format!(
                "self-test FAILED: expected \"{EXPECTED_WORD}\" in \"{text}\""
            ));
            1
        }
        Err(e) => {
            log(&format!("self-test FAILED: {e}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::heard_it;

    #[test]
    fn looks_for_the_expected_word() {
        assert!(heard_it("Please send the Invoice to the accounts team"));
        assert!(!heard_it(""));
        assert!(!heard_it("Please send the in voice"));
    }
}
