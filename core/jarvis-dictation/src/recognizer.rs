use crate::{Punctuator, Recognizer, Update};
use jarvis_engine::{OfflineRecognizer, Vad};
use std::time::Instant;

/// Live preview: while a speech segment is still open, re-decode its growing audio about
/// every `interval_seconds` and emit it as an interim result, so words appear as you speak
/// and are corrected in place when the segment closes. Costs CPU: see [`RecognizerStats`].
/// Turn it off in paste-when-done mode (nothing is shown until the end) and when the user
/// disables it in Settings.
#[derive(Debug, Clone, Copy)]
pub struct PreviewConfig {
    pub enabled: bool,
    /// Measured in audio seconds fed, so it behaves the same in real time and when a WAV is
    /// fed faster than real time.
    pub interval_seconds: f64,
    /// Speech shorter than this is not previewed.
    pub min_seconds: f64,
    /// Audio from before the VAD's segment start that is given to every decode. Silero
    /// notices speech a little late; without this run-up a leading "s" is clipped and "Stop
    /// Jarvis" can come out as "Jarvis".
    pub lead_in_seconds: f64,
    /// Upper bound on the share of wall-clock time spent on preview decodes. After each
    /// preview the next one waits at least `last decode time / max_cpu_share` seconds of
    /// audio, so on a slow PC or in a long sentence preview updates less often instead of
    /// falling behind (Round 1: re-decoding a 20 s segment every 0.6 s took 70 % of a core on
    /// a Ryzen 5 5500U, with 7 of 16 updates late). A decode with N threads keeps up to N
    /// cores busy, so to cap preview at a share of one core pass `share / N`.
    pub max_cpu_share: f64,
}

impl Default for PreviewConfig {
    fn default() -> Self {
        PreviewConfig {
            enabled: true,
            interval_seconds: 0.6,
            min_seconds: 0.4,
            lead_in_seconds: 0.25,
            max_cpu_share: 0.5,
        }
    }
}

/// Decode work done so far, for measuring what live preview costs.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RecognizerStats {
    pub preview_decodes: u32,
    pub preview_decode_seconds: f64,
    pub final_decodes: u32,
    pub final_decode_seconds: f64,
    pub audio_seconds: f64,
}

const RATE: f64 = 16_000.0;
const FRAME: usize = 512;

/// The real [`Recognizer`]: Silero VAD, then one offline decode per finished speech segment
/// (final), plus optional live preview of the open segment (interim).
pub struct EngineRecognizer {
    vad: Vad,
    asr: OfflineRecognizer,
    preview: PreviewConfig,
    /// Audio since `base` (only what preview and VAD start-up need is kept).
    buf: Vec<f32>,
    base: usize,
    total: usize,
    /// Absolute sample index where the open speech segment began, if one is open.
    open_since: Option<usize>,
    last_preview_total: usize,
    /// Audio samples to wait after the last preview before the next (grows when decodes are slow).
    preview_gap: usize,
    /// An interim result is showing that no final has replaced yet.
    preview_showing: bool,
    stats: RecognizerStats,
    /// Adds sentence punctuation Parakeet leaves out (see [`Punctuator`]).
    punctuator: Option<Punctuator>,
}

impl EngineRecognizer {
    pub fn new(vad: Vad, asr: OfflineRecognizer, preview: PreviewConfig) -> Self {
        EngineRecognizer {
            vad,
            asr,
            preview,
            buf: Vec::new(),
            base: 0,
            total: 0,
            open_since: None,
            last_preview_total: 0,
            preview_gap: 0,
            preview_showing: false,
            stats: RecognizerStats::default(),
            punctuator: Some(Punctuator::default()),
        }
    }

    pub fn stats(&self) -> RecognizerStats {
        self.stats
    }

    /// Sentence punctuation on (the default) or off.
    pub fn set_punctuation(&mut self, on: bool) {
        self.punctuator = on.then(Punctuator::default);
    }

    pub fn set_preview(&mut self, preview: PreviewConfig) {
        self.preview = preview;
    }

    fn decode_final(&mut self, samples: &[f32], out: &mut Vec<Update>) {
        let t = Instant::now();
        let mut text = self.asr.decode(samples).unwrap_or_default();
        if let Some(p) = self.punctuator.as_mut() {
            text = p.phrase(&text);
        }
        self.stats.final_decodes += 1;
        self.stats.final_decode_seconds += t.elapsed().as_secs_f64();
        self.preview_showing = false;
        // Pushed even when empty: it replaces any interim text still on screen.
        out.push(Update {
            text,
            is_final: true,
        });
    }

    fn lead_in(&self) -> usize {
        (self.preview.lead_in_seconds * RATE) as usize
    }

