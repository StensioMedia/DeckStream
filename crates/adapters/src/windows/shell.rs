use super::wide;
use std::{io, ptr};
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

pub fn open(path: &str) -> io::Result<()> {
    if path.contains('\0') {
        return Err(io::Error::other("Ogiltigt mål"));
    }
    // SAFETY: Strängarna är terminierade och parametrarna som saknas får vara null.
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            wide("open").as_ptr(),
            wide(path).as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        return Err(io::Error::other("Windows kunde inte öppna målet"));
    }
    Ok(())
}
