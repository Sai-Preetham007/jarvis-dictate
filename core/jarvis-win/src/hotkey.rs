//! The dictation hotkey: a low-level keyboard hook (`WH_KEYBOARD_LL`) on a dedicated thread.
//!
//! [`KeyFilter`] is the pure part: for each key event it decides what it means for dictation
//! (hotkey down or up, another key while held, Return) and whether the hook swallows it.
//! [`HotkeyHook`] (Windows) only feeds it, timestamps the result and posts it over a
//! channel; the hook callback never does any other work, so it always returns well inside
//! Windows' hook timeout.

use crate::vk;
use jarvis_dictation::InputKind;

/// `KBDLLHOOKSTRUCT.flags` bits.
pub const LLKHF_EXTENDED: u32 = 0x01;
pub const LLKHF_LOWER_IL_INJECTED: u32 = 0x02;
pub const LLKHF_INJECTED: u32 = 0x10;
pub const LLKHF_UP: u32 = 0x80;

/// The Left Ctrl that Windows sends ahead of Right Alt on AltGr layouts has this scan code
/// (0x1D with the 0x200 "fake" bit). It is not marked injected.
pub const ALTGR_FAKE_LCTRL_SCAN: u32 = 0x21D;

/// Which key starts dictation (D4). Right Ctrl is the default; Right Alt is AltGr on many
/// non-US layouts, so Settings warns that it is for US-style layouts only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HotkeyChoice {
    #[default]
    RightCtrl,
    RightAlt,
    CapsLock,
    Insert,
    /// F13 to F24 (only the number: 13..=24).
    F(u8),
}

impl HotkeyChoice {
    pub fn all() -> Vec<HotkeyChoice> {
        let mut v = vec![
            HotkeyChoice::RightCtrl,
            HotkeyChoice::RightAlt,
            HotkeyChoice::CapsLock,
            HotkeyChoice::Insert,
        ];
        v.extend((13..=24).map(HotkeyChoice::F));
        v
    }

    pub fn vk(self) -> u16 {
        match self {
            HotkeyChoice::RightCtrl => vk::RCONTROL,
            HotkeyChoice::RightAlt => vk::RMENU,
            HotkeyChoice::CapsLock => vk::CAPITAL,
            HotkeyChoice::Insert => vk::INSERT,
            HotkeyChoice::F(n) => vk::F13 + u16::from(n.clamp(13, 24) - 13),
        }
    }

    /// The setting's value, as in `settings.json` and `--hotkey`.
    pub fn id(self) -> String {
        match self {
            HotkeyChoice::RightCtrl => "right-ctrl".into(),
            HotkeyChoice::RightAlt => "right-alt".into(),
            HotkeyChoice::CapsLock => "caps-lock".into(),
            HotkeyChoice::Insert => "insert".into(),
            HotkeyChoice::F(n) => format!("f{n}"),
        }
    }

    pub fn parse(id: &str) -> Option<HotkeyChoice> {
        HotkeyChoice::all()
            .into_iter()
            .find(|c| c.id().eq_ignore_ascii_case(id))
    }

    pub fn title(self) -> String {
        match self {
            HotkeyChoice::RightCtrl => "Right Ctrl".into(),
            HotkeyChoice::RightAlt => "Right Alt (US-style layouts only)".into(),
            HotkeyChoice::CapsLock => "Caps Lock".into(),
            HotkeyChoice::Insert => "Insert".into(),
            HotkeyChoice::F(n) => format!("F{n}"),
        }
    }

    /// Whether the key itself is hidden from apps. Caps Lock would toggle capitals and Insert
    /// overwrite mode; F13–F24 can be bound in apps. Right Ctrl goes through, so Right Ctrl
    /// shortcuts keep working (pressing another key cancels the dictation, as on the Mac).
    /// Right Alt goes through too, but its release is replaced when it was pressed alone,
    /// see [`Decision::replay_alt_up`].
    pub fn swallows(self) -> bool {
        matches!(
            self,
            HotkeyChoice::CapsLock | HotkeyChoice::Insert | HotkeyChoice::F(_)
        )
    }

