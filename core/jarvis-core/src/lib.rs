//! Jarvis shared core.
//!
//! Pure logic only: no FFI, no ONNX, no operating-system APIs. Phase 0 (W2) ports
//! `Sources/JarvisCore` from Jarvis 1.1 so it behaves *exactly* like the Swift
//! original, proven by replaying a recording of the unchanged Swift code
//! (`tests/golden/`).
//!
//! Swift semantics the port reproduces (see [`unicode`] and [`icu`]):
//! - a "character" is an extended grapheme cluster;
//! - two characters are equal when canonically equivalent (`é` == `e` + U+0301);
//! - `Character.isWhitespace` / `isLetter` look at the cluster's **first** scalar;
//! - `NSRegularExpression` (ICU) `\b` skips combining marks and format characters,
//!   unlike the Rust `regex` crate, so the `\b` patterns are matched by hand;
//! - `NSString` lengths and ranges count **UTF-16 code units**.

pub mod hotkey;
pub mod icu;
pub mod text;
pub mod unicode;
pub mod voice;

pub use hotkey::{Action, HotkeyGesture, DEFAULT_HOLD_THRESHOLD};
pub use text::{edit, TextEdit, Transcript};
pub use voice::cancel_phrase::{is_cancel, InteractionMode};
pub use voice::stop_phrase::text_before_stop;
pub use voice::voice_match::{centroid, cosine, normalized, trim_silence, DEFAULT_PAD};
pub use voice::wake_phrase::{
    contains, count, tail, text_after_wake, text_after_wake_at, time_range, DEFAULT_TAIL_WORDS,
    DEFAULT_WINDOW,
};
pub use voice::TimedWord;
