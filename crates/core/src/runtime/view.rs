use super::{Agents, Gesture, SessionState};
use crate::model::{Action, Button, Config, Confirm, Layout, PermissionDecision, Tile};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    #[default]
    Unknown,
    Ok,
    Warning,
    Error,
}

impl Level {
    fn style(self) -> &'static str {
        match self {
            Self::Unknown => "idle",
            Self::Ok => "ok",
            Self::Warning => "wait",
            Self::Error => "err",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TileState {
    pub level: Level,
    pub label: Option<String>,
    pub sub: String,
}

pub type TileStates = BTreeMap<Tile, TileState>;

pub fn alarm_count(layout: &Layout, states: &TileStates) -> usize {
    layout
        .pages
        .iter()
        .flat_map(|page| page.keys.values())
        .filter(|button| !button.v2)
        .filter_map(|button| button.tile.as_ref())
        .filter(|tile| {
            states
                .get(tile)
                .is_some_and(|state| state.level == Level::Error)
        })
        .count()
}

pub struct ViewContext<'a> {
    pub config: &'a Config,
    pub agents: &'a Agents,
    pub pane_available: bool,
    pub tiles: &'a TileStates,
    pub now_ms: u64,
    pub clock: &'a str,
    pub alarm_count: usize,
    pub muted: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct KeyView {
    pub blank: bool,
    pub glyph: String,
    pub label: String,
    pub sub: String,
    pub style: String,
    pub icon: Option<String>,
    pub confirm: Confirm,
    pub progress: Option<u8>,
    pub awaiting_second: bool,
    pub selected: bool,
    pub blink: bool,
    pub blink_enabled: bool,
    pub disabled: bool,
    pub dimmed: bool,
}

impl KeyView {
    pub fn from_button(button: Option<&Button>, gesture: Gesture, ctx: &ViewContext<'_>) -> Self {
        let Some(button) = button.filter(|button| {
            button.v2
                || button.action.is_some()
                || button.hold_action.is_some()
                || button.tile.is_some()
                || button.icon.is_some()
                || !button.label.is_empty()
                || !button.sub.is_empty()
                || !button.glyph.is_empty()
        }) else {
            return Self {
                blank: true,
                ..Self::default()
            };
        };
        let mut view = Self {
            glyph: button.glyph.clone(),
            label: button.label.clone(),
            sub: button.sub.clone(),
            style: button.style.clone(),
            icon: button.icon.clone(),
            confirm: button.effective_confirm(ctx.config),
            ..Self::default()
        };
        if button.v2 {
            view.style = "v2".into();
            view.sub = "v2".into();
            view.disabled = true;
            view.confirm = Confirm::None;
            return view;
        }
        if let Some(action) = &button.action {
            view.action(action, ctx);
            // En kombinerad knapp måste fortfarande visa sin ruta eller hållåtgärd tydligt.
            view.dimmed = view.disabled
                && !view.blank
                && button.tile.is_none()
                && button.hold_action.is_none();
        }
        if let Some(tile) = &button.tile {
            view.tile(tile, ctx);
        }
        if view.mark_blocked_pane(button, ctx) {
            return view;
        }
        match gesture {
            Gesture::Idle => {}
            Gesture::Holding(pct) => view.progress = Some(pct),
            Gesture::AwaitingSecond => {
                view.awaiting_second = true;
                view.sub = "TRYCK IGEN".into();
            }
        }
        view
    }

    fn action(&mut self, action: &Action, ctx: &ViewContext<'_>) {
        if let Action::Permission { decision } = action {
            let target = ctx.agents.target_request();
            if *decision == PermissionDecision::Always
                && target.is_none_or(|r| r.suggestions.is_empty())
            {
                self.blank = true;
                self.disabled = true;
            } else if let Some(request) = target {
                self.sub.clone_from(&request.summary);
            } else {
                self.disabled = true;
            }
        }
    }

    fn mark_blocked_pane(&mut self, button: &Button, ctx: &ViewContext<'_>) -> bool {
        if ctx.config.psmux.enabled && ctx.pane_available {
            return false;
        }
        let tap = button.action.as_ref();
        let hold = button.hold_action.as_ref();
        let tap_blocked = tap.is_some_and(Action::requires_pane);
        let hold_blocked = hold.is_some_and(Action::requires_pane);
        if !tap_blocked && !hold_blocked {
            return false;
        }
        let all_blocked = (tap.is_none() || tap_blocked) && (hold.is_none() || hold_blocked);
        self.sub = if all_blocked {
            self.disabled = true;
            self.dimmed = button.tile.is_none();
            self.confirm = Confirm::None;
            if ctx.config.psmux.enabled {
                "Ingen panel"
            } else {
                "psmux av"
            }
        } else if hold_blocked {
            "Håll spärrat"
        } else {
            "Tryck spärrat"
        }
        .into();
        all_blocked
    }

    fn tile(&mut self, tile: &Tile, ctx: &ViewContext<'_>) {
        match tile {
            Tile::Agent { slot } => self.agent(*slot, ctx),
            Tile::Queue => {
                self.sub = ctx
                    .agents
                    .target_request()
                    .and_then(|target| {
                        let queue = ctx.agents.queue();
                        let pos = queue.iter().position(|r| r.id == target.id)? + 1;
                        Some(format!("{pos}/{} · {}", queue.len(), target.tool))
                    })
                    .unwrap_or_else(|| "0 väntande".into());
                self.style = if ctx.agents.queue().is_empty() {
                    "idle"
                } else {
                    "wait"
                }
                .into();
            }
            Tile::Clock => self.label = ctx.clock.into(),
            Tile::Alarm => {
                self.sub = if ctx.muted {
                    format!("{} fel · tyst", ctx.alarm_count)
                } else {
                    format!("{} fel", ctx.alarm_count)
                };
                self.style = if ctx.alarm_count > 0 { "err" } else { "ok" }.into();
                self.blink_enabled = ctx.alarm_count > 0 && !ctx.muted;
                self.blink = self.blink_enabled && (ctx.now_ms / 600).is_multiple_of(2);
            }
            _ => {
                if let Some(state) = ctx.tiles.get(tile) {
                    self.style = state.level.style().into();
                    if let Some(label) = &state.label {
                        self.label.clone_from(label);
                    }
                    self.sub.clone_from(&state.sub);
                } else {
                    self.style = "idle".into();
                    self.sub = "Väntar på status".into();
                }
            }
        }
    }

    fn agent(&mut self, slot: u8, ctx: &ViewContext<'_>) {
        let session = slot
            .checked_sub(1)
            .and_then(|i| ctx.agents.sessions().get(usize::from(i)));
        let Some(session) = session else {
            self.style = "idle".into();
            self.sub = "Ledig plats".into();
            return;
        };
        self.label.clone_from(&session.name);
        let (style, sub, blinking) = match session.state {
            SessionState::Idle => ("idle", "Vilar", false),
            SessionState::Working => ("work", "Arbetar", false),
            SessionState::AwaitingPermission => {
                let on_deck = ctx
                    .agents
                    .queue()
                    .iter()
                    .any(|r| r.belongs_to(&session.id, None));
                if on_deck {
                    ("wait", "Behöver tillstånd", true)
                } else {
                    ("idle", "Se Claude", false)
                }
            }
            SessionState::AwaitingInput => ("ask", "Väntar på svar", true),
            SessionState::Done => ("ok", "Klar", false),
        };
        self.style = style.into();
        self.sub = sub.into();
        self.selected = ctx.agents.selected().is_some_and(|s| s.id == session.id);
        self.blink_enabled = blinking;
        self.blink = self.blink_enabled && (ctx.now_ms / 600).is_multiple_of(2);
    }
}
