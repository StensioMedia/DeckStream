//! On-demand MCP connections. Tool calls are never automatically replayed.
mod connect;
#[cfg(test)]
mod tests;

use deckstream_core::model::McpServerConfig;
use rmcp::{RoleClient, model::CallToolRequestParams, service::RunningService};
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, io, sync::Arc, time::Duration};
use tokio::sync::Mutex;

type Client = RunningService<RoleClient, ()>;
type Slot = Arc<Mutex<Option<Session>>>;

struct Session {
    definition: McpServerConfig,
    secrets: BTreeMap<String, String>,
    client: Client,
}

#[derive(Default)]
pub struct McpClients {
    sessions: Mutex<BTreeMap<String, Slot>>,
}

enum Request<'a> {
    Tools,
    Call(&'a str, &'a Map<String, Value>),
}

impl McpClients {
    /// Returns the complete paginated tools list as `{ "tools": [...] }`.
    pub async fn tools(
        &self,
        id: &str,
        definition: &McpServerConfig,
        secrets: &BTreeMap<String, String>,
    ) -> io::Result<Value> {
        self.request(id, definition, secrets, Request::Tools).await
    }

    /// Returns the MCP CallToolResult, including its `isError` field.
    pub async fn call(
        &self,
        id: &str,
        definition: &McpServerConfig,
        secrets: &BTreeMap<String, String>,
        tool: &str,
        arguments: &Map<String, Value>,
    ) -> io::Result<Value> {
        self.request(id, definition, secrets, Request::Call(tool, arguments))
            .await
    }

    async fn request(
        &self,
        id: &str,
        definition: &McpServerConfig,
        secrets: &BTreeMap<String, String>,
        request: Request<'_>,
    ) -> io::Result<Value> {
        let duration = Duration::from_secs(definition.timeout_s);
        let deadline = tokio::time::Instant::now()
            .checked_add(duration)
            .filter(|_| !duration.is_zero())
            .ok_or_else(|| io::Error::other("Ogiltig MCP-tidsgräns"))?;
        let operation = async {
            let slot = self.slot(id).await;
            let mut cached = slot.lock().await;
            // Taking ownership makes cancellation discard this connection too.
            let prior = cached.take();
            // Validate after taking the session so a removed credential revokes an
            // idle connection without replacing a gate that another call still owns.
            let credentials = connect::credentials(definition, secrets)?;
            let session = self.session(prior, definition, credentials).await?;
            let value = perform(&session.client, request).await?;
            *cached = Some(session);
            Ok(value)
        };
        tokio::time::timeout_at(deadline, operation)
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "MCP-tidsgränsen passerades"))?
    }

    async fn slot(&self, id: &str) -> Slot {
        self.sessions
            .lock()
            .await
            .entry(id.to_owned())
            .or_default()
            .clone()
    }

    async fn session(
        &self,
        prior: Option<Session>,
        definition: &McpServerConfig,
        secrets: BTreeMap<String, String>,
    ) -> io::Result<Session> {
        if let Some(mut session) = prior {
            if session.definition == *definition
                && session.secrets == secrets
                && !session.client.is_closed()
            {
                return Ok(session);
            }
            let _ = session.client.close().await;
        }
        let client = connect::open(definition, &secrets).await?;
        Ok(Session {
            definition: definition.clone(),
            secrets,
            client,
        })
    }

    /// Close all connections after config/credential changes and before runtime shutdown.
    /// Active requests finish first. Keep slots registered so concurrent new work
    /// waits behind the same server gate while its cached connection is cleared.
    pub async fn clear(&self) {
        let sessions: Vec<_> = self.sessions.lock().await.values().cloned().collect();
        let mut closing = tokio::task::JoinSet::new();
        for slot in sessions {
            closing.spawn(async move {
                if let Some(mut session) = slot.lock().await.take() {
                    let _ = session
                        .client
                        .close_with_timeout(Duration::from_secs(5))
                        .await;
                }
            });
        }
        while closing.join_next().await.is_some() {}
    }
}

async fn perform(client: &Client, request: Request<'_>) -> io::Result<Value> {
    match request {
        Request::Tools => client
            .list_all_tools()
            .await
            .map(|tools| json!({"tools": tools}))
            .map_err(|_| io::Error::other("MCP kunde inte lista verktygen")),
        Request::Call(tool, arguments) => {
            let params =
                CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments.clone());
            let result = client.call_tool(params).await.map_err(|_| {
                io::Error::other("MCP-verktygsanropet misslyckades; det upprepas inte")
            })?;
            serde_json::to_value(result).map_err(|_| io::Error::other("Ogiltigt MCP-verktygssvar"))
        }
    }
}