    /// A small number for `PostThreadMessage` (and back with [`HotkeyChoice::from_code`]).
    pub fn code(self) -> usize {
        usize::from(self.vk())
    }

    pub fn from_code(code: usize) -> Option<HotkeyChoice> {
        HotkeyChoice::all().into_iter().find(|c| c.code() == code)
    }
}

/// One `WH_KEYBOARD_LL` event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawKey {
    pub vk: u32,
    pub scan: u32,
    pub flags: u32,
}

impl RawKey {
    pub fn down(vk: u16) -> RawKey {
        RawKey {
            vk: u32::from(vk),
            scan: 0,
            flags: 0,
        }
    }

    pub fn up(vk: u16) -> RawKey {
        RawKey {
            vk: u32::from(vk),
            scan: 0,
            flags: LLKHF_UP,
        }
    }
}

/// What the hook does with one key event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Decision {
    pub input: Option<InputKind>,
    /// Hide the event from every app (the hook returns 1).
    pub swallow: bool,
    /// Right Alt was pressed and let go on its own: this release is swallowed, and the hook
    /// thread sends [`vk::MASK`] then a Right Alt release, so the app doesn't open its menu
    /// bar (which would take the focus away from the text).
    pub replay_alt_up: bool,
}

/// The hotkey's state, fed every key event.
#[derive(Debug, Clone)]
pub struct KeyFilter {
    choice: HotkeyChoice,
    down: [bool; 256],
    hotkey_down: bool,
    shift_at_down: bool,
    other_during_hold: bool,
}

impl KeyFilter {
    pub fn new(choice: HotkeyChoice) -> Self {
        KeyFilter {
            choice,
            down: [false; 256],
            hotkey_down: false,
            shift_at_down: false,
            other_during_hold: false,
        }
    }

    pub fn choice(&self) -> HotkeyChoice {
        self.choice
    }

    /// Change the hotkey. A press in progress is forgotten (as the Mac does).
    pub fn set_choice(&mut self, choice: HotkeyChoice) {
        self.choice = choice;
        self.hotkey_down = false;
        self.other_during_hold = false;
    }

    pub fn hotkey_down(&self) -> bool {
        self.hotkey_down
    }

    pub fn handle(&mut self, key: RawKey) -> Decision {
        let pass = Decision::default();
        // Our own typing, and any other program's synthetic keys, are not the user.
        if key.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED) != 0 {
            return pass;
        }
        if key.vk == u32::from(vk::LCONTROL) && key.scan == ALTGR_FAKE_LCTRL_SCAN {
            return pass;
        }
        let Ok(code) = u8::try_from(key.vk) else {
            return pass;
        };
        let is_down = key.flags & LLKHF_UP == 0;
        // The hook has no repeat flag: a down for a key that is already down is a repeat.
        let repeat = is_down && self.down[usize::from(code)];
        self.down[usize::from(code)] = is_down;

        if u16::from(code) == self.choice.vk() {
            let swallow = self.choice.swallows();
            if is_down {
                if repeat || self.hotkey_down {
                    return Decision { swallow, ..pass };
                }
                self.hotkey_down = true;
                self.other_during_hold = false;
                self.shift_at_down = self.is_down(vk::LSHIFT) || self.is_down(vk::RSHIFT);
                return Decision {
                    input: Some(InputKind::HotkeyDown),
                    swallow,
                    ..pass
                };
            }
            if !self.hotkey_down {
                return Decision { swallow, ..pass };
            }
            self.hotkey_down = false;
            let replay_alt_up = self.choice == HotkeyChoice::RightAlt && !self.other_during_hold;
            return Decision {
                input: Some(InputKind::HotkeyUp),
                swallow: swallow || replay_alt_up,
                replay_alt_up,
            };
        }

