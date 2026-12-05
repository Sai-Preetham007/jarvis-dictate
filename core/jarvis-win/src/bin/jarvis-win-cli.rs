//! `jarvis-win-cli`: Jarvis Dictate from a console window, with no UI. The full pipeline: the
//! hotkey hook, the microphone, the speech engine and typing into the app in front.
//!
//! ```text
//! jarvis-win-cli [--hotkey right-ctrl|right-alt|caps-lock|insert|f13..f24] [--paste]
//!                [--no-preview] [--engine parakeet|moonshine] [--threads N]
//!                [--lib-dir DIR] [--models-dir DIR]
//! jarvis-win-cli --check              # hook, microphone and engine checks, then exit
//! jarvis-win-cli --open-mic-settings  # Settings → Privacy & security → Microphone
//! jarvis-win-cli --type-test <dir>     # replay recorded typing into Notepad and Edge (CI)
//! ```
//!
//! Hold the hotkey to talk, or tap it to start and tap again to stop. Press another key with
//! it to cancel. Return, "Stop Jarvis" or "Thanks Jarvis" ends a dictation. Ctrl+C quits.

#[cfg(not(windows))]
fn main() {
    println!("jarvis-win-cli runs on Windows only (build it with `make win-check` or in CI).");
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    app::main()
}

#[cfg(windows)]
mod app {
    use jarvis_dictation::{
        Dictation, EngineRecognizer, InsertMode, Overlay, PreviewConfig, Settings, State,
    };
    use jarvis_engine::{
        default_lib_dir, default_models_dir, Engine, ModelFiles, OfflineConfig, OfflineRecognizer,
        Vad, VadConfig,
    };
    use jarvis_win::audio::{default_input_name, CpalAudio};
    use jarvis_win::hotkey::{HotkeyChoice, HotkeyHook};
    use jarvis_win::inject::SendInputSink;
    use jarvis_win::{mic_privacy, MonotonicClock};
    use std::path::PathBuf;
    use std::process::ExitCode;
    use std::time::Duration;

    /// How often the pipeline runs a step (hotkey events, audio, timers).
    const STEP: Duration = Duration::from_millis(15);

    struct Args {
        hotkey: HotkeyChoice,
        paste: bool,
        preview: bool,
        engine: String,
        threads: i32,
        lib_dir: PathBuf,
        models_dir: PathBuf,
        check: bool,
        open_mic_settings: bool,
    }

