//! Win32 window helpers for the app (S06): a floating overlay that never takes the focus,
//! and remembering which app was in front before the tray menu opened.
//!
//! Window handles are passed as `isize` (Tauri's `HWND.0`), so callers need no `windows-sys`.

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindow,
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

    /// The window in front, if it belongs to another process (not Jarvis's tray menu,
    /// Settings or overlay).
    pub fn foreground_of_other_app() -> Option<isize> {
        // SAFETY: plain queries.
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() {
                return None;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(fg, &mut pid);
            (pid != GetCurrentProcessId()).then_some(fg as isize)
        }
    }

    /// Brings a remembered window back to the front (after the tray menu took the focus).
    /// Returns whether Windows allowed it.
    pub fn restore_foreground(hwnd: isize) -> bool {
        // SAFETY: the handle is checked first; SetForegroundWindow fails harmlessly.
        unsafe { IsWindow(h(hwnd)) != 0 && SetForegroundWindow(h(hwnd)) != 0 }
    }
}
