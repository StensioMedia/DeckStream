use super::HttpResult;
use super::metrics::Metrics;
use super::process::{capture, invalid};
use deckstream_core::model::{
    valid_deck_command as valid_remote_command, valid_ssh_alias as valid_alias,
};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::OnceCell;

#[path = "http.rs"]
mod http;

#[derive(Clone, Debug)]
pub struct ServerIo {
    ssh: PathBuf,
    connect_timeout_s: u64,
    http: Arc<OnceCell<reqwest::Client>>,
}

fn system_tool(windows_relative: &str, unix: &str) -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("System32")
            .join(windows_relative)
    } else {
        PathBuf::from(unix)
    }
}

impl Default for ServerIo {
    fn default() -> Self {
        Self::with_ssh("ssh.exe", 5)
    }
}

impl ServerIo {
    pub fn with_ssh(executable: &str, connect_timeout_s: u64) -> Self {
        let ssh = if matches!(executable, "ssh" | "ssh.exe" | "") {
            system_tool("OpenSSH/ssh.exe", "ssh")
        } else {
            PathBuf::from(executable)
        };
        Self {
            ssh,
            connect_timeout_s: connect_timeout_s.max(1),
            http: Arc::new(OnceCell::new()),
        }
    }

    pub async fn ssh(&self, alias: &str, command: &str, deadline: Duration) -> io::Result<String> {
        if !valid_alias(alias) || !valid_remote_command(command) {
            return Err(invalid("Ogiltigt SSH-alias eller okänt deck-run-kommando"));
        }
        let mut child = Command::new(&self.ssh);
        child
            .args([
                "-T",
                "-o",
                "BatchMode=yes",
                "-o",
                "StrictHostKeyChecking=yes",
                "-o",
                "ClearAllForwardings=yes",
                "-o",
                "PermitLocalCommand=no",
                "-o",
                "UpdateHostKeys=no",
                "-o",
                "ForwardAgent=no",
                "-o",
            ])
            .arg(format!("ConnectTimeout={}", self.connect_timeout_s))
            .args(["--", alias, command]);
        let output = capture(child, None, deadline).await?;
        String::from_utf8(output)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "SSH-utdata är inte UTF-8"))
    }

    pub async fn metrics(&self, alias: &str, deadline: Duration) -> io::Result<Metrics> {
        Metrics::parse(&self.ssh(alias, "metrics", deadline).await?)
    }

    pub async fn http(
        &self,
        method: &str,
        url: &str,
        bearer: Option<&str>,
        body: Option<&str>,
        deadline: Duration,
    ) -> io::Result<HttpResult> {
        http::send(&self.http, method, url, bearer, body, deadline).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_accepts_only_forced_command_protocol() {
        for ok in ["metrics", "reboot", "restart nginx", "reload foo@a.service"] {
            assert!(valid_remote_command(ok));
        }
        for bad in [
            "",
            "ssh",
            "restart  nginx",
            "restart nginx\n",
            "restart -f",
            "reboot now",
            "stop nginx",
        ] {
            assert!(!valid_remote_command(bad));
        }
        assert!(!valid_alias("-oBatchMode=no"));
        assert!(valid_alias("deck@server-1"));
    }
}
