//! Win32 window helpers for the app (S06): a floating overlay that never takes the focus,
//! and remembering which app was in front before the tray menu opened.
//!
//! Window handles are passed as `isize` (Tauri's `HWND.0`), so callers need no `windows-sys`.

use std::sync::atomic::{AtomicIsize, Ordering};

/// Window classes of the taskbar and the tray. Clicking the tray icon makes one of these the
/// front window for a moment; they are never where words should go. (By class, not by
/// process: File Explorer windows run in the same `explorer.exe` and are fine targets.)
pub fn is_shell_window_class(class: &str) -> bool {
    matches!(
        class,
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
    )
}

/// A window of our own process that dictation may type into: the welcome guide's "Try it" box
/// (every other Jarvis window is refused, so words never land in Settings or the tray menu).
static TYPABLE_OWN_WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn set_typable_own_window(hwnd: Option<isize>) {
    TYPABLE_OWN_WINDOW.store(hwnd.unwrap_or(0), Ordering::SeqCst);
}

pub fn is_typable_own_window(hwnd: isize) -> bool {
    hwnd != 0 && TYPABLE_OWN_WINDOW.load(Ordering::SeqCst) == hwnd
}

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindow,
        SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE,
        HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE,
        SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    };

    fn h(hwnd: isize) -> HWND {
        hwnd as HWND
    }

    /// Makes a window an overlay: it never activates (clicks and showing it leave the focus
    /// where it is), stays out of Alt+Tab and the taskbar, and floats on top.
    pub fn make_overlay(hwnd: isize) {
        // SAFETY: style bits on a window handle we own; invalid handles are ignored by Windows.
        unsafe {
            let ex = GetWindowLongPtrW(h(hwnd), GWL_EXSTYLE);
            let add = (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize;
            SetWindowLongPtrW(h(hwnd), GWL_EXSTYLE, ex | add);
        }
    }

    /// Shows the window on top without activating it (Tauri's `show()` would activate it,
    /// and typing would then go to Jarvis instead of the app you're dictating into).
    pub fn show_no_activate(hwnd: isize) {
        // SAFETY: as above.
        unsafe {
            ShowWindow(h(hwnd), SW_SHOWNOACTIVATE);
            SetWindowPos(
                h(hwnd),
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
        }
    }

    pub fn hide(hwnd: isize) {
        // SAFETY: as above.
        unsafe { ShowWindow(h(hwnd), SW_HIDE) };
    }

    /// The window's class name ("Shell_TrayWnd").
    pub fn class_name(hwnd: isize) -> String {
        let mut buf = [0u16; 128];
        // SAFETY: `buf` holds 128 u16s; an invalid handle returns 0.
        let n = unsafe { GetClassNameW(h(hwnd), buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    /// The taskbar or the tray (see [`super::is_shell_window_class`]).
    pub fn is_shell_window(hwnd: isize) -> bool {
        super::is_shell_window_class(&class_name(hwnd))
    }

    /// The window in front, if it is a place to type: not Jarvis's own (tray menu, Settings,
    /// overlay) and not the taskbar or tray.
    pub fn foreground_of_other_app() -> Option<isize> {
        // SAFETY: plain queries.
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() {
                return None;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(fg, &mut pid);
            (pid != GetCurrentProcessId() && !is_shell_window(fg as isize)).then_some(fg as isize)
        }
    }

    /// Brings a remembered window back to the front (after the tray menu took the focus).
    /// Returns whether Windows allowed it.
    pub fn restore_foreground(hwnd: isize) -> bool {
        // SAFETY: the handle is checked first; SetForegroundWindow fails harmlessly.
        unsafe { IsWindow(h(hwnd)) != 0 && SetForegroundWindow(h(hwnd)) != 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_shell_window_class, is_typable_own_window, set_typable_own_window};

    #[test]
    fn only_the_chosen_own_window_is_typable() {
        assert!(!is_typable_own_window(0));
        set_typable_own_window(Some(42));
        assert!(is_typable_own_window(42) && !is_typable_own_window(43));
        set_typable_own_window(None);
        assert!(!is_typable_own_window(42) && !is_typable_own_window(0));
    }

    #[test]
    fn taskbar_and_tray_classes_are_not_typing_targets() {
        for c in [
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "NotifyIconOverflowWindow",
            "TopLevelWindowForOverflowXamlIsland",
        ] {
            assert!(is_shell_window_class(c), "{c}");
        }
        // File Explorer, Notepad, a browser: fine.
        for c in ["CabinetWClass", "Notepad", "Chrome_WidgetWin_1", ""] {
            assert!(!is_shell_window_class(c), "{c}");
        }
    }
}
