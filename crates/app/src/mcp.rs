use crate::{secrets::Secrets, service::Service};
use deckstream_core::model::{Config, McpServerConfig, McpTransport};
use deckstream_server::HttpReply;
use serde_json::{Value, json};
use std::{collections::BTreeMap, io, path::PathBuf};

pub fn check_layout_change(
    before: &deckstream_core::model::Layout,
    next: &deckstream_core::model::Layout,
) -> Result<(), String> {
    use deckstream_core::model::Tile;
    let existing: std::collections::BTreeSet<_> = before
        .pages
        .iter()
        .flat_map(|p| p.keys.values())
        .filter(|button| !button.v2)
        .filter_map(|b| match &b.tile {
            Some(Tile::Cmd { id }) => Some(id),
            _ => None,
        })
        .collect();
    if next
        .pages
        .iter()
        .flat_map(|p| p.keys.values())
        .any(|b| !b.v2 && matches!(&b.tile, Some(Tile::Cmd { id }) if !existing.contains(id)))
    {
        return Err("Nya kommandorutor kräver granskning i den lokala redigeraren.".into());
    }
    Ok(())
}

pub fn bridge(root: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let settings: Config = serde_json::from_slice(&std::fs::read(root.join("config.json"))?)?;
    if !settings.mcp.enabled {
        return Err("Aktivera MCP i DeckStreams Inställningar först.".into());
    }
    let token = Secrets::new(false)
        .existing_mcp_token()?
        .ok_or("Starta DeckStream före MCP-klienten.")?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    runtime.block_on(deckstream_server::mcp::stdio_bridge(settings.port, token))?;
    Ok(())
}

impl Service {
    pub fn reset_mcp_clients(&self) {
        let clients = self.mcp_clients.clone();
        tokio::spawn(async move {
            clients.clear().await;
        });
    }
    pub async fn mcp(&self, op: &str, input: Value) -> HttpReply {
        let live = self.live.lock().await;
        let enabled = live.settings.config.mcp.enabled;
        if op == "_enabled" {
            return Ok(json!(enabled));
        }
        if !enabled {
            return Err("MCP är avstängt i Inställningar.".into());
        }
        drop(live);
        let result = match op {
            "deckstream_status" => Ok(self.live.lock().await.mcp_status()),
            "deckstream_get_layout" => {
                let live = self.live.lock().await;
                Ok(json!({"layout":live.settings.layout,"revision":live.revision}))
            }
            "deckstream_update_layout" => self.update_mcp_layout(input).await,
            "deckstream_show_page" => self.editor("page", input).await,
            "deckstream_set_brightness" => {
                let percent = input["percent"]
                    .as_u64()
                    .filter(|v| *v <= 100)
                    .ok_or("Ljusstyrka ska vara 0–100.")?;
                self.live.lock().await.brightness = percent as u8;
                Ok(json!({"brightness":percent}))
            }
            _ => Err("Okänt MCP-verktyg.".into()),
        };
        if op != "deckstream_status" && op != "deckstream_get_layout" {
            self.audit
                .record(None, op, if result.is_ok() { "ok" } else { "fel" });
            self.repaint.notify_one();
        }
        result
    }
    async fn update_mcp_layout(&self, input: Value) -> HttpReply {
        if input.get("config").is_some() {
            return Err("MCP får inte ändra kommandon, anslutningar eller hemligheter.".into());
        }
        self.persist("mcp_layout", input).await
    }
    pub async fn mcp_info(&self) -> HttpReply {
        let live = self.live.lock().await;
        let executable = std::env::current_exe().map_err(|e| e.to_string())?;
        Ok(
            json!({"enabled":live.settings.config.mcp.enabled,"url":format!("http://127.0.0.1:{}/mcp",self.http.port()),
            "client_config":{"mcpServers":{"deckstream":{"command":executable,"args":["--mcp","--data-dir",self.files.root]}}}}),
        )
    }
    pub async fn list_mcp_tools(&self, input: Value) -> HttpReply {
        if self.virtual_mode && !self.live_io {
            return Err("Externa MCP-anslutningar är avstängda i virtuellt provläge.".into());
        }
        let id = input["server"].as_str().ok_or("MCP-server krävs.")?;
        let definition = self
            .live
            .lock()
            .await
            .settings
            .config
            .mcp
            .servers
            .get(id)
            .cloned()
            .ok_or("Okänd MCP-server.")?;
        let secrets = self
            .resolve_mcp_secrets(&definition)
            .map_err(|e| e.to_string())?;
        self.mcp_clients
            .tools(id, &definition, &secrets)
            .await
            .map_err(|_| {
                "MCP-anslutningen misslyckades. Kontrollera servern, hemligheterna och tidsgränsen."
                    .into()
            })
    }
    pub async fn call_mcp(&self, config: &Config, id: &str) -> io::Result<String> {
        let binding = config
            .mcp
            .bindings
            .get(id)
            .ok_or_else(|| io::Error::other("Okänd MCP-koppling."))?;
        let definition = config
            .mcp
            .servers
            .get(&binding.server)
            .ok_or_else(|| io::Error::other("Okänd MCP-server."))?;
        let secrets = self.resolve_mcp_secrets(definition)?;
        let response = self
            .mcp_clients
            .call(
                &binding.server,
                definition,
                &secrets,
                &binding.tool,
                &binding.arguments,
            )
            .await;
        self.record_mcp_result(id, response).await
    }
    fn resolve_mcp_secrets(
        &self,
        definition: &McpServerConfig,
    ) -> io::Result<BTreeMap<String, String>> {
        let names: Vec<_> = match &definition.transport {
            McpTransport::Stdio { env_secrets, .. } => env_secrets.values().collect(),
            McpTransport::Http { secret, .. } => secret.iter().collect(),
        };
        names
            .into_iter()
            .map(|name| {
                Ok((
                    name.clone(),
                    self.secrets
                        .user_get(name)?
                        .ok_or_else(|| io::Error::other("En MCP-hemlighet saknas."))?,
                ))
            })
            .collect()
    }
    async fn record_mcp_result(&self, id: &str, response: io::Result<Value>) -> io::Result<String> {
        let failed = response.as_ref().map_or(true, |r| r["isError"] == true);
        let text = match response {
            Ok(result) => result
                .get("content")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    result
                        .get("structuredContent")
                        .unwrap_or(&result)
                        .to_string()
                }),
            Err(_) => "MCP-anropet misslyckades eller fick timeout.".into(),
        };
        let mut live = self.live.lock().await;
        if live.mcp_results.len() >= 16
            && !live.mcp_results.contains_key(id)
            && let Some(oldest) = live
                .mcp_results
                .iter()
                .min_by_key(|(_, v)| v["time_ms"].as_u64())
                .map(|(k, _)| k.clone())
        {
            live.mcp_results.remove(&oldest);
        }
        live.mcp_results.insert(id.into(), json!({"error":failed,"text":text.chars().take(8192).collect::<String>(),"time_ms":self.now()}));
        if failed {
            Err(io::Error::other(
                "MCP-verktyget misslyckades. Se resultatet under Status.",
            ))
        } else {
            Ok("MCP klart".into())
        }
    }
}
