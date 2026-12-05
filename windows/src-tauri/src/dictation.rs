//! The dictation thread: the S05 pipeline (`jarvis-dictation` + `jarvis-win`) running in the
//! background, driven every 15 ms. The UI talks to it with [`Command`]s and hears back through
//! the [`Ui`] trait (tray look and overlay). The speech engine loads here, in the background,
//! so the tray is up at once and says "Getting ready…" for the 4–5 s a cold load takes.
//!
//! [`OverlayModel`] decides what the overlay shows (as the Mac's `OverlayView`). It is pure
//! and tested everywhere; the thread itself is Windows only.

// The Windows thread uses everything here; the Mac stub (UI development) only part of it.
#![cfg_attr(not(windows), allow(dead_code))]

use crate::settings::AppSettings;
use crate::tray_icons::TrayLook;
use jarvis_dictation::State;
use serde::Serialize;

pub enum Command {
    /// Tray "Start/Stop Dictation".
    Toggle,
    /// New settings from the Settings window.
    Apply(AppSettings),
    /// A short notice for the overlay ("Diagnostics copied").
    Notice(String),
    Quit,
}

/// What the overlay window shows; sent to it as the `overlay` event.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OverlayView {
    pub visible: bool,
    /// `idle`, `starting`, `listening` or `finishing`.
    pub state: &'static str,
    pub caption: String,
    /// The caption is the live text (not a placeholder or a message).
    pub is_text: bool,
    /// A problem or notice ("Can't type into …").
    pub is_message: bool,
    pub hint: String,
    pub level: f32,
}

/// The tray's look and the first (disabled) line of its menu.
#[derive(Debug, Clone, PartialEq)]
pub struct TrayView {
    pub look: TrayLook,
    pub header: String,
    pub active: bool,
}

pub trait Ui: Send + 'static {
    fn overlay(&self, view: &OverlayView);
    fn tray(&self, view: &TrayView);
}

/// How long a notice stays on screen after dictation ends.
pub const MESSAGE_SECONDS: f64 = 4.0;

#[derive(Debug, Clone)]
pub struct OverlayModel {
    pub show_overlay: bool,
    pub hotkey_title: String,
    message: String,
    message_until: f64,
    /// A blocking problem (no engine, no hook): stays in the tray header until fixed.
    pub problem: Option<String>,
}

impl OverlayModel {
    pub fn new(show_overlay: bool, hotkey_title: String) -> Self {
        OverlayModel {
            show_overlay,
            hotkey_title,
            message: String::new(),
            message_until: 0.0,
            problem: None,
        }
    }

    /// A notice to show (an empty one clears it).
    pub fn message(&mut self, text: &str, now: f64) {
        self.message = text.to_string();
        self.message_until = if text.is_empty() {
            0.0
        } else {
            now + MESSAGE_SECONDS
        };
    }

    fn current_message(&self, state: State, now: f64) -> &str {
        // While dictating a notice stays until replaced; after, for a few seconds.
        if self.message.is_empty() || (state == State::Idle && now > self.message_until) {
            ""
        } else {
            &self.message
        }
    }

    pub fn overlay(&self, state: State, text: &str, level: f32, now: f64) -> OverlayView {
        let message = self.current_message(state, now);
        let active = state != State::Idle;
        let (caption, is_text, is_message) = if !message.is_empty() && (!active || text.is_empty())
        {
            (message.to_string(), false, true)
        } else if !text.is_empty() {
            (text.to_string(), true, false)
        } else {
            let placeholder = match state {
                State::Starting => "Starting…",
                State::Finishing => "Finishing…",
                _ => "Listening… start talking",
            };
            (placeholder.to_string(), false, false)
        };
        let hint = if is_message || state == State::Finishing || !active {
            String::new()
        } else {
            "“Stop Jarvis” to finish".to_string()
        };
        OverlayView {
            // Notices show even with the overlay switched off: they explain why nothing typed.
            visible: (active && self.show_overlay) || is_message,
            state: match state {
                State::Idle => "idle",
                State::Starting => "starting",
                State::Listening => "listening",
                State::Finishing => "finishing",
            },
            caption,
            is_text,
            is_message,
            hint,
            level: if state == State::Listening {
                level.clamp(0.0, 1.0)
            } else {
                0.0
            },
        }
    }

