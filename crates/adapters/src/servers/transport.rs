use super::HttpResult;
use super::metrics::Metrics;
use super::process::{capture, invalid};
use deckstream_core::model::{
    valid_deck_command as valid_remote_command, valid_ssh_alias as valid_alias,
};
use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::process::Command;

#[derive(Clone, Debug)]
pub struct ServerIo {
    ssh: PathBuf,
    connect_timeout_s: u64,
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
        let input = curl_input(method, url, bearer, body)?;
        let mut child = Command::new(system_tool("curl.exe", "curl"));
        let sink = if cfg!(windows) { "NUL" } else { "/dev/null" };
        child.args([
            "--disable",
            "--silent",
            "--globoff",
            "--proto",
            "=http,https",
            "--output",
            sink,
            "--write-out",
            "%{http_code}",
            "--config",
            "-",
        ]);
        let start = Instant::now();
        let bytes = capture(child, Some(input.as_bytes()), deadline).await?;
        let status = std::str::from_utf8(&bytes)
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|code| (100..=599).contains(code))
            .ok_or_else(|| io::Error::other("Ogiltig HTTP-status"))?;
        Ok(HttpResult {
            status,
            latency_ms: start.elapsed().as_millis().try_into().unwrap_or(u64::MAX),
        })
    }
}

fn curl_value(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
}

fn curl_input(
    method: &str,
    url: &str,
    bearer: Option<&str>,
    body: Option<&str>,
) -> io::Result<String> {
    if !matches!(
        method,
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
    ) || !url.starts_with("http://") && !url.starts_with("https://")
        || url.chars().any(char::is_control)
    {
        return Err(invalid("Ogiltig HTTP-metod eller URL"));
    }
    let mut input = format!("url = \"{}\"\nrequest = \"{method}\"\n", curl_value(url));
    if method == "HEAD" {
        input.push_str("head\n");
    }
    if let Some(token) = bearer {
        if token.is_empty() || !token.bytes().all(|b| (33..=126).contains(&b)) {
            return Err(invalid("Ogiltig HTTP-token"));
        }
        input.push_str(&format!(
            "header = \"Authorization: Bearer {}\"\n",
            curl_value(token)
        ));
    }
    if let Some(data) = body {
        if data.contains('\0') || data.len() > 1024 * 1024 {
            return Err(invalid("Ogiltig storlek eller NUL i HTTP-innehåll"));
        }
        input.push_str(&format!("data-raw = \"{}\"\n", curl_value(data)));
    }
    Ok(input)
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

    #[test]
    fn curl_quotes_literal_data_and_rejects_invalid_headers() {
        assert_eq!(curl_value("a\n\"b\\c"), "a\\n\\\"b\\\\c");
        assert!(curl_input("GET", "file:///a", None, None).is_err());
        assert!(curl_input("GET", "https://a", Some("ab\rc"), None).is_err());
        assert!(curl_input("GET", "https://a", None, None).is_ok());
    }
}
