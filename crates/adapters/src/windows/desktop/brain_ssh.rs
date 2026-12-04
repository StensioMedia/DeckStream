use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::io;
use std::os::windows::{
    ffi::OsStrExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use std::path::{Path, PathBuf};
use std::ptr::null;
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0},
    System::{
        SystemInformation::GetSystemDirectoryW,
        Threading::{
            CREATE_NEW_CONSOLE, CreateProcessW, GetExitCodeProcess, INFINITE, PROCESS_INFORMATION,
            STARTUPINFOW, WaitForSingleObject,
        },
    },
};

const SCRIPT: &str = include_str!("brain_ssh.ps1");

pub struct BrainSetupWindow(OwnedHandle);

impl BrainSetupWindow {
    pub fn open(data: &Path) -> io::Result<Self> {
        let exe = system_powershell()?;
        let executable: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
        let directory: Vec<_> = data.as_os_str().encode_wide().chain([0]).collect();
        let script = STANDARD.encode(
            SCRIPT
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        );
        let mut command = super::wide(&format!(
            "powershell.exe -NoLogo -NoProfile -EncodedCommand {script}"
        ));
        let start = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        // SAFETY: Sökvägarna är nollterminerade. Kommandoraden är skrivbar och giltig under anropet.
        // Windows skapar konsolens egna standardhandtag. Inga öppna handtag ärvs från appen.
        if unsafe {
            CreateProcessW(
                executable.as_ptr(),
                command.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_NEW_CONSOLE,
                null(),
                directory.as_ptr(),
                &start,
                &mut process,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: Ett lyckat CreateProcessW överlämnar två nya, ägda handtag.
        unsafe {
            CloseHandle(process.hThread);
            Ok(Self(OwnedHandle::from_raw_handle(process.hProcess)))
        }
    }

    pub fn wait(self) -> io::Result<bool> {
        let handle = self.0.as_raw_handle();
        let mut code = 0;
        // SAFETY: Processhandtaget ägs under hela väntan och code pekar på skrivbart minne.
        if unsafe { WaitForSingleObject(handle, INFINITE) } != WAIT_OBJECT_0
            || unsafe { GetExitCodeProcess(handle, &mut code) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(code == 0)
    }
}

fn system_powershell() -> io::Result<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    let mut path = [0u16; 32768];
    // SAFETY: Bufferten är skrivbar och rymmer det angivna antalet UTF-16-enheter.
    let size = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    if size == 0 || size >= path.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(PathBuf::from(OsString::from_wide(&path[..size]))
        .join("WindowsPowerShell/v1.0/powershell.exe"))
}
