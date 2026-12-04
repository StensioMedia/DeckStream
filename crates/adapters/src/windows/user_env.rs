use super::wide;
use std::io;
use windows_sys::Win32::{System::Registry::*, UI::WindowsAndMessaging::*};
pub fn set_hook_token(token: &str) -> io::Result<()> {
    let data = wide(token);
    // SAFETY: RegSetKeyValueW kopierar hela den nollterminerade UTF-16-bufferten.
    let rc = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide("Environment").as_ptr(),
            wide("DECKSTREAM_TOKEN").as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        )
    };
    if rc != 0 {
        return Err(io::Error::from_raw_os_error(rc as i32));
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
