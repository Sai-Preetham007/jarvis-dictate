//! Jarvis Dictate on Windows: the Win32 side of the [`jarvis_dictation`] traits.
//!
//! * [`hotkey`]: a low-level keyboard hook (`WH_KEYBOARD_LL`) on its own thread, the
//!   [`jarvis_dictation::Events`] source.
//! * [`inject`]: `SendInput` typing (Unicode, Backspace corrections) and clipboard paste, the
//!   [`jarvis_dictation::TextSink`]. Locks onto the window a dictation started in and never
//!   types into an app running as administrator (UIPI); both are reported, not silent.
//! * [`audio`]: WASAPI capture through `cpal`, resampled to 16 kHz mono, the
//!   [`jarvis_dictation::AudioSource`].
//! * [`mic_privacy`]: the Settings → Privacy → Microphone switches.
//! * [`window`] and [`sound`]: for the app (S06): an overlay that never takes the focus, the
//!   app that was in front before the tray menu, and the start/stop sounds.
//!
//! Each module keeps its decisions in pure code (key filtering, keystroke encoding and
//! batching, resampling, the privacy rules) that compiles and is unit-tested on every
//! platform. Only the thin Win32 layer is `#[cfg(windows)]`.

pub mod audio;
pub mod hotkey;
pub mod inject;
pub mod mic_privacy;
pub mod readback;
pub mod sound;
pub mod typing_test;
pub mod window;

use jarvis_dictation::Clock;
use std::time::Instant;

/// Seconds since the clock was made, on a monotonic timeline. `Copy`, so the hotkey thread
/// stamps key events on the same timeline the dictation driver reads.
#[derive(Debug, Clone, Copy)]
pub struct MonotonicClock {
    origin: Instant,
}

impl MonotonicClock {
    pub fn new() -> Self {
        MonotonicClock {
            origin: Instant::now(),
        }
    }
}

impl Default for MonotonicClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for MonotonicClock {
    fn now(&self) -> f64 {
        self.origin.elapsed().as_secs_f64()
    }
}

/// Virtual-key codes used here (winuser.h), so the pure code doesn't need `windows-sys`.
pub mod vk {
    pub const BACK: u16 = 0x08;
    pub const RETURN: u16 = 0x0D;
    pub const CAPITAL: u16 = 0x14;
    pub const INSERT: u16 = 0x2D;
    pub const V: u16 = 0x56;
    pub const LWIN: u16 = 0x5B;
    pub const RWIN: u16 = 0x5C;
    pub const F13: u16 = 0x7C;
    pub const F24: u16 = 0x87;
    pub const LSHIFT: u16 = 0xA0;
    pub const RSHIFT: u16 = 0xA1;
    pub const LCONTROL: u16 = 0xA2;
    pub const RCONTROL: u16 = 0xA3;
    pub const LMENU: u16 = 0xA4;
    pub const RMENU: u16 = 0xA5;
    /// Unassigned. Pressed between an Alt or Win key going down and up, so letting go of it
    /// doesn't open the menu bar or the Start menu.
    pub const MASK: u16 = 0xE8;
}

/// `dwExtraInfo` on every key event this crate injects ("JARV", as on the Mac).
pub const EVENT_MARKER: usize = 0x4A41_5256;
