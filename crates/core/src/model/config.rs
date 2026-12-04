use super::Confirm;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub port: u16,
    pub brightness: u8,
    pub dim_brightness: u8,
    pub dim_after_s: u64,
    pub hold_ms: u64,
    pub double_window_ms: u64,
    pub permission_timeout_s: u64,
    pub pane_env: String,
    pub psmux: PsmuxConfig,
    pub ssh: SshConfig,
    pub mcp: super::McpConfig,
    #[serde(deserialize_with = "super::unique_map")]
    pub servers: BTreeMap<String, Server>,
    pub thresholds: Thresholds,
    pub poll_s: PollIntervals,
    #[serde(deserialize_with = "read_commands")]
    pub commands: BTreeMap<String, CommandDef>,
    pub dangerous_always_patterns: Vec<String>,
}

fn read_commands<'de, D>(input: D) -> Result<BTreeMap<String, CommandDef>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let mut commands: BTreeMap<String, CommandDef> = super::unique_map(input)?;
    // Äldre fabriksinställningar kan också komma från Ångra eller en avbruten sparning.
    for (id, old) in [
        ("ny-codex", ["wt.exe", "new-tab", "codex"].as_slice()),
        ("codex-review", &["wt.exe", "new-tab", "codex", "review"]),
    ] {
        if let Some(command) = commands.get_mut(id)
            && command.run == old
        {
            #[derive(Deserialize)]
            struct Factory {
                commands: BTreeMap<String, CommandDef>,
            }
            let mut factory: Factory =
                serde_json::from_str(include_str!("../../../../assets/defaults/config.json"))
                    .map_err(serde::de::Error::custom)?;
            command.run = factory
                .commands
                .remove(id)
                .ok_or_else(|| {
                    serde::de::Error::custom(format!("Fabriksinställningen saknar {id}"))
                })?
                .run;
        }
    }
    Ok(commands)
}

impl Default for Config {
    fn default() -> Self {
        Self {
            port: 47600,
            brightness: 70,
            dim_brightness: 15,
            dim_after_s: 600,
            hold_ms: 1500,
            double_window_ms: 3000,
            permission_timeout_s: 110,
            pane_env: "TMUX_PANE".into(),
            psmux: PsmuxConfig::default(),
            ssh: SshConfig::default(),
            mcp: super::McpConfig::default(),
            servers: BTreeMap::new(),
            thresholds: Thresholds::default(),
            poll_s: PollIntervals::default(),
            commands: BTreeMap::new(),
            dangerous_always_patterns: [
                "rm ",
                "rm -",
                "remove-item",
                "del ",
                "curl",
                "| sh",
                "iex",
                "invoke-expression",
                "ssh ",
                "git push --force",
                "git push -f",
                "format ",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PsmuxConfig {
    pub enabled: bool,
    pub send_text: Vec<String>,
    pub send_key: Vec<String>,
    pub focus: Vec<String>,
}
impl Default for PsmuxConfig {
    fn default() -> Self {
        fn args<const N: usize>(items: [&str; N]) -> Vec<String> {
            items.into_iter().map(String::from).collect()
        }
        Self {
            enabled: true,
            send_text: args(["psmux", "send-keys", "-t", "{pane}", "-l", "{text}"]),
            send_key: args(["psmux", "send-keys", "-t", "{pane}", "{key}"]),
            focus: args(["psmux", "select-pane", "-t", "{pane}"]),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SshConfig {
    pub executable: String,
    pub connect_timeout_s: u64,
    pub timeout_s: u64,
}

impl Default for SshConfig {
    fn default() -> Self {
        Self {
            executable: "ssh.exe".into(),
            connect_timeout_s: 5,
            timeout_s: 10,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    pub ssh_alias: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Thresholds {
    pub warn: u8,
    pub error: u8,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            warn: 80,
            error: 90,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PollIntervals {
    pub http: u64,
    pub ssh_metrics: u64,
    pub cmd: u64,
}

impl Default for PollIntervals {
    fn default() -> Self {
        Self {
            http: 30,
            ssh_metrics: 30,
            cmd: 30,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandDef {
    pub run: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default)]
    pub detached: bool,
    #[serde(default = "default_timeout")]
    pub timeout_s: u64,
    #[serde(default)]
    pub confirm: Confirm,
    #[serde(default)]
    pub label: String,
}
fn default_timeout() -> u64 {
    30
}
