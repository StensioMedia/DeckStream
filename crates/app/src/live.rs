use crate::files::Settings;
use deckstream_core::ports::PaneTarget;
use deckstream_core::{model::*, runtime::*};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc};
use tokio::sync::oneshot;

pub struct Live {
    pub settings: Arc<Settings>,
    pub revision: u64,
    pub navigation: Navigation,
    pub press: PressEngine,
    pub agents: Agents,
    pub tiles: TileStates,
    pub waiters: HashMap<u64, oneshot::Sender<Value>>,
    pub brightness: u8,
    pub muted_until: u64,
    pub connected: bool,
    pub web_press: PressEngine,
    pub icon_revision: u64,
    pub mux_sessions: HashMap<String, String>,
    pub reload_feedback: Option<(u64, bool)>,
    pub mcp_results: HashMap<String, Value>,
}
pub struct Bound {
    pub trigger: Trigger,
    pub settings: Arc<Settings>,
    pub pane: Option<PaneTarget>,
    pub request: Option<u64>,
}
impl Live {
    pub fn new(s: Settings) -> Self {
        let c = &s.config;
        Self {
            revision: 1,
            icon_revision: 0,
            mux_sessions: HashMap::new(),
            reload_feedback: None,
            mcp_results: HashMap::new(),
            web_press: PressEngine::new(c.hold_ms, c.double_window_ms, 0, 0),
            navigation: Navigation::new(&s.layout),
            press: Self::press_engine(c, 0),
            agents: Agents::default(),
            tiles: TileStates::new(),
            waiters: HashMap::new(),
            brightness: c.brightness,
            muted_until: 0,
            connected: false,
            settings: Arc::new(s),
        }
    }
    fn press_engine(c: &Config, now: u64) -> PressEngine {
        PressEngine::new(
            c.hold_ms,
            c.double_window_ms,
            c.dim_after_s.saturating_mul(1000),
            now,
        )
    }
    pub fn replace(&mut self, s: Settings, now: u64) {
        self.mcp_results
            .retain(|id, _| s.config.mcp.bindings.contains_key(id));
        self.reload_feedback = None;
        self.navigation.reconcile(&s.layout);
        self.press = Self::press_engine(&s.config, now);
        self.web_press = PressEngine::new(s.config.hold_ms, s.config.double_window_ms, 0, now);
        self.brightness = s.config.brightness;
        self.tiles.clear();
        self.settings = Arc::new(s);
        self.revision += 1;
    }
    pub fn cancel_gestures(&mut self) {
        self.web_press.cancel_gestures();
        self.press.cancel_gestures();
    }
    pub fn reconnect(&mut self, connected: bool, now: u64) {
        self.connected = connected;
        self.press = Self::press_engine(&self.settings.config, now);
    }
    pub fn selected_pane(&self) -> Option<PaneTarget> {
        let s = self.agents.selected()?;
        Some(PaneTarget {
            id: s.pane.clone()?,
            session: Some(self.mux_sessions.get(&s.id)?.clone()),
        })
    }
    pub fn bind(&self, trigger: Trigger) -> Bound {
        Bound {
            trigger,
            settings: self.settings.clone(),
            pane: self.selected_pane(),
            request: self.agents.target_request().map(|r| r.id),
        }
    }
    pub fn edge(&mut self, key: u8, down: bool, now: u64, web: bool) -> Option<Bound> {
        let b = self
            .settings
            .layout
            .page(self.navigation.current())
            .and_then(|p| p.keys.get(&key));
        // En köplatta utan egen åtgärd bläddrar mellan väntande frågor.
        let mut queue_button;
        let b = if let Some(button) = b.filter(|b| {
            b.tile == Some(Tile::Queue) && b.action.is_none() && b.hold_action.is_none()
        }) {
            queue_button = button.clone();
            queue_button.action = Some(Action::Open {
                target: "deckstream:queue".into(),
            });
            Some(&queue_button)
        } else {
            b
        };
        let waking = web && self.press.dimmed();
        let pane_available = self.selected_pane().is_some();
        let engine = if web {
            if down {
                self.press.cancel_gestures();
                self.press.wake(now);
            }
            &mut self.web_press
        } else {
            if down {
                self.web_press.cancel_gestures();
            }
            &mut self.press
        };
        let trigger = if down {
            engine.down(
                key,
                if waking { None } else { b },
                &self.settings.config,
                pane_available,
                now,
            )
        } else {
            engine.up(key, now)
        };
        trigger.map(|t| self.bind(t))
    }
    pub fn finish(&mut self, completed: Vec<Completion>) {
        for c in completed {
            if let Some(reply) = self.waiters.remove(&c.id) {
                let _ = reply.send(c.response);
            }
        }
    }
    pub fn views(&self, page: &str, s: &Settings, now: u64) -> Result<Vec<KeyView>, String> {
        let p = s.layout.page(page).ok_or("Sidan finns inte")?;
        let clock = crate::wall_time::clock();
        let ctx = ViewContext {
            config: &s.config,
            agents: &self.agents,
            pane_available: self.selected_pane().is_some(),
            tiles: &self.tiles,
            now_ms: now,
            clock: &clock,
            alarm_count: alarm_count(&s.layout, &self.tiles),
            muted: now < self.muted_until,
        };
        Ok((0..32)
            .map(|n| {
                let g = match self.press.gesture(n, now) {
                    Gesture::Idle => self.web_press.gesture(n, now),
                    g => g,
                };
                let button = p.keys.get(&n);
                let mut view = KeyView::from_button(button, g, &ctx);
                if !view.disabled
                    && matches!(button.and_then(|b| b.action.as_ref()),
                    Some(Action::Open { target }) if target == "deckstream:reload")
                    && let Some((until, succeeded)) = self.reload_feedback
                    && now < until
                {
                    view.style = if succeeded { "ok" } else { "err" }.into();
                    view.sub = if succeeded { "Omladdad" } else { "Läsfel" }.into();
                }
                view
            })
            .collect())
    }
    pub fn status(&self, virtual_mode: bool, log: Vec<String>) -> Value {
        let problems: Vec<_> = self
            .tiles
            .iter()
            .filter(|(_, v)| v.level == Level::Error)
            .map(|(t, v)| json!({"tile":t,"message":v.sub}))
            .collect();
        json!({"layout":self.settings.layout,"config":self.settings.config,"page":self.navigation.current(),
            "revision":self.revision,"connected":self.connected,"sessions":self.agents.sessions(),
            "queue":self.agents.queue(),"log":log,"brightness":self.brightness,"dimmed":self.press.dimmed(),
            "virtual":virtual_mode,"poll_errors":problems,"mcp_results":self.mcp_results})
    }
    pub fn mcp_status(&self) -> Value {
        let errors: Vec<_> = self
            .tiles
            .iter()
            .filter(|(_, s)| s.level == Level::Error)
            .map(|(tile, s)| json!({"tile":tile,"message":s.sub}))
            .collect();
        json!({"page":self.navigation.current(),"connected":self.connected,"brightness":self.brightness,
            "sessions":self.agents.sessions(),"queue":self.agents.queue(),"poll_errors":errors})
    }
}
