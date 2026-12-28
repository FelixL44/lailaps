//! "Bei der Anmeldung starten": per user, no admin rights. The state always comes from the system,
//! because the user can also change it in the system settings or the Task Manager.
#[cfg(target_os = "macos")]
pub use mac::*;
#[cfg(windows)]
pub use win::*;

/// The app as a login item of macOS 13+; it shows up in System Settings under its own name.
#[cfg(target_os = "macos")]
mod mac {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSError;

    #[link(name = "ServiceManagement", kind = "framework")]
    unsafe extern "C" {}

    fn this_app() -> Retained<AnyObject> {
        // SAFETY: a class property without arguments; the framework is linked above.
        unsafe { msg_send![class!(SMAppService), mainAppService] }
    }

    pub fn is_on() -> bool {
        const ENABLED: isize = 1; // SMAppServiceStatusEnabled
        // SAFETY: `status` is an NSInteger property.
        let status: isize = unsafe { msg_send![&*this_app(), status] };
        status == ENABLED
    }

    pub fn set(on: bool) -> Result<(), String> {
        let app = this_app();
        // SAFETY: both take only an NSError out-pointer and return BOOL.
        let done: Result<(), Retained<NSError>> = unsafe {
            if on { msg_send![&*app, registerAndReturnError: _] } else { msg_send![&*app, unregisterAndReturnError: _] }
        };
        if is_on() == on {
            return Ok(());
        }
        let why = done.err().map(|e| format!(" ({})", e.localizedDescription())).unwrap_or_default();
        Err(format!("macOS hat das nicht übernommen{why}. Ändern kannst du es unter Systemeinstellungen › Allgemein › Anmeldeobjekte."))
    }

    /// macOS says so in the event that opens the app, which is the current one only during `setup`.
    pub fn started_at_login() -> bool {
        const PROPERTY_DATA: u32 = u32::from_be_bytes(*b"prdt"); // keyAEPropData
        const LOGIN_ITEM: u32 = u32::from_be_bytes(*b"lgit"); // keyAELaunchedAsLogInItem
        // SAFETY: documented signatures; messages to a missing event or parameter are not sent.
        unsafe {
            let manager: Retained<AnyObject> = msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
            let event: Option<Retained<AnyObject>> = msg_send![&*manager, currentAppleEvent];
            let Some(event) = event else { return false };
            let reason: Option<Retained<AnyObject>> = msg_send![&*event, paramDescriptorForKeyword: PROPERTY_DATA];
            reason.is_some_and(|r| {
                let code: u32 = msg_send![&*r, enumCodeValue];
                code == LOGIN_ITEM
            })
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use objc2::sel;

        /// Reads only. Never call `set` here: it would register a real login item on this Mac.
        #[test]
        fn the_test_program_is_no_login_item() {
            assert!(!is_on());
            assert!(!started_at_login());
            for method in [sel!(registerAndReturnError:), sel!(unregisterAndReturnError:)] {
                // SAFETY: NSObject protocol method.
                let known: bool = unsafe { msg_send![&*this_app(), respondsToSelector: method] };
                assert!(known, "{method}");
            }
        }
    }
}

/// The `Run` key of the current user. The uninstaller removes the value named after the product.
#[cfg(windows)]
mod win {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
    use windows::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, REG_SZ, RRF_RT_REG_BINARY,
        RRF_RT_REG_SZ,
    };

    const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    /// Where the Task Manager and the Settings note that the user switched an entry off.
    const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
    const AT_LOGIN: &str = "--at-login";

    pub fn is_on() -> bool {
        is_on_as(crate::TITLE)
    }

    pub fn set(on: bool) -> Result<(), String> {
        set_as(crate::TITLE, on).map_err(|e| format!("Windows hat das nicht übernommen ({e})."))
    }

    pub fn started_at_login() -> bool {
        std::env::args_os().any(|a| a == AT_LOGIN)
    }

    fn command() -> std::io::Result<HSTRING> {
        Ok(HSTRING::from(format!("\"{}\" {AT_LOGIN}", std::env::current_exe()?.display())))
    }

    /// On means: exactly this program is entered, and not switched off elsewhere.
    fn is_on_as(name: &str) -> bool {
        let entered = read(RUN, name, RRF_RT_REG_SZ);
        let ours = command().is_ok_and(|c| entered.as_deref() == Some(&to_bytes(&c)));
        // The first byte is even for "on" and odd for "off"; without a value nobody switched it off.
        ours && !read(APPROVED, name, RRF_RT_REG_BINARY).is_some_and(|v| v.first().is_some_and(|b| b & 1 == 1))
    }

    fn set_as(name: &str, on: bool) -> std::io::Result<()> {
        let value = HSTRING::from(name);
        // SAFETY: all strings and `data` outlive the calls.
        unsafe {
            if !on {
                return removed(RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, &value));
            }
            removed(RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, &value))?;
            let data = to_bytes(&command()?);
            let len = data.len() as u32;
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN, &value, REG_SZ.0, Some(data.as_ptr().cast()), len).ok()?;
        }
        Ok(())
    }

    /// Nothing there to remove is fine too.
    fn removed(result: WIN32_ERROR) -> std::io::Result<()> {
        if result == ERROR_FILE_NOT_FOUND { Ok(()) } else { Ok(result.ok()?) }
    }

    /// UTF-16 with the closing NUL, as the registry stores it.
    fn to_bytes(s: &HSTRING) -> Vec<u8> {
        s.iter().chain(&[0]).flat_map(|c| c.to_le_bytes()).collect()
    }

    fn read(key: PCWSTR, name: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; 4096];
        let mut len = buf.len() as u32;
        let name = HSTRING::from(name);
        // SAFETY: `len` is the size of `buf`; both outlive the call.
        let result = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, key, &name, kind, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
        };
        buf.truncate(len as usize);
        result.is_ok().then_some(buf)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use windows::Win32::System::Registry::REG_BINARY;

        #[test]
        fn switches_on_and_off_and_sees_the_task_manager() {
            const NAME: &str = "indexer-pur-test"; // not the real entry
            struct Cleanup;
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    for key in [RUN, APPROVED] {
                        // SAFETY: the strings outlive the call.
                        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, &HSTRING::from(NAME)) };
                    }
                }
            }
            let _cleanup = Cleanup;
            assert!(!is_on_as(NAME));
            set_as(NAME, false).unwrap(); // already off
            set_as(NAME, true).unwrap();
            assert!(is_on_as(NAME));

            let off = [3u8, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]; // what the Task Manager writes
            // SAFETY: `off` outlives the call.
            unsafe {
                RegSetKeyValueW(HKEY_CURRENT_USER, APPROVED, &HSTRING::from(NAME), REG_BINARY.0, Some(off.as_ptr().cast()), 12)
            }
            .ok()
            .unwrap();
            assert!(!is_on_as(NAME), "switched off in the Task Manager");
            set_as(NAME, true).unwrap();
            assert!(is_on_as(NAME), "the menu item switches it on again");

            set_as(NAME, false).unwrap();
            assert!(!is_on_as(NAME));
        }
    }
}
