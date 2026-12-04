//! Windowsintegration. FFI hanteras endast i dessa moduler.
#![allow(unsafe_code)]
mod audio;
pub mod claude_team;
pub mod credentials;
pub mod desktop;
pub mod keyboard;
pub mod shell;
pub mod user_env;

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Serialiserar redigering av Claudes inställningar mellan GUI och CLI. Windows städar vid avslut.
pub fn settings_lock(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(path)
        .map_err(|error| {
            if error.raw_os_error()
                == Some(windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION as i32)
            {
                std::io::Error::new(
                    std::io::ErrorKind::WouldBlock,
                    "DeckStream ändrar redan Claude-inställningarna. Försök igen.",
                )
            } else {
                error
            }
        })
}
