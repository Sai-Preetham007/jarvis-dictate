//! The welcome guide's microphone check: its own capture on its own thread (so it works even
//! while the speech engine is still loading), sending the level to the guide about 20 times a
//! second. Only runs while that page is shown; the audio is measured and thrown away.

use serde::Serialize;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize)]
pub struct MicLevel {
    pub level: f32,
    /// Why the microphone can't be opened (empty when it works).
    pub error: String,
}

/// Dropping it stops the capture.
pub struct MicMeter {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for MicMeter {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

fn send(app: &AppHandle, level: f32, error: &str) {
    let _ = app.emit_to(
        "welcome",
        "mic-level",
        MicLevel {
            level,
            error: error.to_string(),
        },
    );
}

impl MicMeter {
    pub fn start(app: AppHandle) -> MicMeter {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = std::sync::Arc::clone(&stop);
        std::thread::spawn(move || run(app, flag));
        MicMeter { stop }
    }
}

#[cfg(windows)]
fn run(app: AppHandle, stop: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    use jarvis_dictation::{level_of, AudioSource};
    use jarvis_win::audio::CpalAudio;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    let mut audio = CpalAudio::new();
    let mut open = false;
    let mut retry_at = Instant::now();
    let mut level = 0.0f32;
    while !stop.load(Ordering::SeqCst) {
        if !open {
            // Retried every second, so switching the privacy setting on is picked up at once.
            if Instant::now() >= retry_at {
                match audio.start() {
                    Ok(()) => open = true,
                    Err(e) => {
                        send(&app, 0.0, &e);
                        retry_at = Instant::now() + Duration::from_secs(1);
                    }
                }
            }
        } else {
            let samples = audio.read();
            if !samples.is_empty() {
                // Rise at once, fall gently, so short words are visible.
                level = level_of(&samples).max(level * 0.75);
            }
            send(&app, level, "");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    audio.stop();
}

#[cfg(not(windows))]
fn run(app: AppHandle, _stop: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    send(&app, 0.0, "The microphone check runs on Windows only.");
}