        if !is_down || repeat {
            return pass;
        }
        if self.hotkey_down {
            let shift = u16::from(code) == vk::LSHIFT || u16::from(code) == vk::RSHIFT;
            if shift && self.shift_at_down {
                return pass;
            }
            // Another key, or another modifier, with the hotkey held: it's a shortcut.
            self.other_during_hold = true;
            return Decision {
                input: Some(InputKind::OtherKey),
                ..pass
            };
        }
        if u16::from(code) == vk::RETURN {
            // Return and keypad Enter (the same key code, extended) end a dictation.
            return Decision {
                input: Some(InputKind::Return),
                ..pass
            };
        }
        pass
    }

    fn is_down(&self, key: u16) -> bool {
        self.down[usize::from(key as u8)]
    }
}

#[cfg(windows)]
pub use win::HotkeyHook;

#[cfg(windows)]
mod win {
    use super::{HotkeyChoice, KeyFilter, RawKey};
    use crate::{inject, MonotonicClock};
    use jarvis_dictation::{Clock, Events, InputEvent};
    use std::cell::RefCell;
    use std::ptr::{null, null_mut};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::thread::{self, JoinHandle};
    use windows_sys::Win32::Foundation::{GetLastError, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW,
        SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HC_ACTION, KBDLLHOOKSTRUCT, MSG,
        PM_NOREMOVE, WH_KEYBOARD_LL, WM_APP, WM_QUIT, WM_USER,
    };

    const WM_SET_CHOICE: u32 = WM_APP + 1;
    const WM_REPLAY_ALT_UP: u32 = WM_APP + 2;

    struct HookState {
        filter: KeyFilter,
        tx: Sender<InputEvent>,
        clock: MonotonicClock,
        thread_id: u32,
    }

    thread_local! {
        static STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
    }

    /// The installed hook. Dropping it removes the hook and ends its thread.
    pub struct HotkeyHook {
        thread_id: u32,
        join: Option<JoinHandle<()>>,
        rx: Receiver<InputEvent>,
    }

    impl HotkeyHook {
        /// Installs the hook on a new thread. Events are stamped with `clock`, the driver's.
        pub fn start(choice: HotkeyChoice, clock: MonotonicClock) -> Result<HotkeyHook, String> {
            let (tx, rx) = mpsc::channel();
            let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, String>>();
            let join = thread::Builder::new()
                .name("jarvis-hotkey".into())
                .spawn(move || run(choice, clock, tx, ready_tx))
                .map_err(|e| format!("couldn't start the hotkey thread: {e}"))?;
            match ready_rx.recv() {
                Ok(Ok(thread_id)) => Ok(HotkeyHook {
                    thread_id,
                    join: Some(join),
                    rx,
                }),
                Ok(Err(e)) => {
                    let _ = join.join();
                    Err(e)
                }
                Err(_) => Err("the hotkey thread ended unexpectedly".into()),
            }
        }

        pub fn set_choice(&self, choice: HotkeyChoice) {
            // SAFETY: posting to our own thread's queue (created before `start` returned).
            unsafe { PostThreadMessageW(self.thread_id, WM_SET_CHOICE, choice.code(), 0) };
        }
    }

    impl Events for HotkeyHook {
        fn poll(&mut self) -> Vec<InputEvent> {
            self.rx.try_iter().collect()
        }
    }

    impl Drop for HotkeyHook {
        fn drop(&mut self) {
            // SAFETY: as in `set_choice`.
            unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
            if let Some(j) = self.join.take() {
                let _ = j.join();
            }
        }
    }

