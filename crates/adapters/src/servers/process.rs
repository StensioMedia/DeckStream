use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

const MAX_OUTPUT: u64 = 1024 * 1024;

pub async fn run_command(
    argv: &[String],
    cwd: Option<&str>,
    timeout: Duration,
) -> io::Result<Vec<u8>> {
    let (program, args) = argv.split_first().ok_or_else(|| invalid("Tomt kommando"))?;
    let mut command = Command::new(program);
    command.args(args);
    if let Some(path) = cwd {
        command.current_dir(Path::new(path));
    }
    capture(command, None, timeout).await
}

pub(super) fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub async fn run_psmux(args: &[String]) -> io::Result<()> {
    let (exe, argv) = args
        .split_first()
        .ok_or_else(|| invalid("Tom psmux-mall"))?;
    let mut cmd = Command::new(exe);
    cmd.args(argv);
    for key in [
        "PSMUX_TARGET_FULL",
        "PSMUX_TARGET_SESSION",
        "PSMUX_SESSION",
        "PSMUX_SESSION_NAME",
        "TMUX",
        "TMUX_PANE",
    ] {
        cmd.env_remove(key);
    }
    capture(cmd, None, Duration::from_secs(3)).await.map(|_| ())
}

pub(super) async fn capture(
    mut command: Command,
    input: Option<&[u8]>,
    timeout: Duration,
) -> io::Result<Vec<u8>> {
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW för bakgrundsarbete.
    command
        .kill_on_drop(true)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let operation = async {
        let mut child = crate::process_start::spawn(move || command.spawn()).await?;
        let mut stdin = child.stdin.take();
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Utkanal saknas"))?;
        let read = async {
            let mut output = Vec::new();
            stdout.take(MAX_OUTPUT + 1).read_to_end(&mut output).await?;
            if output.len() as u64 > MAX_OUTPUT {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Utdata översteg 1 MiB",
                ));
            }
            Ok(output)
        };
        let write = async {
            if let (Some(mut pipe), Some(bytes)) = (stdin.take(), input) {
                pipe.write_all(bytes).await?;
                pipe.shutdown().await?;
            }
            Ok(())
        };
        let (status, output, ()) = tokio::try_join!(child.wait(), read, write)?;
        if status.success() {
            Ok(output)
        } else {
            Err(io::Error::other(format!(
                "Processen avslutades med {status}"
            )))
        }
    };
    tokio::time::timeout(timeout, operation)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "Tidsgränsen passerades"))?
}
