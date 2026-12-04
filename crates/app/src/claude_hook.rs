use crate::secrets::Secrets;
use serde_json::{Value, json};
use std::{
    env,
    io::{self, Read},
};

/// Read the current user's existing credential on each invocation.
/// A long-running terminal may have inherited an older environment.
fn hook_token() -> io::Result<Option<String>> {
    let saved = Secrets::new(false).existing_hook_token();
    resolve_token(saved, env::var("DECKSTREAM_TOKEN").ok())
}

fn resolve_token(
    saved: io::Result<Option<String>>,
    inherited: Option<String>,
) -> io::Result<Option<String>> {
    match saved {
        Ok(Some(token)) if !token.is_empty() => Ok(Some(token)),
        result => match inherited.filter(|v| !v.is_empty()) {
            Some(token) => Ok(Some(token)),
            None => result,
        },
    }
}

pub fn forward(port: &str, pane_env: &str, event: &str) -> Result<(), Box<dyn std::error::Error>> {
    let port = port.parse::<u16>()?;
    let result = hook_token().and_then(|token| match token {
        Some(token) => send(port, &token, &env::var(pane_env).unwrap_or_default(), event),
        None => Ok(json!({})),
    });
    let output = result.unwrap_or_else(|error| {
        if !matches!(
            error.kind(),
            io::ErrorKind::ConnectionRefused | io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ) {
            eprintln!(
                "DeckStream kunde inte ta emot händelsen. Besvara eventuella frågor i Claude."
            );
        }
        json!({})
    });
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}

fn send(port: u16, token: &str, pane: &str, event: &str) -> io::Result<Value> {
    use deckstream_adapters::hook_probe::send_event_with_role;
    const LIMIT: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    io::stdin().lock().take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "För stor Claude-händelse",
        ));
    }
    let input: Value = serde_json::from_slice(&bytes)?;
    let role = input["session_id"]
        .as_str()
        .and_then(deckstream_adapters::windows::claude_team::teammate);
    let reply = send_event_with_role(port, token, pane, event, bytes.as_slice(), role)?;
    if event == "PermissionRequest" {
        Ok(permission_reply(&input, reply))
    } else {
        Ok(json!({}))
    }
}

// Bygg de enda svar som DeckStream får ge. Regeln måste komma från samma fråga.
fn permission_reply(input: &Value, reply: Value) -> Value {
    use deckstream_core::model::PermissionDecision::{Allow, Always, Deny};
    use deckstream_core::runtime::{Agents, decision_response};
    let mut agents = Agents::default();
    if agents
        .apply_hook("PermissionRequest", input, None, 0, 1, &[])
        .is_err()
    {
        return json!({});
    }
    let Some(mut request) = agents.target_request().cloned() else {
        return json!({});
    };
    for decision in [Allow, Deny] {
        if decision_response(&request, decision).as_ref() == Some(&reply) {
            return reply;
        }
    }
    let Some(updates) = reply
        .pointer("/hookSpecificOutput/decision/updatedPermissions")
        .and_then(Value::as_array)
    else {
        return json!({});
    };
    if !updates.iter().all(|update| {
        request
            .suggestions
            .iter()
            .any(|s| suggested_subset(s, update))
    }) {
        return json!({});
    }
    request.suggestions.clone_from(updates);
    if decision_response(&request, Always).as_ref() == Some(&reply) {
        reply
    } else {
        json!({})
    }
}

fn suggested_subset(suggestion: &Value, response: &Value) -> bool {
    let (Some(offered), Some(rules)) =
        (suggestion["rules"].as_array(), response["rules"].as_array())
    else {
        return false;
    };
    if rules.is_empty() || !rules.iter().all(|rule| offered.contains(rule)) {
        return false;
    }
    let mut expected = suggestion.clone();
    expected["rules"] = Value::Array(rules.clone());
    &expected == response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(decision: Value) -> Value {
        json!({"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":decision}})
    }

    #[test]
    fn forwards_only_exact_decisions_for_an_actual_request() {
        let input = json!({"session_id":"s","tool_name":"Read","tool_input":{"file_path":"a.md"}});
        for valid in [
            reply(json!({"behavior":"allow"})),
            reply(json!({"behavior":"deny","message":"Nekad från Stream Deck"})),
        ] {
            assert_eq!(permission_reply(&input, valid.clone()), valid);
        }
        for invalid in [
            json!({"continue":false}),
            reply(json!({"behavior":"allow","updatedInput":{}})),
            json!({"hookSpecificOutput":{"hookEventName":"PreToolUse","decision":{"behavior":"allow"}}}),
        ] {
            assert_eq!(permission_reply(&input, invalid), json!({}));
        }
        assert_eq!(
            permission_reply(&json!({}), reply(json!({"behavior":"allow"}))),
            json!({})
        );
    }

    #[test]
    fn persistent_decision_only_returns_rules_offered_for_this_request() {
        let first = json!({"toolName":"Read","ruleContent":"a.md"});
        let second = json!({"toolName":"Read","ruleContent":"b.md"});
        let mut suggestion = json!({"type":"addRules","destination":"session","behavior":"allow","rules":[first,second]});
        let input = json!({"session_id":"s","tool_name":"Read","tool_input":{},"permission_suggestions":[suggestion]});
        suggestion["rules"] = json!([first]);
        let exact = reply(json!({"behavior":"allow","updatedPermissions":[suggestion]}));
        assert_eq!(permission_reply(&input, exact.clone()), exact);
        suggestion["destination"] = json!("userSettings");
        let other = reply(json!({"behavior":"allow","updatedPermissions":[suggestion]}));
        assert_eq!(permission_reply(&input, other), json!({}));
    }

    #[test]
    fn existing_credential_survives_missing_and_stale_process_environment() {
        assert_eq!(
            resolve_token(Ok(Some("current".into())), None)
                .unwrap()
                .as_deref(),
            Some("current")
        );
        assert_eq!(
            resolve_token(Ok(Some("current".into())), Some("old".into()))
                .unwrap()
                .as_deref(),
            Some("current")
        );
        assert_eq!(
            resolve_token(Ok(None), Some("test".into()))
                .unwrap()
                .as_deref(),
            Some("test")
        );
        assert_eq!(resolve_token(Ok(None), None).unwrap(), None);
        assert!(resolve_token(Err(io::Error::other("unavailable")), None).is_err());
    }
}
