//! Windows has no microphone prompt for desktop apps. Instead three switches in Settings →
//! Privacy & security → Microphone decide, stored by the CapabilityAccessManager:
//!
//! * "Microphone access" for the whole device: `HKLM\...\ConsentStore\microphone` `Value`;
//! * "Microphone access" for this user: `HKCU\...\ConsentStore\microphone` `Value`;
//! * "Let desktop apps access your microphone": `HKCU\...\microphone\NonPackaged` `Value`.
//!
//! Each holds "Allow" or "Deny"; a missing value means the default, which is allowed. If any
//! says Deny, the microphone delivers nothing, so dictation says so and offers
//! [`open_settings`] instead of listening to silence. (A Group Policy can also force it off;
//! that isn't read here.)

pub const CONSENT_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicAccess {
    Allowed,
    /// Off for the whole device (needs an administrator to turn back on).
    BlockedForDevice,
    /// "Microphone access" is off for this user.
    BlockedForUser,
    /// "Let desktop apps access your microphone" is off.
    BlockedForDesktopApps,
}

impl MicAccess {
    pub fn is_blocked(self) -> bool {
        self != MicAccess::Allowed
    }

    /// For the overlay.
    pub fn message(self) -> &'static str {
        match self {
            MicAccess::Allowed => "Microphone access is on.",
            MicAccess::BlockedForDevice => {
                "Microphone access is off for this PC. Turn it on in Settings → Privacy & security → Microphone (needs an administrator)."
            }
            MicAccess::BlockedForUser => {
                "Microphone access is off. Turn on \"Microphone access\" in Settings → Privacy & security → Microphone."
            }
            MicAccess::BlockedForDesktopApps => {
                "Desktop apps can't use the microphone. Turn on \"Let desktop apps access your microphone\" in Settings → Privacy & security → Microphone."
            }
        }
    }
}

fn denies(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim().eq_ignore_ascii_case("deny"))
}

/// The rule, from the three registry values (`None` when a value is missing).
pub fn decide(device: Option<&str>, user: Option<&str>, desktop_apps: Option<&str>) -> MicAccess {
    if denies(device) {
        MicAccess::BlockedForDevice
    } else if denies(user) {
        MicAccess::BlockedForUser
    } else if denies(desktop_apps) {
        MicAccess::BlockedForDesktopApps
    } else {
        MicAccess::Allowed
    }
}

#[cfg(windows)]
pub use win::{check, open_settings, read_values};

#[cfg(windows)]
mod win {
    use super::{decide, MicAccess, CONSENT_KEY};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn read(root: HKEY, subkey: &str) -> Option<String> {
        let key = wide(subkey);
        let name = wide("Value");
        let mut buf = [0u16; 64];
        let mut len = std::mem::size_of_val(&buf) as u32;
        // SAFETY: `buf` holds `len` bytes; the strings are null-terminated.
        let status = unsafe {
            RegGetValueW(
                root,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        };
        if status != 0 {
            return None;
        }
        let units = (len as usize / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..units]);
        Some(s.trim_end_matches('\0').to_string())
    }

    /// The raw values: (device, user, desktop apps).
    pub fn read_values() -> (Option<String>, Option<String>, Option<String>) {
        (
            read(HKEY_LOCAL_MACHINE, CONSENT_KEY),
            read(HKEY_CURRENT_USER, CONSENT_KEY),
            read(HKEY_CURRENT_USER, &format!(r"{CONSENT_KEY}\NonPackaged")),
        )
    }

    pub fn check() -> MicAccess {
        let (device, user, apps) = read_values();
        decide(device.as_deref(), user.as_deref(), apps.as_deref())
    }

    /// Opens Settings → Privacy & security → Microphone.
    pub fn open_settings() {
        let verb = wide("open");
        let uri = wide("ms-settings:privacy-microphone");
        // SAFETY: null-terminated strings; no window owner.
        unsafe {
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                uri.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_values_mean_allowed() {
        assert_eq!(decide(None, None, None), MicAccess::Allowed);
        assert_eq!(
            decide(Some("Allow"), Some("Allow"), Some("Allow")),
            MicAccess::Allowed
        );
    }

    #[test]
    fn any_deny_blocks_and_the_widest_switch_is_named() {
        assert_eq!(
            decide(Some("Deny"), Some("Deny"), Some("Deny")),
            MicAccess::BlockedForDevice
        );
        assert_eq!(
            decide(Some("Allow"), Some("Deny"), None),
            MicAccess::BlockedForUser
        );
        assert_eq!(
            decide(None, Some("Allow"), Some("Deny")),
            MicAccess::BlockedForDesktopApps
        );
        assert_eq!(
            decide(None, Some(" deny "), None),
            MicAccess::BlockedForUser
        );
    }

    #[test]
    fn unknown_values_are_not_treated_as_blocked() {
        assert_eq!(decide(Some("Prompt"), Some(""), None), MicAccess::Allowed);
    }

    #[test]
    fn messages_point_to_settings() {
        for a in [
            MicAccess::BlockedForDevice,
            MicAccess::BlockedForUser,
            MicAccess::BlockedForDesktopApps,
        ] {
            assert!(a.is_blocked());
            assert!(a.message().contains("Privacy & security → Microphone"));
        }
        assert!(!MicAccess::Allowed.is_blocked());
    }
}
