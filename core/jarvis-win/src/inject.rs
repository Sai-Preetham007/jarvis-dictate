//! Typing into other apps: `SendInput` for live typing and corrections, the clipboard plus
//! Ctrl+V for paste mode.
//!
//! The pure part turns text into keystrokes ([`strokes`]), keystrokes into key events
//! ([`Stroke::events`]), and those into `SendInput` batches that never split a character
//! ([`batches`]). It also plans the release of modifiers the user is physically holding
//! ([`release_held`]): in hold-to-talk the hotkey (Right Ctrl) is down while corrections are
//! typed, and Ctrl+Backspace would delete whole words, Ctrl+Enter would send a chat message.
//!
//! [`SendInputSink`] (Windows) is the [`jarvis_dictation::TextSink`]. Like the Mac's
//! `TextInjector`, it locks onto the window a dictation started in: while another window is
//! in front, the words wait and are typed when it comes back. It refuses to type into a
//! window of a process with a higher integrity level (an app run as administrator), which
//! Windows would silently block (UIPI), and says so.

use crate::vk;
use jarvis_core::unicode::graphemes;
use jarvis_core::TextEdit;
use std::fmt;
use std::ops::Range;

/// At most this many key events per `SendInput` call.
pub const MAX_BATCH: usize = 64;

/// One key press (down then up).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stroke {
    /// A virtual key: Backspace, Return.
    Key(u16),
    /// A character, sent as its UTF-16 units with `KEYEVENTF_UNICODE` (two for emoji and
    /// other characters outside the Basic Multilingual Plane).
    Char(char),
}

/// One `KEYBDINPUT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEvent {
    Key { vk: u16, up: bool },
    Unicode { unit: u16, up: bool },
}

/// Keys whose scan code needs `KEYEVENTF_EXTENDEDKEY`.
pub fn is_extended(key: u16) -> bool {
    matches!(
        key,
        vk::RCONTROL | vk::RMENU | vk::LWIN | vk::RWIN | vk::INSERT
    )
}

impl Stroke {
    pub fn events(self) -> Vec<KeyEvent> {
        match self {
            Stroke::Key(vk) => vec![
                KeyEvent::Key { vk, up: false },
                KeyEvent::Key { vk, up: true },
            ],
            Stroke::Char(c) => {
                let mut buf = [0u16; 2];
                c.encode_utf16(&mut buf)
                    .iter()
                    .flat_map(|&unit| {
                        [
                            KeyEvent::Unicode { unit, up: false },
                            KeyEvent::Unicode { unit, up: true },
                        ]
                    })
                    .collect()
            }
        }
    }

    pub fn event_count(self) -> usize {
        match self {
            Stroke::Key(_) => 2,
            Stroke::Char(c) => 2 * c.len_utf16(),
        }
    }
}

/// The keystrokes for an edit: Backspaces, then the text. Line breaks are typed as Return
/// (`\r\n` is one Return).
pub fn strokes(edit: &TextEdit) -> Vec<Stroke> {
    let mut out = vec![Stroke::Key(vk::BACK); edit.backspaces];
    let mut chars = edit.insert.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(Stroke::Key(vk::RETURN));
            }
            '\n' => out.push(Stroke::Key(vk::RETURN)),
            c => out.push(Stroke::Char(c)),
        }
    }
    out
}

/// Groups strokes into `SendInput` calls of at most `max` events. A stroke is never split,
/// so a character's surrogate pair, and a key's down and up, always go in one call (another
/// program's input can't land in the middle). A stroke bigger than `max` gets a call of its
/// own.
pub fn batches(strokes: &[Stroke], max: usize) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut count = 0;
    for (i, s) in strokes.iter().enumerate() {
        let n = s.event_count();
        if count > 0 && count + n > max {
            out.push(start..i);
            start = i;
            count = 0;
        }
        count += n;
    }
    if start < strokes.len() {
        out.push(start..strokes.len());
    }
    out
}

/// Pause after a run of Backspaces before typing text. Apps that take typed text through the
/// Windows text-input layer (Windows 11 Notepad, browsers) can handle a Backspace after
/// letters sent just after it, deleting the wrong characters (suspected cause of the garbled
/// text in Round 2). Rare with finals-only typing, so the pause costs nothing in practice.
pub const SETTLE_AFTER_BACKSPACES_MS: u64 = 30;
/// Pause between two `SendInput` calls of text, so a slow app can keep up.
pub const PAUSE_BETWEEN_BATCHES_MS: u64 = 4;