    fn parse() -> Result<Args, String> {
        let mut a = Args {
            hotkey: HotkeyChoice::default(),
            paste: false,
            preview: true,
            engine: "parakeet".into(),
            threads: 1,
            lib_dir: default_lib_dir(),
            models_dir: default_models_dir(),
            check: false,
            open_mic_settings: false,
        };
        let mut it = std::env::args().skip(1);
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--hotkey" => {
                    let v = it.next().ok_or("--hotkey needs a value")?;
                    a.hotkey = HotkeyChoice::parse(&v).ok_or(format!("unknown hotkey {v}"))?;
                }
                "--paste" => a.paste = true,
                "--no-preview" => a.preview = false,
                "--engine" => a.engine = it.next().ok_or("--engine needs a value")?,
                "--threads" => {
                    a.threads = it
                        .next()
                        .and_then(|v| v.parse().ok())
                        .filter(|n| (1..=8).contains(n))
                        .ok_or("--threads needs 1 to 8")?
                }
                "--lib-dir" => a.lib_dir = it.next().ok_or("--lib-dir needs a value")?.into(),
                "--models-dir" => {
                    a.models_dir = it.next().ok_or("--models-dir needs a value")?.into()
                }
                "--check" => a.check = true,
                "--open-mic-settings" => a.open_mic_settings = true,
                "-h" | "--help" => {
                    return Err(
                        "usage: jarvis-win-cli [--hotkey KEY] [--paste] [--no-preview] \
                         [--engine parakeet|moonshine] [--threads N] [--lib-dir DIR] \
                         [--models-dir DIR] | --check | --open-mic-settings"
                            .into(),
                    )
                }
                other => return Err(format!("unknown option {other}")),
            }
        }
        if a.engine != "parakeet" && a.engine != "moonshine" {
            return Err(format!("unknown engine {}", a.engine));
        }
        Ok(a)
    }

    /// Prints what the overlay and tray would show.
    struct ConsoleOverlay {
        clock: MonotonicClock,
    }

    impl Overlay for ConsoleOverlay {
        fn state(&mut self, state: State) {
            use jarvis_dictation::Clock;
            let label = match state {
                State::Idle => "idle",
                State::Starting => "starting…",
                State::Listening => "listening",
                State::Finishing => "finishing",
            };
            println!("[{:7.2}] {label}", self.clock.now());
        }

        fn status(&mut self, message: &str) {
            println!("          {message}");
        }
    }

    fn check(a: &Args) -> ExitCode {
        let mut ok = true;
        println!("jarvis-win-cli {} check", env!("CARGO_PKG_VERSION"));

        match HotkeyHook::start(a.hotkey, MonotonicClock::new()) {
            Ok(hook) => {
                println!(
                    "hotkey hook   : installed and removed ({})",
                    a.hotkey.title()
                );
                drop(hook);
            }
            Err(e) => {
                println!("hotkey hook   : FAILED: {e}");
                ok = false;
            }
        }

        let (device, user, apps) = mic_privacy::read_values();
        let access = mic_privacy::check();
        println!(
            "mic privacy   : {:?} (device={}, user={}, desktop apps={})",
            access,
            device.as_deref().unwrap_or("-"),
            user.as_deref().unwrap_or("-"),
            apps.as_deref().unwrap_or("-")
        );
        if access.is_blocked() {
            println!("                {}", access.message());
        }
        println!(
            "microphone    : {}",
            default_input_name().unwrap_or_else(|| "none found".into())
        );

        match Engine::load(&a.lib_dir) {
            Ok(_) => println!("speech engine : loaded from {}", a.lib_dir.display()),
            Err(e) => println!("speech engine : not loaded ({e})"),
        }
        println!(
            "models        : {} ({})",
            a.models_dir.display(),
            if a.models_dir.is_dir() {
                "found"
            } else {
                "missing"
            }
        );

        if ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }

    fn run(a: &Args) -> Result<(), String> {
        let engine = Engine::load(&a.lib_dir).map_err(|e| e.to_string())?;
        let model = if a.engine == "moonshine" {
            ModelFiles::moonshine(&a.models_dir)
        } else {
            ModelFiles::parakeet(&a.models_dir)
        };
        let asr = OfflineRecognizer::new(
            &engine,
            &OfflineConfig {
                model,
                num_threads: a.threads,
            },
        )
        .map_err(|e| e.to_string())?;
        let vad = Vad::new(
            &engine,
            &ModelFiles::vad(&a.models_dir),
            &VadConfig::default(),
        )
        .map_err(|e| e.to_string())?;
        // Paste mode shows nothing until the end, so live preview would only cost CPU.
        let preview = PreviewConfig {
            enabled: a.preview && !a.paste,
            // At most half of one core, whatever the thread count.
            max_cpu_share: 0.5 / f64::from(a.threads),
            ..PreviewConfig::default()
        };
        let recognizer = EngineRecognizer::new(vad, asr, preview);

        let clock = MonotonicClock::new();
        let hook = HotkeyHook::start(a.hotkey, clock)?;
        let settings = Settings {
            insert_mode: if a.paste {
                InsertMode::PasteWhenDone
            } else {
                InsertMode::Live
            },
            ..Settings::default()
        };
        let mut d = Dictation::new(
            settings,
            CpalAudio::new(),
            SendInputSink::new(),
            clock,
            hook,
            recognizer,
            ConsoleOverlay { clock },
        );

        let access = mic_privacy::check();
        if access.is_blocked() {
            println!("{}", access.message());
            println!("Run `jarvis-win-cli --open-mic-settings` to open that page.");
        }
        println!(
            "Ready. Microphone: {}. Hold {} to talk, or tap it to start and stop.",
            default_input_name().unwrap_or_else(|| "none found".into()),
            a.hotkey.title()
        );
        println!(
            "Engine: {} ({} thread{}), {}, live preview {}. Ctrl+C quits.",
            a.engine,
            a.threads,
            if a.threads == 1 { "" } else { "s" },
            if a.paste {
                "paste when done"
            } else {
                "live typing"
            },
            if preview.enabled { "on" } else { "off" }
        );

        loop {
            d.step();
            d.sink.flush();
            for p in d.sink.take_problems() {
                println!("          ! {p}");
            }
            for p in d.audio.take_problems() {
                println!("          ! {p}");
            }
            std::thread::sleep(STEP);
        }
    }

    pub fn main() -> ExitCode {
        let raw: Vec<String> = std::env::args().skip(1).collect();
        if raw.first().map(String::as_str) == Some("--type-test") {
            let dir = raw
                .get(1)
                .map(String::as_str)
                .unwrap_or("jarvis-win/tests/fixtures");
            return ExitCode::from(jarvis_win::typing_test::run(std::path::Path::new(dir)) as u8);
        }
        let a = match parse() {
            Ok(a) => a,
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(2);
            }
        };
        if a.open_mic_settings {
            mic_privacy::open_settings();
            return ExitCode::SUCCESS;
        }
        if a.check {
            return check(&a);
        }
        match run(&a) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("jarvis-win-cli: {e}");
                ExitCode::FAILURE
            }
        }
    }
}
