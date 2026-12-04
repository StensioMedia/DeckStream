use super::*;
use crate::model::{Config, PermissionDecision};
use serde_json::{Value, json};

fn send(agents: &mut Agents, event: &str, input: Value, now: u64) -> HookEffect {
    agents
        .apply_hook(
            event,
            &input,
            None,
            now,
            110_000,
            &Config::default().dangerous_always_patterns,
        )
        .unwrap()
}

fn rule(command: &str) -> Value {
    json!({"type":"addRules","destination":"localSettings","behavior":"allow",
        "rules":[{"toolName":"Bash","ruleContent":command}]})
}

fn request(session: &str, command: &str, suggestions: Vec<Value>) -> Value {
    json!({"session_id":session, "tool_name":"Bash","tool_input":{"command":command},
        "permission_suggestions":suggestions})
}

mod teams;

#[test]
fn lifecycle_selection_follows_creation_manual_choice_then_last_question() {
    let mut agents = Agents::default();
    send(
        &mut agents,
        "SessionStart",
        json!({"session_id":"B","cwd":"C:\\work\\project\\"}),
        0,
    );
    send(
        &mut agents,
        "SessionStart",
        json!({"session_id":"A","cwd":"/repos/Deck"}),
        1,
    );
    assert_eq!(agents.sessions()[0].name, "project");
    assert!(agents.selected().is_none());
    send(&mut agents, "Elicitation", json!({"session_id":"A"}), 2);
    assert_eq!(agents.selected().unwrap().id, "A");
    assert_eq!(agents.select_slot(1).unwrap().id, "B");
    send(
        &mut agents,
        "Notification",
        json!({"session_id":"A","notification_type":"permission_prompt"}),
        3,
    );
    assert_eq!(agents.selected().unwrap().id, "B");
    send(&mut agents, "SessionEnd", json!({"session_id":"B"}), 4);
    assert_eq!(agents.selected().unwrap().id, "A");
    send(&mut agents, "Stop", json!({"session_id":"A"}), 5);
    assert_eq!(agents.sessions()[0].state, SessionState::Done);
    agents.expire(120 * 60 * 1000 + 5);
    assert!(agents.sessions().is_empty());
}

#[test]
fn notifications_map_to_states_and_unknown_notifications_are_ignored() {
    let mut agents = Agents::default();
    for (kind, state) in [
        ("idle_prompt", SessionState::Idle),
        ("permission_prompt", SessionState::AwaitingPermission),
        ("elicitation_dialog", SessionState::AwaitingInput),
        ("other", SessionState::AwaitingInput),
    ] {
        send(
            &mut agents,
            "Notification",
            json!({"session_id":"1","notification_type":kind}),
            10,
        );
        assert_eq!(agents.sessions()[0].state, state);
    }
    send(&mut agents, "SessionStart", json!({"session_id":"1"}), 11);
    assert_eq!(agents.sessions()[0].state, SessionState::Idle);
}

#[test]
fn fifo_can_target_another_request_and_decisions_roundtrip() {
    let mut agents = Agents::default();
    let safe = rule("git status");
    let a = send(
        &mut agents,
        "PermissionRequest",
        request("1", "git status", vec![safe.clone()]),
        0,
    )
    .request
    .unwrap();
    let b = send(
        &mut agents,
        "PermissionRequest",
        request("2", "git status", vec![]),
        1,
    )
    .request
    .unwrap();
    assert_eq!(agents.target_request().unwrap().id, a);
    assert_eq!(agents.cycle_request().unwrap().id, b);
    assert_eq!(agents.cycle_request().unwrap().id, a);
    assert!(agents.select_request(b));
    assert_eq!(agents.target_request().unwrap().id, b);
    let denied = agents.decide(b, PermissionDecision::Deny, 2).unwrap();
    assert_eq!(
        denied.response["hookSpecificOutput"]["decision"]["message"],
        "Nekad från Stream Deck"
    );
    assert_eq!(agents.target_request().unwrap().id, a);
    let allowed = agents.decide(a, PermissionDecision::Always, 3).unwrap();
    assert_eq!(
        allowed.response["hookSpecificOutput"]["decision"]["updatedPermissions"],
        json!([safe])
    );
    assert!(agents.decide(a, PermissionDecision::Allow, 3).is_none());
}

#[test]
fn expire_at_deadline_returns_no_decision() {
    let mut agents = Agents::default();
    let a = send(
        &mut agents,
        "PermissionRequest",
        request("A", "git status", vec![]),
        0,
    )
    .request
    .unwrap();
    assert_eq!(
        agents
            .decide(a, PermissionDecision::Allow, 110_000)
            .unwrap()
            .response,
        json!({})
    );
}

#[test]
fn terminal_progress_closes_only_its_own_requests() {
    let mut agents = Agents::default();
    for event in [
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUse",
        "SessionEnd",
    ] {
        let a = send(
            &mut agents,
            "PermissionRequest",
            request("A", "git status", vec![]),
            150_000,
        )
        .request
        .unwrap();
        let b = send(
            &mut agents,
            "PermissionRequest",
            request("B", "git status", vec![]),
            150_001,
        )
        .request
        .unwrap();
        let effect = send(&mut agents, event, json!({"session_id":"A"}), 150_002);
        assert_eq!(
            effect.completed,
            vec![Completion {
                id: a,
                response: json!({})
            }]
        );
        assert_eq!(agents.target_request().unwrap().id, b);
        assert!(
            agents
                .decide(a, PermissionDecision::Allow, 150_003)
                .is_none()
        );
        assert_eq!(
            agents.expire(260_001),
            vec![Completion {
                id: b,
                response: json!({})
            }]
        );
    }
}

#[test]
fn always_permission_filters_dangerous_actions_rules_and_broad_grants() {
    let mut agents = Agents::default();
    let malicious = [
        rule("rm:*"),
        rule("*"),
        rule("git:*"),
        rule("git push"),
        json!({"type":"setMode","mode":"bypassPermissions"}),
    ];
    let a = send(
        &mut agents,
        "PermissionRequest",
        request("A", "git status", malicious.to_vec()),
        0,
    )
    .request
    .unwrap();
    assert!(agents.target_request().unwrap().suggestions.is_empty());
    assert!(agents.decide(a, PermissionDecision::Always, 1).is_none());
    assert!(agents.decide(a, PermissionDecision::Allow, 2).is_some());
    let b = send(
        &mut agents,
        "PermissionRequest",
        request("A", "RM   -rf mydir", vec![rule("git status")]),
        3,
    )
    .request
    .unwrap();
    assert!(agents.decide(b, PermissionDecision::Always, 4).is_none());
    assert_eq!(agents.queue().len(), 1);
}
