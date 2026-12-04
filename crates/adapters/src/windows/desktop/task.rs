use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$taskName = 'DeckStream'
$description = 'DeckStream: start vid inloggning och omstart vid fel.'
$old = Get-ScheduledTask -TaskName $taskName -TaskPath '\' -ErrorAction SilentlyContinue
if ($old -and $old.Description -ne $description) { throw 'Namnet används redan av en annan uppgift.' }
if ($env:DECKSTREAM_TASK_ACTION -eq 'remove') {
    if ($old) { Unregister-ScheduledTask -TaskName $taskName -TaskPath '\' -Confirm:$false }
    return
}
$user = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$arguments = @{Execute = $env:DECKSTREAM_TASK_EXE; Argument = '--supervise'}
if ($env:DECKSTREAM_TASK_DIR) {
    $arguments.Argument = '--supervise --data-dir "' + $env:DECKSTREAM_TASK_DIR.TrimEnd('\','/') + '\."'
}
$action = New-ScheduledTaskAction @arguments
$settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
Register-ScheduledTask -TaskName $taskName -TaskPath '\' -Principal $principal -Trigger $trigger -Action $action -Settings $settings -Description $description -Force | Out-Null
"#;

fn scheduler(exe: Option<&Path>, data: Option<&Path>) -> io::Result<()> {
    let windows = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let powershell = windows.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut cmd = Command::new(powershell);
    cmd.env_remove("DECKSTREAM_TASK_DIR");
    if let Some(dir) = data {
        if !dir.is_absolute() || dir.to_string_lossy().contains(['"', '\r', '\n']) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Datakatalogen måste vara en absolut Windows-sökväg",
            ));
        }
        cmd.env("DECKSTREAM_TASK_DIR", dir);
    }
    cmd.creation_flags(0x0800_0000)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            SCRIPT,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some(path) = exe {
        if !path.is_absolute() || !path.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Exe-filen måste finnas och anges med absolut sökväg",
            ));
        }
        cmd.env("DECKSTREAM_TASK_ACTION", "install")
            .env("DECKSTREAM_TASK_EXE", path);
    } else {
        cmd.env("DECKSTREAM_TASK_ACTION", "remove");
    }
    let output = cmd.output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "Schemaläggaren: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

/// Installerar uppgiften för aktuell interaktiv Windows-användare.
pub fn install(exe: &Path) -> io::Result<()> {
    scheduler(Some(exe), None)
}
pub fn install_with_data_dir(exe: &Path, data: Option<&Path>) -> io::Result<()> {
    scheduler(Some(exe), data)
}
pub fn uninstall() -> io::Result<()> {
    scheduler(None, None)
}
