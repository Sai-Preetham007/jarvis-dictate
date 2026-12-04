use crate::engine::Engine;
use crate::error::{Error, Result};
use crate::vad::path_cstring;
use crate::SAMPLE_RATE;
use std::path::Path;

/// Reads a WAV file with sherpa-onnx's own reader (the same PCM path as the benchmark
/// harness) and requires 16 kHz mono; anything else is rejected, not converted.
pub fn read_wav_16k_mono(engine: &Engine, path: &Path) -> Result<Vec<f32>> {
    let bytes = std::fs::read(path)
        .map_err(|e| Error::Audio(format!("cannot read {}: {e}", path.display())))?;
    let (channels, rate) = wav_format(&bytes)
        .ok_or_else(|| Error::Audio(format!("{} is not a WAV file", path.display())))?;
    if channels != 1 || rate != SAMPLE_RATE as u32 {
        return Err(Error::Audio(format!(
            "{} is {channels} channel(s) at {rate} Hz; the engine needs 16 kHz mono",
            path.display()
        )));
    }
    let c = path_cstring(path).map_err(|e| Error::Audio(e.to_string()))?;
    // SAFETY: `c` is a valid C string; the wave is copied then freed.
    unsafe {
        let w = engine.api.SherpaOnnxReadWave(c.as_ptr());
        if w.is_null() {
            return Err(Error::Audio(format!(
                "sherpa-onnx cannot decode {}",
                path.display()
            )));
        }
        let wave = &*w;
        let samples = if wave.samples.is_null() || wave.num_samples <= 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(wave.samples, wave.num_samples as usize).to_vec()
        };
        engine.api.SherpaOnnxFreeWave(w);
        Ok(samples)
    }
}

/// Channel count and sample rate from the `fmt ` chunk of a RIFF/WAVE file.
fn wav_format(b: &[u8]) -> Option<(u16, u32)> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let mut i = 12;
    while i + 8 <= b.len() {
        let size = u32::from_le_bytes(b[i + 4..i + 8].try_into().ok()?) as usize;
        if &b[i..i + 4] == b"fmt " && i + 8 + 8 <= b.len() {
            let f = &b[i + 8..];
            let channels = u16::from_le_bytes(f[2..4].try_into().ok()?);
            let rate = u32::from_le_bytes(f[4..8].try_into().ok()?);
            return Some((channels, rate));
        }
        i += 8 + size + (size & 1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::wav_format;

    fn header(channels: u16, rate: u32) -> Vec<u8> {
        let mut v = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&channels.to_le_bytes());
        v.extend_from_slice(&rate.to_le_bytes());
        v.extend_from_slice(&[0; 8]);
        v
    }

    #[test]
    fn reads_channels_and_rate() {
        assert_eq!(wav_format(&header(1, 16000)), Some((1, 16000)));
        assert_eq!(wav_format(&header(2, 44100)), Some((2, 44100)));
    }

    #[test]
    fn rejects_non_wav() {
        assert_eq!(wav_format(b"not a wav file at all"), None);
    }
}
