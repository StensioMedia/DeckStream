use super::{ServerIo, run_command};
use deckstream_core::ports::{CommandRunner, HttpClient, HttpResult, SshClient};
use std::{io, time::Duration};

impl HttpClient for ServerIo {
    async fn request(
        &self,
        method: &str,
        url: &str,
        bearer: Option<&str>,
        body: Option<&str>,
        deadline: Duration,
    ) -> io::Result<HttpResult> {
        self.http(method, url, bearer, body, deadline).await
    }
}

impl CommandRunner for ServerIo {
    async fn run(
        &self,
        argv: &[String],
        cwd: Option<&str>,
        deadline: Duration,
    ) -> io::Result<Vec<u8>> {
        run_command(argv, cwd, deadline).await
    }
}

impl SshClient for ServerIo {
    async fn remote(&self, alias: &str, command: &str, deadline: Duration) -> io::Result<String> {
        self.ssh(alias, command, deadline).await
    }
}
