use crate::engine::Engine;
use crate::error::{Error, Result};
use crate::ffi;
use crate::SAMPLE_RATE;
use std::ffi::CString;
use std::path::Path;
use std::sync::Arc;

/// Silero VAD settings. The defaults are the benchmarked ones (`bench/configs/silero-vad.json`).
#[derive(Clone, Debug)]
pub struct VadConfig {
    /// Speech probability above which a frame counts as speech.
    pub threshold: f32,
    /// Hang-over: silence this long ends a segment (seconds).
    pub min_silence_duration: f32,
    /// Speech shorter than this is dropped (seconds).
    pub min_speech_duration: f32,
    /// Samples per VAD frame (512 at 16 kHz).
    pub window_size: i32,
    /// A segment is cut at this length (seconds).
    pub max_speech_duration: f32,
    /// Audio buffered inside the detector (seconds).
    pub buffer_seconds: f32,
    pub num_threads: i32,
}

impl Default for VadConfig {
    fn default() -> Self {
        VadConfig {
            threshold: 0.5,
            min_silence_duration: 0.25,
            min_speech_duration: 0.25,
            window_size: 512,
            max_speech_duration: 20.0,
            buffer_seconds: 30.0,
            num_threads: 1,
        }
    }
}

/// One stretch of speech found by the VAD.
#[derive(Clone, Debug)]
pub struct SpeechSegment {
    /// Index of the first sample, in the stream fed to the detector.
    pub start: usize,
    /// 16 kHz mono samples.
    pub samples: Vec<f32>,
}

/// A streaming voice-activity detector. Feed 16 kHz mono f32 audio with
/// [`Vad::accept`], collect finished segments with [`Vad::take_segments`].
pub struct Vad {
    engine: Arc<Engine>,
    ptr: *const ffi::SherpaOnnxVoiceActivityDetector,
}

// SAFETY: the detector is only used through `&mut self`/`&self` on one thread at a
// time; it has no thread affinity. It is deliberately not `Sync`.
unsafe impl Send for Vad {}

impl Vad {
    pub fn new(engine: &Arc<Engine>, model: &Path, config: &VadConfig) -> Result<Vad> {
        if !model.is_file() {
            return Err(Error::Model(format!(
                "VAD model {} not found. Run `python3 -I scripts/fetch-models.py`.",
                model.display()
            )));
        }
        let model_c = path_cstring(model)?;
        let provider = CString::new("cpu").unwrap();
        // SAFETY: the C config structs are plain data; the API requires them zeroed first.
        let mut c: ffi::SherpaOnnxVadModelConfig = unsafe { std::mem::zeroed() };
        c.silero_vad.model = model_c.as_ptr();
        c.silero_vad.threshold = config.threshold;
        c.silero_vad.min_silence_duration = config.min_silence_duration;
        c.silero_vad.min_speech_duration = config.min_speech_duration;
        c.silero_vad.window_size = config.window_size;
        c.silero_vad.max_speech_duration = config.max_speech_duration;
        c.sample_rate = SAMPLE_RATE;
        c.num_threads = config.num_threads;
        c.provider = provider.as_ptr();
        c.debug = 0;
        // SAFETY: `c` and the strings it points to live across the call.
        let ptr = unsafe {
            engine
                .api
                .SherpaOnnxCreateVoiceActivityDetector(&c, config.buffer_seconds)
        };
        if ptr.is_null() {
            return Err(Error::Model(format!(
                "sherpa-onnx could not create the VAD from {}",
                model.display()
            )));
        }
        Ok(Vad {
            engine: Arc::clone(engine),
            ptr,
        })
    }

    /// Feeds audio (any length; 16 kHz mono f32).
    pub fn accept(&mut self, samples: &[f32]) {
        let n = i32::try_from(samples.len()).expect("chunk longer than i32::MAX samples");
        // SAFETY: `ptr` is live; `samples` is valid for `n` floats.
        unsafe {
            self.engine
                .api
                .SherpaOnnxVoiceActivityDetectorAcceptWaveform(self.ptr, samples.as_ptr(), n)
        };
    }

    /// Ends the stream: a segment still in progress is closed and queued.
    pub fn flush(&mut self) {
        // SAFETY: `ptr` is live.
        unsafe {
            self.engine
                .api
                .SherpaOnnxVoiceActivityDetectorFlush(self.ptr)
        };
    }

    /// Returns the segments finished so far, oldest first, and removes them.
    pub fn take_segments(&mut self) -> Vec<SpeechSegment> {
        let api = &self.engine.api;
        let mut out = Vec::new();
        // SAFETY: `ptr` is live; each `Front` result is copied before it is destroyed.
        unsafe {
            while api.SherpaOnnxVoiceActivityDetectorEmpty(self.ptr) == 0 {
                let seg = api.SherpaOnnxVoiceActivityDetectorFront(self.ptr);
                if !seg.is_null() {
                    let s = &*seg;
                    let samples = if s.samples.is_null() || s.n <= 0 {
                        Vec::new()
                    } else {
                        std::slice::from_raw_parts(s.samples, s.n as usize).to_vec()
                    };
                    out.push(SpeechSegment {
                        start: s.start.max(0) as usize,
                        samples,
                    });
                    api.SherpaOnnxDestroySpeechSegment(seg);
                }
                api.SherpaOnnxVoiceActivityDetectorPop(self.ptr);
            }
        }
        out
    }

    /// Whether the detector is inside speech right now (a segment is open and not yet
    /// returned by [`Vad::take_segments`]). Used to find where live-preview audio starts.
    pub fn is_speech_detected(&self) -> bool {
        // SAFETY: `ptr` is live.
        unsafe {
            self.engine
                .api
                .SherpaOnnxVoiceActivityDetectorDetected(self.ptr)
                != 0
        }
    }

    /// Forgets all buffered audio and state.
    pub fn reset(&mut self) {
        // SAFETY: `ptr` is live.
        unsafe {
            self.engine
                .api
                .SherpaOnnxVoiceActivityDetectorReset(self.ptr)
        };
    }
}

impl Drop for Vad {
    fn drop(&mut self) {
        // SAFETY: `ptr` came from Create and is destroyed exactly once.
        unsafe {
            self.engine
                .api
                .SherpaOnnxDestroyVoiceActivityDetector(self.ptr)
        };
    }
}

pub(crate) fn path_cstring(p: &Path) -> Result<CString> {
    let s = p
        .to_str()
        .ok_or_else(|| Error::Model(format!("path is not valid UTF-8: {}", p.display())))?;
    CString::new(s).map_err(|_| Error::Model(format!("path contains a NUL byte: {}", p.display())))
}