    fn run(
        choice: HotkeyChoice,
        clock: MonotonicClock,
        tx: Sender<InputEvent>,
        ready: Sender<Result<u32, String>>,
    ) {
        // SAFETY: plain Win32 calls on this thread; `msg` outlives every call that uses it.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            // Creates this thread's message queue, so PostThreadMessage works from now on.
            PeekMessageW(&mut msg, null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
            let thread_id = GetCurrentThreadId();
            STATE.with(|s| {
                *s.borrow_mut() = Some(HookState {
                    filter: KeyFilter::new(choice),
                    tx,
                    clock,
                    thread_id,
                })
            });
            let hook =
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), GetModuleHandleW(null()), 0);
            if hook.is_null() {
                let _ = ready.send(Err(format!(
                    "couldn't install the keyboard hook (error {})",
                    GetLastError()
                )));
                return;
            }
            let _ = ready.send(Ok(thread_id));
            loop {
                let r = GetMessageW(&mut msg, null_mut(), 0, 0);
                if r == 0 || r == -1 {
                    break;
                }
                match msg.message {
                    WM_SET_CHOICE => {
                        if let Some(c) = HotkeyChoice::from_code(msg.wParam) {
                            STATE.with(|s| {
                                if let Some(st) = s.borrow_mut().as_mut() {
                                    st.filter.set_choice(c);
                                }
                            });
                        }
                    }
                    // Outside the hook callback, so sending input here is allowed.
                    WM_REPLAY_ALT_UP => inject::replay_alt_up(),
                    _ => {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
            UnhookWindowsHookEx(hook);
        }
    }

    /// Runs for every key press on the system: filter, post, return. Nothing else.
    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            // SAFETY: for HC_ACTION, lparam points at a KBDLLHOOKSTRUCT (WH_KEYBOARD_LL docs).
            let k = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            let key = RawKey {
                vk: k.vkCode,
                scan: k.scanCode,
                flags: k.flags,
            };
            let swallow = STATE.with(|s| {
                let Ok(mut s) = s.try_borrow_mut() else {
                    return false;
                };
                let Some(st) = s.as_mut() else {
                    return false;
                };
                let d = st.filter.handle(key);
                if let Some(kind) = d.input {
                    let _ = st.tx.send(InputEvent {
                        at: st.clock.now(),
                        kind,
                    });
                }
                if d.replay_alt_up {
                    // SAFETY: posting to this very thread's queue.
                    unsafe { PostThreadMessageW(st.thread_id, WM_REPLAY_ALT_UP, 0, 0) };
                }
                d.swallow
            });
            if swallow {
                return 1;
            }
        }
        // SAFETY: passing the event on unchanged, as the hook contract requires.
        unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use InputKind::*;

    fn feed(f: &mut KeyFilter, keys: &[RawKey]) -> Vec<Decision> {
        keys.iter().map(|k| f.handle(*k)).collect()
    }

    fn inputs(f: &mut KeyFilter, keys: &[RawKey]) -> Vec<InputKind> {
        feed(f, keys).into_iter().filter_map(|d| d.input).collect()
    }

    #[test]
    fn choices_round_trip_and_map_to_keys() {
        for c in HotkeyChoice::all() {
            assert_eq!(HotkeyChoice::parse(&c.id()), Some(c));
            assert_eq!(HotkeyChoice::from_code(c.code()), Some(c));
        }
        assert_eq!(HotkeyChoice::all().len(), 16);
        assert_eq!(HotkeyChoice::default().vk(), vk::RCONTROL);
        assert_eq!(HotkeyChoice::F(13).vk(), vk::F13);
        assert_eq!(HotkeyChoice::F(24).vk(), vk::F24);
        assert_eq!(HotkeyChoice::parse("F15"), Some(HotkeyChoice::F(15)));
        assert_eq!(HotkeyChoice::parse("f25"), None);
        assert_eq!(HotkeyChoice::parse("left-ctrl"), None);
    }

    #[test]
    fn right_ctrl_hold_reports_down_and_up_once_despite_repeats() {
        let mut f = KeyFilter::new(HotkeyChoice::RightCtrl);
        let ds = feed(
            &mut f,
            &[
                RawKey::down(vk::RCONTROL),
                RawKey::down(vk::RCONTROL), // auto-repeat
                RawKey::down(vk::RCONTROL),
                RawKey::up(vk::RCONTROL),
            ],
        );
        let got: Vec<_> = ds.iter().filter_map(|d| d.input).collect();
        assert_eq!(got, vec![HotkeyDown, HotkeyUp]);
        assert!(ds.iter().all(|d| !d.swallow), "Right Ctrl reaches apps");
    }

    #[test]
    fn left_ctrl_is_not_the_hotkey() {
        let mut f = KeyFilter::new(HotkeyChoice::RightCtrl);
        assert!(inputs(
            &mut f,
            &[RawKey::down(vk::LCONTROL), RawKey::up(vk::LCONTROL)]
        )
        .is_empty());
    }

