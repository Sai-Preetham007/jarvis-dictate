//! The typing test (`jarvis-win-cli --type-test <fixtures>`): replays a recorded dictation's
//! edits into real apps with the real [`crate::inject::SendInputSink`], reads back what landed
//! (Ctrl+A, Ctrl+C), and compares it with what should be there.
//!
//! The fixtures come from `jarvis-dictate-demo --edits-out` on `test_wavs/0.wav`:
//! `typing-live.txt` is alpha.1's live typing (12 edits, 173 Backspaces) and
//! `typing-finals.txt` is finals-only typing (3 appends). Round 2 found Notepad and browsers
//! garbling the live kind; CI runs this on Windows to see whether that reproduces there and
//! whether the new way is clean.

use jarvis_core::TextEdit;

/// A recorded dictation: the edits in order and the text they should leave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recording {
    pub edits: Vec<TextEdit>,
    pub result: String,
}

/// Reads the `--edits-out` format: `<backspaces>\t<text>` per edit, then `RESULT\t<text>`.
pub fn parse_recording(text: &str) -> Result<Recording, String> {
    let mut edits = Vec::new();
    let mut result = None;
    for (n, line) in text.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let (head, rest) = line
            .split_once('\t')
            .ok_or(format!("line {}: no tab", n + 1))?;
        if head == "RESULT" {
            result = Some(rest.to_string());
        } else {
            let backspaces = head
                .parse()
                .map_err(|_| format!("line {}: bad count {head:?}", n + 1))?;
            edits.push(TextEdit {
                backspaces,
                insert: rest.to_string(),
            });
        }
    }
    Ok(Recording {
        edits,
        result: result.ok_or("no RESULT line")?,
    })
}

/// Text read back from an app, made comparable: Windows line ends and trailing white space
/// don't count.
pub fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").trim_end().to_string()
}

/// Where two texts first differ (in characters), for the report.
pub fn first_difference(a: &str, b: &str) -> Option<usize> {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i))
}

#[cfg(windows)]
pub use win::run;

#[cfg(windows)]
mod win {
    use super::*;
    use crate::inject::{self, KeyEvent, SendInputSink};
    use crate::{vk, window};
    use jarvis_dictation::TextSink;
    use std::path::Path;
    use std::process::{Child, Command};
    use std::time::Duration;

    const TITLE: &str = "JarvisTypingTest";

    struct Target {
        name: &'static str,
        child: Child,
        hwnd: isize,
    }

    impl Drop for Target {
        fn drop(&mut self) {
            let _ = self.child.kill();
        }
    }

    fn key(vk: u16, up: bool) -> KeyEvent {
        KeyEvent::Key { vk, up }
    }

    fn ctrl(letter: u16) -> Vec<KeyEvent> {
        vec![
            key(vk::LCONTROL, false),
            key(letter, false),
            key(letter, true),
            key(vk::LCONTROL, true),
        ]
    }

    fn wait_for_window(part: &str) -> Option<isize> {
        for _ in 0..100 {
            if let Some(h) = window::find_window_titled(part) {
                return Some(h);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        None
    }

    fn open(name: &'static str, dir: &Path) -> Result<Target, String> {
        let (child, part) = match name {
            "notepad" => (Command::new("notepad.exe").spawn(), "Notepad"),
            _ => {
                let page = dir.join("typing-test.html");
                std::fs::write(
                    &page,
                    format!(
                        "<!doctype html><title>{TITLE}</title>\
                         <textarea autofocus style='width:95vw;height:90vh'></textarea>"
                    ),
                )
                .map_err(|e| e.to_string())?;
                let edge = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";
                let profile = dir.join("edge-profile");
                (
                    Command::new(edge)
                        .arg(format!("--app=file:///{}", page.display()))
                        .arg(format!("--user-data-dir={}", profile.display()))
                        .args([
                            "--no-first-run",
                            "--no-default-browser-check",
                            "--disable-extensions",
                        ])
                        .spawn(),
                    TITLE,
                )
            }
        };
        let child = child.map_err(|e| format!("couldn't start {name}: {e}"))?;
        let hwnd = wait_for_window(part).ok_or(format!("{name}: no window appeared"))?;
        std::thread::sleep(Duration::from_millis(1500)); // let the page or editor settle
        Ok(Target { name, child, hwnd })
    }

    fn clear(t: &Target) -> Result<(), String> {
        if !window::bring_to_front(t.hwnd) {
            return Err(format!("{}: couldn't bring it to the front", t.name));
        }
        let mut keys = ctrl(0x41); // Ctrl+A
        keys.extend([key(0x2E, false), key(0x2E, true)]); // Delete
        inject::send_keys(&keys).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(300));
        Ok(())
    }

    fn read_back(t: &Target) -> Result<String, String> {
        inject::copy_text("").map_err(|e| e.to_string())?;
        let mut keys = ctrl(0x41);
        keys.extend(ctrl(0x43)); // Ctrl+C
        inject::send_keys(&keys).map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(500));
        let text = inject::read_clipboard_text().unwrap_or_default();
        // Leave the selection collapsed at the end for the next run.
        inject::send_keys(&[key(0x23, false), key(0x23, true)]).map_err(|e| e.to_string())?;
        if window::foreground() != t.hwnd {
            return Err(format!("{}: lost the front during the test", t.name));
        }
        Ok(text)
    }

