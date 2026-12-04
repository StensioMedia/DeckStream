use super::Confirm;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct McpConfig {
    pub enabled: bool,
    #[serde(deserialize_with = "super::unique_map")]
    pub servers: BTreeMap<String, McpServerConfig>,
    #[serde(deserialize_with = "super::unique_map")]
    pub bindings: BTreeMap<String, McpBinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerConfig {
    #[serde(flatten)]
    pub transport: McpTransport,
    #[serde(default = "timeout")]
    pub timeout_s: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "transport", rename_all = "snake_case", deny_unknown_fields)]
pub enum McpTransport {
    Stdio {
        command: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[serde(default, deserialize_with = "super::unique_map")]
        env_secrets: BTreeMap<String, String>,
    },
    Http {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        secret: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpBinding {
    pub server: String,
    pub tool: String,
    #[serde(default)]
    pub arguments: Map<String, Value>,
    #[serde(default = "hold")]
    pub confirm: Confirm,
}

fn timeout() -> u64 {
    30
}
fn hold() -> Confirm {
    Confirm::Hold
}

pub(super) fn validate(mcp: &McpConfig) -> Result<(), String> {
    use super::value_checks::safe_name;
    for (id, server) in &mcp.servers {
        if !safe_name(id) || !(1..=120).contains(&server.timeout_s) {
            return Err("MCP-servern behöver ett giltigt namn och tidsgräns 1–120 s.".into());
        }
        validate_server(server)?;
    }
    for (id, binding) in &mcp.bindings {
        if !safe_name(id)
            || !mcp.servers.contains_key(&binding.server)
            || binding.tool.is_empty()
            || binding.tool.len() > 128
            || !binding
                .tool
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        {
            return Err(
                "MCP-kopplingen behöver giltigt namn, verktyg och en definierad server.".into(),
            );
        }
        if serde_json::to_vec(&binding.arguments)
            .map_err(|e| e.to_string())?
            .len()
            > 1024 * 1024
        {
            return Err("MCP-argumenten får vara högst 1 MB.".into());
        }
    }
    Ok(())
}

fn validate_server(server: &McpServerConfig) -> Result<(), String> {
    use super::value_checks::{http_url, safe_name};
    match &server.transport {
        McpTransport::Stdio {
            command,
            cwd,
            env_secrets,
        } => {
            if command.first().is_none_or(|s| s.trim().is_empty())
                || command.iter().any(|s| s.contains('\0'))
                || cwd
                    .as_ref()
                    .is_some_and(|s| s.trim().is_empty() || s.contains('\0'))
            {
                return Err("MCP stdio kräver en argumentlista och giltig arbetsmapp.".into());
            }
            for (variable, name) in env_secrets {
                if variable.is_empty()
                    || !variable
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'_')
                    || !safe_name(name)
                {
                    return Err(
                        "MCP-miljövariabler ska referera till namngivna hemligheter.".into(),
                    );
                }
            }
        }
        McpTransport::Http { url, secret } => {
            if !http_url(url) || secret.as_ref().is_some_and(|s| !safe_name(s)) {
                return Err("MCP HTTP kräver HTTP(S)-adress och giltig hemlighetsreferens.".into());
            }
        }
    }
    Ok(())
}
