//! Fakes for tests and the demo: a clock you advance by hand, scripted hotkey input, audio
//! from a WAV, a recognizer that replays a script, and a "screen" that records what was typed.
//! Cheap to clone (they share their state), so a test keeps a handle after handing one to
//! [`crate::Dictation`].

use crate::{
    AudioSource, Clock, Dictation, Events, InputEvent, InputKind, Overlay, Recognizer, State,
    TextEdit, TextSink, Update,
};
use jarvis_core::unicode::graphemes;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

// ---------------------------------------------------------------- clock

#[derive(Clone, Default)]
pub struct FakeClock(Rc<Cell<f64>>);

impl FakeClock {
    pub fn advance(&self, seconds: f64) {
        self.0.set(self.0.get() + seconds);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> f64 {
        self.0.get()
    }
}

// ---------------------------------------------------------------- screen (TextSink)

/// What happened in the target app, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Typed {
    Edit { backspaces: usize, insert: String },
    Paste(String),
}

#[derive(Default)]
struct ScreenState {
    text: String,
    log: Vec<Typed>,
    over_deleted: bool,
}

/// A text box: applies edits like a real one (a Backspace removes one visible character)
/// and keeps a log.
#[derive(Clone, Default)]
pub struct ScreenSink(Rc<RefCell<ScreenState>>);

impl ScreenSink {
    pub fn text(&self) -> String {
        self.0.borrow().text.clone()
    }
    pub fn log(&self) -> Vec<Typed> {
        self.0.borrow().log.clone()
    }
    /// Total characters typed (inserts) over the whole session, never counting backspaces.
    pub fn everything_typed(&self) -> String {
        self.0
            .borrow()
            .log
            .iter()
            .map(|t| match t {
                Typed::Edit { insert, .. } => insert.as_str(),
                Typed::Paste(p) => p.as_str(),
            })
            .collect()
    }
    /// True if a Backspace was ever pressed with nothing of ours left to delete.
    pub fn over_deleted(&self) -> bool {
        self.0.borrow().over_deleted
    }
    pub fn backspaces(&self) -> usize {
        self.0
            .borrow()
            .log
            .iter()
            .map(|t| match t {
                Typed::Edit { backspaces, .. } => *backspaces,
                _ => 0,
            })
            .sum()
    }
}

impl TextSink for ScreenSink {
    fn edit(&mut self, e: &TextEdit) {
        let mut s = self.0.borrow_mut();
        let g = graphemes(&s.text).len();
        if e.backspaces > g {
            s.over_deleted = true;
        }
        let keep: String = graphemes(&s.text)
            .into_iter()
            .take(g.saturating_sub(e.backspaces))
            .collect();
        s.text = keep + &e.insert;
        s.log.push(Typed::Edit {
            backspaces: e.backspaces,
            insert: e.insert.clone(),
        });
    }

    fn paste(&mut self, text: &str) {
        let mut s = self.0.borrow_mut();
        s.text.push_str(text);
        s.log.push(Typed::Paste(text.to_string()));
    }
}

// ---------------------------------------------------------------- hotkey input

/// Hotkey events that become due as the [`FakeClock`] passes their time.
#[derive(Clone)]
pub struct ScriptedEvents {
    clock: FakeClock,
    queue: Rc<RefCell<VecDeque<InputEvent>>>,
}

impl ScriptedEvents {
    pub fn new(clock: &FakeClock) -> Self {
        ScriptedEvents {
            clock: clock.clone(),
            queue: Rc::default(),
        }
    }
    /// Schedules an event at time `at` (events must be added in time order).
    pub fn at(&self, at: f64, kind: InputKind) -> &Self {
        self.queue.borrow_mut().push_back(InputEvent { at, kind });
        self
    }
}

impl Events for ScriptedEvents {
    fn poll(&mut self) -> Vec<InputEvent> {
        let now = self.clock.now();
        let mut q = self.queue.borrow_mut();
        let mut due = Vec::new();
        while q.front().is_some_and(|e| e.at <= now + 1e-9) {
            due.push(q.pop_front().unwrap());
        }
        due
    }
}

// ---------------------------------------------------------------- audio

#[derive(Default)]
struct AudioState {
    queue: VecDeque<f32>,
    start_error: Option<String>,
    running: bool,
    starts: u32,
}

/// An audio source you fill by hand with [`FakeAudio::push`].
#[derive(Clone, Default)]
pub struct FakeAudio(Rc<RefCell<AudioState>>);

impl FakeAudio {
    pub fn push(&self, samples: &[f32]) {
        self.0.borrow_mut().queue.extend(samples.iter().copied());
    }
    pub fn fail_to_start(&self, message: &str) {
        self.0.borrow_mut().start_error = Some(message.to_string());
    }
    pub fn is_running(&self) -> bool {
        self.0.borrow().running
    }
    pub fn starts(&self) -> u32 {
        self.0.borrow().starts
    }
}

