mod panels;

use crate::live::Bound;
use crate::{files::Settings, service::Service};
use deckstream_adapters::{
    psmux::Psmux,
    servers::{ServerIo, run_command},
    windows::{keyboard::WindowsKeyboard, shell},
};
use deckstream_core::model::*;
use deckstream_core::ports::{KeyboardOutput, PaneCommand, PaneSender, PaneTarget};
use std::{collections::VecDeque, io, process::Stdio, time::Duration};

impl Service {
    pub async fn execute(&self, job: Bound) {
        let Bound {
            trigger,
            settings: s,
            pane,
            request,
        } = job;
        if trigger.action.requires_pane() && (!s.config.psmux.enabled || pane.is_none()) {
            self.audit.record(
                Some(trigger.key),
                action_kind(&trigger.action),
                "Spärrad: kräver psmux-panel",
            );
            return;
        }
        let _panel_guard = if trigger.action.requires_pane() {
            match pane.as_ref() {
                Some(target) => Some(self.panel_gates.acquire(target).await),
                None => None,
            }
        } else {
            None
        };
        let mut steps = VecDeque::from([trigger.action]);
        while let Some(action) = steps.pop_front() {
            if let Action::Multi { steps: children } = action {
                for child in children.into_iter().rev() {
                    steps.push_front(child)
                }
                continue;
            }
            let kind = action_kind(&action);
            let r = self.apply(&s, action, pane.as_ref(), request).await;
            self.repaint.notify_one();
            self.audit
                .record(Some(trigger.key), kind, r.as_deref().unwrap_or("fel"));
            if let Err(error) = r {
                tracing::warn!("Knapp {}: {kind}: {error}", trigger.key);
                break;
            }
        }
    }
    async fn apply(
        &self,
        s: &Settings,
        a: Action,
        pane: Option<&PaneTarget>,
        request: Option<u64>,
    ) -> io::Result<String> {
        use Action::*;
        match a {
            Page { id } => {
                let mut l = self.live.lock().await;
                l.cancel_gestures();
                let current = l.settings.clone();
                l.navigation.open(&id, &current.layout);
            }
            Back | Home => {
                let mut l = self.live.lock().await;
                l.cancel_gestures();
                let current = l.settings.clone();
                if a == Back {
                    l.navigation.back(&current.layout)
                } else {
                    l.navigation.home(&current.layout)
                }
            }
            Permission { decision } => {
                let mut l = self.live.lock().await;
                let c = request
                    .and_then(|id| l.agents.decide(id, decision, self.now()))
                    .ok_or_else(|| io::Error::other("Ingen giltig väntande fråga"))?;
                l.finish(vec![c]);
                return Ok(format!("{decision:?}"));
            }
            SelectSlot { slot } => self.focus_slot(slot, &s.config).await?,
            Mute { minutes } => {
                self.live.lock().await.muted_until = self.now() + u64::from(minutes) * 60_000
            }
            Brightness { delta } => {
                let mut l = self.live.lock().await;
                l.brightness = (i16::from(l.brightness) + delta).clamp(0, 100) as u8;
            }
            Delay { ms } => tokio::time::sleep(Duration::from_millis(ms)).await,
            Open { target } if target == "deckstream:reload" => {
                self.reload(true).await.map_err(io::Error::other)?;
                return Ok("omladdad".into());
            }
            Open { target } if target == "deckstream:queue" => {
                self.live.lock().await.agents.cycle_request();
            }
            Open { target } if target == "deckstream:settings" || target == "deckstream:status" => {
                self.open_editor(target.ends_with("status"))?;
            }
            other => return self.external(&s.config, other, pane).await,
        }
        Ok("ok".into())
    }
    async fn focus_slot(&self, slot: u8, config: &Config) -> io::Result<()> {
        let target = {
            let mut l = self.live.lock().await;
            if l.agents.select_slot(slot).is_some() {
                self.repaint.notify_one();
                l.selected_pane()
            } else {
                None
            }
        };
        if let Some(pane) =
            target.filter(|_| config.psmux.enabled && (!self.virtual_mode || self.live_io))
        {
            Psmux.send(&config.psmux, &pane, PaneCommand::Focus).await?;
        }
        Ok(())
    }
    async fn external(
        &self,
        c: &Config,
        a: Action,
        pane: Option<&PaneTarget>,
    ) -> io::Result<String> {
        use Action::*;
        if self.virtual_mode && !self.live_io {
            return Ok("simulerad".into());
        }
        match a {
            Command { id } => {
                run_defined(
                    c.commands
                        .get(&id)
                        .ok_or_else(|| io::Error::other("Okänt kommando"))?,
                )
                .await?;
            }
            Mcp { id } => return self.call_mcp(c, &id).await,
            Text { text } => WindowsKeyboard.text(&text)?,
            Hotkey { keys } => WindowsKeyboard.hotkey(&keys)?,
            Open { target } if target == "deckstream:codex-review" => {
                deckstream_adapters::windows::desktop::open_codex_review()?;
            }
            Open { target } => shell::open(&target)?,
            Pane { text, key, enter } => {
                let target = pane.ok_or_else(|| io::Error::other("Ingen vald psmux-panel"))?;
                panels::send(
                    &Psmux,
                    &c.psmux,
                    target,
                    text.as_deref(),
                    key.as_deref(),
                    enter,
                )
                .await?;
            }
            Ssh { server, command } => {
                send_ssh(c, &server, &command).await?;
            }
            Http {
                method,
                url,
                body,
                secret,
            } => {
                return self
                    .send_http(&method, &url, secret.as_deref(), body.as_deref())
                    .await;
            }
            _ => return Err(io::Error::other("Okänd extern åtgärd")),
        }
        Ok("ok".into())
    }
    async fn send_http(
        &self,
        method: &str,
        url: &str,
        secret: Option<&str>,
        body: Option<&str>,
    ) -> io::Result<String> {
        let bearer = match secret {
            Some(name) => Some(
                self.secrets
                    .user_get(name)?
                    .ok_or_else(|| io::Error::other("Hemligheten saknas"))?,
            ),
            None => None,
        };
        let response = ServerIo::default()
            .http(
                method,
                url,
                bearer.as_deref(),
                body,
                Duration::from_secs(10),
            )
            .await?;
        let status = format!("HTTP {}", response.status);
        if (200..300).contains(&response.status) {
            Ok(status)
        } else {
            Err(io::Error::other(status))
        }
    }
}
fn action_kind(a: &Action) -> &'static str {
    use Action::*;
    match a {
        Page { .. } => "page",
        Back => "back",
        Home => "home",
        Command { .. } => "command",
        Mcp { .. } => "mcp",
        Text { .. } => "text",
        Pane { .. } => "pane",
        Hotkey { .. } => "hotkey",
        Ssh { .. } => "ssh",
        Http { .. } => "http",
        Open { .. } => "open",
        Permission { .. } => "permission",
        SelectSlot { .. } => "select_slot",
        Mute { .. } => "mute",
        Brightness { .. } => "brightness",
        Multi { .. } => "multi",
        Delay { .. } => "delay",
    }
}
async fn run_defined(def: &CommandDef) -> io::Result<()> {
    if !def.detached {
        run_command(
            &def.run,
            def.cwd.as_deref(),
            Duration::from_secs(def.timeout_s),
        )
        .await?;
        return Ok(());
    }
    let (exe, args) = def
        .run
        .split_first()
        .ok_or_else(|| io::Error::other("Tomt kommando"))?;
    let mut child = tokio::process::Command::new(exe);
    child
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = &def.cwd {
        child.current_dir(dir);
    }
    let mut child = child.spawn()?;
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
    Ok(())
}
async fn send_ssh(c: &Config, server: &str, command: &str) -> io::Result<()> {
    let alias = &c
        .servers
        .get(server)
        .ok_or_else(|| io::Error::other("Okänd server"))?
        .ssh_alias;
    ServerIo::with_ssh(&c.ssh.executable, c.ssh.connect_timeout_s)
        .ssh(alias, command, Duration::from_secs(c.ssh.timeout_s))
        .await?;
    Ok(())
}
