//! The start and stop sounds: two short, soft tones made here (no sound files), played with
//! `PlaySoundW` from memory.

/// A mono 16-bit PCM WAV of `notes` (frequency in Hz, milliseconds) at `volume` (0..1), each
/// with a short fade in and out so it doesn't click.
pub fn tone_wav(notes: &[(f32, u32)], volume: f32) -> Vec<u8> {
    const RATE: u32 = 22_050;
    let mut pcm: Vec<i16> = Vec::new();
    for &(freq, ms) in notes {
        let n = (RATE * ms / 1000) as usize;
        let fade = (RATE as usize / 200).min(n / 2).max(1); // 5 ms
        for i in 0..n {
            let t = i as f32 / RATE as f32;
            let env = (i.min(n - 1 - i) as f32 / fade as f32).min(1.0);
            let s = (2.0 * std::f32::consts::PI * freq * t).sin() * volume.clamp(0.0, 1.0) * env;
            pcm.push((s * f32::from(i16::MAX)) as i16);
        }
    }
    let data_len = (pcm.len() * 2) as u32;
    let mut w = Vec::with_capacity(44 + data_len as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&RATE.to_le_bytes());
    w.extend_from_slice(&(RATE * 2).to_le_bytes()); // byte rate
    w.extend_from_slice(&2u16.to_le_bytes()); // block align
    w.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    for s in pcm {
        w.extend_from_slice(&s.to_le_bytes());
    }
    w
}

/// Rising: dictation started.
pub fn start_tones() -> Vec<u8> {
    tone_wav(&[(660.0, 60), (880.0, 90)], 0.18)
}

/// Falling: dictation ended.
pub fn stop_tones() -> Vec<u8> {
    tone_wav(&[(880.0, 60), (587.0, 100)], 0.18)
}

#[cfg(windows)]
pub use win::{play_start, play_stop};

#[cfg(windows)]
mod win {
    use std::sync::OnceLock;
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

    // PlaySoundW reads the buffer while it plays asynchronously: it must live for good.
    static START: OnceLock<Vec<u8>> = OnceLock::new();
    static STOP: OnceLock<Vec<u8>> = OnceLock::new();

    fn play(wav: &'static [u8]) {
        // SAFETY: SND_MEMORY reads `wav`, which is 'static.
        unsafe {
            PlaySoundW(
                wav.as_ptr().cast(),
                std::ptr::null_mut(),
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            )
        };
    }

    pub fn play_start() {
        play(START.get_or_init(super::start_tones));
    }

    pub fn play_stop() {
        play(STOP.get_or_init(super::stop_tones));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_and_length() {
        let w = tone_wav(&[(440.0, 100)], 0.5);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..16], b"WAVEfmt ");
        let samples = 22_050 / 10;
        assert_eq!(w.len(), 44 + samples * 2);
        let riff = u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize;
        assert_eq!(riff, w.len() - 8);
    }

    #[test]
    fn tones_are_soft_and_fade_in_and_out() {
        let w = start_tones();
        let pcm: Vec<i16> = w[44..]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak > 1000 && peak <= (0.18 * 32767.0) as u16 + 1, "{peak}");
        assert!(pcm[0].unsigned_abs() < 100 && pcm.last().unwrap().unsigned_abs() < 600);
        assert_ne!(start_tones(), stop_tones());
    }
}