    fn drain_segments(&mut self, out: &mut Vec<Update>) -> bool {
        let segs = self.vad.take_segments();
        let any = !segs.is_empty();
        for seg in segs {
            // Real audio from just before the segment, so a clipped first sound is restored.
            let from = seg.start.saturating_sub(self.lead_in()).max(self.base);
            let mut audio = Vec::with_capacity(seg.start.saturating_sub(from) + seg.samples.len());
            if from < seg.start && seg.start - self.base <= self.buf.len() {
                audio.extend_from_slice(&self.buf[from - self.base..seg.start - self.base]);
            }
            audio.extend_from_slice(&seg.samples);
            self.decode_final(&audio, out);
        }
        any
    }
}

impl Recognizer for EngineRecognizer {
    fn reset(&mut self) {
        self.vad.reset();
        self.buf.clear();
        self.base = 0;
        self.total = 0;
        self.open_since = None;
        self.last_preview_total = 0;
        self.preview_gap = 0;
        self.preview_showing = false;
        if let Some(p) = self.punctuator.as_mut() {
            p.reset();
        }
    }

    fn accept(&mut self, samples: &[f32]) -> Vec<Update> {
        let mut out = Vec::new();
        self.buf.extend_from_slice(samples);
        self.stats.audio_seconds += samples.len() as f64 / RATE;
        for chunk in samples.chunks(FRAME) {
            self.vad.accept(chunk);
            self.total += chunk.len();
            if self.drain_segments(&mut out) {
                self.open_since = None;
            }
            if self.vad.is_speech_detected() {
                // The segment began a little before the detector noticed.
                let start = self
                    .total
                    .saturating_sub(chunk.len() + 4 * FRAME)
                    .max(self.base);
                if self.open_since.is_none() {
                    self.preview_gap = 0; // a new segment starts short and cheap again
                }
                self.open_since.get_or_insert(start);
            } else if self.open_since.take().is_some() && self.preview_showing {
                // Speech ended without producing a segment (too short): clear the guess.
                self.preview_showing = false;
                out.push(Update {
                    text: String::new(),
                    is_final: true,
                });
            }
            if let (true, Some(start)) = (self.preview.enabled, self.open_since) {
                let due = ((self.preview.interval_seconds * RATE) as usize).max(self.preview_gap);
                let long_enough = (self.total - start) as f64 >= self.preview.min_seconds * RATE;
                if long_enough && self.total - self.last_preview_total >= due {
                    self.last_preview_total = self.total;
                    let t = Instant::now();
                    let from = start.saturating_sub(self.lead_in()).max(self.base);
                    let audio = &self.buf[from - self.base..];
                    let text = self.asr.decode(audio).unwrap_or_default();
                    let cost = t.elapsed().as_secs_f64();
                    self.stats.preview_decodes += 1;
                    self.stats.preview_decode_seconds += cost;
                    self.preview_gap = preview_gap(cost, self.preview.max_cpu_share);
                    self.preview_showing = true;
                    out.push(Update {
                        text,
                        is_final: false,
                    });
                }
            }
        }
        // Keep the open segment, or the last second as run-up for the next one.
        let keep_from = self
            .open_since
            .unwrap_or(self.total.saturating_sub(RATE as usize))
            .max(self.base);
        if keep_from - self.base > RATE as usize * 2 {
            self.buf.drain(..keep_from - self.base);
            self.base = keep_from;
        }
        out
    }

    fn finish(&mut self) -> Vec<Update> {
        let mut out = Vec::new();
        self.vad.flush();
        self.drain_segments(&mut out);
        if self.preview_showing {
            self.preview_showing = false;
            out.push(Update {
                text: String::new(),
                is_final: true,
            });
        }
        if let Some(p) = self.punctuator.as_mut() {
            let end = p.end();
            if !end.is_empty() {
                out.push(Update {
                    text: end.to_string(),
                    is_final: true,
                });
            }
            p.reset();
        }
        self.vad.reset();
        self.buf.clear();
        self.base = 0;
        self.total = 0;
        self.open_since = None;
        self.last_preview_total = 0;
        self.preview_gap = 0;
        out
    }
}

/// Audio samples to wait before the next preview, so preview decoding stays under
/// `max_cpu_share` of one core when audio arrives in real time.
fn preview_gap(decode_seconds: f64, max_cpu_share: f64) -> usize {
    if max_cpu_share <= 0.0 || !decode_seconds.is_finite() {
        return 0;
    }
    ((decode_seconds / max_cpu_share).min(3600.0) * RATE) as usize
}

#[cfg(test)]
mod tests {
    use super::preview_gap;

    #[test]
    fn preview_waits_longer_after_slow_decodes() {
        // 0.1 s decode at 50 %: 0.2 s of audio, less than the 0.6 s interval (no change).
        assert_eq!(preview_gap(0.1, 0.5), 3_200);
        // Round 1, 20 s segment on the friend's laptop: 2.4 s decode -> 4.8 s between previews.
        assert_eq!(preview_gap(2.4, 0.5), 76_800);
        assert_eq!(preview_gap(1.0, 0.0), 0, "0 turns the cap off");
        assert_eq!(preview_gap(f64::NAN, 0.5), 0);
    }
}