/// The `SendInput` calls for some strokes, and how long to wait after each: Backspaces are
/// sent on their own and given time to land before any text, and long text is paced.
pub fn typing_plan(strokes: &[Stroke], max: usize) -> Vec<(Range<usize>, u64)> {
    let backspaces = strokes
        .iter()
        .take_while(|s| **s == Stroke::Key(vk::BACK))
        .count();
    let mut plan: Vec<(Range<usize>, u64)> = Vec::new();
    for r in batches(&strokes[..backspaces], max) {
        plan.push((r, 0));
    }
    if let Some(last) = plan.last_mut() {
        if backspaces < strokes.len() {
            last.1 = SETTLE_AFTER_BACKSPACES_MS;
        }
    }
    for r in batches(&strokes[backspaces..], max) {
        plan.push((
            r.start + backspaces..r.end + backspaces,
            PAUSE_BETWEEN_BATCHES_MS,
        ));
    }
    if let Some(last) = plan.last_mut() {
        last.1 = 0; // nothing follows
    }
    plan
}

/// The modifiers checked before typing, left and right separately.
pub const MODIFIERS: [u16; 8] = [
    vk::LSHIFT,
    vk::RSHIFT,
    vk::LCONTROL,
    vk::RCONTROL,
    vk::LMENU,
    vk::RMENU,
    vk::LWIN,
    vk::RWIN,
];

/// Key-ups for the modifiers the user is holding, so typed keys arrive unmodified. Letting go
/// of Alt or Win on its own opens the menu bar or the Start menu, so if either is held an
/// unassigned key ([`vk::MASK`]) is pressed first. The hook ignores injected keys, so the
/// hotkey still counts as held until it is physically released.
pub fn release_held(held: &[u16]) -> Vec<KeyEvent> {
    let mut out = Vec::new();
    if held
        .iter()
        .any(|k| matches!(*k, vk::LMENU | vk::RMENU | vk::LWIN | vk::RWIN))
    {
        out.push(KeyEvent::Key {
            vk: vk::MASK,
            up: false,
        });
        out.push(KeyEvent::Key {
            vk: vk::MASK,
            up: true,
        });
    }
    for &k in held {
        out.push(KeyEvent::Key { vk: k, up: true });
    }
    out
}

/// Ctrl+V.
pub fn paste_keys() -> Vec<KeyEvent> {
    vec![
        KeyEvent::Key {
            vk: vk::LCONTROL,
            up: false,
        },
        KeyEvent::Key {
            vk: vk::V,
            up: false,
        },
        KeyEvent::Key {
            vk: vk::V,
            up: true,
        },
        KeyEvent::Key {
            vk: vk::LCONTROL,
            up: true,
        },
    ]
}

/// Applies an edit to a model of the text on screen (Backspace deletes one character).
pub fn apply(text: &str, edit: &TextEdit) -> String {
    let g = graphemes(text);
    let keep = g.len().saturating_sub(edit.backspaces);
    let mut s: String = g[..keep].concat();
    s.push_str(&edit.insert);
    s
}

/// Clipboard formats that can't be copied as plain memory (GDI handles, owner-drawn,
/// private handle ranges). They are not saved and restored around a paste.
pub fn is_restorable_clipboard_format(format: u32) -> bool {
    const CF_BITMAP: u32 = 2;
    const CF_METAFILEPICT: u32 = 3;
    const CF_PALETTE: u32 = 9;
    const CF_ENHMETAFILE: u32 = 14;
    const CF_OWNERDISPLAY: u32 = 0x80;
    const CF_DSPBITMAP: u32 = 0x82;
    const CF_DSPMETAFILEPICT: u32 = 0x83;
    const CF_DSPENHMETAFILE: u32 = 0x8E;
    !matches!(
        format,
        CF_BITMAP
            | CF_METAFILEPICT
            | CF_PALETTE
            | CF_ENHMETAFILE
            | CF_OWNERDISPLAY
            | CF_DSPBITMAP
            | CF_DSPMETAFILEPICT
            | CF_DSPENHMETAFILE
            | 0x200..=0x3FF // CF_PRIVATEFIRST..CF_GDIOBJLAST
    ) && format != 0
}

/// Whether Windows would block our input to a process (User Interface Privilege Isolation):
/// it does for a higher integrity level. If the level can't be read, the process is assumed
/// to be elevated, since that is the usual reason it can't be read.
pub fn uipi_blocks(own_level: u32, target_level: Option<u32>) -> bool {
    target_level.is_none_or(|t| t > own_level)
}

/// Keystrokes sent for one dictation (for the tester report).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TypingStats {
    pub edits: u32,
    pub backspaces: u32,
    pub characters: u32,
    pub pastes: u32,
    /// `SendInput` calls Windows took only part of.
    pub short_sends: u32,
}

/// Why words weren't typed. The overlay shows these (S06); the CLI prints them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeProblem {
    /// The app in front runs as administrator; Windows blocks typing into it.
    CannotTypeHere { app: String },
    /// Another window is in front; the words wait for the one the dictation started in.
    Holding { app: String },
    /// `SendInput` took fewer events than it was given (blocked, e.g. by a UAC prompt).
    SendFailed { sent: u32, expected: u32 },
    /// Another app kept the clipboard busy, so paste mode couldn't use it.
    ClipboardBusy,
}

