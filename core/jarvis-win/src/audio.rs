//! Microphone capture: the default input device through `cpal` (WASAPI shared mode),
//! converted to the 16 kHz mono f32 the speech engine takes.
//!
//! The conversion is pure ([`downmix`], [`Resampler`]) and tested everywhere. [`CpalAudio`]
//! (Windows) is the [`jarvis_dictation::AudioSource`]: it checks the microphone privacy
//! switches before opening the device, reopens the stream when the device is unplugged, and
//! follows a change of the default microphone.

/// The engine's sample rate.
pub const TARGET_RATE: u32 = 16_000;

/// Averages interleaved channels into mono, appending to `out`.
pub fn downmix(interleaved: &[f32], channels: usize, out: &mut Vec<f32>) {
    if channels <= 1 {
        out.extend_from_slice(interleaved);
        return;
    }
    let scale = 1.0 / channels as f32;
    out.extend(
        interleaved
            .chunks_exact(channels)
            .map(|frame| frame.iter().sum::<f32>() * scale),
    );
}

/// Streaming sample-rate converter to 16 kHz: a windowed-sinc low-pass at the input rate
/// (so nothing above 8 kHz folds back into the speech band), then linear interpolation.
/// Works for any input rate (48 and 44.1 kHz are usual); 16 kHz passes through untouched.
#[derive(Debug, Clone)]
pub struct Resampler {
    /// Input samples per output sample.
    step: f64,
    taps: Vec<f32>,
    /// The last `taps.len() - 1` raw input samples.
    history: Vec<f32>,
    /// Filtered samples not yet fully used.
    filtered: Vec<f32>,
    /// Position of the next output sample in `filtered`.
    pos: f64,
}

impl Resampler {
    pub fn new(input_rate: u32) -> Self {
        let step = f64::from(input_rate.max(1)) / f64::from(TARGET_RATE);
        let taps = if input_rate == TARGET_RATE {
            Vec::new()
        } else {
            lowpass(input_rate)
        };
        let history = vec![0.0; taps.len().saturating_sub(1)];
        Resampler {
            step,
            taps,
            history,
            filtered: Vec::new(),
            pos: 0.0,
        }
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.taps.is_empty() {
            out.extend_from_slice(input);
            return;
        }
        let n = self.taps.len();
        self.history.extend_from_slice(input);
        for i in 0..input.len() {
            let window = &self.history[i..i + n];
            let y: f32 = window
                .iter()
                .zip(self.taps.iter().rev())
                .map(|(x, t)| x * t)
                .sum();
            self.filtered.push(y);
        }
        self.history.drain(..input.len());

        while self.pos + 1.0 < self.filtered.len() as f64 {
            let i = self.pos.floor() as usize;
            let frac = (self.pos - i as f64) as f32;
            out.push(self.filtered[i] * (1.0 - frac) + self.filtered[i + 1] * frac);
            self.pos += self.step;
        }
        let used = (self.pos.floor() as usize).min(self.filtered.len());
        self.filtered.drain(..used);
        self.pos -= used as f64;
    }
}

/// Blackman-windowed sinc, cutoff 6.8 kHz (85 % of Nyquist at 16 kHz), unity gain at DC.
/// About 32 taps per output sample, so 97 at 48 kHz.
fn lowpass(input_rate: u32) -> Vec<f32> {
    let ratio = f64::from(input_rate) / f64::from(TARGET_RATE);
    let n = ((32.0 * ratio).ceil() as usize) | 1;
    let fc = 0.85 * f64::from(TARGET_RATE) / 2.0 / f64::from(input_rate);
    let m = (n - 1) as f64;
    let mut taps: Vec<f64> = (0..n)
        .map(|i| {
            let x = i as f64 - m / 2.0;
            let sinc = if x == 0.0 {
                2.0 * fc
            } else {
                (2.0 * std::f64::consts::PI * fc * x).sin() / (std::f64::consts::PI * x)
            };
            let w = 0.42 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / m).cos()
                + 0.08 * (4.0 * std::f64::consts::PI * i as f64 / m).cos();
            sinc * w
        })
        .collect();
    let sum: f64 = taps.iter().sum();
    for t in &mut taps {
        *t /= sum;
    }
    taps.into_iter().map(|t| t as f32).collect()
}

/// The overlay messages for audio failures.
pub mod messages {
    pub const NO_MICROPHONE: &str =
        "No microphone found. Plug one in, or pick one in Windows Settings → System → Sound.";
    pub const UNPLUGGED: &str = "The microphone was disconnected. Plug it back in to continue.";
}

#[cfg(windows)]
pub use win::{default_input_name, input_device_names, CpalAudio};

