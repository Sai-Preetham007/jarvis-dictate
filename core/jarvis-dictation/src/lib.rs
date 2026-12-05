//! Jarvis dictation: the behaviour of the Mac's `DictationController` as a platform-free
//! pipeline, built and tested entirely off-device.
//!
//! * [`Controller`] is the session state machine with no I/O (hotkey events, results and
//!   timer ticks in; [`Effect`]s out).
//! * [`Dictation`] wires a controller to the world through five small traits: [`Events`]
//!   (hotkey input), [`AudioSource`], [`Recognizer`] (speech to text), [`TextSink`] (typing)
//!   and [`Overlay`], plus a [`Clock`]. The Windows app (S05+) implements them with Win32
//!   and WASAPI; the tests implement them with fakes and WAV files ([`testing`]).
//! * [`EngineRecognizer`] is the real [`Recognizer`]: Silero VAD, Parakeet or Moonshine per
//!   speech segment, and optional **live preview** (re-decode the open segment about every
//!   600 ms so the text appears while you speak and is corrected in place).

mod controller;
mod driver;
mod punctuate;
mod recognizer;
pub mod testing;

pub use controller::{Controller, Effect, InsertMode, Settings, State, Trigger};
pub use driver::{level_of, Dictation};
pub use jarvis_core::TextEdit;
pub use punctuate::Punctuator;
pub use recognizer::{EngineRecognizer, PreviewConfig, RecognizerStats};

/// Seconds on a monotonic clock. The real clock is `Instant`-based; tests use a fake.
pub trait Clock {
    fn now(&self) -> f64;
}

/// 16 kHz mono f32 audio, non-blocking.
pub trait AudioSource {
    /// Opens the device. `Err` carries a message fit for the overlay ("Microphone is blocked...").
    fn start(&mut self) -> Result<(), String>;
    fn stop(&mut self);
    /// The samples captured since the last call (possibly none).
    fn read(&mut self) -> Vec<f32>;
}

/// Types into the focused app.
pub trait TextSink {
    /// A new dictation is starting: the app in front now is the one its text belongs to.
    /// The Windows sink locks onto that window, so corrections never go into another app.
    fn begin(&mut self) {}
    /// Press Backspace `edit.backspaces` times, then type `edit.insert`.
    fn edit(&mut self, edit: &TextEdit);
    /// Put `text` in the app in one go (clipboard + Ctrl+V; restore the clipboard).
    fn paste(&mut self, text: &str);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    HotkeyDown,
    HotkeyUp,
    /// Another key went down while the hotkey was held.
    OtherKey,
    /// Return or Enter.
    Return,
    /// Tray or menu "start/stop dictation".
    MenuToggle,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputEvent {
    /// When it happened, on the [`Clock`]'s timeline.
    pub at: f64,
    pub kind: InputKind,
}

/// Hotkey and keyboard input, already reduced to the events above.
pub trait Events {
    fn poll(&mut self) -> Vec<InputEvent>;
}

/// Speech to text. Feed audio, get text: interim guesses (`is_final == false`, each replacing
/// the last) and final segments (appended).
pub trait Recognizer {
    /// Forget everything and start a fresh session.
    fn reset(&mut self);
    fn accept(&mut self, samples: &[f32]) -> Vec<Update>;
    /// The audio has ended: flush and return what is left.
    fn finish(&mut self) -> Vec<Update>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub text: String,
    pub is_final: bool,
}

/// What the overlay and tray show. All methods are optional.
pub trait Overlay {
    fn state(&mut self, _state: State) {}
    fn status(&mut self, _message: &str) {}
    /// Microphone level, 0.0 to 1.0.
    fn level(&mut self, _level: f32) {}
}

/// An [`Overlay`] that shows nothing.
pub struct NoOverlay;
impl Overlay for NoOverlay {}