impl fmt::Display for TypeProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TypeProblem::CannotTypeHere { app } => write!(
                f,
                "Can't type into {app}: it runs as administrator. Your words are kept; switch to another app."
            ),
            TypeProblem::Holding { app } => {
                write!(f, "Holding your words for {app}. Switch back to type them.")
            }
            TypeProblem::SendFailed { sent, expected } => write!(
                f,
                "Windows accepted only {sent} of {expected} keystrokes (a security prompt or the lock screen may be in front)."
            ),
            TypeProblem::ClipboardBusy => {
                f.write_str("Couldn't paste: another app is using the clipboard.")
            }
        }
    }
}

#[cfg(windows)]
pub use win::{
    copy_text, read_clipboard_text, replay_alt_up, send_keys, set_pacing, SendInputSink,
};

#[cfg(windows)]
mod win {
    use super::*;
    use crate::EVENT_MARKER;
    use jarvis_dictation::TextSink;
    use std::ptr::{null, null_mut};
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HWND};
    use windows_sys::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel,
        TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
        GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetAncestor, GetForegroundWindow, GetWindowThreadProcessId,
        GA_ROOTOWNER, HWND_MESSAGE,
    };

    const CF_UNICODETEXT: u32 = 13;
    /// How long the pasted text stays on the clipboard before the old content comes back
    /// (the Mac uses 0.6 s).
    const RESTORE_AFTER: Duration = Duration::from_millis(600);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn input(e: KeyEvent) -> INPUT {
        let ki = match e {
            KeyEvent::Key { vk, up } => {
                let mut flags = 0;
                if up {
                    flags |= KEYEVENTF_KEYUP;
                }
                if is_extended(vk) {
                    flags |= KEYEVENTF_EXTENDEDKEY;
                }
                KEYBDINPUT {
                    wVk: vk,
                    // SAFETY: a pure lookup in the active keyboard layout.
                    wScan: unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: EVENT_MARKER,
                }
            }
            KeyEvent::Unicode { unit, up } => KEYBDINPUT {
                wVk: 0,
                wScan: unit,
                dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: EVENT_MARKER,
            },
        };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki },
        }
    }

    /// Sends the events in one call. Returns a problem if Windows took fewer.
    fn send(events: &[KeyEvent]) -> Result<(), TypeProblem> {
        if events.is_empty() {
            return Ok(());
        }
        let inputs: Vec<INPUT> = events.iter().map(|&e| input(e)).collect();
        // SAFETY: `inputs` is a valid array of INPUT for the duration of the call.
        let sent = unsafe {
            SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            )
        };
        if sent as usize == inputs.len() {
            Ok(())
        } else {
            Err(TypeProblem::SendFailed {
                sent,
                expected: inputs.len() as u32,
            })
        }
    }

    fn held_modifiers() -> Vec<u16> {
        MODIFIERS
            .iter()
            .copied()
            // SAFETY: a plain state query. The high bit is set while the key is down.
            .filter(|&k| unsafe { GetAsyncKeyState(i32::from(k)) } < 0)
            .collect()
    }

    /// Right Alt was pressed and released on its own (the hook swallowed the release): press
    /// the mask key, then release Right Alt, so no menu bar opens. Called on the hook thread,
    /// outside the hook callback.
    pub fn replay_alt_up() {
        let _ = send(&release_held(&[vk::RMENU]));
    }

    /// Each `SendInput` call starts by releasing whatever modifier is held right then. One
    /// call is atomic, but between calls a held hotkey's auto-repeat (Right Ctrl) can press
    /// the modifier again, and the next Backspace would become Ctrl+Backspace.
    static PACING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

    /// Turns the pauses of [`typing_plan`] off: only for the typing test, to compare with
    /// how alpha.1 typed.
    pub fn set_pacing(on: bool) {
        PACING.store(on, std::sync::atomic::Ordering::SeqCst);
    }

    /// Presses keys in the front app (the typing test's Ctrl+A, Ctrl+C, Delete).
    pub fn send_keys(events: &[KeyEvent]) -> Result<(), TypeProblem> {
        let mut all = release_held(&held_modifiers());
        all.extend_from_slice(events);
        send(&all)
    }

    fn type_strokes(strokes: &[Stroke]) -> Result<(), TypeProblem> {
        if !PACING.load(std::sync::atomic::Ordering::SeqCst) {
            for r in batches(strokes, MAX_BATCH) {
                let mut events = release_held(&held_modifiers());
                events.extend(strokes[r].iter().flat_map(|s| s.events()));
                send(&events)?;
            }
            return Ok(());
        }
        for (r, pause_ms) in typing_plan(strokes, MAX_BATCH) {
            let mut events = release_held(&held_modifiers());
            events.extend(strokes[r].iter().flat_map(|s| s.events()));
            send(&events)?;
            if pause_ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(pause_ms));
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ windows and processes

    /// The top-level window that owns `hwnd` (a dialog belongs to its app's main window).
    fn root(hwnd: HWND) -> isize {
        if hwnd.is_null() {
            return 0;
        }
        // SAFETY: GetAncestor accepts any window handle and returns null for invalid ones.
        let r = unsafe { GetAncestor(hwnd, GA_ROOTOWNER) };
        if r.is_null() {
            hwnd as isize
        } else {
            r as isize
        }
    }

    fn foreground() -> HWND {
        // SAFETY: no arguments; may return null (no window in front, secure desktop).
        unsafe { GetForegroundWindow() }
    }

    fn process_of(hwnd: HWND) -> u32 {
        let mut pid = 0;
        // SAFETY: `pid` is a valid out pointer.
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        pid
    }

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: we own this handle.
                unsafe { CloseHandle(self.0) };
            }
        }
    }

    /// The mandatory integrity level (RID) of a process: 0x2000 medium, 0x3000 high.
    fn integrity_level(process: HANDLE) -> Option<u32> {
        // SAFETY: standard token query; buffers are sized from the first call.
        unsafe {
            let mut token: HANDLE = null_mut();
            if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
                return None;
            }
            let token = Handle(token);
            let mut len = 0u32;
            GetTokenInformation(token.0, TokenIntegrityLevel, null_mut(), 0, &mut len);
            if len == 0 {
                return None;
            }
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            if GetTokenInformation(
                token.0,
                TokenIntegrityLevel,
                buf.as_mut_ptr().cast(),
                len,
                &mut len,
            ) == 0
            {
                return None;
            }
            let label = &*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL);
            let sid = label.Label.Sid;
            let count = *GetSidSubAuthorityCount(sid);
            if count == 0 {
                return None;
            }
            Some(*GetSidSubAuthority(sid, u32::from(count) - 1))
        }
    }

    fn own_integrity_level() -> u32 {
        // SAFETY: the pseudo handle needs no closing.
        integrity_level(unsafe { GetCurrentProcess() }).unwrap_or(0x2000)
    }

    fn open_process(pid: u32) -> Option<Handle> {
        // SAFETY: plain open; the handle is closed by `Handle`.
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!h.is_null()).then_some(Handle(h))
    }

    /// "notepad.exe", for messages.
    fn app_name(hwnd: HWND) -> String {
        let fallback = || "that app".to_string();
        let Some(p) = open_process(process_of(hwnd)) else {
            return fallback();
        };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        // SAFETY: `buf` holds `len` u16s.
        if unsafe {
            QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len)
        } == 0
        {
            return fallback();
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit('\\')
            .next()
            .map_or_else(fallback, str::to_string)
    }

    /// Own windows we never type into: everything of ours except the guide's "Try it" box.
    fn is_refused_own_window(hwnd: HWND) -> bool {
        is_own_window(hwnd) && !crate::window::is_typable_own_window(root(hwnd))
    }

    /// A window of this process (the tray menu, Settings, the overlay).
    pub(crate) fn is_own_window(hwnd: HWND) -> bool {
        // SAFETY: no arguments.
        process_of(hwnd) == unsafe { windows_sys::Win32::System::Threading::GetCurrentProcessId() }
    }

    fn blocked_by_uipi(hwnd: HWND, own: u32) -> bool {
        let level = open_process(process_of(hwnd)).and_then(|p| integrity_level(p.0));
        uipi_blocks(own, level)
    }

    // ------------------------------------------------------------ clipboard

    /// A message-only window to own the clipboard while we change it (with no owner,
    /// `SetClipboardData` can fail after `EmptyClipboard`).
    struct ClipWindow(HWND);

    impl ClipWindow {
        fn new() -> Option<ClipWindow> {
            let class = wide("STATIC");
            // SAFETY: creates a message-only child of HWND_MESSAGE; destroyed in Drop on this thread.
            let h = unsafe {
                CreateWindowExW(
                    0,
                    class.as_ptr(),
                    null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                )
            };
            (!h.is_null()).then_some(ClipWindow(h))
        }

        /// Opens the clipboard, retrying for about 200 ms while another app holds it.
        fn open(&self) -> Option<OpenClip> {
            for _ in 0..20 {
                // SAFETY: our own window handle.
                if unsafe { OpenClipboard(self.0) } != 0 {
                    return Some(OpenClip);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            None
        }
    }

    impl Drop for ClipWindow {
        fn drop(&mut self) {
            // SAFETY: created by this thread.
            unsafe { DestroyWindow(self.0) };
        }
    }

    struct OpenClip;
    impl Drop for OpenClip {
        fn drop(&mut self) {
            // SAFETY: the clipboard was opened by this thread.
            unsafe { CloseClipboard() };
        }
    }

    type Saved = Vec<(u32, Vec<u8>)>;

    /// Copies every memory-backed format on the clipboard. The clipboard must be open.
    fn save_clipboard() -> Saved {
        let mut saved = Vec::new();
        let mut format = 0;
        // SAFETY: the clipboard is open; each handle is locked only while copied.
        unsafe {
            loop {
                format = EnumClipboardFormats(format);
                if format == 0 {
                    break;
                }
                if !is_restorable_clipboard_format(format) {
                    continue;
                }
                let h = GetClipboardData(format);
                if h.is_null() {
                    continue;
                }
                let size = GlobalSize(h);
                let p = GlobalLock(h) as *const u8;
                if p.is_null() {
                    continue;
                }
                saved.push((format, std::slice::from_raw_parts(p, size).to_vec()));
                GlobalUnlock(h);
            }
        }
        saved
    }

    /// Puts bytes on the open clipboard. On success the clipboard owns the memory.
    fn put(format: u32, bytes: &[u8]) {
        // SAFETY: allocate, copy, unlock, hand over; freed by us only if the handover fails.
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
            if h.is_null() {
                return;
            }
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                GlobalFree(h);
                return;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            GlobalUnlock(h);
            if SetClipboardData(format, h).is_null() {
                GlobalFree(h);
            }
        }
    }

    fn put_text(text: &str) {
        let units: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        put(CF_UNICODETEXT, &bytes);
        // Keep dictated text out of clipboard history (Win+V) and cloud clipboard.
        for name in [
            "ExcludeClipboardContentFromMonitorProcessing",
            "CanIncludeInClipboardHistory",
            "CanUploadToCloudClipboard",
        ] {
            let n = wide(name);
            // SAFETY: a null-terminated name.
            let f = unsafe { RegisterClipboardFormatW(n.as_ptr()) };
            if f != 0 {
                put(f, &0u32.to_le_bytes());
            }
        }
    }

    /// The clipboard's text, if any (the typing test reads back what landed in the app).
    pub fn read_clipboard_text() -> Option<String> {
        let window = ClipWindow::new()?;
        let _open = window.open()?;
        // SAFETY: the clipboard is open; the handle is locked only while copied.
        unsafe {
            let h = GetClipboardData(CF_UNICODETEXT);
            if h.is_null() {
                return None;
            }
            let p = GlobalLock(h) as *const u16;
            if p.is_null() {
                return None;
            }
            let units = GlobalSize(h) / 2;
            let slice = std::slice::from_raw_parts(p, units);
            let end = slice.iter().position(|&u| u == 0).unwrap_or(units);
            let text = String::from_utf16_lossy(&slice[..end]);
            GlobalUnlock(h);
            Some(text)
        }
    }

    /// Puts `text` on the clipboard (Copy diagnostics). Unlike paste mode it stays there.
    pub fn copy_text(text: &str) -> Result<(), TypeProblem> {
        let window = ClipWindow::new().ok_or(TypeProblem::ClipboardBusy)?;
        let _open = window.open().ok_or(TypeProblem::ClipboardBusy)?;
        // SAFETY: the clipboard is open and owned by `window`.
        unsafe { EmptyClipboard() };
        let units: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
        put(CF_UNICODETEXT, &bytes);
        Ok(())
    }

    /// Saves the clipboard, puts `text` on it, presses Ctrl+V and, 0.6 s later on another
    /// thread, puts the old content back unless something else was copied meanwhile.
    fn paste_now(text: &str) -> Result<(), TypeProblem> {
        let window = ClipWindow::new().ok_or(TypeProblem::ClipboardBusy)?;
        let saved = {
            let _open = window.open().ok_or(TypeProblem::ClipboardBusy)?;
            let saved = save_clipboard();
            // SAFETY: the clipboard is open and owned by `window`.
            unsafe { EmptyClipboard() };
            put_text(text);
            saved
        };
        // The clipboard is closed again. SAFETY: no arguments.
        let seq = unsafe { GetClipboardSequenceNumber() };
        drop(window);
        let mut keys = release_held(&held_modifiers());
        keys.extend(paste_keys());
        let sent = send(&keys);
        std::thread::spawn(move || {
            std::thread::sleep(RESTORE_AFTER);
            let Some(window) = ClipWindow::new() else {
                return;
            };
            let Some(_open) = window.open() else {
                return;
            };
            // SAFETY: the clipboard is open and owned by `window`.
            unsafe {
                if GetClipboardSequenceNumber() != seq {
                    return; // the user (or an app) copied something new: keep it
                }
                EmptyClipboard();
            }
            for (format, bytes) in &saved {
                put(*format, bytes);
            }
        });
        sent
    }

    // ------------------------------------------------------------ the sink

    /// The Windows [`TextSink`]. Call [`SendInputSink::flush`] regularly (each driver step):
    /// it types words that were waiting for their window. Drain [`SendInputSink::take_problems`]
    /// for the overlay.
    pub struct SendInputSink {
        /// The window the dictation started in (its root owner); `None` types anywhere.
        target: Option<isize>,
        target_app: String,
        /// What has been typed into the target in this dictation.
        typed: String,
        /// What should be there (the controller's view).
        desired: String,
        paste_pending: Option<String>,
        /// The dictation started while Jarvis itself (or nothing) was in front: lock onto the
        /// next other app that comes to the front.
        lock_pending: bool,
        stats: TypingStats,
        own_level: u32,
        problems: Vec<TypeProblem>,
        last_problem: Option<TypeProblem>,
    }

    impl Default for SendInputSink {
        fn default() -> Self {
            Self::new()
        }
    }

    impl SendInputSink {
        pub fn new() -> Self {
            SendInputSink {
                target: None,
                target_app: String::new(),
                typed: String::new(),
                desired: String::new(),
                paste_pending: None,
                lock_pending: false,
                stats: TypingStats::default(),
                own_level: own_integrity_level(),
                problems: Vec::new(),
                last_problem: None,
            }
        }

        /// What was sent since the dictation began.
        pub fn stats(&self) -> TypingStats {
            self.stats
        }

        /// The app the dictation is locked onto ("notepad.exe"), or "" before it locks.
        pub fn target_app(&self) -> &str {
            &self.target_app
        }

        /// Problems since the last call, each reported once until it changes.
        pub fn take_problems(&mut self) -> Vec<TypeProblem> {
            std::mem::take(&mut self.problems)
        }

        /// Words are waiting (their window isn't in front, or it can't be typed into).
        pub fn has_waiting_words(&self) -> bool {
            self.paste_pending.is_some() || self.typed != self.desired
        }

        /// Types anything that was waiting, if its window is in front now.
        pub fn flush(&mut self) {
            if self.has_waiting_words() {
                self.deliver();
            }
        }

        fn report(&mut self, p: Option<TypeProblem>) {
            if p != self.last_problem {
                if let Some(p) = &p {
                    self.problems.push(p.clone());
                }
                self.last_problem = p;
            }
        }

        fn deliver(&mut self) {
            let fg = foreground();
            if fg.is_null() {
                return; // lock screen, UAC prompt or a window switch in progress: wait
            }
            if is_refused_own_window(fg) || crate::window::is_shell_window(fg as isize) {
                // Jarvis's own tray menu or Settings, or the taskbar: never type into those;
                // wait for the app the words are for.
                return;
            }
            if self.target.is_none() && self.lock_pending {
                // Started from the tray: lock onto the first app that comes back in front.
                self.target = Some(root(fg));
                self.target_app = app_name(fg);
                self.lock_pending = false;
            }
            if let Some(t) = self.target {
                if root(fg) != t {
                    let app = self.target_app.clone();
                    self.report(Some(TypeProblem::Holding { app }));
                    return;
                }
            }
            if blocked_by_uipi(fg, self.own_level) {
                self.report(Some(TypeProblem::CannotTypeHere { app: app_name(fg) }));
                return;
            }
            let result = if let Some(text) = self.paste_pending.take() {
                self.stats.pastes += 1;
                let r = paste_now(&text);
                if r.is_ok() {
                    self.typed = self.desired.clone();
                } else if r != Err(TypeProblem::ClipboardBusy) {
                    // Ctrl+V may or may not have arrived; don't paste twice.
                    self.typed = self.desired.clone();
                } else {
                    self.paste_pending = Some(text);
                }
                r
            } else {
                let edit = jarvis_core::edit(&self.typed, &self.desired);
                self.stats.edits += 1;
                self.stats.backspaces += edit.backspaces as u32;
                self.stats.characters += edit.insert.chars().count() as u32;
                let r = type_strokes(&strokes(&edit));
                if matches!(r, Err(TypeProblem::SendFailed { .. })) {
                    self.stats.short_sends += 1;
                }
                // Even after a partial failure, assume it arrived: retyping could duplicate
                // text, and the next correction diff starts from here.
                self.typed = self.desired.clone();
                r
            };
            self.report(result.err());
        }
    }

    impl TextSink for SendInputSink {
        fn begin(&mut self) {
            let fg = foreground();
            let usable = !fg.is_null()
                && !is_refused_own_window(fg)
                && !crate::window::is_shell_window(fg as isize);
            self.target = usable.then(|| root(fg));
            self.target_app = if usable { app_name(fg) } else { String::new() };
            self.lock_pending = !usable;
            self.stats = TypingStats::default();
            // Words still waiting from the last dictation are dropped: the Mac keeps them per
            // app; S06 can add that if it is missed.
            self.typed.clear();
            self.desired.clear();
            self.paste_pending = None;
            self.last_problem = None;
        }

        fn edit(&mut self, edit: &TextEdit) {
            self.desired = apply(&self.desired, edit);
            self.deliver();
        }

        fn paste(&mut self, text: &str) {
            if text.is_empty() {
                return;
            }
            self.desired.push_str(text);
            self.paste_pending = Some(text.to_string());
            self.deliver();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(backspaces: usize, insert: &str) -> TextEdit {
        TextEdit {
            backspaces,
            insert: insert.into(),
        }
    }

    fn events(strokes: &[Stroke]) -> Vec<KeyEvent> {
        strokes.iter().flat_map(|s| s.events()).collect()
    }

    #[test]
    fn backspaces_then_text() {
        let s = strokes(&edit(2, "hi"));
        assert_eq!(
            s,
            vec![
                Stroke::Key(vk::BACK),
                Stroke::Key(vk::BACK),
                Stroke::Char('h'),
                Stroke::Char('i')
            ]
        );
        let e = events(&s);
        assert_eq!(e.len(), 8);
        assert_eq!(
            &e[..2],
            &[
                KeyEvent::Key {
                    vk: vk::BACK,
                    up: false
                },
                KeyEvent::Key {
                    vk: vk::BACK,
                    up: true
                }
            ]
        );
        assert_eq!(
            e[4],
            KeyEvent::Unicode {
                unit: 'h' as u16,
                up: false
            }
        );
    }

    #[test]
    fn line_breaks_are_return() {
        let s = strokes(&edit(0, "a\nb\r\nc\rd"));
        let returns = s.iter().filter(|x| **x == Stroke::Key(vk::RETURN)).count();
        assert_eq!(returns, 3);
        assert_eq!(s.len(), 7);
    }

    #[test]
    fn emoji_is_a_surrogate_pair_in_one_stroke() {
        let s = strokes(&edit(0, "ok 👍"));
        assert_eq!(s.len(), 4);
        let e = s[3].events();
        assert_eq!(
            e,
            vec![
                KeyEvent::Unicode {
                    unit: 0xD83D,
                    up: false
                },
                KeyEvent::Unicode {
                    unit: 0xD83D,
                    up: true
                },
                KeyEvent::Unicode {
                    unit: 0xDC4D,
                    up: false
                },
                KeyEvent::Unicode {
                    unit: 0xDC4D,
                    up: true
                },
            ]
        );
        assert_eq!(s[3].event_count(), 4);
        // Accented and non-Latin text: one unit each.
        for c in "é漢ñ".chars() {
            assert_eq!(Stroke::Char(c).event_count(), 2);
        }
    }

    #[test]
    fn batches_never_split_a_character_and_respect_the_limit() {
        // 31 ASCII chars = 62 events; the emoji (4 events) must move to the next batch whole.
        let text = format!("{}👍{}", "a".repeat(31), "b".repeat(40));
        let s = strokes(&edit(3, &text));
        let rs = batches(&s, MAX_BATCH);
        let mut covered = 0;
        for r in &rs {
            assert_eq!(r.start, covered, "contiguous");
            covered = r.end;
            let n: usize = s[r.clone()].iter().map(|x| x.event_count()).sum();
            assert!(n <= MAX_BATCH, "{n} events");
            assert!(n > 0);
        }
        assert_eq!(covered, s.len());
        // Every surrogate pair sits inside one batch, by construction: check via events.
        for r in &rs {
            let e = events(&s[r.clone()]);
            let highs = e
                .iter()
                .filter(|x| {
                    matches!(
                        x,
                        KeyEvent::Unicode {
                            unit: 0xD800..=0xDBFF,
                            ..
                        }
                    )
                })
                .count();
            let lows = e
                .iter()
                .filter(|x| {
                    matches!(
                        x,
                        KeyEvent::Unicode {
                            unit: 0xDC00..=0xDFFF,
                            ..
                        }
                    )
                })
                .count();
            assert_eq!(highs, lows);
        }
        // 3 backspaces (6) + 31 a's (62) = 68 > 64: the first batch stops before the emoji.
        assert!(rs.len() >= 2);
    }

    #[test]
    fn batches_edge_cases() {
        assert!(batches(&[], MAX_BATCH).is_empty());
        let one = [Stroke::Char('👍')];
        assert_eq!(
            batches(&one, 2),
            vec![0..1],
            "an oversized stroke gets its own call"
        );
        let s = vec![Stroke::Char('a'); 64];
        assert_eq!(batches(&s, MAX_BATCH), vec![0..32, 32..64]);
    }

    #[test]
    fn backspaces_go_alone_and_settle_before_text() {
        let s = strokes(&edit(3, "hi there"));
        let plan = typing_plan(&s, MAX_BATCH);
        assert_eq!(plan[0], (0..3, SETTLE_AFTER_BACKSPACES_MS));
        assert_eq!(plan[1], (3..s.len(), 0));
        // Only text: one call, no pause. Only Backspaces: no pause after.
        assert_eq!(
            typing_plan(&strokes(&edit(0, "hi")), MAX_BATCH),
            [(0..2, 0)]
        );
        assert_eq!(typing_plan(&strokes(&edit(4, "")), MAX_BATCH), [(0..4, 0)]);
        assert!(typing_plan(&[], MAX_BATCH).is_empty());
        // Long text is paced between calls and covers every stroke once.
        let long = strokes(&edit(40, &"a".repeat(100)));
        let plan = typing_plan(&long, MAX_BATCH);
        let mut next = 0;
        for (r, _) in &plan {
            assert_eq!(r.start, next);
            next = r.end;
            let bs = long[r.clone()]
                .iter()
                .filter(|x| **x == Stroke::Key(vk::BACK))
                .count();
            assert!(
                bs == 0 || bs == r.len(),
                "never Backspaces and text in one call"
            );
        }
        assert_eq!(next, long.len());
        assert!(plan.iter().any(|(_, p)| *p == PAUSE_BETWEEN_BATCHES_MS));
        assert_eq!(plan.last().unwrap().1, 0);
    }

    #[test]
    fn held_modifiers_are_released_with_a_mask_for_alt_and_win() {
        assert!(release_held(&[]).is_empty());
        assert_eq!(
            release_held(&[vk::RCONTROL]),
            vec![KeyEvent::Key {
                vk: vk::RCONTROL,
                up: true
            }]
        );
        for k in [vk::LMENU, vk::RMENU, vk::LWIN, vk::RWIN] {
            let e = release_held(&[vk::LSHIFT, k]);
            assert_eq!(
                &e[..2],
                &[
                    KeyEvent::Key {
                        vk: vk::MASK,
                        up: false
                    },
                    KeyEvent::Key {
                        vk: vk::MASK,
                        up: true
                    }
                ]
            );
            assert_eq!(e.len(), 4);
            assert!(e[2..]
                .iter()
                .all(|x| matches!(x, KeyEvent::Key { up: true, .. })));
        }
    }

    #[test]
    fn paste_is_ctrl_v() {
        let k = paste_keys();
        assert_eq!(k.len(), 4);
        assert_eq!(
            k[1],
            KeyEvent::Key {
                vk: vk::V,
                up: false
            }
        );
    }

    #[test]
    fn extended_keys() {
        assert!(is_extended(vk::RCONTROL) && is_extended(vk::RMENU) && is_extended(vk::INSERT));
        assert!(!is_extended(vk::LCONTROL) && !is_extended(vk::BACK) && !is_extended(vk::MASK));
    }

    #[test]
    fn apply_works_on_characters() {
        assert_eq!(apply("hello", &edit(2, "p!")), "help!");
        assert_eq!(apply("ok 👍", &edit(1, "🎉"),), "ok 🎉");
        assert_eq!(
            apply("e\u{301}", &edit(1, "a")),
            "a",
            "é as two code points is one Backspace"
        );
        assert_eq!(apply("ab", &edit(5, "x")), "x");
    }

    #[test]
    fn clipboard_formats() {
        for f in [1, 7, 8, 13, 15, 16, 17, 0xC000, 0xC123] {
            assert!(is_restorable_clipboard_format(f), "{f}");
        }
        for f in [
            0, 2, 3, 9, 14, 0x80, 0x82, 0x83, 0x8E, 0x200, 0x2FF, 0x300, 0x3FF,
        ] {
            assert!(!is_restorable_clipboard_format(f), "{f}");
        }
    }

    #[test]
    fn uipi() {
        assert!(!uipi_blocks(0x2000, Some(0x2000)));
        assert!(
            !uipi_blocks(0x2000, Some(0x1000)),
            "low integrity (sandboxed) is fine"
        );
        assert!(uipi_blocks(0x2000, Some(0x3000)), "administrator");
        assert!(uipi_blocks(0x2000, Some(0x4000)), "system");
        assert!(uipi_blocks(0x2000, None), "unreadable: assume elevated");
        assert!(!uipi_blocks(0x3000, Some(0x3000)), "we run elevated too");
    }

    #[test]
    fn problems_read_well() {
        let p = TypeProblem::CannotTypeHere {
            app: "taskmgr.exe".into(),
        };
        assert!(p.to_string().contains("administrator"));
        assert!(TypeProblem::Holding { app: "x".into() }
            .to_string()
            .contains("Switch back"));
    }
}