impl AudioSource for FakeAudio {
    fn start(&mut self) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        match s.start_error.clone() {
            Some(e) => Err(e),
            None => {
                s.running = true;
                s.starts += 1;
                Ok(())
            }
        }
    }
    fn stop(&mut self) {
        self.0.borrow_mut().running = false;
    }
    fn read(&mut self) -> Vec<f32> {
        self.0.borrow_mut().queue.drain(..).collect()
    }
}

/// A WAV played into the session from the moment it starts: `chunk` samples per read, then
/// optional silence, then nothing.
pub struct WavAudio {
    samples: Vec<f32>,
    pos: usize,
    chunk: usize,
    running: bool,
}

impl WavAudio {
    /// `samples` at 16 kHz, `chunk_seconds` of audio per `read` (match the step size).
    pub fn new(mut samples: Vec<f32>, chunk_seconds: f64, trailing_silence_seconds: f64) -> Self {
        samples.extend(std::iter::repeat(0.0).take((trailing_silence_seconds * 16_000.0) as usize));
        WavAudio {
            samples,
            pos: 0,
            chunk: (chunk_seconds * 16_000.0) as usize,
            running: false,
        }
    }
    pub fn total_seconds(&self) -> f64 {
        self.samples.len() as f64 / 16_000.0
    }
}

impl AudioSource for WavAudio {
    fn start(&mut self) -> Result<(), String> {
        self.running = true;
        self.pos = 0;
        Ok(())
    }
    fn stop(&mut self) {
        self.running = false;
    }
    fn read(&mut self) -> Vec<f32> {
        if !self.running {
            return Vec::new();
        }
        let end = (self.pos + self.chunk).min(self.samples.len());
        let out = self.samples[self.pos..end].to_vec();
        self.pos = end;
        out
    }
}

// ---------------------------------------------------------------- recognizer

/// Replays a script: each update is released once that many seconds of audio have been fed.
/// `finish_updates` come out when the audio ends.
#[derive(Clone, Default)]
pub struct ScriptedRecognizer {
    script: Rc<RefCell<Vec<(f64, Update)>>>,
    finish_updates: Rc<RefCell<Vec<Update>>>,
    fed: Rc<Cell<f64>>,
    next: Rc<Cell<usize>>,
}

impl ScriptedRecognizer {
    pub fn say(&self, at_audio_seconds: f64, text: &str, is_final: bool) -> &Self {
        self.script.borrow_mut().push((
            at_audio_seconds,
            Update {
                text: text.into(),
                is_final,
            },
        ));
        self
    }
    /// Forgets the script (for a second session in the same test).
    pub fn clear(&self) -> &Self {
        self.script.borrow_mut().clear();
        self.finish_updates.borrow_mut().clear();
        self
    }
    pub fn on_finish(&self, text: &str, is_final: bool) -> &Self {
        self.finish_updates.borrow_mut().push(Update {
            text: text.into(),
            is_final,
        });
        self
    }
}

impl Recognizer for ScriptedRecognizer {
    fn reset(&mut self) {
        self.fed.set(0.0);
        self.next.set(0);
    }
    fn accept(&mut self, samples: &[f32]) -> Vec<Update> {
        self.fed
            .set(self.fed.get() + samples.len() as f64 / 16_000.0);
        let script = self.script.borrow();
        let mut out = Vec::new();
        while let Some((at, u)) = script.get(self.next.get()) {
            if *at > self.fed.get() + 1e-9 {
                break;
            }
            out.push(u.clone());
            self.next.set(self.next.get() + 1);
        }
        out
    }
    fn finish(&mut self) -> Vec<Update> {
        // Whatever the script has not released yet is *not* delivered; only `on_finish` is.
        self.finish_updates.borrow().clone()
    }
}

// ---------------------------------------------------------------- overlay

/// Records the overlay's states and status messages.
#[derive(Clone, Default)]
pub struct RecordingOverlay {
    pub states: Rc<RefCell<Vec<State>>>,
    pub statuses: Rc<RefCell<Vec<String>>>,
}

impl Overlay for RecordingOverlay {
    fn state(&mut self, state: State) {
        self.states.borrow_mut().push(state);
    }
    fn status(&mut self, message: &str) {
        self.statuses.borrow_mut().push(message.to_string());
    }
}

// ---------------------------------------------------------------- stepping

/// Advances the fake clock by `step` and runs one pipeline step, `seconds / step` times.
pub fn run_for<A, T, E, R, O>(d: &mut Dictation<A, T, FakeClock, E, R, O>, seconds: f64, step: f64)
where
    A: AudioSource,
    T: TextSink,
    E: Events,
    R: Recognizer,
    O: Overlay,
{
    let n = (seconds / step).round() as usize;
    for _ in 0..n {
        d.clock.advance(step);
        d.step();
    }
}
