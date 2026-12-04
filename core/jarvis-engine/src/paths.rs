use std::path::{Path, PathBuf};

/// Directory name for this platform under `<vendor>/engine/` (matches `scripts/fetch-sherpa.py`).
pub fn platform_dir() -> &'static str {
    if cfg!(all(windows, target_arch = "x86_64")) {
        "windows-x64"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "macos-arm64"
    } else {
        "unsupported"
    }
}

fn vendor_dir() -> PathBuf {
    match std::env::var_os("JARVIS_VENDOR_DIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor"),
    }
}

/// Where the sherpa-onnx libraries are: `$JARVIS_SHERPA_LIB_DIR`, else
/// `<vendor>/engine/<platform>/lib` (`$JARVIS_VENDOR_DIR`, default `<repo>/vendor`).
pub fn default_lib_dir() -> PathBuf {
    match std::env::var_os("JARVIS_SHERPA_LIB_DIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => vendor_dir().join("engine").join(platform_dir()).join("lib"),
    }
}

/// Where the models are: `$JARVIS_MODELS_DIR`, else `<vendor>/models`.
pub fn default_models_dir() -> PathBuf {
    match std::env::var_os("JARVIS_MODELS_DIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => vendor_dir().join("models"),
    }
}

/// File names inside a models directory, as written by `scripts/fetch-models.py`.
pub struct ModelFiles;

impl ModelFiles {
    const PARAKEET: &'static str = "sherpa-onnx-nemo-parakeet_tdt_ctc_110m-en-36000-int8";
    const MOONSHINE: &'static str = "sherpa-onnx-moonshine-base-en-quantized-2026-02-27";

    pub fn vad(models: &Path) -> PathBuf {
        models.join("silero_vad.onnx")
    }

    pub fn parakeet(models: &Path) -> crate::Model {
        crate::Model::Parakeet {
            model: models.join(Self::PARAKEET).join("model.int8.onnx"),
            tokens: models.join(Self::PARAKEET).join("tokens.txt"),
        }
    }

    pub fn moonshine(models: &Path) -> crate::Model {
        crate::Model::Moonshine {
            encoder: models.join(Self::MOONSHINE).join("encoder_model.ort"),
            merged_decoder: models
                .join(Self::MOONSHINE)
                .join("decoder_model_merged.ort"),
            tokens: models.join(Self::MOONSHINE).join("tokens.txt"),
        }
    }

    /// The sample clips shipped inside the Parakeet archive (`0.wav`, `1.wav`).
    pub fn parakeet_test_wav(models: &Path, name: &str) -> PathBuf {
        models.join(Self::PARAKEET).join("test_wavs").join(name)
    }
}
