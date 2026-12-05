//! `jarvis-dictate-demo <clip.wav>`: plays a WAV into the dictation pipeline as if it were
//! the microphone and prints what would be typed, edit by edit, for the hold, tap and
//! stop-phrase scenarios. Runs faster than real time (the clock is simulated), and reports
//! what live preview costs in CPU.
//!
//! Options: `--scenario hold|tap|stop-phrase|all` (default all), `--paste` (paste-when-done
//! instead of live typing), `--no-preview`, `--engine parakeet|moonshine`, `--lib-dir`,
//! `--models-dir`.

use jarvis_dictation::testing::{FakeClock, ScreenSink, ScriptedEvents, Typed, WavAudio};
use jarvis_dictation::{
    Clock, Dictation, EngineRecognizer, InputKind::*, InsertMode, NoOverlay, PreviewConfig,
    Settings, State, TextEdit, TextSink,
};
use jarvis_engine::{
    default_lib_dir, default_models_dir, process_cpu_seconds, read_wav_16k_mono, Engine,
    ModelFiles, OfflineConfig, OfflineRecognizer, Vad, VadConfig,
};
use std::cell::Cell;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;

const STEP: f64 = 0.1;

/// Types into a [`ScreenSink`] and prints every edit with the simulated time.
struct PrintSink {
    screen: ScreenSink,
    now: Rc<Cell<f64>>,
}

impl TextSink for PrintSink {
    fn edit(&mut self, e: &TextEdit) {
        self.screen.edit(e);
        let back = if e.backspaces > 0 {
            format!("backspace x{:<3}", e.backspaces)
        } else {
            " ".repeat(14)
        };
        println!(
            "  [{:5.2}s] {back} type {:?}   -> {:?}",
            self.now.get(),
            e.insert,
            self.screen.text()
        );
    }
    fn paste(&mut self, text: &str) {
        self.screen.paste(text);
        println!("  [{:5.2}s] paste {:?}", self.now.get(), text);
    }
}

struct Args {
    wav: PathBuf,
    scenarios: Vec<&'static str>,
    paste: bool,
    preview: bool,
    engine: String,
    lib_dir: PathBuf,
    models_dir: PathBuf,
    /// Type only final phrases (the Windows app's default since Round 2).
    finals_only: bool,
    /// Write the edits of the last scenario here, one per line: `<backspaces>\t<text>`, then
    /// `RESULT\t<text>` (the typing test of jarvis-win-cli replays them into real apps).
    edits_out: Option<PathBuf>,
}

fn parse() -> Result<Args, String> {
    let mut a = Args {
        wav: PathBuf::new(),
        scenarios: vec!["hold", "tap", "stop-phrase"],
        paste: false,
        preview: true,
        engine: "parakeet".into(),
        lib_dir: default_lib_dir(),
        models_dir: default_models_dir(),
        finals_only: false,
        edits_out: None,
    };
    let mut have_wav = false;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--scenario" => {
                a.scenarios = match it.next().ok_or("--scenario needs a value")?.as_str() {
                    "hold" => vec!["hold"],
                    "tap" => vec!["tap"],
                    "stop-phrase" => vec!["stop-phrase"],
                    "all" => vec!["hold", "tap", "stop-phrase"],
                    other => return Err(format!("unknown scenario '{other}'")),
                }
            }
            "--paste" => a.paste = true,
            "--finals-only" => a.finals_only = true,
            "--edits-out" => {
                a.edits_out = Some(it.next().ok_or("--edits-out needs a value")?.into())
            }
            "--no-preview" => a.preview = false,
            "--engine" => a.engine = it.next().ok_or("--engine needs a value")?,
            "--lib-dir" => a.lib_dir = it.next().ok_or("--lib-dir needs a value")?.into(),
            "--models-dir" => a.models_dir = it.next().ok_or("--models-dir needs a value")?.into(),
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            s if !have_wav => {
                a.wav = s.into();
                have_wav = true;
            }
            s => return Err(format!("unexpected argument {s}")),
        }
    }
    if !have_wav {
        return Err("missing <clip.wav>".into());
    }
    Ok(a)
}

