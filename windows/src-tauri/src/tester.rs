//! The tester report. When "Keep a test report" is on, every dictation adds one record to
//! `%APPDATA%\Jarvis\test-report.jsonl`: the app it typed into, the settings, what was heard,
//! what was typed, the keystrokes sent, problems, and whether the text that landed in the app
//! matches (read back with UI Automation). "Save Test Report" turns those records, the
//! diagnostics and CPU/RAM measurements into one readable file on the Desktop.
//!
//! The records contain what was said, which is why they live in their own file, never in
//! `jarvis.log`, and only while the switch is on. Nothing is sent anywhere.

// Records are written by the Windows dictation thread only.
#![cfg_attr(not(windows), allow(dead_code))]

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The records file stops growing at this size (the oldest half is dropped).
const MAX_BYTES: u64 = 2_000_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Record {
    pub time: String,
    /// "notepad.exe" (the program, never a window title).
    pub app: String,
    pub insert_mode: String,
    /// "Correct words as I speak" (typing the in-progress guess).
    pub type_interim: bool,
    pub live_preview: bool,
    pub engine: String,
    pub seconds: f64,
    pub heard: String,
    /// What the session left in the app (typed or pasted).
    pub typed: String,
    pub edits: u32,
    pub backspaces: u32,
    pub characters: u32,
    pub pastes: u32,
    pub short_sends: u32,
    pub problems: Vec<String>,
    /// "intact", "different" or "unknown: <reason>".
    pub landed: String,
    /// When different: the end of the field's text.
    pub field_tail: String,
}

pub fn records_path(data_dir: &Path) -> PathBuf {
    data_dir.join("test-report.jsonl")
}

/// Appends one record (dropping the oldest half when the file gets big).
pub fn append(path: &Path, record: &Record) -> std::io::Result<()> {
    let line = serde_json::to_string(record)? + "\n";
    if std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) > MAX_BYTES {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let keep = lines[lines.len() / 2..].join("\n") + "\n";
        std::fs::write(path, keep)?;
    }
    use std::io::Write;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(line.as_bytes())
}

pub fn read_all(path: &Path) -> Vec<Record> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// CPU use measured by the dictation thread, one sample a minute (% of one core).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Perf {
    pub idle_samples: Vec<f64>,
    pub active_samples: Vec<f64>,
}

pub static PERF: Mutex<Perf> = Mutex::new(Perf {
    idle_samples: Vec::new(),
    active_samples: Vec::new(),
});

/// Records a minute's CPU use (the last 120 of each kind are kept).
pub fn note_cpu(idle: bool, percent: f64) {
    if let Ok(mut p) = PERF.lock() {
        let v = if idle {
            &mut p.idle_samples
        } else {
            &mut p.active_samples
        };
        v.push(percent);
        if v.len() > 120 {
            v.remove(0);
        }
    }
}

fn summary(v: &[f64]) -> String {
    if v.is_empty() {
        return "no full minute measured yet".into();
    }
    let avg = v.iter().sum::<f64>() / v.len() as f64;
    let max = v.iter().cloned().fold(0.0, f64::max);
    format!(
        "average {avg:.1}%, highest {max:.1}% over {} minute(s)",
        v.len()
    )
}

