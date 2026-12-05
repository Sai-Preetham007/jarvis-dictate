//! What actually landed in the app: the text of the focused field, read with UI Automation,
//! for the tester report. Its pure part decides whether the dictated text arrived intact.
//!
//! Only a short tail of the field is kept (about twice what was dictated), so a report never
//! carries the rest of someone's document.

/// The outcome of a read-back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Landed {
    /// The field ends with exactly what was typed.
    Intact,
    /// It doesn't: the tail of the field is kept for the report.
    Different { field_tail: String },
    /// The field couldn't be read (the app doesn't expose its text, or it took too long).
    Unknown(String),
}

/// Spaces and line ends don't count: apps differ in how they store them.
fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The last `n` characters of `s`.
pub fn tail(s: &str, n: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    chars[chars.len().saturating_sub(n)..].iter().collect()
}

/// Compares a field's text with what was typed into it.
pub fn check(field: &str, typed: &str) -> Landed {
    let (field, typed) = (squash(field), squash(typed));
    if typed.is_empty() || field.ends_with(&typed) {
        Landed::Intact
    } else {
        Landed::Different {
            field_tail: tail(&field, typed.chars().count() * 2 + 20),
        }
    }
}

#[cfg(windows)]
pub use win::focused_text;

#[cfg(windows)]
mod win {
    use std::sync::mpsc;
    use std::time::Duration;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationTextPattern, IUIAutomationValuePattern,
        UIA_TextPatternId, UIA_ValuePatternId,
    };

    /// Up to `max_chars` of the focused field's text (its end, for long documents). Runs on a
    /// thread of its own with COM set up there, and gives up after `timeout`: an app that is
    /// busy can block UI Automation calls, and the caller must never wait for that.
    pub fn focused_text(max_chars: usize, timeout: Duration) -> Result<String, String> {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(read(max_chars));
        });
        rx.recv_timeout(timeout)
            .unwrap_or_else(|_| Err("the app didn't answer in time".into()))
    }

    fn read(max_chars: usize) -> Result<String, String> {
        // SAFETY: COM is initialised for this thread only and released before it ends; the
        // interfaces are dropped (released) before CoUninitialize.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(|e| e.to_string())?;
            let text = (|| -> Result<String, String> {
                let uia: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                        .map_err(|e| e.to_string())?;
                let el = uia.GetFocusedElement().map_err(|e| e.to_string())?;
                if let Ok(v) =
                    el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                {
                    if let Ok(s) = v.CurrentValue() {
                        return Ok(super::tail(&s.to_string(), max_chars));
                    }
                }
                let t = el
                    .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                    .map_err(|_| "the field doesn't expose its text".to_string())?;
                // Whole document, capped: big documents are read only up to a limit.
                let range = t.DocumentRange().map_err(|e| e.to_string())?;
                let s = range.GetText(200_000).map_err(|e| e.to_string())?;
                Ok(super::tail(&s.to_string(), max_chars))
            })();
            CoUninitialize();
            text
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intact_when_the_field_ends_with_the_dictation() {
        assert_eq!(
            check(
                "Dear Sam,\r\nHello world. How are you?",
                "Hello world. How are you?"
            ),
            Landed::Intact
        );
        assert_eq!(
            check("Hello  world.\n", "Hello world."),
            Landed::Intact,
            "spacing doesn't count"
        );
        assert_eq!(check("anything", ""), Landed::Intact);
    }

    #[test]
    fn different_keeps_only_a_short_tail() {
        let doc = format!("{} Hello wrld.", "private text ".repeat(50));
        match check(&doc, "Hello world.") {
            Landed::Different { field_tail } => {
                assert!(field_tail.ends_with("Hello wrld."));
                assert!(field_tail.chars().count() <= "Hello world.".len() * 2 + 20);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn tail_counts_characters() {
        assert_eq!(tail("héllo", 3), "llo");
        assert_eq!(tail("ab", 5), "ab");
    }
}
