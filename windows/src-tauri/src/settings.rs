//! `%APPDATA%\Jarvis\settings.json`. Keys match the Mac app's (`AppSettings`) where the
//! setting exists there; the Windows-only ones are `livePreview`, `engine` and
//! `engineThreads`. Launch at login is not stored: it is read from the registry (autostart).

// Some helpers are used only by the Windows dictation thread.
#![cfg_attr(not(windows), allow(dead_code))]

use jarvis_dictation::{InsertMode, Settings as ControllerSettings};
use jarvis_win::hotkey::HotkeyChoice;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    /// `right-ctrl`, `right-alt`, `caps-lock`, `insert`, `f13`…`f24` (D4).
    pub hotkey: String,
    /// `live` or `pasteWhenDone` (the Mac's values).
    pub insert_mode: String,
    pub play_sounds: bool,
    pub show_overlay: bool,
    /// Voice-started dictation stops after this much silence (used from S10, "Hey Jarvis").
    pub silence_seconds: f64,
    pub onboarding_done: bool,
    /// Windows only: show words while you speak (re-decodes the open phrase; costs CPU).
    pub live_preview: bool,
    /// Windows only: `parakeet` (default, D1) or `moonshine` (uses less memory).
    pub engine: String,
    /// Windows only: decode threads; 0 = automatic (2 on PCs with 4+ logical cores, D1).
    pub engine_threads: u32,
    /// Windows only: also type the in-progress guess and correct it in place, as the Mac
    /// does. Off (default since Round 2): each phrase is typed once it's final, because
    /// Notepad and browsers garbled the Backspace corrections.
    pub type_interim: bool,
    /// Windows only: keep a test report of each dictation (includes what was said). Off by
    /// default.
    pub tester_report: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            hotkey: HotkeyChoice::default().id(),
            insert_mode: "live".into(),
            play_sounds: true,
            show_overlay: true,
            silence_seconds: 3.0,
            onboarding_done: false,
            live_preview: true,
            engine: "parakeet".into(),
            engine_threads: 0,
            type_interim: false,
            tester_report: false,
        }
    }
}

pub const SILENCE_CHOICES: [f64; 5] = [2.0, 3.0, 5.0, 8.0, 12.0];

impl AppSettings {
    /// Reads the file; a missing or broken file gives the defaults (a broken one is kept
    /// aside as `settings.json.bad` so it isn't lost).
    pub fn load(path: &Path) -> AppSettings {
        let Ok(text) = std::fs::read_to_string(path) else {
            return AppSettings::default();
        };
        match serde_json::from_str::<AppSettings>(&text) {
            Ok(s) => s.normalized(),
            Err(_) => {
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                AppSettings::default()
            }
        }
    }

    /// Writes the file (via a temporary file, so a crash can't leave half a file).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)? + "\n")?;
        std::fs::rename(tmp, path)
    }

    /// Unknown values replaced by defaults, numbers clamped.
    pub fn normalized(mut self) -> AppSettings {
        let d = AppSettings::default();
        if HotkeyChoice::parse(&self.hotkey).is_none() {
            self.hotkey = d.hotkey;
        }
        if self.insert_mode != "live" && self.insert_mode != "pasteWhenDone" {
            self.insert_mode = d.insert_mode;
        }
        if self.engine != "parakeet" && self.engine != "moonshine" {
            self.engine = d.engine;
        }
        if !self.silence_seconds.is_finite() {
            self.silence_seconds = d.silence_seconds;
        }
        self.silence_seconds = self.silence_seconds.clamp(1.0, 30.0);
        self.engine_threads = self.engine_threads.min(8);
        self
    }

    /// Falls back to Parakeet when the chosen engine's files aren't in this installation
    /// (the installer ships only Parakeet), so a saved choice can never stop the app working.
    pub fn with_installed_engine(mut self, moonshine_installed: bool) -> AppSettings {
        if self.engine == "moonshine" && !moonshine_installed {
            self.engine = AppSettings::default().engine;
        }
        self
    }

    pub fn hotkey_choice(&self) -> HotkeyChoice {
        HotkeyChoice::parse(&self.hotkey).unwrap_or_default()
    }

    pub fn paste_mode(&self) -> bool {
        self.insert_mode == "pasteWhenDone"
    }

    pub fn controller(&self) -> ControllerSettings {
        ControllerSettings {
            insert_mode: if self.paste_mode() {
                InsertMode::PasteWhenDone
            } else {
                InsertMode::Live
            },
            silence_seconds: self.silence_seconds,
            type_interim: self.type_interim,
            ..ControllerSettings::default()
        }
    }

    /// Decode threads for this PC (D1: 2 when there are at least 4 logical cores).
    pub fn threads(&self, logical_cores: usize) -> i32 {
        match self.engine_threads {
            0 if logical_cores >= 4 => 2,
            0 => 1,
            n => n as i32,
        }
    }

    /// Live preview runs only in live typing (paste mode shows nothing until the end).
    pub fn preview_enabled(&self) -> bool {
        self.live_preview && !self.paste_mode()
    }

    /// Changes that need the speech engine reloaded (4–5 s), done only while idle.
    pub fn needs_new_engine(&self, other: &AppSettings) -> bool {
        self.engine != other.engine || self.engine_threads != other.engine_threads
    }
}

