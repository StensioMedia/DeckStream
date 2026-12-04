use super::{Service, decode};
use crate::files::Settings;
use deckstream_server::HttpReply;
use serde_json::{Value, json};

impl Service {
    pub async fn persist(&self, op: &str, mut input: Value) -> HttpReply {
        let guard = self.disk.clone().lock_owned().await;
        let files = self.files.clone();
        let before = self.live.lock().await.settings.clone();
        let current_revision = self.live.lock().await.revision;
        if matches!(op, "save" | "mcp_layout")
            && input["revision"].as_u64() != Some(current_revision)
        {
            return Err("Filerna har ändrats. Läs in senaste versionen.".into());
        }
        if op == "mcp_layout" {
            input["config"] = serde_json::to_value(&before.config).map_err(|e| e.to_string())?;
        }
        let undo = op == "undo";
        let old_port = before.config.port;
        let f = files.clone();
        let next = tokio::task::spawn_blocking(move || -> Result<Settings, String> {
            if undo {
                f.previous().map_err(|e| e.to_string())
            } else {
                decode(&input)
            }
        })
        .await
        .map_err(|e| e.to_string())??;
        if op == "mcp_layout" {
            crate::mcp::check_layout_change(&before.layout, &next.layout)?;
        }
        let mcp_changed = before.config.mcp != next.config.mcp;
        let socket = crate::http_host::HttpHost::prepare(old_port, next.config.port)
            .await
            .map_err(|e| e.to_string())?;
        let (next, _guard) = tokio::task::spawn_blocking(move || {
            files.save(&before, &next)?;
            Ok::<_, std::io::Error>((next, guard))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        self.live.lock().await.replace(next, self.now());
        if mcp_changed {
            self.reset_mcp_clients();
        }
        self.audit.record(None, op, "ok");
        if let Some(socket) = socket {
            self.http.switch(socket).map_err(|e| e.to_string())?;
            return Ok(json!({"new_port":self.http.port()}));
        }
        Ok(json!({}))
    }
}
