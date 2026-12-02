//! Port of `HotkeyGesture.swift`: one hotkey, two ways to use it.
//!
//! - **Push-to-talk:** hold the key, speak, release, and recording stops.
//! - **Tap to toggle:** a quick tap (shorter than `hold_threshold`) leaves recording
//!   on; tap again to stop.
//!
//! Recording starts on key-down in both cases. Time is always passed in; this
//! module never reads a clock.

/// The default tap/hold boundary, in seconds (Swift: `holdThreshold = 0.3`).
pub const DEFAULT_HOLD_THRESHOLD: f64 = 0.3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    Start,
    Stop,
    /// The key was used as a normal modifier (e.g. ⌥+arrow), not for dictation.
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    /// Recording; gesture not decided yet.
    Pressed {
        at: f64,
    },
    /// Tap-to-toggle: recording, key released.
    Latched,
    /// Stop sent on key-down, waiting for key-up.
    Stopping,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HotkeyGesture {
    pub hold_threshold: f64,
    phase: Phase,
}

impl Default for HotkeyGesture {
    fn default() -> Self {
        Self::new(DEFAULT_HOLD_THRESHOLD)
    }
}

impl HotkeyGesture {
    pub fn new(hold_threshold: f64) -> Self {
        Self {
            hold_threshold,
            phase: Phase::Idle,
        }
    }

    pub fn is_recording(&self) -> bool {
        matches!(self.phase, Phase::Pressed { .. } | Phase::Latched)
    }

    pub fn key_down(&mut self, t: f64) -> Action {
        match self.phase {
            Phase::Idle => {
                self.phase = Phase::Pressed { at: t };
                Action::Start
            }
            Phase::Latched => {
                self.phase = Phase::Stopping;
                Action::Stop
            }
            // Key repeat or duplicate event.
            Phase::Pressed { .. } | Phase::Stopping => Action::None,
        }
    }

    pub fn key_up(&mut self, t: f64) -> Action {
        match self.phase {
            Phase::Pressed { at } => {
                if t - at < self.hold_threshold {
                    self.phase = Phase::Latched;
                    return Action::None;
                }
                self.phase = Phase::Idle;
                Action::Stop
            }
            Phase::Stopping => {
                self.phase = Phase::Idle;
                Action::None
            }
            Phase::Idle | Phase::Latched => Action::None,
        }
    }

    /// Another key was pressed while the hotkey was held down, so it's being used
    /// as a modifier, not for dictation.
    pub fn other_key_pressed(&mut self) -> Action {
        if let Phase::Pressed { .. } = self.phase {
            self.phase = Phase::Idle;
            return Action::Cancel;
        }
        Action::None
    }

    /// Recording was stopped some other way (menu, error). Forget the gesture. If
    /// the key is still physically down, wait for its key-up before accepting a new
    /// press.
    pub fn reset(&mut self) {
        self.phase = if let Phase::Pressed { .. } = self.phase {
            Phase::Stopping
        } else {
            Phase::Idle
        };
    }
}