    pub fn tray(&self, state: State, text: &str) -> TrayView {
        let active = state != State::Idle;
        let look = match state {
            State::Idle => TrayLook::Idle,
            State::Finishing => TrayLook::Dictating,
            _ if !text.is_empty() => TrayLook::Dictating,
            _ => TrayLook::Listening,
        };
        let header = if let Some(p) = &self.problem {
            p.clone()
        } else if active {
            "Dictating… (tap the key again to stop)".to_string()
        } else {
            format!("Hold {} to talk, or tap it", self.hotkey_title)
        };
        TrayView {
            look,
            header,
            active,
        }
    }
}

/// Whether to send a new overlay view: anything but the level changed, or the level moved
/// noticeably and the last send was at least 50 ms ago (about 20 updates a second).
pub fn should_send(last: Option<&OverlayView>, next: &OverlayView, since_last: f64) -> bool {
    match last {
        None => true,
        Some(l) => {
            let same = OverlayView {
                level: next.level,
                ..l.clone()
            } == *next;
            !same || ((l.level - next.level).abs() > 0.02 && since_last >= 0.05)
        }
    }
}

#[cfg(windows)]
pub use win::spawn;

#[cfg(not(windows))]
pub use stub::spawn;

/// Off Windows (developing the UI on a Mac) there is no dictation: the tray says so, and
/// notices ("Diagnostics copied") still show in the overlay, so the UI can be tried.
#[cfg(not(windows))]
mod stub {
    use super::*;
    use std::sync::mpsc::{self, Sender};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    pub fn spawn(
        ui: impl Ui,
        settings: AppSettings,
        engine_status: Arc<Mutex<String>>,
    ) -> Sender<Command> {
        let (tx, rx) = mpsc::channel();
        if let Ok(mut e) = engine_status.lock() {
            *e = "not available (dictation runs on Windows only)".into();
        }
        std::thread::spawn(move || {
            let start = Instant::now();
            let mut model =
                OverlayModel::new(settings.show_overlay, settings.hotkey_choice().title());
            model.problem = Some("Dictation runs on Windows only".into());
            ui.tray(&model.tray(State::Idle, ""));
            while let Ok(cmd) = rx.recv() {
                let now = start.elapsed().as_secs_f64();
                match cmd {
                    Command::Toggle => {
                        let p = model.problem.clone().unwrap_or_default();
                        model.message(&p, now);
                    }
                    Command::Apply(s) => model.show_overlay = s.show_overlay,
                    Command::Notice(text) => model.message(&text, now),
                    Command::Quit => break,
                }
                ui.overlay(&model.overlay(State::Idle, "", 0.0, now));
            }
        });
        tx
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::logs::log;
    use jarvis_dictation::{
        Clock, Controller, Dictation, EngineRecognizer, Overlay, PreviewConfig,
    };
    use jarvis_engine::{
        default_lib_dir, default_models_dir, Engine, ModelFiles, OfflineConfig, OfflineRecognizer,
        Vad, VadConfig,
    };
    use jarvis_win::audio::CpalAudio;
    use jarvis_win::hotkey::HotkeyHook;
    use jarvis_win::inject::SendInputSink;
    use jarvis_win::{sound, window, MonotonicClock};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    const STEP: Duration = Duration::from_millis(15);

    /// The [`Overlay`] the driver calls: it only records, the loop turns it into views.
    struct Recorder {
        state: State,
        level: f32,
        status: Option<String>,
        sounds: bool,
        reached_listening: bool,
    }

    impl Overlay for Recorder {
        fn state(&mut self, state: State) {
            if self.sounds && state == State::Listening && self.state == State::Starting {
                sound::play_start();
            }
            if state == State::Listening {
                self.reached_listening = true;
            }
            if state == State::Idle && self.state != State::Idle {
                if self.sounds && self.reached_listening {
                    sound::play_stop();
                }
                self.reached_listening = false;
            }
            self.state = state;
        }

        fn status(&mut self, message: &str) {
            self.status = Some(message.to_string());
        }

        fn level(&mut self, level: f32) {
            self.level = level;
        }
    }

    type Pipeline =
        Dictation<CpalAudio, SendInputSink, MonotonicClock, HotkeyHook, EngineRecognizer, Recorder>;

    fn threads(s: &AppSettings) -> i32 {
        s.threads(
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1),
        )
    }

