use super::Config;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confirm {
    #[default]
    None,
    Hold,
    Hold2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDecision {
    Allow,
    Deny,
    Always,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Page {
        id: String,
    },
    Back,
    Home,
    Command {
        id: String,
    },
    Mcp {
        id: String,
    },
    Hotkey {
        keys: Vec<String>,
    },
    Text {
        text: String,
    },
    Pane {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        #[serde(default)]
        enter: bool,
    },
    Ssh {
        server: String,
        command: String,
    },
    Http {
        url: String,
        #[serde(default = "default_method")]
        method: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        secret: Option<String>,
    },
    Open {
        target: String,
    },
    Permission {
        decision: PermissionDecision,
    },
    SelectSlot {
        slot: u8,
    },
    Mute {
        minutes: u32,
    },
    Brightness {
        delta: i16,
    },
    Multi {
        steps: Vec<Action>,
    },
    Delay {
        ms: u64,
    },
}

fn default_method() -> String {
    "GET".into()
}

impl Action {
    pub fn requires_pane(&self) -> bool {
        match self {
            Self::Pane { .. } => true,
            Self::Multi { steps } => steps.iter().any(Self::requires_pane),
            _ => false,
        }
    }

    pub fn minimum_confirm(&self, config: &Config) -> Confirm {
        match self {
            Self::Mcp { id } => config
                .mcp
                .bindings
                .get(id)
                .map(|b| b.confirm)
                .unwrap_or(Confirm::Hold),
            Self::Ssh { command, .. } => match command.split_ascii_whitespace().next() {
                Some("reboot" | "shutdown") => Confirm::Hold2,
                Some("restart" | "reload" | "stop") => Confirm::Hold,
                _ => Confirm::None,
            },
            Self::Command { id } => config
                .commands
                .get(id)
                .map(|c| c.confirm)
                .unwrap_or_default(),
            Self::Multi { steps } => steps
                .iter()
                .map(|s| s.minimum_confirm(config))
                .max()
                .unwrap_or_default(),
            Self::Text { text }
            | Self::Pane {
                text: Some(text), ..
            } if has_clear(text) => Confirm::Hold,
            _ => Confirm::None,
        }
    }
}

fn has_clear(text: &str) -> bool {
    text.split(['\r', '\n'])
        .any(|line| line.split_whitespace().next() == Some("/clear"))
}
