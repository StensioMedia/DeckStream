use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{io, os::windows::ffi::OsStrExt, path::PathBuf, ptr::null};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{
        SystemInformation::GetSystemDirectoryW,
        Threading::{CREATE_NEW_CONSOLE, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW},
    },
};

const SCRIPT: &str = include_str!("codex_review.ps1");

/// Opens an independent STA console. The folder dialog and review run in that process.
pub fn open_codex_review() -> io::Result<()> {
    let exe = system_powershell()?;
    let executable: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
    let mut command = command_line()?;
    let start = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: Executable is NUL-terminated; command is writable and lives through the call.
    // No parent handles are inherited. Windows gives the new console its own standard handles.
    if unsafe {
        CreateProcessW(
            executable.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            0,
            CREATE_NEW_CONSOLE,
            null(),
            null(),
            &start,
            &mut process,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: A successful CreateProcessW returns these two owned handles exactly once.
    // Closing them neither waits for nor terminates the independent console process.
    unsafe {
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
    }
    Ok(())
}

fn command_line() -> io::Result<Vec<u16>> {
    let bytes: Vec<_> = SCRIPT.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encoded = STANDARD.encode(bytes);
    let command = super::wide(&format!(
        "powershell.exe -NoLogo -NoProfile -STA -EncodedCommand {encoded}"
    ));
    if command.len() > 32767 {
        return Err(io::Error::other("Codex review-startfilen är för stor."));
    }
    Ok(command)
}

fn system_powershell() -> io::Result<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let mut path = [0u16; 32768];
    // SAFETY: The buffer is writable and holds the specified number of UTF-16 code units.
    let size = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    if size == 0 || size >= path.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(PathBuf::from(OsString::from_wide(&path[..size]))
        .join("WindowsPowerShell/v1.0/powershell.exe"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn encoded_launcher_is_sta_and_within_the_windows_command_line_limit() {
        let line = super::command_line().unwrap();
        let text = String::from_utf16(&line[..line.len() - 1]).unwrap();
        assert!(text.contains("-NoProfile -STA -EncodedCommand "));
        assert!(line.len() < 32767);
    }
}
