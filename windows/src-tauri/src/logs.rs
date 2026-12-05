//! `%APPDATA%\Jarvis\logs\jarvis.log`: one line per event, UTC time stamps, rotated at
//! 1 MB (the previous file is kept as `jarvis.1.log`).
//!
//! **Never log what was said** (no transcripts, no typed text) and never window titles:
//! Copy diagnostics includes the last 200 lines. Only states, settings changes, timings,
//! device names and error messages go here.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 1_000_000;

static LOG: Mutex<Option<Logger>> = Mutex::new(None);

struct Logger {
    path: PathBuf,
    file: File,
}

/// Starts logging into `dir` (created if needed).
pub fn init(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("jarvis.log");
    let file = OpenOptions::new().create(true).append(true).open(&path)?;
    if let Ok(mut l) = LOG.lock() {
        *l = Some(Logger { path, file });
    }
    Ok(())
}

/// Appends one line. Does nothing before [`init`] (or if the disk refuses).
pub fn log(message: &str) {
    let line = format!(
        "{} {}\n",
        timestamp(SystemTime::now()),
        message.replace('\n', " ")
    );
    if cfg!(debug_assertions) {
        eprint!("{line}");
    }
    let Ok(mut guard) = LOG.lock() else {
        return;
    };
    let Some(l) = guard.as_mut() else {
        return;
    };
    if l.file.metadata().map(|m| m.len()).unwrap_or(0) > MAX_BYTES {
        let old = l.path.with_file_name("jarvis.1.log");
        let _ = std::fs::rename(&l.path, old);
        if let Ok(f) = OpenOptions::new().create(true).append(true).open(&l.path) {
            l.file = f;
        }
    }
    let _ = l.file.write_all(line.as_bytes());
}

/// The last `n` lines of the current log.
pub fn tail(n: usize) -> Vec<String> {
    let path = match LOG.lock() {
        Ok(g) => g.as_ref().map(|l| l.path.clone()),
        Err(_) => None,
    };
    let Some(path) = path else {
        return Vec::new();
    };
    let text = std::fs::read_to_string(path).unwrap_or_default();
    last_lines(&text, n)
}

pub fn last_lines(text: &str, n: usize) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

/// `2026-12-05 14:31:02Z`.
pub fn timestamp(t: SystemTime) -> String {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days as i64);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn timestamps() {
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01 00:00:00Z");
        let t = UNIX_EPOCH + Duration::from_secs(1_796_481_062); // 2026-12-05 14:31:02 UTC
        assert_eq!(timestamp(t), "2026-12-05 14:31:02Z");
        let leap = UNIX_EPOCH + Duration::from_secs(951_782_400); // 2000-02-29
        assert_eq!(&timestamp(leap)[..10], "2000-02-29");
    }

    #[test]
    fn last_lines_takes_the_end() {
        assert_eq!(last_lines("a\nb\nc\n", 2), vec!["b", "c"]);
        assert_eq!(last_lines("a", 5), vec!["a"]);
        assert!(last_lines("", 3).is_empty());
    }
}
