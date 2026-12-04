use super::Client;
use deckstream_core::model::{McpServerConfig, McpTransport};
use process_wrap::tokio::{CommandWrap, KillOnDrop};
use rmcp::{
    ServiceExt,
    transport::{
        StreamableHttpClientTransport, TokioChildProcess, common::client_side_sse::NeverRetry,
        streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use std::{collections::BTreeMap, io, process::Stdio, sync::Arc};

pub(super) fn credentials(
    definition: &McpServerConfig,
    secrets: &BTreeMap<String, String>,
) -> io::Result<BTreeMap<String, String>> {
    let names: Vec<_> = match &definition.transport {
        McpTransport::Stdio { env_secrets, .. } => env_secrets.values().collect(),
        McpTransport::Http { secret, .. } => secret.iter().collect(),
    };
    names
        .into_iter()
        .map(|name| {
            let value = secrets
                .get(name)
                .ok_or_else(|| io::Error::other("En MCP-hemlighet saknas"))?;
            Ok((name.clone(), value.clone()))
        })
        .collect()
}

pub(super) async fn open(
    definition: &McpServerConfig,
    secrets: &BTreeMap<String, String>,
) -> io::Result<Client> {
    let result = match &definition.transport {
        McpTransport::Stdio {
            command,
            cwd,
            env_secrets,
        } => {
            let child = child(command, cwd.as_deref(), env_secrets, secrets).await?;
            ().serve(child).await
        }
        McpTransport::Http { url, secret } => {
            let mut config = StreamableHttpClientTransportConfig::with_uri(url.clone())
                .reinit_on_expired_session(false)
                .max_sse_event_size(1024 * 1024)
                .max_json_response_size(1024 * 1024)
                .max_error_response_size(0);
            config.retry_config = Arc::new(NeverRetry::default());
            if let Some(token) = secret.as_ref().and_then(|name| secrets.get(name)) {
                if token.is_empty() || !token.bytes().all(|b| (33..=126).contains(&b)) {
                    return Err(io::Error::other("Ogiltig MCP-token"));
                }
                config = config.auth_header(token);
            }
            let client = http_client().await?;
            ().serve(StreamableHttpClientTransport::with_client(client, config))
                .await
        }
    };
    // Transport errors may contain server-controlled text or credentials.
    result.map_err(|_| io::Error::other("MCP-anslutningen kunde inte startas"))
}

async fn http_client() -> io::Result<reqwest::Client> {
    tokio::task::spawn_blocking(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .pool_max_idle_per_host(0)
            .build()
    })
    .await
    .map_err(|_| io::Error::other("MCP HTTP-klienten kunde inte startas"))?
    .map_err(|_| io::Error::other("MCP HTTP-klienten kunde inte startas"))
}

async fn child(
    command: &[String],
    cwd: Option<&str>,
    env_secrets: &BTreeMap<String, String>,
    secrets: &BTreeMap<String, String>,
) -> io::Result<TokioChildProcess> {
    let (executable, args) = command
        .split_first()
        .ok_or_else(|| io::Error::other("MCP-kommandot är tomt"))?;
    let mut command = tokio::process::Command::new(executable);
    command.args(args).kill_on_drop(true);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    for (variable, name) in env_secrets {
        let value = secrets
            .get(name)
            .ok_or_else(|| io::Error::other("En MCP-hemlighet saknas"))?;
        if variable.is_empty() || variable.contains(['=', '\0']) || value.contains('\0') {
            return Err(io::Error::other("Ogiltig MCP-miljövariabel"));
        }
        command.env(variable, value);
    }
    crate::process_start::spawn(move || {
        TokioChildProcess::builder(process_tree(command))
            .stderr(Stdio::null())
            .spawn()
            .map(|(transport, _)| transport)
    })
    .await
    .map_err(|_| io::Error::other("MCP-processen kunde inte startas"))
}

fn process_tree(command: tokio::process::Command) -> CommandWrap {
    let mut command = CommandWrap::from(command);
    command.wrap(KillOnDrop);
    #[cfg(windows)]
    command
        .wrap(process_wrap::tokio::CreationFlags(0x0800_0000))
        .wrap(process_wrap::tokio::JobObject);
    #[cfg(unix)]
    command.wrap(process_wrap::tokio::ProcessGroup::leader());
    command
}
