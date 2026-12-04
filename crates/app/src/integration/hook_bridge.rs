use super::Fixture;
use deckstream_adapters::hook_probe::send_event;
use serde_json::{Value, json};
use std::{io, time::Duration};

async fn bridge(f: &Fixture, token: &str, event: &'static str, body: Value) -> io::Result<Value> {
    let port = f.svc.http.port();
    let token = token.to_owned();
    let body = serde_json::to_vec(&body).unwrap();
    let call =
        tokio::task::spawn_blocking(move || send_event(port, &token, "%7", event, body.as_slice()));
    tokio::time::timeout(Duration::from_secs(6), call)
        .await
        .expect("Hookbryggan överskred provets tidsgräns")
        .unwrap()
}

fn permission() -> Value {
    json!({"session_id":"prov","tool_name":"Write","tool_input":{"file_path":"önskemål.md"}})
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn credential_backed_command_hooks_reach_the_running_server() {
    let f = Fixture::new().await;
    let port = f.svc.http.port();
    let credentials = f.svc.secrets.clone();
    tokio::task::spawn_blocking(move || {
        let start = br#"{"session_id":"hook-cli"}"#;
        let absent = crate::secrets::Secrets::new(true);
        assert_eq!(
            crate::claude_hook::send(&absent, port, "%1", "SessionStart", b"invalid".as_slice())
                .unwrap(),
            json!({})
        );
        absent.hook_token().unwrap();
        for event in ["SessionStart", "UserPromptSubmit"] {
            assert_eq!(
                crate::claude_hook::send(&absent, port, "%1", event, start.as_slice())
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::PermissionDenied
            );
            assert_eq!(
                crate::claude_hook::send(&credentials, port, "%1", event, start.as_slice())
                    .unwrap(),
                json!({})
            );
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn team_requests_reach_the_deck_without_occupying_a_session_slot() {
    let f = Fixture::new().await;
    let worker_headers = format!(
        "Authorization: Bearer {}\r\nX-DeckStream-Session-Role: teammate\r\n",
        f.token
    );
    for n in 0..20 {
        let worker = json!({"session_id":format!("worker-{n}")});
        assert_eq!(
            f.request(
                "POST",
                "/hooks/claude/SessionStart",
                &worker_headers,
                &worker.to_string()
            )
            .await
            .code,
            200
        );
    }
    for id in ["lead", "standalone"] {
        assert_eq!(
            f.hook("SessionStart", json!({"session_id":id})).await.code,
            200
        );
    }
    let mut question = permission();
    question["session_id"] = json!("worker-19");
    let respond = async {
        f.queued().await;
        let state = f.api("state", json!({})).await.json();
        let slots: Vec<_> = state["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap())
            .collect();
        assert_eq!(slots, ["lead", "standalone"]);
        assert_eq!(state["queue"].as_array().unwrap().len(), 1);
        for edge in ["down", "up"] {
            assert_eq!(
                f.api("press", json!({"page":"hem","key":9,"edge":edge}))
                    .await
                    .code,
                200
            );
        }
    };
    let (reply, ()) = tokio::join!(f.hook("PermissionRequest", question), respond);
    assert_eq!(
        reply.json()["hookSpecificOutput"]["decision"]["behavior"],
        "deny"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn session_start_keeps_session_and_pane_only_with_valid_token() {
    let f = Fixture::new().await;
    let body = json!({"session_id":"prov","cwd":"H:/dev/Övning"});
    assert!(
        bridge(&f, "fel-token", "SessionStart", body.clone())
            .await
            .is_err()
    );
    assert!(f.svc.live.lock().await.agents.sessions().is_empty());

    assert_eq!(
        bridge(&f, &f.token, "SessionStart", body).await.unwrap(),
        json!({})
    );
    let live = f.svc.live.lock().await;
    let sessions = live.agents.sessions();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, "prov");
    assert_eq!(sessions[0].name, "Övning");
    assert_eq!(sessions[0].pane.as_deref(), Some("%7"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn permission_replies_survive_command_bridge_and_editor_keypress() {
    let f = Fixture::new().await;
    for (key, expected) in [
        (8, json!({"behavior":"allow"})),
        (
            9,
            json!({"behavior":"deny","message":"Nekad från Stream Deck"}),
        ),
    ] {
        let press = async {
            f.queued().await;
            for edge in ["down", "up"] {
                let reply = f
                    .api("press", json!({"key":key,"edge":edge,"page":"hem"}))
                    .await;
                assert_eq!(reply.code, 200);
            }
        };
        let (result, ()) = tokio::join!(
            bridge(&f, &f.token, "PermissionRequest", permission()),
            press
        );
        assert_eq!(
            result.unwrap(),
            json!({"hookSpecificOutput":{
                "hookEventName":"PermissionRequest","decision":expected
            }})
        );
        assert!(f.svc.live.lock().await.agents.queue().is_empty());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn permission_timeout_returns_empty_object_over_bridge() {
    let f = Fixture::new().await;
    let (result, ()) = tokio::join!(
        bridge(&f, &f.token, "PermissionRequest", permission()),
        f.queued()
    );
    assert_eq!(result.unwrap(), json!({}));
    let live = f.svc.live.lock().await;
    assert!(live.agents.queue().is_empty());
    assert!(live.waiters.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn always_only_answers_the_selected_request_with_its_own_safe_rule() {
    let f = Fixture::new().await;
    let ask = |id: &str, command: &str| {
        json!({
            "session_id":id, "tool_name":"Bash", "tool_input":{"command":command},
            "permission_suggestions":[{
                "type":"addRules", "behavior":"allow", "destination":"session",
                "rules":[{"toolName":"Bash", "ruleContent":command}]
            }]
        })
    };
    let safe = ask("safe", "git status");
    let unsafe_request = ask("unsafe", "rm -rf test-fixture");
    let answer = async {
        let queue = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let queue = f.svc.live.lock().await.agents.queue().clone();
                if queue.len() == 2 {
                    break queue;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        for (id, key) in [("unsafe", 10), ("safe", 10), ("unsafe", 9)] {
            let request = queue.iter().find(|q| q.session_id == id).unwrap();
            assert_eq!(request.suggestions.is_empty(), id == "unsafe");
            assert_eq!(
                f.api("select_request", json!({"id":request.id})).await.code,
                200
            );
            for edge in ["down", "up"] {
                assert_eq!(
                    f.api("press", json!({"page":"hem","key":key,"edge":edge}))
                        .await
                        .code,
                    200
                );
            }
        }
    };
    let (safe_reply, unsafe_reply, ()) = tokio::join!(
        bridge(&f, &f.token, "PermissionRequest", safe.clone()),
        bridge(&f, &f.token, "PermissionRequest", unsafe_request),
        answer
    );
    let safe_reply = safe_reply.unwrap();
    let decision = &safe_reply["hookSpecificOutput"]["decision"];
    assert_eq!(decision["behavior"], "allow");
    assert_eq!(
        decision["updatedPermissions"],
        safe["permission_suggestions"]
    );
    assert_eq!(
        unsafe_reply.unwrap()["hookSpecificOutput"]["decision"]["behavior"],
        "deny"
    );
    assert!(f.svc.live.lock().await.agents.queue().is_empty());
}
