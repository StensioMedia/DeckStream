mod persist;
use crate::{
    audit::Audit,
    files::{Files, Settings},
    live::Live,
    secrets::Secrets,
};
use deckstream_core::model::{Action, validate};
use deckstream_server::{Backend, ConfigReply, Endpoint, HookSource, HttpReply};
use serde_json::{Value, json};
use std::{sync::Arc, time::Instant};
use tokio::sync::{Mutex, Notify, oneshot};

#[derive(Clone)]
pub struct Service {
    pub live: Arc<Mutex<Live>>,
    pub repaint: Arc<Notify>,
    pub files: Arc<Files>,
    pub disk: Arc<Mutex<()>>,
    pub brain_setup: Arc<Mutex<()>>,
    pub mcp_clients: Arc<deckstream_adapters::mcp::McpClients>,
    pub panel_gates: Arc<crate::panel_gates::PanelGates>,
    pub audit: Arc<Audit>,
    pub secrets: Arc<Secrets>,
    pub virtual_mode: bool,
    pub live_io: bool,
    pub http: Arc<crate::http_host::HttpHost>,
    pub epoch: Instant,
}
impl Backend for Service {
    fn call<'a>(
        &'a self,
        kind: Endpoint,
        op: String,
        input: Value,
        pane: HookSource,
    ) -> ConfigReply<'a> {
        Box::pin(async move {
            let reply = match kind {
                Endpoint::Hook => self.hook(&op, input, pane).await,
                Endpoint::Editor => self.editor(&op, input).await,
                Endpoint::Mcp => self.mcp(&op, input).await,
            };
            if !matches!(
                op.as_str(),
                "state"
                    | "preview"
                    | "secrets"
                    | "mcp_info"
                    | "mcp_tools"
                    | "_enabled"
                    | "deckstream_status"
                    | "deckstream_get_layout"
            ) {
                self.repaint.notify_one();
            }
            reply
        })
    }
}
impl Service {
    pub fn now(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }
    pub fn open_editor(&self, status: bool) -> std::io::Result<()> {
        let url = if status {
            format!("{}#status", self.http.url())
        } else {
            self.http.url()
        };
        deckstream_adapters::windows::shell::open(&url)
    }
    async fn hook(&self, event: &str, input: Value, source: HookSource) -> HttpReply {
        if input["hook_event_name"]
            .as_str()
            .is_some_and(|s| s != event)
        {
            return Err("Händelsen stämmer inte med URL".into());
        }
        let mut l = self.live.lock().await;
        self.repaint.notify_one();
        let settings = l.settings.clone();
        let pane = source.pane.as_deref().filter(|s| {
            s.len() < 256
                && !s.starts_with('-')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"%_-.:".contains(&b))
        });
        let eff = l.agents.apply_hook(
            event,
            &input,
            pane,
            self.now(),
            settings.config.permission_timeout_s * 1000,
            &settings.config.dangerous_always_patterns,
        )?;
        l.finish(eff.completed);
        if eff.update_route {
            update_route(&mut l, event, &input, &source, pane);
        }
        if event == "PermissionRequest"
            || matches!(event, "Elicitation")
            || input["notification_type"] == "permission_prompt"
        {
            l.press.wake(self.now());
        }
        let Some(id) = eff.request else {
            return Ok(json!({}));
        };
        let (sender, rx) = oneshot::channel();
        l.waiters.insert(id, sender);
        drop(l);
        Ok(rx.await.unwrap_or_else(|_| json!({})))
    }
    pub async fn reload(&self, show_feedback: bool) -> Result<(), String> {
        let _guard = self.disk.lock().await;
        let result = self.read_configuration().await;
        if show_feedback {
            self.live.lock().await.reload_feedback = Some((self.now() + 3000, result.is_ok()));
        }
        self.repaint.notify_one();
        result
    }
    async fn read_configuration(&self) -> Result<(), String> {
        let f = self.files.clone();
        let s = tokio::task::spawn_blocking(move || f.load())
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let before = self.live.lock().await.settings.clone();
        if before.layout != s.layout || before.config != s.config {
            let mcp_changed = before.config.mcp != s.config.mcp;
            let socket = crate::http_host::HttpHost::prepare(before.config.port, s.config.port)
                .await
                .map_err(|e| e.to_string())?;
            self.live.lock().await.replace(s, self.now());
            if mcp_changed {
                self.reset_mcp_clients();
            }
            if let Some(socket) = socket {
                self.http.switch(socket).map_err(|e| e.to_string())?
            }
            self.audit.record(None, "reload", "ok");
        }
        Ok(())
    }
    pub async fn dispatch(&self, job: crate::live::Bound) {
        if matches!(
            job.trigger.action,
            Action::Page { .. }
                | Action::Back
                | Action::Home
                | Action::Permission { .. }
                | Action::Mute { .. }
                | Action::Brightness { .. }
        ) {
            self.execute(job).await
        } else {
            let service = self.clone();
            tokio::spawn(async move {
                service.execute(job).await;
            });
        }
    }
}

pub fn decode(input: &Value) -> Result<Settings, String> {
    use deckstream_core::model::{parse_config, parse_layout};
    let layout = parse_layout(&input["layout"].to_string())?;
    let config = parse_config(&input["config"].to_string())?;
    validate(&layout, &config)?;
    Ok(Settings { layout, config })
}
fn update_route(
    live: &mut Live,
    event: &str,
    input: &Value,
    source: &HookSource,
    pane: Option<&str>,
) {
    let Some(id) = input["session_id"].as_str() else {
        return;
    };
    if matches!(event, "SessionEnd" | "SessionStart")
        || source.pane.is_some()
        || source.session.is_some()
    {
        live.mux_sessions.remove(id);
    }
    if event != "SessionEnd"
        && pane.is_some_and(|p| !p.is_empty())
        && let Some(name) = source.session.as_ref().filter(|s| {
            !s.is_empty()
                && s.len() < 128
                && !s.starts_with('-')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        })
    {
        live.mux_sessions.insert(id.to_owned(), name.clone());
    }
}
