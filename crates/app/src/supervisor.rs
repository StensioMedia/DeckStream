//! Schemaläggarens action väntar på appen och begränsar kraschåterstarter.
use deckstream_core::runtime::RestartBudget;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

const RETRY_MS: u64 = 180_000;
const WINDOW_MS: u64 = 600_000;
const RETRIES: usize = 3;

pub fn run(root: PathBuf) -> io::Result<i32> {
    fs::create_dir_all(&root)?;
    let root = root.canonicalize()?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(["--supervised-child", "--data-dir"])
        .arg(&root);
    watch_command(&mut command, &root, RETRY_MS, WINDOW_MS, RETRIES)
}

fn watch_command(
    command: &mut Command,
    root: &Path,
    delay_ms: u64,
    window_ms: u64,
    retries: usize,
) -> io::Result<i32> {
    let mut log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("supervisor.log"))?;
    let errors = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("supervisor-child.log"))?;
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(errors);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let clock = Instant::now();
    let mut budget = RestartBudget::new(retries, window_ms, delay_ms);
    let mut starts = 0;
    loop {
        starts += 1;
        record(&mut log, &format!("start {starts}"));
        let result = wait_for_child(command);
        let detail = match &result {
            Ok(status) => format!("exit {status}"),
            Err(error) => format!("startfel {error}"),
        };
        record(&mut log, &detail);
        if result.as_ref().is_ok_and(|status| status.success()) {
            return Ok(0);
        }
        let now = clock.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let Some(next) = budget.next_restart(now) else {
            record(&mut log, "omstartsbudget förbrukad");
            return result.map(|status| status.code().unwrap_or(1));
        };
        record(&mut log, &format!("väntar {delay_ms} ms före omstart"));
        std::thread::sleep(Duration::from_millis(next.saturating_sub(now)));
    }
}

fn wait_for_child(command: &mut Command) -> io::Result<ExitStatus> {
    let mut child = command.spawn()?;
    // wait() stänger annars stdin. Detta handtag är barnets livstidskoppling.
    let _lifetime = child.stdin.take();
    child.wait()
}

pub fn follow_parent(exit: deckstream_adapters::windows::desktop::DesktopExit) -> io::Result<()> {
    std::thread::Builder::new()
        .name("deckstream-parent".into())
        .spawn(move || {
            let mut byte = [0];
            let input = io::stdin();
            let mut input = input.lock();
            loop {
                match input.read(&mut byte) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            let _ = exit.request_quit();
        })?;
    Ok(())
}

fn record(file: &mut File, event: &str) {
    let _ = writeln!(file, "{} | {}", crate::wall_time::timestamp(), event);
    let _ = file.flush();
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
