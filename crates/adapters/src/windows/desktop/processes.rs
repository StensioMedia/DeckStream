use std::io;
use std::mem::size_of;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_FILES, GetLastError, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

/// Körs endast som diagnos vid fel när USB-enheten öppnas.
pub fn elgato_running() -> io::Result<bool> {
    // SAFETY: TH32CS_SNAPPROCESS behöver inget process-id; giltigt handtag stängs nedan.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: entry har rätt dwSize och finns kvar genom hela enumereringen.
    let mut found = unsafe { Process32FirstW(snapshot, &mut entry) };
    let result = loop {
        if found == 0 {
            // SAFETY: Läs samma tråds felkod direkt efter Process32FirstW/NextW.
            let error = unsafe { GetLastError() };
            break if error == ERROR_NO_MORE_FILES {
                Ok(false)
            } else {
                Err(io::Error::from_raw_os_error(error as i32))
            };
        }
        let name = &entry.szExeFile;
        let length = name.iter().position(|ch| *ch == 0).unwrap_or(name.len());
        if String::from_utf16_lossy(&name[..length]).eq_ignore_ascii_case("StreamDeck.exe") {
            break Ok(true);
        }
        // SAFETY: Samma giltiga snapshot och entriestruktur som vid första anropet.
        found = unsafe { Process32NextW(snapshot, &mut entry) };
    };
    // SAFETY: snapshot ägs av detta anrop och stängs exakt en gång.
    unsafe {
        CloseHandle(snapshot);
    }
    result
}