/// The Desktop file.
pub fn render(
    version: &str,
    recording_on: bool,
    perf: &Perf,
    peak_ram_mb: Option<f64>,
    diagnostics: &str,
    records: &[Record],
) -> String {
    let mut o = String::new();
    o.push_str(&format!("JARVIS DICTATE TEST REPORT (version {version})\n"));
    o.push_str(
        "Contains what was said during the recorded dictations. Nothing was sent anywhere.\n\n",
    );
    let intact = records.iter().filter(|r| r.landed == "intact").count();
    let different = records.iter().filter(|r| r.landed == "different").count();
    o.push_str(&format!(
        "Dictations recorded: {} ({intact} landed intact, {different} landed different, {} could not be checked)\n",
        records.len(),
        records.len() - intact - different
    ));
    if !recording_on {
        o.push_str("Recording of dictations is OFF: turn on Settings → Testing → \"Keep a test report\".\n");
    }
    o.push_str(&format!(
        "CPU while idle:      {} (target: 2% or less)\n",
        summary(&perf.idle_samples)
    ));
    o.push_str(&format!(
        "CPU while dictating: {}\n",
        summary(&perf.active_samples)
    ));
    o.push_str(&format!(
        "Peak memory:         {}\n\n",
        peak_ram_mb.map_or("unknown".into(), |m| format!(
            "{m:.0} MB (target: about 600 MB)"
        ))
    ));

    o.push_str("=== DICTATIONS (newest last)\n");
    for (i, r) in records.iter().enumerate() {
        o.push_str(&format!(
            "\n#{} {}  {}  [{}]\n",
            i + 1,
            r.time,
            if r.app.is_empty() { "?" } else { &r.app },
            r.landed.to_uppercase()
        ));
        o.push_str(&format!(
            "   settings: {}, correct-as-I-speak {}, preview {}, {}; {:.1} s\n",
            r.insert_mode,
            if r.type_interim { "on" } else { "off" },
            if r.live_preview { "on" } else { "off" },
            r.engine,
            r.seconds
        ));
        o.push_str(&format!("   heard:  {:?}\n", r.heard));
        o.push_str(&format!("   typed:  {:?}\n", r.typed));
        if r.landed == "different" {
            o.push_str(&format!("   in app: {:?}\n", r.field_tail));
        }
        o.push_str(&format!(
            "   keys:   {} edit(s), {} Backspace(s), {} character(s), {} paste(s){}\n",
            r.edits,
            r.backspaces,
            r.characters,
            r.pastes,
            if r.short_sends > 0 {
                format!(", {} blocked send(s)", r.short_sends)
            } else {
                String::new()
            }
        ));
        for p in &r.problems {
            o.push_str(&format!("   problem: {p}\n"));
        }
    }
    o.push_str("\n=== DIAGNOSTICS\n");
    o.push_str(diagnostics);
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(landed: &str) -> Record {
        Record {
            time: "2026-12-06 10:00:00Z".into(),
            app: "notepad.exe".into(),
            insert_mode: "live".into(),
            engine: "parakeet".into(),
            heard: "Hello world.".into(),
            typed: "Hello world.".into(),
            edits: 1,
            characters: 12,
            landed: landed.into(),
            field_tail: if landed == "different" {
                "Helo wrld.".into()
            } else {
                String::new()
            },
            ..Record::default()
        }
    }

    #[test]
    fn records_round_trip_through_the_file() {
        let dir = std::env::temp_dir().join(format!("jarvis-tester-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = records_path(&dir);
        append(&p, &record("intact")).unwrap();
        append(&p, &record("different")).unwrap();
        let all = read_all(&p);
        assert_eq!(all.len(), 2);
        assert_eq!(all[1], record("different"));
    }

    #[test]
    fn the_report_counts_and_shows_what_landed() {
        let perf = Perf {
            idle_samples: vec![0.5, 1.5],
            active_samples: vec![],
        };
        let r = render(
            "1.0.0-alpha.2",
            true,
            &perf,
            Some(612.0),
            "DIAG",
            &[record("intact"), record("different")],
        );
        for want in [
            "1 landed intact, 1 landed different, 0 could not be checked",
            "average 1.0%, highest 1.5% over 2 minute(s)",
            "no full minute measured yet",
            "612 MB",
            "notepad.exe  [DIFFERENT]",
            "in app: \"Helo wrld.\"",
            "=== DIAGNOSTICS\nDIAG",
        ] {
            assert!(r.contains(want), "missing {want:?} in\n{r}");
        }
        assert!(render("x", false, &perf, None, "", &[]).contains("Recording of dictations is OFF"));
    }

    #[test]
    fn cpu_samples_are_capped() {
        for _ in 0..130 {
            note_cpu(true, 1.0);
        }
        assert_eq!(PERF.lock().unwrap().idle_samples.len(), 120);
    }
}