fn run(a: &Args) -> Result<(), jarvis_engine::Error> {
    let engine = Engine::load(&a.lib_dir)?;
    let mut samples = vec![0.0; 8_000]; // half a second before speaking, as when you press the key first
    samples.extend(read_wav_16k_mono(&engine, &a.wav)?);

    for scenario in &a.scenarios {
        let model = if a.engine == "moonshine" {
            ModelFiles::moonshine(&a.models_dir)
        } else {
            ModelFiles::parakeet(&a.models_dir)
        };
        let asr = OfflineRecognizer::new(
            &engine,
            &OfflineConfig {
                model,
                num_threads: 1,
            },
        )?;
        let vad = Vad::new(
            &engine,
            &ModelFiles::vad(&a.models_dir),
            &VadConfig::default(),
        )?;
        let preview = PreviewConfig {
            enabled: a.preview,
            ..PreviewConfig::default()
        };

        let clock = FakeClock::default();
        let now = Rc::new(Cell::new(0.0));
        let screen = ScreenSink::default();
        let events = ScriptedEvents::new(&clock);
        let audio = WavAudio::new(samples.clone(), STEP, 3.0);
        let end = audio.total_seconds() - 3.0; // when the speech ends
        let settings = Settings {
            insert_mode: if a.paste {
                InsertMode::PasteWhenDone
            } else {
                InsertMode::Live
            },
            type_interim: !a.finals_only,
            ..Settings::default()
        };
        let sink = PrintSink {
            screen: screen.clone(),
            now: now.clone(),
        };
        let mut d = Dictation::new(
            settings,
            audio,
            sink,
            clock.clone(),
            events.clone(),
            EngineRecognizer::new(vad, asr, preview),
            NoOverlay,
        );

        let what = match *scenario {
            "hold" => {
                events.at(0.05, HotkeyDown).at(end + 0.3, HotkeyUp);
                "hold the key while speaking, release at the end"
            }
            "tap" => {
                events
                    .at(0.05, HotkeyDown)
                    .at(0.15, HotkeyUp)
                    .at(end + 0.5, HotkeyDown)
                    .at(end + 0.6, HotkeyUp);
                "tap to start, tap again to stop"
            }
            _ => {
                events.at(0.05, HotkeyDown).at(end + 3.0, HotkeyUp);
                "hold the key; saying \"Stop Jarvis\" ends it (the phrase is never typed)"
            }
        };
        println!(
            "\n=== {scenario}: {what}\n    {} typing, live preview {}",
            if a.paste { "paste-when-done" } else { "live" },
            if a.preview && !a.paste { "on" } else { "off" }
        );

        let cpu0 = process_cpu_seconds().unwrap_or(0.0);
        let mut ended_at = None;
        for _ in 0..((end + 6.0) / STEP) as usize {
            clock.advance(STEP);
            now.set(clock.now());
            d.step();
            if d.controller.state() == State::Idle && ended_at.is_none() && now.get() > 0.2 {
                ended_at = Some(now.get());
                break;
            }
        }
        let cpu = process_cpu_seconds().unwrap_or(0.0) - cpu0;
        let s = d.recognizer.stats();
        println!("  RESULT {:?}", screen.text());
        if let Some(path) = &a.edits_out {
            let mut out = String::new();
            for t in screen.log() {
                if let Typed::Edit { backspaces, insert } = t {
                    out.push_str(&format!("{backspaces}\t{insert}\n"));
                }
            }
            out.push_str(&format!("RESULT\t{}\n", screen.text()));
            std::fs::write(path, out).map_err(|e| {
                jarvis_engine::Error::Audio(format!("cannot write {}: {e}", path.display()))
            })?;
        }
        println!(
            "  session ended at {:.2}s (speech ended at {end:.2}s); {} edits, {} backspaces",
            ended_at.unwrap_or(f64::NAN),
            screen.log().len(),
            screen.backspaces()
        );
        println!(
            "  decode work: {} final ({:.2}s) + {} preview ({:.2}s) for {:.1}s of audio = {:.1}% of one core in real time; process CPU {:.2}s",
            s.final_decodes, s.final_decode_seconds, s.preview_decodes, s.preview_decode_seconds, s.audio_seconds,
            (s.final_decode_seconds + s.preview_decode_seconds) / s.audio_seconds.max(f64::EPSILON) * 100.0, cpu
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse() {
        Ok(a) => a,
        Err(m) => {
            eprintln!("error: {m}\nusage: jarvis-dictate-demo <clip.wav> [--scenario hold|tap|stop-phrase|all] [--paste] [--no-preview] [--engine parakeet|moonshine]");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
