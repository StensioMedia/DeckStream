use super::{Action, Config, Confirm};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub home: String,
    pub pages: Vec<Page>,
}

impl Layout {
    pub fn page(&self, id: &str) -> Option<&Page> {
        self.pages.iter().find(|p| p.id == id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub id: String,
    pub name: String,
    #[serde(default, deserialize_with = "super::unique_map")]
    pub keys: BTreeMap<u8, Button>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Button {
    pub glyph: String,
    pub label: String,
    pub sub: String,
    #[serde(default = "default_style")]
    pub style: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold_action: Option<Action>,
    pub confirm: Confirm,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile: Option<Tile>,
    pub v2: bool,
}

fn default_style() -> String {
    "idle".into()
}

impl Default for Button {
    fn default() -> Self {
        Self {
            glyph: String::new(),
            label: String::new(),
            sub: String::new(),
            style: default_style(),
            icon: None,
            action: None,
            hold_action: None,
            confirm: Confirm::None,
            tile: None,
            v2: false,
        }
    }
}

impl Button {
    pub fn effective_confirm(&self, config: &Config) -> Confirm {
        [&self.action, &self.hold_action]
            .into_iter()
            .flatten()
            .map(|a| a.minimum_confirm(config))
            .fold(self.confirm, Confirm::max)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Tile {
    Agent {
        slot: u8,
    },
    Queue,
    Http {
        server: String,
        #[serde(default = "default_status")]
        expect: u16,
        #[serde(default = "default_warn_ms")]
        warn_ms: u64,
    },
    SshMetrics {
        server: String,
        show: Metric,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    Alarm,
    Clock,
    Cmd {
        id: String,
    },
}

fn default_status() -> u16 {
    200
}
fn default_warn_ms() -> u64 {
    1500
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    Summary,
    Cpu,
    Mem,
    Disk,
    Failed,
    Apt,
    Uptime,
    Service,
    Timer,
}
