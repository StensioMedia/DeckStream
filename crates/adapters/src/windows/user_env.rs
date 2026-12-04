use super::wide;
use std::io;
use windows_sys::Win32::{System::Registry::*, UI::WindowsAndMessaging::*};
fn delete_token(key: &str) -> io::Result<bool> {
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS,
    };

    // SAFETY: Båda namnen är nollterminerade och giltiga under registeranropet.
    let rc = unsafe {
        RegDeleteKeyValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide("DECKSTREAM_TOKEN").as_ptr(),
        )
    };
    match rc {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(false),
        ERROR_SUCCESS => Ok(true),
        _ => Err(io::Error::from_raw_os_error(rc as i32)),
    }
}

pub fn remove_hook_token() -> io::Result<()> {
    if !delete_token("Environment")? {
        return Ok(());
    }
    let section = wide("Environment");
    // SAFETY: Den synkrona broadcasten bär en giltig sträng tills anropet har återkommit.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            section.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            1000,
            std::ptr::null_mut(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;

    struct TestKey(Vec<u16>);
    impl Drop for TestKey {
        fn drop(&mut self) {
            // SAFETY: Testet äger nyckeln och namnet är nollterminerat under anropet.
            unsafe {
                RegDeleteKeyW(HKEY_CURRENT_USER, self.0.as_ptr());
            }
        }
    }

    #[test]
    fn removes_only_the_named_value_and_tolerates_a_missing_value_or_key() {
        let name = format!(r"Software\DeckStream-RegistryTest-{}", std::process::id());
        let path = TestKey(wide(&name));
        let data = wide("syntetiskt");
        // SAFETY: Endast testprocessens namngivna undernyckel berörs. Buffertarna lever under anropen.
        unsafe {
            for name in ["DECKSTREAM_TOKEN", "behåll"] {
                assert_eq!(
                    RegSetKeyValueW(
                        HKEY_CURRENT_USER,
                        path.0.as_ptr(),
                        wide(name).as_ptr(),
                        REG_SZ,
                        data.as_ptr().cast(),
                        (data.len() * 2) as u32
                    ),
                    ERROR_SUCCESS
                );
            }
            assert!(delete_token(&name).unwrap());
            assert!(!delete_token(&name).unwrap());
            assert_eq!(
                RegDeleteKeyValueW(HKEY_CURRENT_USER, path.0.as_ptr(), wide("behåll").as_ptr()),
                ERROR_SUCCESS
            );
            assert_eq!(
                RegDeleteKeyW(HKEY_CURRENT_USER, path.0.as_ptr()),
                ERROR_SUCCESS
            );
            assert!(!delete_token(&name).unwrap());
        }
    }
}
