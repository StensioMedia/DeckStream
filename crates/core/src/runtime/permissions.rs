use crate::model::PermissionDecision;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize)]
pub struct PermissionRequest {
    pub id: u64,
    pub session_id: String,
    #[serde(skip)]
    pub(super) agent_id: Option<String>,
    pub tool: String,
    pub summary: String,
    pub suggestions: Vec<Value>,
    pub deadline: u64,
}

#[derive(Debug, PartialEq)]
pub struct Completion {
    pub id: u64,
    pub response: Value,
}

impl Completion {
    pub(super) fn unanswered(id: u64) -> Self {
        Self {
            id,
            response: json!({}),
        }
    }
}

impl PermissionRequest {
    pub(super) fn belongs_to(&self, session_id: &str, agent_id: Option<&str>) -> bool {
        self.session_id == session_id && self.agent_id.as_deref() == agent_id
    }

    pub(super) fn from_hook(
        id: u64,
        session_id: &str,
        input: &Value,
        deadline: u64,
        patterns: &[String],
    ) -> Self {
        let tool = input["tool_name"].as_str().unwrap_or("").to_owned();
        let args = &input["tool_input"];
        let summary = match tool.as_str() {
            "Bash" => args["command"].as_str(),
            "Edit" | "Write" => args["file_path"].as_str(),
            "WebFetch" => args["url"].as_str(),
            _ => None,
        }
        .unwrap_or(&tool)
        .to_owned();
        let suggestions = if contains_danger(args, patterns) {
            Vec::new()
        } else {
            input["permission_suggestions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| safe_suggestion(s, &tool, &summary, patterns))
                .collect()
        };
        Self {
            id,
            session_id: session_id.to_owned(),
            agent_id: hook_agent_id(input).map(str::to_owned),
            tool,
            summary,
            suggestions,
            deadline,
        }
    }
}

pub(super) fn hook_agent_id(input: &Value) -> Option<&str> {
    input["agent_id"].as_str().filter(|id| !id.is_empty())
}

fn contains_danger(data: &Value, patterns: &[String]) -> bool {
    match data {
        Value::String(s) => {
            let normalized = s
                .to_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let rule = normalized.replace(":*", " *");
            patterns.iter().any(|p| {
                !p.is_empty()
                    && (rule.contains(&p.to_lowercase()) || rule == p.trim().to_lowercase())
            })
        }
        Value::Array(items) => items.iter().any(|v| contains_danger(v, patterns)),
        Value::Object(items) => items.values().any(|v| contains_danger(v, patterns)),
        _ => false,
    }
}

/// Bygg svaret med kända fält. Okända framtida förslag och generella verktygsregler kräver terminalen.
fn safe_suggestion(s: &Value, tool: &str, summary: &str, patterns: &[String]) -> Option<Value> {
    if s["type"] != "addRules" || s["behavior"] != "allow" || tool.is_empty() {
        return None;
    }
    let destination = s["destination"].as_str()?;
    if !matches!(
        destination,
        "session" | "userSettings" | "projectSettings" | "localSettings"
    ) {
        return None;
    }
    let mut rules = Vec::new();
    for rule in s["rules"].as_array()? {
        let Some(content) = rule["ruleContent"].as_str() else {
            continue;
        };
        if rule["toolName"] != tool
            || content.trim().is_empty()
            || content.trim_start().starts_with('*')
            || (tool == "Bash" && (content != summary || content.contains('*')))
            || contains_danger(rule, patterns)
        {
            continue;
        }
        rules.push(json!({ "toolName": tool, "ruleContent": content }));
    }
    (!rules.is_empty()).then(|| {
        json!({
            "type": "addRules", "rules": rules, "behavior": "allow", "destination": destination
        })
    })
}

/// Ett inaktuellt eller otillåtet "alltid" ger inget beslut; användaren kan fortfarande välja engångstillstånd.
pub fn decision_response(
    request: &PermissionRequest,
    decision: PermissionDecision,
) -> Option<Value> {
    let body = match decision {
        PermissionDecision::Allow => json!({"behavior":"allow"}),
        PermissionDecision::Deny => json!({"behavior":"deny","message":"Nekad från Stream Deck"}),
        PermissionDecision::Always if !request.suggestions.is_empty() => {
            json!({"behavior":"allow","updatedPermissions":request.suggestions})
        }
        PermissionDecision::Always => return None,
    };
    Some(json!({"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":body}}))
}
