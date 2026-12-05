//! The session state machine: a port of `DictationController.swift` with all I/O removed.
//!
//! It never reads a clock, opens a microphone or types a key. Callers pass events in (with
//! the time they happened) and take [`Effect`]s out: start or stop the audio, type this edit,
//! paste this text, show this state. That makes every scenario testable with plain function
//! calls and a fake clock.
//!
//! Ported: idle → starting → listening → finishing; hold vs tap and "hotkey + another key =
//! cancel" (`HotkeyGesture`); Return ends the session; "Stop Jarvis" / "Thanks Jarvis" (the
//! phrase is never typed); the silence timeout of voice-started sessions; live typing vs
//! paste-when-done. Not ported yet: "Hey Jarvis" arming and voice check (S10), pause,
//! sounds, and Jarvis Control's command sessions and "switch typing to" (out of scope for v1).

use jarvis_core::{edit, text_before_stop, Action, HotkeyGesture, TextEdit, Transcript};

/// Where a session is. (The Mac's `armed` state, listening only for "Hey Jarvis", arrives in S10.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Idle,
    /// Audio is being started; the hotkey was pressed.
    Starting,
    Listening,
    /// Stopping: the last results are still being delivered.
    Finishing,
}

/// What started the session; it decides how the session ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// Hotkey or menu: ends when you say so (release, tap, stop phrase, Return).
    Hotkey,
    /// "Hey Jarvis": also ends after a stretch of silence.
    Voice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertMode {
    /// Type as you speak and correct in place.
    Live,
    /// Type nothing until you finish, then paste everything at once.
    PasteWhenDone,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub insert_mode: InsertMode,
    /// Voice-started dictation ends after this much silence (Swift default 3 s)...
    pub silence_seconds: f64,
    /// ...or this long if nothing at all is said after "Hey Jarvis".
    pub nothing_said_timeout: f64,
    /// Tap/hold boundary of the hotkey gesture.
    pub hold_threshold: f64,
    /// Live mode: also type the in-progress guess and correct it in place (Backspace and
    /// retype), as the Mac does. Off: type each phrase once it is final, so the target only
    /// ever gets appended text. The overlay shows the guess either way ([`Controller::output`]).
    /// Apps that handle synthetic Backspaces badly (Windows Notepad, browsers: Round 2) need
    /// it off; the Windows app defaults to off.
    pub type_interim: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            insert_mode: InsertMode::Live,
            silence_seconds: 3.0,
            nothing_said_timeout: 6.0,
            hold_threshold: jarvis_core::DEFAULT_HOLD_THRESHOLD,
            type_interim: true,
        }
    }
}