    /// Replays one recording; returns whether the app ended with exactly the right text.
    fn replay(
        t: &Target,
        label: &str,
        rec: &Recording,
        paced: bool,
        gap_ms: u64,
    ) -> Result<bool, String> {
        clear(t)?;
        inject::set_pacing(paced);
        let mut sink = SendInputSink::new();
        sink.begin();
        for e in &rec.edits {
            sink.edit(e);
            std::thread::sleep(Duration::from_millis(gap_ms));
        }
        std::thread::sleep(Duration::from_millis(500));
        inject::set_pacing(true);
        let problems = sink.take_problems();
        let got = normalize(&read_back(t)?);
        let ok = got == rec.result;
        println!(
            "{:<8} {:<34} {}{}",
            t.name,
            label,
            if ok { "OK" } else { "MISMATCH" },
            if problems.is_empty() {
                String::new()
            } else {
                format!("  (problems: {problems:?})")
            }
        );
        if !ok {
            let at = first_difference(&got, &rec.result).unwrap_or(0);
            println!("         expected: {:?}", rec.result);
            println!("         got:      {got:?}");
            println!("         first difference at character {at}");
        }
        Ok(ok)
    }

    /// Exit code 0 when finals-only typing is right in every app; the old live typing is
    /// reported but not required to pass (it shows whether the Round 2 bug reproduces here).
    pub fn run(fixtures: &Path) -> i32 {
        let read = |name: &str| {
            std::fs::read_to_string(fixtures.join(name))
                .map_err(|e| format!("{name}: {e}"))
                .and_then(|t| parse_recording(&t))
        };
        let (live, finals) = match (read("typing-live.txt"), read("typing-finals.txt")) {
            (Ok(l), Ok(f)) => (l, f),
            (Err(e), _) | (_, Err(e)) => {
                println!("typing test: {e}");
                return 2;
            }
        };
        let dir = std::env::temp_dir().join("jarvis-typing-test");
        let _ = std::fs::create_dir_all(&dir);
        let mut failed = false;
        for name in ["notepad", "edge"] {
            let t = match open(name, &dir) {
                Ok(t) => t,
                Err(e) => {
                    println!("{name:<8} FAILED: {e}");
                    failed = true;
                    continue;
                }
            };
            println!(
                "{name:<8} window {:?}, class {:?}, program {}",
                window::title(t.hwnd),
                window::class_name(t.hwnd),
                window::process_path(t.hwnd)
            );
            let runs: [(&str, &Recording, bool, u64, bool); 4] = [
                ("live, unpaced, fast (alpha.1)", &live, false, 30, false),
                ("live, unpaced (alpha.1)", &live, false, 400, false),
                ("live, paced", &live, true, 400, false),
                ("finals only, paced (alpha.2)", &finals, true, 400, true),
            ];
            for (label, rec, paced, gap, required) in runs {
                match replay(&t, label, rec, paced, gap) {
                    Ok(ok) => failed |= required && !ok,
                    Err(e) => {
                        println!("{name:<8} {label:<34} FAILED: {e}");
                        failed = true;
                    }
                }
            }
        }
        if failed {
            1
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_demo_format() {
        let r = parse_recording("0\tHello\n3\tp! you\nRESULT\tHelp! you\n").unwrap();
        assert_eq!(r.edits.len(), 2);
        assert_eq!(r.edits[1].backspaces, 3);
        assert_eq!(r.edits[1].insert, "p! you");
        assert_eq!(r.result, "Help! you");
        assert!(parse_recording("0\tHi\n").is_err(), "needs RESULT");
        assert!(parse_recording("x\tHi\nRESULT\tHi\n").is_err());
    }

    #[test]
    fn the_committed_fixtures_replay_to_their_result() {
        for name in ["typing-live.txt", "typing-finals.txt"] {
            let text = std::fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures")
                    .join(name),
            )
            .unwrap();
            let r = parse_recording(&text).unwrap();
            let mut screen = String::new();
            for e in &r.edits {
                screen = crate::inject::apply(&screen, e);
            }
            assert_eq!(screen, r.result, "{name}");
        }
    }

    #[test]
    fn comparison_helpers() {
        assert_eq!(normalize("a\r\nb \r\n"), "a\nb");
        assert_eq!(first_difference("abc", "abd"), Some(2));
        assert_eq!(first_difference("ab", "abc"), Some(2));
        assert_eq!(first_difference("same", "same"), None);
    }
}