#[cfg(windows)]
mod win {
    use super::{downmix, messages, Resampler};
    use crate::mic_privacy;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{DeviceId, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
    use jarvis_dictation::AudioSource;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// How often to look for a new default microphone, or retry a lost one.
    const DEVICE_CHECK: Duration = Duration::from_secs(2);

    #[derive(Default)]
    struct Shared {
        samples: Mutex<Vec<f32>>,
        /// The stream reported the device gone or invalid.
        lost: AtomicBool,
    }

    /// The name of the default microphone, or `None` if there is none.
    pub fn default_input_name() -> Option<String> {
        let device = cpal::default_host().default_input_device()?;
        device.description().ok().map(|d| d.name().to_string())
    }

    /// The names of all microphones (for diagnostics).
    pub fn input_device_names() -> Vec<String> {
        let Ok(devices) = cpal::default_host().input_devices() else {
            return Vec::new();
        };
        devices
            .filter_map(|d| d.description().ok().map(|d| d.name().to_string()))
            .collect()
    }

    /// The Windows [`AudioSource`]. Drain [`CpalAudio::take_problems`] for the overlay.
    pub struct CpalAudio {
        stream: Option<Stream>,
        shared: Arc<Shared>,
        device_id: Option<DeviceId>,
        device_name: String,
        running: bool,
        last_check: Instant,
        problems: Vec<String>,
    }

    impl Default for CpalAudio {
        fn default() -> Self {
            Self::new()
        }
    }

    impl CpalAudio {
        pub fn new() -> Self {
            CpalAudio {
                stream: None,
                shared: Arc::new(Shared::default()),
                device_id: None,
                device_name: String::new(),
                running: false,
                last_check: Instant::now(),
                problems: Vec::new(),
            }
        }

        /// The microphone in use, for the overlay and logs.
        pub fn device_name(&self) -> &str {
            &self.device_name
        }

        pub fn take_problems(&mut self) -> Vec<String> {
            std::mem::take(&mut self.problems)
        }

        fn open(&mut self) -> Result<(), String> {
            self.stream = None;
            self.shared = Arc::new(Shared::default());
            let host = cpal::default_host();
            let device = host
                .default_input_device()
                .ok_or_else(|| messages::NO_MICROPHONE.to_string())?;
            let config = device
                .default_input_config()
                .map_err(|e| format!("Couldn't use the microphone: {e}"))?;
            let format = config.sample_format();
            let config: StreamConfig = config.into();
            let shared = Arc::clone(&self.shared);
            let stream = match format {
                SampleFormat::F32 => build::<f32>(&device, &config, shared),
                SampleFormat::I16 => build::<i16>(&device, &config, shared),
                SampleFormat::I32 => build::<i32>(&device, &config, shared),
                SampleFormat::U16 => build::<u16>(&device, &config, shared),
                SampleFormat::U8 => build::<u8>(&device, &config, shared),
                SampleFormat::F64 => build::<f64>(&device, &config, shared),
                other => Err(format!("Unsupported microphone sample format: {other}")),
            }?;
            stream
                .play()
                .map_err(|e| format!("Couldn't start the microphone: {e}"))?;
            self.device_id = device.id().ok();
            self.device_name = device
                .description()
                .map(|d| d.name().to_string())
                .unwrap_or_default();
            self.stream = Some(stream);
            Ok(())
        }

        /// Reopens the stream if the device was lost or the default microphone changed.
        fn check_device(&mut self) {
            if self.last_check.elapsed() < DEVICE_CHECK {
                return;
            }
            self.last_check = Instant::now();
            let lost = self.shared.lost.load(Ordering::Relaxed) || self.stream.is_none();
            let current = cpal::default_host()
                .default_input_device()
                .and_then(|d| d.id().ok());
            let changed = current.is_some() && current != self.device_id;
            if !lost && !changed {
                return;
            }
            let had_stream = self.stream.is_some();
            match self.open() {
                Ok(()) => {
                    if lost || changed {
                        self.problems
                            .push(format!("Using the microphone \"{}\".", self.device_name));
                    }
                }
                Err(e) => {
                    self.stream = None;
                    if had_stream {
                        self.problems.push(messages::UNPLUGGED.to_string());
                    }
                    let _ = e;
                }
            }
        }
    }

    fn build<T>(
        device: &cpal::Device,
        config: &StreamConfig,
        shared: Arc<Shared>,
    ) -> Result<Stream, String>
    where
        T: SizedSample,
        f32: FromSample<T>,
    {
        let channels = usize::from(config.channels.max(1));
        let mut resampler = Resampler::new(config.sample_rate);
        let mut mono = Vec::new();
        let mut converted = Vec::new();
        let mut out = Vec::new();
        let on_error = {
            let shared = Arc::clone(&shared);
            move |e: cpal::StreamError| {
                if matches!(
                    e,
                    cpal::StreamError::DeviceNotAvailable | cpal::StreamError::StreamInvalidated
                ) {
                    shared.lost.store(true, Ordering::Relaxed);
                }
            }
        };
        device
            .build_input_stream(
                config,
                move |data: &[T], _| {
                    converted.clear();
                    converted.extend(data.iter().map(|&s| f32::from_sample_(s)));
                    mono.clear();
                    downmix(&converted, channels, &mut mono);
                    out.clear();
                    resampler.process(&mono, &mut out);
                    if let Ok(mut s) = shared.samples.lock() {
                        s.extend_from_slice(&out);
                    }
                },
                on_error,
                None,
            )
            .map_err(|e| format!("Couldn't open the microphone: {e}"))
    }

    impl AudioSource for CpalAudio {
        fn start(&mut self) -> Result<(), String> {
            let access = mic_privacy::check();
            if access.is_blocked() {
                return Err(access.message().to_string());
            }
            self.open()?;
            self.running = true;
            self.last_check = Instant::now();
            Ok(())
        }

        fn stop(&mut self) {
            self.stream = None;
            self.running = false;
        }

        fn read(&mut self) -> Vec<f32> {
            if !self.running {
                return Vec::new();
            }
            let samples = match self.shared.samples.lock() {
                Ok(mut s) => std::mem::take(&mut *s),
                Err(_) => Vec::new(),
            };
            self.check_device();
            samples
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(freq: f64, rate: u32, seconds: f64) -> Vec<f32> {
        let n = (f64::from(rate) * seconds) as usize;
        (0..n)
            .map(|i| {
                (2.0 * std::f64::consts::PI * freq * i as f64 / f64::from(rate)).sin() as f32 * 0.5
            })
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// Feeds in uneven chunks, as an audio callback does.
    fn run(r: &mut Resampler, input: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        let mut i = 0;
        let sizes = [480, 441, 1, 1024, 7, 960];
        let mut k = 0;
        while i < input.len() {
            let n = sizes[k % sizes.len()].min(input.len() - i);
            r.process(&input[i..i + n], &mut out);
            i += n;
            k += 1;
        }
        out
    }

    #[test]
    fn downmix_averages_channels() {
        let mut out = Vec::new();
        downmix(&[1.0, 0.0, 0.5, 0.5, -1.0, 1.0], 2, &mut out);
        assert_eq!(out, vec![0.5, 0.5, 0.0]);
        out.clear();
        downmix(&[0.1, 0.2], 1, &mut out);
        assert_eq!(out, vec![0.1, 0.2]);
    }

    #[test]
    fn sixteen_khz_passes_through() {
        let mut r = Resampler::new(16_000);
        let input = tone(440.0, 16_000, 0.1);
        assert_eq!(run(&mut r, &input), input);
    }

    #[test]
    fn output_length_matches_the_rate_ratio() {
        for rate in [48_000, 44_100, 32_000, 22_050, 8_000] {
            let mut r = Resampler::new(rate);
            let out = run(&mut r, &tone(440.0, rate, 2.0));
            let expected = 32_000.0;
            let got = out.len() as f64;
            assert!((got - expected).abs() < 3.0, "{rate}: {got}");
        }
    }

    #[test]
    fn speech_band_tone_keeps_its_level() {
        for rate in [48_000, 44_100] {
            for freq in [300.0, 1_000.0, 3_000.0] {
                let mut r = Resampler::new(rate);
                let out = run(&mut r, &tone(freq, rate, 1.0));
                let level = rms(&out[1_000..]); // skip the filter's start-up
                let want = 0.5 / 2f32.sqrt();
                assert!(
                    (level - want).abs() / want < 0.03,
                    "{rate} Hz, {freq} Hz: {level}"
                );
            }
        }
    }

    #[test]
    fn tones_above_eight_khz_dont_alias_into_speech() {
        // 12 kHz at 48 kHz would land at 4 kHz with plain decimation.
        for (rate, freq) in [(48_000, 12_000.0), (48_000, 9_500.0), (44_100, 11_000.0)] {
            let mut r = Resampler::new(rate);
            let out = run(&mut r, &tone(freq, rate, 1.0));
            let level = rms(&out[1_000..]);
            assert!(level < 0.01, "{rate} Hz, {freq} Hz leaked: {level}");
        }
    }

    #[test]
    fn a_1khz_tone_is_still_1khz() {
        let mut r = Resampler::new(48_000);
        let out = run(&mut r, &tone(1_000.0, 48_000, 1.0));
        // Count rising zero crossings over 0.5 s of output: 500 for 1 kHz.
        let part = &out[4_000..12_000];
        let crossings = part
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count();
        assert!((499..=501).contains(&crossings), "{crossings}");
    }
}
