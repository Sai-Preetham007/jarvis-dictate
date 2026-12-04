use crate::error::Result;
use crate::offline::OfflineRecognizer;
use crate::vad::{SpeechSegment, Vad};
use crate::SAMPLE_RATE;
use std::time::Instant;

/// One recognised stretch of speech.
#[derive(Clone, Debug)]
pub struct SegmentResult {
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub text: String,
    /// Wall time of the recognizer call for this segment.
    pub decode_ms: f64,
}

/// The result of [`transcribe`].
#[derive(Clone, Debug)]
pub struct Transcript {
    pub segments: Vec<SegmentResult>,
    /// Segment texts that are not empty, joined by a single space.
    pub text: String,
}

/// Runs the whole clip through the VAD in 512-sample frames, then decodes each speech
/// segment on its own. The VAD is flushed at the end and left reset, ready for reuse.
pub fn transcribe(
    vad: &mut Vad,
    recognizer: &OfflineRecognizer,
    samples: &[f32],
) -> Result<Transcript> {
    vad.reset();
    let mut segments = Vec::new();
    let decode = |seg: SpeechSegment, out: &mut Vec<SegmentResult>| -> Result<()> {
        let t0 = Instant::now();
        let text = recognizer.decode(&seg.samples)?;
        let decode_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let rate = f64::from(SAMPLE_RATE);
        out.push(SegmentResult {
            start_seconds: seg.start as f64 / rate,
            end_seconds: (seg.start + seg.samples.len()) as f64 / rate,
            text,
            decode_ms,
        });
        Ok(())
    };
    for frame in samples.chunks(512) {
        vad.accept(frame);
        for seg in vad.take_segments() {
            decode(seg, &mut segments)?;
        }
    }
    vad.flush();
    for seg in vad.take_segments() {
        decode(seg, &mut segments)?;
    }
    vad.reset();
    let text = segments
        .iter()
        .map(|s| s.text.as_str())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Ok(Transcript { segments, text })
}
