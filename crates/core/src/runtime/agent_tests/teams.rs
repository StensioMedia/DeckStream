use super::*;

#[test]
fn an_unidentified_session_waits_for_a_slot_and_can_still_request_permission() {
    let mut agents = Agents::default();
    let mut ask = request("new", "echo hej", vec![]);
    ask["_deckstream_teammate"] = Value::Null;
    let id = send(&mut agents, "PermissionRequest", ask, 0)
        .request
        .unwrap();
    send(&mut agents, "Elicitation", json!({"session_id":"new"}), 1);
    assert!(agents.sessions().is_empty());
    assert!(agents.selected().is_none());
    assert_eq!(agents.target_request().unwrap().id, id);
    assert!(agents.decide(id, PermissionDecision::Allow, 2).is_some());

    for (name, worker) in [("new", false), ("worker", true)] {
        let definite = json!({"session_id":name,"_deckstream_teammate":worker});
        send(&mut agents, "SessionStart", definite, 3);
        let unknown = json!({"session_id":name,"_deckstream_teammate":null});
        send(&mut agents, "Elicitation", unknown, 4);
    }
    send(
        &mut agents,
        "SessionStart",
        json!({"session_id":"legacy"}),
        5,
    );
    assert_eq!(agents.selected().unwrap().id, "new");
    assert_eq!(agents.select_slot(1).unwrap().id, "new");
    assert_eq!(agents.select_slot(2).unwrap().id, "legacy");
    assert!(agents.select_slot(3).is_none());
}

#[test]
fn twenty_teammates_keep_their_requests_while_only_leads_occupy_slots() {
    let mut agents = Agents::default();
    for i in 0..20 {
        let id = format!("worker-{i}");
        send(
            &mut agents,
            "SessionStart",
            json!({
                "session_id":id, "_deckstream_teammate":true
            }),
            0,
        );
        send(
            &mut agents,
            "PermissionRequest",
            request(&id, "echo hej", vec![]),
            1,
        );
    }
    assert!(agents.sessions().is_empty());
    assert!(agents.selected().is_none());
    assert!(agents.select_slot(1).is_none());
    send(&mut agents, "SessionStart", json!({"session_id":"solo"}), 2);
    send(
        &mut agents,
        "Elicitation",
        json!({"session_id":"lead","_deckstream_teammate":false}),
        2,
    );
    send(
        &mut agents,
        "Elicitation",
        json!({"session_id":"worker-10"}),
        3,
    );
    assert_eq!(agents.selected().unwrap().id, "lead");
    assert_eq!(agents.select_slot(1).unwrap().id, "solo");
    assert_eq!(agents.select_slot(2).unwrap().id, "lead");
    assert!(agents.select_slot(3).is_none());
    assert_eq!(agents.queue().len(), 20);
    let first = agents.target_request().unwrap();
    assert_eq!(first.session_id, "worker-0");
    let id = first.id;
    assert_eq!(
        agents.decide(id, PermissionDecision::Deny, 4).unwrap().id,
        id
    );
    send(
        &mut agents,
        "SessionEnd",
        json!({"session_id":"worker-1"}),
        5,
    );
    assert_eq!(agents.queue().len(), 18);
    assert_eq!(agents.target_request().unwrap().session_id, "worker-2");
    assert_eq!(agents.sessions().len(), 2);
}

#[test]
fn discovering_a_worker_releases_its_selected_slot_and_preserves_its_question() {
    let mut agents = Agents::default();
    send(
        &mut agents,
        "SessionStart",
        json!({"session_id":"worker"}),
        0,
    );
    send(&mut agents, "SessionStart", json!({"session_id":"lead"}), 1);
    agents.select_slot(1).unwrap();
    let question = send(
        &mut agents,
        "PermissionRequest",
        request("worker", "echo hej", vec![]),
        2,
    )
    .request
    .unwrap();
    let notification = json!({"session_id":"worker","notification_type":"permission_prompt",
        "_deckstream_teammate":true});
    send(&mut agents, "Notification", notification, 3);
    assert!(agents.selected().is_none());
    assert_eq!(agents.sessions().len(), 1);
    assert_eq!(agents.select_slot(1).unwrap().id, "lead");
    assert_eq!(agents.target_request().unwrap().id, question);
    agents.expire(4);
    let finish = send(&mut agents, "PreToolUse", json!({"session_id":"worker"}), 5);
    assert_eq!(finish.completed, vec![Completion::unanswered(question)]);
    assert!(agents.select_slot(2).is_none());
    send(&mut agents, "SessionEnd", json!({"session_id":"worker"}), 6);
    send(
        &mut agents,
        "SessionStart",
        json!({"session_id":"worker"}),
        7,
    );
    assert_eq!(agents.select_slot(2).unwrap().id, "worker");
}

#[test]
fn agents_sharing_a_session_have_independent_questions_and_cannot_update_its_route() {
    let mut agents = Agents::default();
    let mut child_question = request("common", "echo child", vec![]);
    child_question["agent_id"] = json!("a");
    let a = send(&mut agents, "PermissionRequest", child_question.clone(), 0);
    assert!(!a.update_route);
    assert!(agents.sessions().is_empty());
    child_question["agent_id"] = json!("b");
    let b = send(&mut agents, "PermissionRequest", child_question, 1);
    let leader = send(
        &mut agents,
        "PermissionRequest",
        request("common", "echo lead", vec![]),
        2,
    );
    assert!(leader.update_route);
    let progress = send(
        &mut agents,
        "PreToolUse",
        json!({
            "session_id":"common", "agent_id":"a", "_deckstream_teammate":true,
            "cwd":"H:/other"
        }),
        3,
    );
    assert!(!progress.update_route);
    assert_eq!(
        progress.completed,
        vec![Completion::unanswered(a.request.unwrap())]
    );
    assert_eq!(
        agents.select_slot(1).unwrap().state,
        SessionState::AwaitingPermission
    );
    assert_eq!(agents.queue().len(), 2);
    let done = send(
        &mut agents,
        "SessionEnd",
        json!({"session_id":"common","agent_id":"b"}),
        4,
    );
    assert!(!done.update_route);
    assert_eq!(
        done.completed,
        vec![Completion::unanswered(b.request.unwrap())]
    );
    assert_eq!(agents.selected().unwrap().id, "common");
    assert_eq!(agents.target_request().unwrap().id, leader.request.unwrap());
    let end = send(&mut agents, "SessionEnd", json!({"session_id":"common"}), 5);
    assert!(end.update_route);
    assert!(agents.queue().is_empty());
    assert!(agents.selected().is_none());
}