    #[test]
    fn another_key_while_held_is_other_key_once_per_press() {
        let mut f = KeyFilter::new(HotkeyChoice::RightCtrl);
        let got = inputs(
            &mut f,
            &[
                RawKey::down(vk::RCONTROL),
                RawKey::down(0x43), // C
                RawKey::down(0x43), // repeat: not another shortcut
                RawKey::up(0x43),
                RawKey::up(vk::RCONTROL),
            ],
        );
        assert_eq!(got, vec![HotkeyDown, OtherKey, HotkeyUp]);
    }

    #[test]
    fn shift_held_from_the_start_is_not_a_shortcut() {
        let mut f = KeyFilter::new(HotkeyChoice::RightCtrl);
        let got = inputs(
            &mut f,
            &[
                RawKey::down(vk::LSHIFT),
                RawKey::down(vk::RCONTROL),
                RawKey::up(vk::LSHIFT),
                RawKey::down(vk::LSHIFT),
                RawKey::up(vk::RCONTROL),
            ],
        );
        assert_eq!(got, vec![HotkeyDown, HotkeyUp]);
        // Without Shift at the start, pressing it is a shortcut.
        let got = inputs(
            &mut f,
            &[
                RawKey::up(vk::LSHIFT),
                RawKey::down(vk::RCONTROL),
                RawKey::down(vk::RSHIFT),
                RawKey::up(vk::RCONTROL),
            ],
        );
        assert_eq!(got, vec![HotkeyDown, OtherKey, HotkeyUp]);
    }

    #[test]
    fn return_counts_once_and_only_while_the_hotkey_is_up() {
        let mut f = KeyFilter::new(HotkeyChoice::RightCtrl);
        let got = inputs(
            &mut f,
            &[
                RawKey::down(vk::RETURN),
                RawKey::down(vk::RETURN), // repeat
                RawKey::up(vk::RETURN),
                RawKey::down(vk::RCONTROL),
                RawKey::down(vk::RETURN), // Ctrl+Enter: a shortcut, not Return
            ],
        );
        assert_eq!(got, vec![Return, HotkeyDown, OtherKey]);
        // Keypad Enter: same key code, extended flag.
        let mut f = KeyFilter::new(HotkeyChoice::RightCtrl);
        let enter = RawKey {
            vk: u32::from(vk::RETURN),
            scan: 0x1C,
            flags: LLKHF_EXTENDED,
        };
        assert_eq!(inputs(&mut f, &[enter]), vec![Return]);
    }

    #[test]
    fn injected_keys_are_ignored() {
        let mut f = KeyFilter::new(HotkeyChoice::RightCtrl);
        let injected = |vk: u16, up: bool| RawKey {
            vk: u32::from(vk),
            scan: 0,
            flags: LLKHF_INJECTED | if up { LLKHF_UP } else { 0 },
        };
        let lower = RawKey {
            vk: u32::from(vk::RETURN),
            scan: 0,
            flags: LLKHF_LOWER_IL_INJECTED,
        };
        let got = feed(
            &mut f,
            &[
                injected(vk::RCONTROL, false),
                RawKey::down(vk::RCONTROL),
                injected(vk::BACK, false), // our own correction while the user holds the key
                injected(vk::BACK, true),
                injected(vk::RCONTROL, true), // we released the held modifier before typing
                lower,
                RawKey::up(vk::RCONTROL),
            ],
        );
        let kinds: Vec<_> = got.iter().filter_map(|d| d.input).collect();
        assert_eq!(kinds, vec![HotkeyDown, HotkeyUp]);
        assert!(got.iter().all(|d| !d.swallow));
    }