/// Whether the Moonshine model's files are next to the app (or in the developer's vendor
/// folder).
pub fn moonshine_installed() -> bool {
    jarvis_engine::ModelFiles::moonshine(&jarvis_engine::default_models_dir()).is_installed()
}

/// `%APPDATA%\Jarvis` on Windows. Elsewhere (developing the UI on a Mac) a folder in the
/// home directory, so the Mac app's own settings are never touched.
pub fn data_dir() -> PathBuf {
    if cfg!(windows) {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("Jarvis");
        }
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .unwrap_or_default();
    PathBuf::from(home).join(".jarvis-windows-dev")
}

pub fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "jarvis-settings-test-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("settings.json")
    }

    #[test]
    fn defaults_follow_the_decisions() {
        let s = AppSettings::default();
        assert_eq!(s.hotkey_choice(), HotkeyChoice::RightCtrl);
        assert_eq!(s.engine, "parakeet");
        assert!(s.live_preview && s.play_sounds && s.show_overlay);
        assert_eq!(s.threads(12), 2);
        assert_eq!(s.threads(2), 1);
        assert_eq!(s.controller().insert_mode, InsertMode::Live);
        assert!(
            !s.controller().type_interim,
            "phrases are typed once final (Round 2)"
        );
        assert!(!s.tester_report);
    }

    #[test]
    fn keys_match_the_mac() {
        let v = serde_json::to_value(AppSettings::default()).unwrap();
        for k in [
            "hotkey",
            "insertMode",
            "playSounds",
            "showOverlay",
            "silenceSeconds",
            "onboardingDone",
        ] {
            assert!(v.get(k).is_some(), "{k}");
        }
        let s: AppSettings =
            serde_json::from_str(r#"{"insertMode":"pasteWhenDone","silenceSeconds":5}"#).unwrap();
        assert!(s.paste_mode());
        assert!(!s.preview_enabled(), "no preview in paste mode");
        assert_eq!(s.controller().silence_seconds, 5.0);
        assert_eq!(s.hotkey, "right-ctrl", "missing keys take defaults");
    }

    #[test]
    fn save_and_load_round_trip() {
        let p = temp("roundtrip");
        let s = AppSettings {
            hotkey: "f13".into(),
            engine: "moonshine".into(),
            engine_threads: 1,
            ..AppSettings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(AppSettings::load(&p), s);
        assert!(!p.with_extension("json.tmp").exists());
    }

    #[test]
    fn broken_or_odd_files_fall_back_safely() {
        let p = temp("broken");
        std::fs::write(&p, "{ not json").unwrap();
        assert_eq!(AppSettings::load(&p), AppSettings::default());
        assert!(p.with_extension("json.bad").exists(), "kept aside");

        let p = temp("odd");
        std::fs::write(
            &p,
            r#"{"hotkey":"left-shift","insertMode":"shout","engine":"whisper","silenceSeconds":999,"engineThreads":64,"extra":1}"#,
        )
        .unwrap();
        let s = AppSettings::load(&p);
        assert_eq!(s.hotkey, "right-ctrl");
        assert_eq!(s.insert_mode, "live");
        assert_eq!(s.engine, "parakeet");
        assert_eq!(s.silence_seconds, 30.0);
        assert_eq!(s.engine_threads, 8);
        assert_eq!(
            AppSettings::load(&temp("missing").with_file_name("none.json")),
            AppSettings::default()
        );
    }

    #[test]
    fn a_missing_engine_falls_back_to_parakeet() {
        let s = AppSettings {
            engine: "moonshine".into(),
            ..AppSettings::default()
        };
        assert_eq!(s.clone().with_installed_engine(false).engine, "parakeet");
        assert_eq!(s.with_installed_engine(true).engine, "moonshine");
        let d = AppSettings::default();
        assert_eq!(d.clone().with_installed_engine(false), d);
    }

    #[test]
    fn engine_reload_only_for_engine_changes() {
        let a = AppSettings::default();
        let mut b = a.clone();
        b.hotkey = "f14".into();
        b.live_preview = false;
        assert!(!a.needs_new_engine(&b));
        b.engine = "moonshine".into();
        assert!(a.needs_new_engine(&b));
    }
}