/// What the controller wants done. The caller carries these out in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Open the audio source (then call [`Controller::audio_started`] or [`Controller::audio_failed`]).
    StartAudio,
    /// Stop the audio, deliver the recognizer's last results via [`Controller::result`], then
    /// call [`Controller::finished`].
    StopAudio,
    /// Stop the audio and drop any results in flight, then call [`Controller::finished`].
    CancelAudio,
    /// Press Backspace `edit.backspaces` times, then type `edit.insert`.
    Edit(TextEdit),
    /// Put this text in the target app in one go (clipboard + paste).
    Paste(String),
    /// The session state changed (tray icon, overlay).
    StateChanged(State),
    /// A message for the overlay's caption (empty clears it).
    Status(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Ending {
    Commit,
    Cancel { erase: bool },
}

pub struct Controller {
    settings: Settings,
    gesture: HotkeyGesture,
    state: State,
    trigger: Trigger,
    transcript: Transcript,
    /// What the controller has typed into the target so far (live mode).
    typed: String,
    /// What the last finished session left in the app (typed or pasted), for reports.
    last_result: String,
    stop_requested: bool,
    cancel_requested: bool,
    /// Whether a cancel requested while still `Starting` erases typed text.
    cancel_erases: bool,
    ending: Ending,
    /// Set when a stop phrase is heard: the final text to keep.
    stop_phrase_output: Option<String>,
    /// Return ended this session: type nothing more.
    typing_frozen: bool,
    last_speech_at: f64,
    started_at: f64,
    effects: Vec<Effect>,
}

impl Controller {
    pub fn new(settings: Settings) -> Controller {
        Controller {
            gesture: HotkeyGesture::new(settings.hold_threshold),
            settings,
            state: State::Idle,
            trigger: Trigger::Hotkey,
            transcript: Transcript::new(),
            typed: String::new(),
            last_result: String::new(),
            stop_requested: false,
            cancel_requested: false,
            cancel_erases: true,
            ending: Ending::Commit,
            stop_phrase_output: None,
            typing_frozen: false,
            last_speech_at: 0.0,
            started_at: 0.0,
            effects: Vec::new(),
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// True while dictating (not idle).
    pub fn is_active(&self) -> bool {
        self.state != State::Idle
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// What should end up in the target app right now.
    pub fn output(&self) -> String {
        self.stop_phrase_output
            .clone()
            .unwrap_or_else(|| self.transcript.text())
    }

    /// What is typed into the target app right now: [`Controller::output`], or, with
    /// `type_interim` off, only the final part of it (the guess still being spoken is left out).
    pub fn typed_output(&self) -> String {
        match &self.stop_phrase_output {
            Some(kept) => kept.clone(),
            None if self.settings.type_interim => self.transcript.text(),
            None => self.transcript.finalized().to_string(),
        }
    }

    /// What the last finished session left in the app: the text typed (live) or pasted, or
    /// "" after a cancel.
    pub fn last_result(&self) -> &str {
        &self.last_result
    }

    /// Removes and returns the effects queued so far.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    // ------------------------------------------------------------- hotkey input

    pub fn key_down(&mut self, now: f64) {
        let a = self.gesture.key_down(now);
        self.apply(a, now);
    }

    pub fn key_up(&mut self, now: f64) {
        let a = self.gesture.key_up(now);
        self.apply(a, now);
    }

    /// Another key was pressed while the hotkey was down: it was a modifier, not dictation.
    pub fn other_key(&mut self, now: f64) {
        let a = self.gesture.other_key_pressed();
        self.apply(a, now);
    }

    /// Return or Enter during live dictation: you've taken over (sent the message, started a
    /// new line), so the session ends now and nothing more is typed. Words still being
    /// recognised are dropped. In paste-when-done mode nothing has been typed yet, so Return
    /// is ignored and your words are pasted when you finish.
    pub fn return_pressed(&mut self) {
        if !matches!(self.state, State::Starting | State::Listening)
            || self.settings.insert_mode != InsertMode::Live
        {
            return;
        }
        self.typing_frozen = true;
        self.gesture.reset();
        self.stop();
    }

    /// Start or stop from a menu or tray click.
    pub fn toggle_from_menu(&mut self, now: f64) {
        if self.is_active() {
            self.stop();
        } else {
            self.start(Trigger::Hotkey, now);
        }
        self.gesture.reset();
    }

    /// Start a voice-triggered session (S10 calls this when "Hey Jarvis" is heard, with the
    /// audio already flowing). Ends on a stop phrase, a tap, or silence.
    pub fn start_voice(&mut self, now: f64) {
        if self.state == State::Idle {
            self.start(Trigger::Voice, now);
        }
    }

    fn apply(&mut self, action: Action, now: f64) {
        match action {
            Action::Start => {
                if self.state == State::Listening && self.trigger == Trigger::Voice {
                    // A tap during voice dictation ends it.
                    self.gesture.reset();
                    self.stop();
                } else {
                    self.start(Trigger::Hotkey, now);
                }
            }
            Action::Stop => self.stop(),
            Action::Cancel => self.cancel(true),
            Action::None => {}
        }
    }

    // ------------------------------------------------------------- audio / recognizer input

    /// The audio source is running: the session is listening.
    pub fn audio_started(&mut self, now: f64) {
        if self.state != State::Starting {
            return;
        }
        self.set_state(State::Listening);
        self.started_at = now;
        self.last_speech_at = now;
        if self.cancel_requested {
            self.cancel(self.cancel_erases);
        } else if self.stop_requested {
            self.stop();
        }
    }

    /// The audio source could not start (microphone blocked, no device, ...).
    pub fn audio_failed(&mut self, message: &str) {
        if self.state != State::Starting {
            return;
        }
        self.effects.push(Effect::Status(message.to_string()));
        self.transcript = Transcript::new();
        self.typed.clear();
        self.gesture.reset();
        self.set_state(State::Idle);
    }

    /// The recognizer produced text for the session: an interim guess or a final segment.
    pub fn result(&mut self, text: &str, is_final: bool, now: f64) {
        if self.cancel_requested || self.state == State::Idle || self.typing_frozen {
            return;
        }
        let before = self.output();
        self.transcript.apply(text, is_final);
        if self.output() != before {
            self.last_speech_at = now;
        }
        // "Stop Jarvis" / "Thanks Jarvis": freeze the text before it and stop now.
        if self.stop_phrase_output.is_none() {
            if let Some(kept) = text_before_stop(&self.transcript.text()) {
                self.stop_phrase_output = Some(kept);
                self.type_current();
                self.stop();
                return;
            }
        }
        self.type_current();
    }

    /// The recognizer has delivered everything and the audio is closed (after
    /// [`Effect::StopAudio`] or [`Effect::CancelAudio`]).
    pub fn finished(&mut self) {
        if self.state != State::Finishing {
            return;
        }
        match self.ending {
            Ending::Commit => self.commit(),
            Ending::Cancel { erase } => {
                if erase && self.settings.insert_mode == InsertMode::Live {
                    self.type_text("");
                }
                self.transcript = Transcript::new();
            }
        }
        self.last_result = match (self.settings.insert_mode, self.ending) {
            (InsertMode::Live, _) => self.typed.clone(),
            (InsertMode::PasteWhenDone, Ending::Commit) => self.output(),
            (InsertMode::PasteWhenDone, _) => String::new(),
        };
        self.typed.clear();
        self.stop_phrase_output = None;
        self.gesture.reset();
        self.set_state(State::Idle);
    }

    /// Call about every 250 ms: ends voice-started sessions after silence.
    pub fn tick(&mut self, now: f64) {
        if self.state != State::Listening || self.trigger != Trigger::Voice {
            return;
        }
        let said = !self.output().is_empty();
        let quiet_for = if said {
            now - self.last_speech_at
        } else {
            now - self.started_at
        };
        let limit = if said {
            self.settings.silence_seconds
        } else {
            self.settings.nothing_said_timeout
        };
        if quiet_for > limit {
            self.stop();
        }
    }

    // ------------------------------------------------------------- lifecycle

    fn start(&mut self, trigger: Trigger, now: f64) {
        if self.state != State::Idle {
            return;
        }
        self.trigger = trigger;
        self.stop_requested = false;
        self.cancel_requested = false;
        self.cancel_erases = true;
        self.stop_phrase_output = None;
        self.typing_frozen = false;
        self.transcript = Transcript::new();
        self.typed.clear();
        self.started_at = now;
        self.last_speech_at = now;
        self.effects.push(Effect::Status(String::new()));
        self.set_state(State::Starting);
        self.effects.push(Effect::StartAudio);
    }

    fn stop(&mut self) {
        match self.state {
            State::Starting => {
                self.stop_requested = true;
                return;
            }
            State::Listening => {}
            _ => return,
        }
        self.ending = Ending::Commit;
        self.set_state(State::Finishing);
        self.effects.push(Effect::StopAudio);
    }

    /// The hotkey was used as an ordinary modifier: abandon, and erase anything typed.
    fn cancel(&mut self, erase: bool) {
        match self.state {
            State::Starting => {
                self.cancel_requested = true;
                self.cancel_erases = erase;
                return;
            }
            State::Listening => {}
            _ => return,
        }
        self.cancel_requested = true; // ignore any results still in flight
        self.ending = Ending::Cancel { erase };
        self.set_state(State::Finishing);
        self.effects.push(Effect::CancelAudio);
    }

    fn commit(&mut self) {
        if self.typing_frozen {
            return;
        }
        let text = self.output();
        match self.settings.insert_mode {
            InsertMode::Live => self.type_text(&text),
            InsertMode::PasteWhenDone => {
                if !text.is_empty() {
                    self.effects.push(Effect::Paste(text));
                }
            }
        }
    }

    fn type_current(&mut self) {
        if self.typing_frozen || self.settings.insert_mode != InsertMode::Live {
            return;
        }
        let out = self.typed_output();
        self.type_text(&out);
    }

    /// Turns "what is typed" into `target` with the fewest keystrokes, and remembers it.
    fn type_text(&mut self, target: &str) {
        let e = edit(&self.typed, target);
        if !e.is_empty() {
            self.typed = target.to_string();
            self.effects.push(Effect::Edit(e));
        }
    }

    fn set_state(&mut self, s: State) {
        if self.state != s {
            self.state = s;
            self.effects.push(Effect::StateChanged(s));
        }
    }
}
