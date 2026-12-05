use crate::controller::{Controller, Effect, Settings, State};
use crate::{AudioSource, Clock, Events, InputKind, Overlay, Recognizer, TextSink};

/// A [`Controller`] wired to its inputs and outputs. Call [`Dictation::step`] often (the
/// Windows app does it every ~20 ms; tests step a fake clock).
pub struct Dictation<A, T, C, E, R, O> {
    pub controller: Controller,
    pub audio: A,
    pub sink: T,
    pub clock: C,
    pub events: E,
    pub recognizer: R,
    pub overlay: O,
    audio_running: bool,
    last_tick: f64,
}

/// How often the silence timeout is checked (the Mac uses 0.25 s).
const TICK_SECONDS: f64 = 0.25;

impl<A, T, C, E, R, O> Dictation<A, T, C, E, R, O>
where
    A: AudioSource,
    T: TextSink,
    C: Clock,
    E: Events,
    R: Recognizer,
    O: Overlay,
{
    pub fn new(
        settings: Settings,
        audio: A,
        sink: T,
        clock: C,
        events: E,
        recognizer: R,
        overlay: O,
    ) -> Self {
        let last_tick = clock.now();
        Dictation {
            controller: Controller::new(settings),
            audio,
            sink,
            clock,
            events,
            recognizer,
            overlay,
            audio_running: false,
            last_tick,
        }
    }

    /// One pass: hotkey events, then fresh audio through the recognizer, then the timer.
    pub fn step(&mut self) {
        for ev in self.events.poll() {
            match ev.kind {
                InputKind::HotkeyDown => self.controller.key_down(ev.at),
                InputKind::HotkeyUp => self.controller.key_up(ev.at),
                InputKind::OtherKey => self.controller.other_key(ev.at),
                InputKind::Return => self.controller.return_pressed(),
                InputKind::MenuToggle => self.controller.toggle_from_menu(ev.at),
            }
            self.process();
        }
        if self.audio_running && self.controller.state() == State::Listening {
            let samples = self.audio.read();
            if !samples.is_empty() {
                self.overlay.level(level_of(&samples));
                for u in self.recognizer.accept(&samples) {
                    self.controller
                        .result(&u.text, u.is_final, self.clock.now());
                    self.process();
                }
            }
        }
        let now = self.clock.now();
        if now - self.last_tick >= TICK_SECONDS {
            self.last_tick = now;
            self.controller.tick(now);
            self.process();
        }
    }

    /// Carries out the controller's effects, and anything they cause, until it is quiet.
    pub fn process(&mut self) {
        loop {
            let effects = self.controller.take_effects();
            if effects.is_empty() {
                return;
            }
            for e in effects {
                match e {
                    Effect::StartAudio => {
                        self.recognizer.reset();
                        self.sink.begin();
                        match self.audio.start() {
                            Ok(()) => {
                                self.audio_running = true;
                                self.controller.audio_started(self.clock.now());
                            }
                            Err(message) => self.controller.audio_failed(&message),
                        }
                    }
                    Effect::StopAudio => {
                        // Take what the device still holds, then close it and flush the recognizer.
                        let rest = self.audio.read();
                        self.audio.stop();
                        self.audio_running = false;
                        let mut updates = if rest.is_empty() {
                            Vec::new()
                        } else {
                            self.recognizer.accept(&rest)
                        };
                        updates.extend(self.recognizer.finish());
                        for u in updates {
                            self.controller
                                .result(&u.text, u.is_final, self.clock.now());
                        }
                        self.controller.finished();
                        self.overlay.level(0.0);
                    }
                    Effect::CancelAudio => {
                        self.audio.stop();
                        self.audio_running = false;
                        self.recognizer.reset();
                        self.controller.finished();
                        self.overlay.level(0.0);
                    }
                    Effect::Edit(edit) => self.sink.edit(&edit),
                    Effect::Paste(text) => self.sink.paste(&text),
                    Effect::StateChanged(s) => self.overlay.state(s),
                    Effect::Status(m) => self.overlay.status(&m),
                }
            }
        }
    }
}

/// Peak-ish microphone level for the overlay meter (RMS, scaled so quiet speech shows).
pub fn level_of(samples: &[f32]) -> f32 {
    let mean_sq = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    (mean_sq.sqrt() * 4.0).min(1.0)
}
