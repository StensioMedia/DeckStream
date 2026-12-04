use crate::{
    files::{atomic_write, icon_path},
    service::{Service, decode},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use deckstream_server::HttpReply;
use serde_json::{Value, json};
use std::{io, path::PathBuf};
mod setup;

fn field<'a>(input: &'a Value, k: &str) -> Result<&'a str, String> {
    input[k].as_str().ok_or_else(|| format!("Fältet {k} krävs"))
}

impl Service {
    pub async fn editor(&self, op: &str, input: Value) -> HttpReply {
        match op {
            "mcp_info" => self.mcp_info().await,
            "mcp_tools" => self.list_mcp_tools(input).await,
            "state" => Ok(self
                .live
                .lock()
                .await
                .status(self.virtual_mode, self.audit.tail())),
            "save" | "undo" => self.persist(op, input).await,
            "preview" => self.preview(input).await,
            "press" => self.test_press(input).await,
            "page" => {
                let mut l = self.live.lock().await;
                let id = field(&input, "id")?;
                let s = l.settings.clone();
                if s.layout.page(id).is_none() {
                    return Err("Okänd sida".into());
                }
                l.cancel_gestures();
                l.navigation.open(id, &s.layout);
                Ok(json!({}))
            }
            "select_request" => {
                let id = input["id"].as_u64().ok_or("Ogiltigt kö-id")?;
                if !self.live.lock().await.agents.select_request(id) {
                    return Err("Frågan finns inte längre".into());
                }
                Ok(json!({}))
            }
            "icon" => self.upload_icon(input).await,
            "secrets" | "secret_set" | "secret_delete" => self.secret_api(op, input).await,
            "install_hooks" => self.install_hooks(input).await,
            "setup_autostart" | "setup_brain_ssh" => self.setup_windows(op).await,
            _ => Err("Okänt API-anrop".into()),
        }
    }
    async fn test_press(&self, input: Value) -> HttpReply {
        let key = input["key"]
            .as_u64()
            .filter(|&k| k < 32)
            .ok_or("Knapp ska vara 0–31")? as u8;
        let down = match field(&input, "edge")? {
            "down" => true,
            "up" => false,
            _ => return Err("Ogiltig knappövergång".into()),
        };
        let mut l = self.live.lock().await;
        if field(&input, "page")? != l.navigation.current() && down {
            return Err("Visa sidan på decken före testtryck".into());
        }
        let trigger = l.edge(key, down, self.now(), true);
        drop(l);
        if let Some(t) = trigger {
            self.dispatch(t).await
        }
        Ok(json!({}))
    }
    async fn preview(&self, input: Value) -> HttpReply {
        let page = field(&input, "page")?.to_owned();
        let draft = if input.get("layout").is_some() {
            Some(decode(&input)?)
        } else {
            None
        };
        let l = self.live.lock().await;
        let views = l.views(&page, draft.as_ref().unwrap_or(&l.settings), self.now())?;
        drop(l);
        let root = self.files.root.clone();
        let images = tokio::task::spawn_blocking(move || -> io::Result<Vec<String>> {
            views
                .iter()
                .map(|v| crate::screen::image(&root, v).map(|b| STANDARD.encode(b)))
                .collect()
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        Ok(json!({"page":page,"keys":images}))
    }
    async fn upload_icon(&self, input: Value) -> HttpReply {
        let name = field(&input, "name")?;
        let path = icon_path(&self.files.root, name).map_err(|e| e.to_string())?;
        let bytes = STANDARD
            .decode(field(&input, "data")?)
            .map_err(|_| "Ogiltig bildkodning")?;
        let _guard = self.disk.lock().await;
        tokio::task::spawn_blocking(move || -> io::Result<()> {
            let reader =
                image::ImageReader::with_format(io::Cursor::new(&bytes), image::ImageFormat::Png);
            let (w, h) = reader.into_dimensions().map_err(io::Error::other)?;
            if w == 0 || h == 0 || w > 1024 || h > 1024 {
                return Err(io::Error::other("PNG ska vara högst 1024 × 1024"));
            }
            image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
                .map_err(io::Error::other)?;
            atomic_write(&path, &bytes)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        self.live.lock().await.icon_revision += 1;
        self.audit.record(None, "ikon", "ok");
        Ok(json!({}))
    }
    async fn secret_api(&self, op: &str, input: Value) -> HttpReply {
        let store = self.secrets.clone();
        let op = op.to_owned();
        let result = tokio::task::spawn_blocking(move || -> HttpReply {
            if op == "secrets" {
                return Ok(json!({"names":store.names().map_err(|e|e.to_string())?}));
            }
            let name = field(&input, "name")?;
            if op == "secret_set" {
                store.user_set(name, field(&input, "value")?)
            } else {
                store.remove(name)
            }
            .map_err(|e| e.to_string())?;
            Ok(json!({}))
        })
        .await
        .map_err(|e| e.to_string())??;
        if result.get("names").is_none() {
            self.audit.record(None, "ändra hemlighet", "ok");
            self.reset_mcp_clients();
        }
        Ok(result)
    }
    async fn install_hooks(&self, input: Value) -> HttpReply {
        if self.virtual_mode {
            return Err("Hookinstallation kräver den vanliga Windows-instansen".into());
        }
        let _guard = self.disk.lock().await;
        let pane = self.live.lock().await.settings.config.pane_env.clone();
        let port = self.http.port();
        let store = self.secrets.clone();
        let bridge = input["session_start_bridge"].as_bool().unwrap_or(false);
        tokio::task::spawn_blocking(move || -> io::Result<()> {
            let dir = std::env::var_os("CLAUDE_CONFIG_DIR")
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(".claude"))
                })
                .ok_or_else(|| io::Error::other("Användarprofil saknas"))?;
            crate::hooks::install(
                &dir,
                port,
                &std::env::current_exe()?,
                &pane,
                &store.hook_token()?,
                bridge,
            )
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        self.audit.record(None, "installera hooks", "ok");
        Ok(json!({}))
    }
}
