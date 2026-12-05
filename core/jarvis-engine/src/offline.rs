use crate::engine::{cstr, Engine};
use crate::error::{Error, Result};
use crate::ffi;
use crate::vad::path_cstring;
use crate::SAMPLE_RATE;
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::Arc;

/// Which offline model to load.
#[derive(Clone, Debug)]
pub enum Model {
    /// Parakeet TDT-CTC 110M INT8 (the CTC branch), the default engine (D1).
    Parakeet { model: PathBuf, tokens: PathBuf },
    /// Moonshine v2 Base EN quantized, the low-RAM fallback.
    Moonshine {
        encoder: PathBuf,
        merged_decoder: PathBuf,
        tokens: PathBuf,
    },
}

impl Model {
    /// The files the model needs.
    pub fn files(&self) -> Vec<&PathBuf> {
        match self {
            Model::Parakeet { model, tokens } => vec![model, tokens],
            Model::Moonshine {
                encoder,
                merged_decoder,
                tokens,
            } => vec![encoder, merged_decoder, tokens],
        }
    }

    /// All of its files are there (the installer ships only Parakeet).
    pub fn is_installed(&self) -> bool {
        self.files().iter().all(|f| f.is_file())
    }
}

/// Recognizer settings. Defaults are the benchmarked ones (`bench/configs/*.json`).
#[derive(Clone, Debug)]
pub struct OfflineConfig {
    pub model: Model,
    pub num_threads: i32,
}

/// An offline (non-streaming) recognizer: give it one speech segment, get its text.
pub struct OfflineRecognizer {
    engine: Arc<Engine>,
    ptr: *const ffi::SherpaOnnxOfflineRecognizer,
}

// SAFETY: see `Vad`. Deliberately not `Sync`.
unsafe impl Send for OfflineRecognizer {}

impl OfflineRecognizer {
    pub fn new(engine: &Arc<Engine>, config: &OfflineConfig) -> Result<OfflineRecognizer> {
        let (files, tokens): (Vec<&PathBuf>, &PathBuf) = match &config.model {
            Model::Parakeet { model, tokens } => (vec![model], tokens),
            Model::Moonshine {
                encoder,
                merged_decoder,
                tokens,
            } => (vec![encoder, merged_decoder], tokens),
        };
        for f in files.iter().copied().chain(std::iter::once(tokens)) {
            if !f.is_file() {
                return Err(Error::Model(format!(
                    "model file {} not found. Run `python3 -I scripts/fetch-models.py`.",
                    f.display()
                )));
            }
        }
        let tokens_c = path_cstring(tokens)?;
        let provider = CString::new("cpu").unwrap();
        let method = CString::new("greedy_search").unwrap();
        let unit = CString::new("cjkchar").unwrap();
        let mut keep = Vec::<CString>::new(); // owns the path strings until Create returns

        // SAFETY: the C config structs are plain data; the API requires them zeroed first.
        let mut c: ffi::SherpaOnnxOfflineRecognizerConfig = unsafe { std::mem::zeroed() };
        c.feat_config.sample_rate = SAMPLE_RATE;
        c.feat_config.feature_dim = 80;
        match &config.model {
            Model::Parakeet { model, .. } => {
                keep.push(path_cstring(model)?);
                c.model_config.nemo_ctc.model = keep[0].as_ptr();
            }
            Model::Moonshine {
                encoder,
                merged_decoder,
                ..
            } => {
                keep.push(path_cstring(encoder)?);
                keep.push(path_cstring(merged_decoder)?);
                c.model_config.moonshine.encoder = keep[0].as_ptr();
                c.model_config.moonshine.merged_decoder = keep[1].as_ptr();
            }
        }
        c.model_config.tokens = tokens_c.as_ptr();
        c.model_config.num_threads = config.num_threads;
        c.model_config.provider = provider.as_ptr();
        c.model_config.debug = 0;
        c.model_config.modeling_unit = unit.as_ptr();
        c.decoding_method = method.as_ptr();
        c.max_active_paths = 4;
        c.hotwords_score = 1.5;
        c.blank_penalty = 0.0;

        // SAFETY: `c` and every string it points to live across the call.
        let ptr = unsafe { engine.api.SherpaOnnxCreateOfflineRecognizer(&c) };
        drop(keep);
        if ptr.is_null() {
            return Err(Error::Model(
                "sherpa-onnx could not create the recognizer (see its message above)".into(),
            ));
        }
        Ok(OfflineRecognizer {
            engine: Arc::clone(engine),
            ptr,
        })
    }

    /// Decodes one speech segment (16 kHz mono f32) and returns its text, trimmed.
    pub fn decode(&self, samples: &[f32]) -> Result<String> {
        let n =
            i32::try_from(samples.len()).map_err(|_| Error::Audio("segment too long".into()))?;
        let api = &self.engine.api;
        // SAFETY: `ptr` is live; the stream and result are destroyed before returning,
        // and the text is copied out first.
        unsafe {
            let stream = api.SherpaOnnxCreateOfflineStream(self.ptr);
            if stream.is_null() {
                return Err(Error::Model("sherpa-onnx could not create a stream".into()));
            }
            api.SherpaOnnxAcceptWaveformOffline(stream, SAMPLE_RATE, samples.as_ptr(), n);
            api.SherpaOnnxDecodeOfflineStream(self.ptr, stream);
            let r = api.SherpaOnnxGetOfflineStreamResult(stream);
            let text = if r.is_null() {
                String::new()
            } else {
                cstr((*r).text)
            };
            if !r.is_null() {
                api.SherpaOnnxDestroyOfflineRecognizerResult(r);
            }
            api.SherpaOnnxDestroyOfflineStream(stream);
            Ok(text.trim().to_string())
        }
    }
}

impl Drop for OfflineRecognizer {
    fn drop(&mut self) {
        // SAFETY: `ptr` came from Create and is destroyed exactly once.
        unsafe { self.engine.api.SherpaOnnxDestroyOfflineRecognizer(self.ptr) };
    }
}
