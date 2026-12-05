//! Jarvis speech engine: a safe wrapper over the sherpa-onnx **2.0.3** C API.
//!
//! * [`Engine`]: loads the pinned native libraries at run time (so building needs no
//!   native files) and checks they really are 2.0.3.
//! * [`Vad`]: Silero voice-activity detection (16 kHz mono f32 in, speech segments out).
//! * [`OfflineRecognizer`]: offline ASR (Parakeet TDT-CTC 110M INT8, or Moonshine v2
//!   Base as the low-RAM fallback; decision D1).
//! * [`transcribe`]: the VAD → per-segment decode pipeline used by `jarvis-transcribe`.
//!
//! Parameters match the benchmark configs in `bench/configs/`; see [`VadConfig`] and
//! [`OfflineConfig`]. The native binaries come from `scripts/fetch-sherpa.py` and the
//! models from `scripts/fetch-models.py`.

#[allow(clippy::all)]
mod ffi;

mod engine;
mod error;
mod mem;
mod offline;
mod paths;
mod pipeline;
pub mod report;
mod system;
mod vad;
mod wav;

pub use engine::{Engine, SHERPA_VERSION};
pub use error::{Error, Result};
pub use mem::{peak_working_set_bytes, process_cpu_seconds};
pub use offline::{Model, OfflineConfig, OfflineRecognizer};
pub use paths::{default_lib_dir, default_models_dir, platform_dir, ModelFiles};
pub use pipeline::{transcribe, SegmentResult, Transcript};
pub use system::system_info;
pub use vad::{SpeechSegment, Vad, VadConfig};
pub use wav::read_wav_16k_mono;

/// Sample rate every part of the engine works at.
pub const SAMPLE_RATE: i32 = 16_000;