    #[test]
    fn caps_lock_insert_and_f_keys_are_swallowed_including_repeats() {
        for c in [
            HotkeyChoice::CapsLock,
            HotkeyChoice::Insert,
            HotkeyChoice::F(13),
            HotkeyChoice::F(24),
        ] {
            let mut f = KeyFilter::new(c);
            let ds = feed(
                &mut f,
                &[
                    RawKey::down(c.vk()),
                    RawKey::down(c.vk()),
                    RawKey::up(c.vk()),
                ],
            );
            assert!(ds.iter().all(|d| d.swallow), "{c:?}");
            let kinds: Vec<_> = ds.iter().filter_map(|d| d.input).collect();
            assert_eq!(kinds, vec![HotkeyDown, HotkeyUp], "{c:?}");
            assert!(ds.iter().all(|d| !d.replay_alt_up));
        }
        // Not the hotkey: Caps Lock works as usual.
        let mut f = KeyFilter::new(HotkeyChoice::RightCtrl);
        assert!(!f.handle(RawKey::down(vk::CAPITAL)).swallow);
    }

    #[test]
    fn right_alt_alone_replays_its_release_behind_a_mask_key() {
        let mut f = KeyFilter::new(HotkeyChoice::RightAlt);
        let ds = feed(&mut f, &[RawKey::down(vk::RMENU), RawKey::up(vk::RMENU)]);
        assert_eq!(ds[0].input, Some(HotkeyDown));
        assert!(!ds[0].swallow, "the press reaches apps");
        assert_eq!(ds[1].input, Some(HotkeyUp));
        assert!(ds[1].swallow && ds[1].replay_alt_up);

        // Right Alt + Tab: a real shortcut, released normally.
        let ds = feed(
            &mut f,
            &[
                RawKey::down(vk::RMENU),
                RawKey::down(0x09),
                RawKey::up(0x09),
                RawKey::up(vk::RMENU),
            ],
        );
        let last = ds.last().unwrap();
        assert_eq!(last.input, Some(HotkeyUp));
        assert!(!last.swallow && !last.replay_alt_up);
    }

    #[test]
    fn altgr_fake_left_ctrl_is_not_another_key() {
        let fake = |up: bool| RawKey {
            vk: u32::from(vk::LCONTROL),
            scan: ALTGR_FAKE_LCTRL_SCAN,
            flags: if up { LLKHF_UP } else { 0 },
        };
        let ralt = |up: bool| RawKey {
            vk: u32::from(vk::RMENU),
            scan: 0x38,
            flags: LLKHF_EXTENDED | if up { LLKHF_UP } else { 0 },
        };
        let mut f = KeyFilter::new(HotkeyChoice::RightAlt);
        let ds = feed(&mut f, &[fake(false), ralt(false), fake(true), ralt(true)]);
        let kinds: Vec<_> = ds.iter().filter_map(|d| d.input).collect();
        assert_eq!(kinds, vec![HotkeyDown, HotkeyUp]);
        assert!(ds[3].replay_alt_up, "pressed alone");

        // With Right Ctrl as the hotkey, AltGr (e.g. typing €) while holding it is a shortcut,
        // once (the fake Ctrl doesn't count twice).
        let mut f = KeyFilter::new(HotkeyChoice::RightCtrl);
        let got = inputs(
            &mut f,
            &[
                RawKey::down(vk::RCONTROL),
                fake(false),
                ralt(false),
                RawKey::up(vk::RCONTROL),
            ],
        );
        assert_eq!(got, vec![HotkeyDown, OtherKey, HotkeyUp]);
    }

    #[test]
    fn changing_the_hotkey_forgets_a_press_in_progress() {
        let mut f = KeyFilter::new(HotkeyChoice::RightCtrl);
        f.handle(RawKey::down(vk::RCONTROL));
        assert!(f.hotkey_down());
        f.set_choice(HotkeyChoice::CapsLock);
        assert!(!f.hotkey_down());
        assert_eq!(f.choice(), HotkeyChoice::CapsLock);
        assert_eq!(f.handle(RawKey::up(vk::RCONTROL)).input, None);
        // A release of the new hotkey without its press is swallowed but means nothing.
        let d = f.handle(RawKey::up(vk::CAPITAL));
        assert_eq!(d.input, None);
        assert!(d.swallow);
    }

    #[test]
    fn out_of_range_key_codes_pass_through() {
        let mut f = KeyFilter::new(HotkeyChoice::RightCtrl);
        let d = f.handle(RawKey {
            vk: 0x1_0000,
            scan: 0,
            flags: 0,
        });
        assert_eq!(d, Decision::default());
    }
}