    fn recognizer(engine: &Arc<Engine>, s: &AppSettings) -> Result<EngineRecognizer, String> {
        let models = default_models_dir();
        let model = if s.engine == "moonshine" {
            ModelFiles::moonshine(&models)
        } else {
            ModelFiles::parakeet(&models)
        };
        let threads = threads(s);
        let asr = OfflineRecognizer::new(
            engine,
            &OfflineConfig {
                model,
                num_threads: threads,
            },
        )
        .map_err(|e| e.to_string())?;
        let vad = Vad::new(engine, &ModelFiles::vad(&models), &VadConfig::default())
            .map_err(|e| e.to_string())?;
        Ok(EngineRecognizer::new(vad, asr, preview(s)))
    }

    fn preview(s: &AppSettings) -> PreviewConfig {
        PreviewConfig {
            enabled: s.preview_enabled(),
            // At most half of one core whatever the thread count (D1).
            max_cpu_share: 0.5 / f64::from(threads(s)),
            ..PreviewConfig::default()
        }
    }

    pub fn spawn(
        ui: impl Ui,
        settings: AppSettings,
        engine_status: Arc<Mutex<String>>,
    ) -> Sender<Command> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("jarvis-dictation".into())
            .spawn(move || run(ui, rx, settings, engine_status))
            .expect("start the dictation thread");
        tx
    }

    fn set_engine_status(status: &Arc<Mutex<String>>, text: String) {
        log(&format!("engine: {text}"));
        if let Ok(mut s) = status.lock() {
            *s = text;
        }
    }

    fn run(
        ui: impl Ui,
        rx: Receiver<Command>,
        mut settings: AppSettings,
        engine_status: Arc<Mutex<String>>,
    ) {
        let clock = MonotonicClock::new();
        let mut model = OverlayModel::new(settings.show_overlay, settings.hotkey_choice().title());
        model.problem = Some("Getting ready…".into());
        ui.tray(&model.tray(State::Idle, ""));
        ui.overlay(&model.overlay(State::Idle, "", 0.0, 0.0));

        // 1. The speech engine (4–5 s cold).
        let started = std::time::Instant::now();
        let lib_dir = default_lib_dir();
        let built = Engine::load(&lib_dir)
            .map_err(|e| e.to_string())
            .and_then(|engine| recognizer(&engine, &settings).map(|r| (engine, r)));
        let (engine, rec) = match built {
            Ok(v) => v,
            Err(e) => {
                set_engine_status(&engine_status, format!("not loaded: {e}"));
                model.problem = Some("Speech engine not found. Reinstall Jarvis Dictate.".into());
                ui.tray(&model.tray(State::Idle, ""));
                wait_without_engine(&ui, &rx, &mut model, &clock);
                return;
            }
        };
        set_engine_status(
            &engine_status,
            format!(
                "{}, {} thread(s), loaded in {:.1} s",
                settings.engine,
                threads(&settings),
                started.elapsed().as_secs_f64()
            ),
        );

        // 2. The hotkey.
        let hook = match HotkeyHook::start(settings.hotkey_choice(), clock) {
            Ok(h) => h,
            Err(e) => {
                log(&format!("hotkey: {e}"));
                model.problem = Some(format!("The shortcut key can't work: {e}"));
                ui.tray(&model.tray(State::Idle, ""));
                wait_without_engine(&ui, &rx, &mut model, &clock);
                return;
            }
        };
        log(&format!("hotkey hook installed ({})", settings.hotkey));

        let recorder = Recorder {
            state: State::Idle,
            level: 0.0,
            status: None,
            sounds: settings.play_sounds,
            reached_listening: false,
        };
        let mut d: Pipeline = Dictation::new(
            settings.controller(),
            CpalAudio::new(),
            SendInputSink::new(),
            clock,
            hook,
            rec,
            recorder,
        );
        model.problem = None;
        let mut pending: Option<AppSettings> = None;
        let mut last_other_app: Option<isize> = None;
        let mut last_view: Option<OverlayView> = None;
        let mut last_sent = 0.0;
        let mut last_tray: Option<TrayView> = None;
        let mut last_state = State::Idle;
        // The dictation in progress, for the tester report.
        let mut session: Option<(f64, String, Vec<String>)> = None; // start, heard, problems
                                                                    // CPU use, sampled each minute.
        let mut cpu_mark = (
            clock.now(),
            jarvis_engine::process_cpu_seconds().unwrap_or(0.0),
            true,
        );

        loop {
            if d.controller.state() == State::Idle {
                if let Some(h) = window::foreground_of_other_app() {
                    last_other_app = Some(h);
                }
            }
            for cmd in rx.try_iter() {
                match cmd {
                    Command::Toggle => {
                        if d.controller.state() == State::Idle {
                            // The tray menu made Jarvis the front app: give the focus back so
                            // the words go where you were typing.
                            if let Some(h) = last_other_app {
                                window::restore_foreground(h);
                            }
                        }
                        d.controller.toggle_from_menu(clock.now());
                        d.process();
                    }
                    Command::Apply(new) => {
                        log(&format!(
                            "settings changed: {}",
                            serde_json::to_string(&new).unwrap_or_default()
                        ));
                        d.events.set_choice(new.hotkey_choice());
                        d.overlay.sounds = new.play_sounds;
                        model.show_overlay = new.show_overlay;
                        model.hotkey_title = new.hotkey_choice().title();
                        pending = Some(new);
                    }
                    Command::Notice(text) => model.message(&text, clock.now()),
                    Command::Quit => return,
                }
            }

            d.step();
            d.sink.flush();
            let now = clock.now();
            for p in d.sink.take_problems() {
                log(&format!("typing: {p}"));
                if let Some(s) = session.as_mut() {
                    s.2.push(p.to_string());
                }
                model.message(&p.to_string(), now);
            }
            for p in d.audio.take_problems() {
                log(&format!("microphone: {p}"));
                if let Some(s) = session.as_mut() {
                    s.2.push(p.clone());
                }
                model.message(&p, now);
            }
            if let Some(s) = d.overlay.status.take() {
                if !s.is_empty() {
                    log(&format!("status: {s}"));
                }
                model.message(&s, now);
            }

            let state = d.controller.state();
            if state != State::Idle {
                let heard = d.controller.output();
                match session.as_mut() {
                    Some(s) => {
                        if !heard.is_empty() {
                            s.1 = heard;
                        }
                    }
                    None => session = Some((now, heard, Vec::new())),
                }
                cpu_mark.2 = false;
            }
            if now - cpu_mark.0 >= 60.0 {
                let cpu = jarvis_engine::process_cpu_seconds().unwrap_or(0.0);
                let percent = (cpu - cpu_mark.1) / (now - cpu_mark.0) * 100.0;
                crate::tester::note_cpu(cpu_mark.2, percent);
                cpu_mark = (now, cpu, state == State::Idle);
            }
            if state == State::Idle {
                if let Some((start, heard, problems)) = session.take() {
                    if settings.tester_report {
                        record_dictation(&settings, &d, now - start, heard, problems);
                    }
                }
            }
            if state != last_state {
                log(&format!("state: {state:?}"));
                last_state = state;
            }
            // Settings that change the session apply between dictations.
            if state == State::Idle {
                if let Some(new) = pending.take() {
                    if new.needs_new_engine(&settings) {
                        model.problem = Some("Getting ready…".into());
                        ui.tray(&model.tray(state, ""));
                        let t = std::time::Instant::now();
                        match recognizer(&engine, &new) {
                            Ok(r) => {
                                d.recognizer = r;
                                set_engine_status(
                                    &engine_status,
                                    format!(
                                        "{}, {} thread(s), loaded in {:.1} s",
                                        new.engine,
                                        threads(&new),
                                        t.elapsed().as_secs_f64()
                                    ),
                                );
                            }
                            Err(e) => {
                                set_engine_status(&engine_status, format!("couldn't switch: {e}"));
                                model.message(
                                    "Couldn't switch the speech engine; kept the previous one.",
                                    now,
                                );
                            }
                        }
                        model.problem = None;
                    } else {
                        d.recognizer.set_preview(preview(&new));
                    }
                    d.controller = Controller::new(new.controller());
                    settings = new;
                }
            }

            let text = d.controller.output();
            let view = model.overlay(state, &text, d.overlay.level, now);
            if should_send(last_view.as_ref(), &view, now - last_sent) {
                ui.overlay(&view);
                last_view = Some(view);
                last_sent = now;
            }
            let tray = model.tray(state, &text);
            if last_tray.as_ref() != Some(&tray) {
                ui.tray(&tray);
                last_tray = Some(tray);
            }
            std::thread::sleep(STEP);
        }
    }

    /// Adds a record to the tester report. The read-back of the app's field runs on a thread
    /// of its own a moment later (UI Automation can block on a busy app).
    fn record_dictation(
        settings: &AppSettings,
        d: &Pipeline,
        seconds: f64,
        heard: String,
        problems: Vec<String>,
    ) {
        use crate::tester::Record;
        use jarvis_win::readback::{self, Landed};
        let stats = d.sink.stats();
        let mut record = Record {
            time: crate::logs::timestamp(std::time::SystemTime::now()),
            app: d.sink.target_app().to_string(),
            insert_mode: settings.insert_mode.clone(),
            type_interim: settings.type_interim,
            live_preview: settings.preview_enabled(),
            engine: format!("{}, {} thread(s)", settings.engine, threads(settings)),
            seconds,
            heard,
            typed: d.controller.last_result().to_string(),
            edits: stats.edits,
            backspaces: stats.backspaces,
            characters: stats.characters,
            pastes: stats.pastes,
            short_sends: stats.short_sends,
            problems,
            ..Record::default()
        };
        std::thread::spawn(move || {
            // Let the app finish handling the keys (and paste mode restore the clipboard).
            std::thread::sleep(Duration::from_millis(700));
            let front = window::foreground_of_other_app()
                .map(|h| window::process_path(h))
                .map(|p| p.rsplit('\\').next().unwrap_or("").to_string())
                .unwrap_or_default();
            let landed = if record.typed.is_empty() {
                Landed::Unknown("nothing was left in the app".into())
            } else if !record.app.is_empty() && !front.eq_ignore_ascii_case(&record.app) {
                Landed::Unknown(format!("another app was in front ({front})"))
            } else {
                let want = record.typed.chars().count() * 2 + 200;
                match readback::focused_text(want, Duration::from_secs(2)) {
                    Ok(field) => readback::check(&field, &record.typed),
                    Err(e) => Landed::Unknown(e),
                }
            };
            match landed {
                Landed::Intact => record.landed = "intact".into(),
                Landed::Different { field_tail } => {
                    record.landed = "different".into();
                    record.field_tail = field_tail;
                }
                Landed::Unknown(why) => record.landed = format!("unknown: {why}"),
            }
            let path = crate::tester::records_path(&crate::settings::data_dir());
            if let Err(e) = crate::tester::append(&path, &record) {
                log(&format!("test report: {e}"));
            }
        });
    }

    /// Without an engine or hotkey: keep answering the tray (Start shows why it can't).
    fn wait_without_engine(
        ui: &impl Ui,
        rx: &Receiver<Command>,
        model: &mut OverlayModel,
        clock: &MonotonicClock,
    ) {
        while let Ok(cmd) = rx.recv() {
            match cmd {
                Command::Toggle => {
                    let problem = model.problem.clone().unwrap_or_default();
                    model.message(&problem, clock.now());
                    ui.overlay(&model.overlay(State::Idle, "", 0.0, clock.now()));
                }
                Command::Apply(s) => {
                    model.show_overlay = s.show_overlay;
                }
                Command::Notice(text) => {
                    model.message(&text, clock.now());
                    ui.overlay(&model.overlay(State::Idle, "", 0.0, clock.now()));
                }
                Command::Quit => return,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> OverlayModel {
        OverlayModel::new(true, "Right Ctrl".into())
    }

    #[test]
    fn idle_is_hidden_and_says_how_to_start() {
        let m = model();
        let v = m.overlay(State::Idle, "", 0.0, 0.0);
        assert!(!v.visible);
        let t = m.tray(State::Idle, "");
        assert_eq!(t.look, TrayLook::Idle);
        assert_eq!(t.header, "Hold Right Ctrl to talk, or tap it");
        assert!(!t.active);
    }

    #[test]
    fn dictating_shows_placeholder_then_text() {
        let m = model();
        let v = m.overlay(State::Starting, "", 0.0, 0.0);
        assert!(v.visible && !v.is_text);
        assert_eq!(v.caption, "Starting…");
        let v = m.overlay(State::Listening, "", 0.4, 0.0);
        assert_eq!(v.caption, "Listening… start talking");
        assert_eq!(v.level, 0.4);
        assert!(v.hint.contains("Stop Jarvis"));
        assert_eq!(m.tray(State::Listening, "").look, TrayLook::Listening);
        let v = m.overlay(State::Listening, "Remind me to", 0.4, 0.0);
        assert!(v.is_text);
        assert_eq!(v.caption, "Remind me to");
        assert_eq!(
            m.tray(State::Listening, "Remind me to").look,
            TrayLook::Dictating
        );
        let v = m.overlay(State::Finishing, "Remind me", 0.9, 0.0);
        assert_eq!(v.level, 0.0, "no meter once the mic is closed");
        assert!(v.hint.is_empty());
    }

    #[test]
    fn notices_show_even_with_the_overlay_off_and_expire_after_dictation() {
        let mut m = OverlayModel::new(false, "Right Ctrl".into());
        assert!(
            !m.overlay(State::Listening, "hi", 0.0, 0.0).visible,
            "overlay switched off"
        );
        m.message(
            "Can't type into taskmgr.exe: it runs as administrator.",
            10.0,
        );
        let v = m.overlay(State::Idle, "", 0.0, 11.0);
        assert!(v.visible && v.is_message);
        assert!(v.caption.contains("administrator"));
        assert!(
            !m.overlay(State::Idle, "", 0.0, 10.0 + MESSAGE_SECONDS + 0.1)
                .visible
        );
        // While dictating, live text wins over an older notice once words arrive.
        m.show_overlay = true;
        m.message("Holding your words for notepad.exe.", 20.0);
        assert!(m.overlay(State::Listening, "", 0.0, 21.0).is_message);
        assert!(m.overlay(State::Listening, "hello", 0.0, 21.0).is_text);
        m.message("", 22.0);
        assert!(!m.overlay(State::Idle, "", 0.0, 22.0).visible);
    }

    #[test]
    fn a_problem_takes_over_the_tray_header() {
        let mut m = model();
        m.problem = Some("Getting ready…".into());
        assert_eq!(m.tray(State::Idle, "").header, "Getting ready…");
    }

    #[test]
    fn level_updates_are_throttled() {
        let m = model();
        let a = m.overlay(State::Listening, "x", 0.30, 0.0);
        let b = m.overlay(State::Listening, "x", 0.31, 0.0);
        let c = m.overlay(State::Listening, "x", 0.60, 0.0);
        let d = m.overlay(State::Listening, "xy", 0.30, 0.0);
        assert!(should_send(None, &a, 0.0));
        assert!(!should_send(Some(&a), &a, 1.0));
        assert!(!should_send(Some(&a), &b, 1.0), "tiny change");
        assert!(!should_send(Some(&a), &c, 0.01), "too soon");
        assert!(should_send(Some(&a), &c, 0.06));
        assert!(should_send(Some(&a), &d, 0.0), "text changes go at once");
    }
}
