use super::*;
use std::path::Path;

#[tokio::test]
async fn a_new_pane_cannot_reuse_an_old_psmux_session() {
    let f = Fixture::new().await;
    for (headers, expected) in [
        (
            "X-DeckStream-Pane: %1\r\nX-DeckStream-Psmux-Session: alpha\r\n",
            Some("alpha"),
        ),
        ("X-DeckStream-Psmux-Session: beta\r\n", None),
        (
            "X-DeckStream-Pane: %1\r\nX-DeckStream-Psmux-Session: alpha\r\n",
            Some("alpha"),
        ),
        ("X-DeckStream-Pane: %3\r\n", None),
        ("X-DeckStream-Psmux-Session: beta\r\n", None),
        (
            "X-DeckStream-Pane: %3\r\nX-DeckStream-Psmux-Session: beta\r\n",
            Some("beta"),
        ),
    ] {
        let reply = f
            .request(
                "POST",
                "/hooks/claude/UserPromptSubmit",
                &format!("Authorization: Bearer {}\r\n{headers}", f.token),
                r#"{"session_id":"one"}"#,
            )
            .await;
        assert_eq!(reply.code, 200);
        let mut live = f.svc.live.lock().await;
        live.agents.select_slot(1);
        assert_eq!(live.selected_pane().is_some(), expected.is_some());
        assert_eq!(live.mux_sessions.get("one").map(String::as_str), expected);
    }
}

#[tokio::test]
async fn blocked_panel_action_stops_the_entire_sequence_before_the_first_step() {
    use deckstream_core::{model::Action, runtime::Trigger};

    let f = Fixture::new().await;
    let routing = format!(
        "Authorization: Bearer {}\r\nX-DeckStream-Pane: %1\r\nX-DeckStream-Psmux-Session: alpha\r\n",
        f.token
    );
    f.request(
        "POST",
        "/hooks/claude/SessionStart",
        &routing,
        r#"{"session_id":"mux"}"#,
    )
    .await;
    f.hook("SessionStart", json!({"session_id":"plain"})).await;
    for (slot, enabled) in [(2, true), (1, false)] {
        let job = {
            let mut live = f.svc.live.lock().await;
            live.agents.select_slot(slot);
            let mut job = live.bind(Trigger {
                key: 4,
                action: Action::Multi {
                    steps: vec![
                        Action::Mute { minutes: 30 },
                        Action::Pane {
                            text: Some("hej".into()),
                            key: None,
                            enter: true,
                        },
                    ],
                },
            });
            std::sync::Arc::make_mut(&mut job.settings)
                .config
                .psmux
                .enabled = enabled;
            job
        };
        f.svc.execute(job).await;
        assert_eq!(f.svc.live.lock().await.muted_until, 0);
        assert!(
            f.svc
                .audit
                .tail()
                .last()
                .unwrap()
                .contains("multi | Spärrad")
        );
    }
}

#[tokio::test]
async fn ignored_notification_preserves_the_complete_pending_pane_target() {
    let f = Fixture::new().await;
    let routing = format!(
        "Authorization: Bearer {}\r\nX-DeckStream-Pane: %1\r\nX-DeckStream-Psmux-Session: alpha\r\n",
        f.token
    );
    let ask = f.request(
        "POST",
        "/hooks/claude/PermissionRequest",
        &routing,
        r#"{"session_id":"one","tool_name":"Read","tool_input":{}}"#,
    );
    let check = async {
        f.queued().await;
        let r = f.request("POST", "/hooks/claude/Notification",
            &format!("Authorization: Bearer {}\r\nX-DeckStream-Pane: %3\r\nX-DeckStream-Psmux-Session: beta\r\n", f.token),
            r#"{"session_id":"one","notification_type":"permission_prompt"}"#).await;
        assert_eq!(r.code, 200);
        let pane = f.svc.live.lock().await.selected_pane().unwrap();
        assert_eq!(pane.id, "%1");
        assert_eq!(pane.session.as_deref(), Some("alpha"));
        f.hook("PreToolUse", json!({"session_id":"one"})).await;
    };
    tokio::join!(ask, check);
}

#[test]
fn repeated_hook_merge_preserves_user_hooks_and_other_settings() {
    let command = json!({"type":"command","command":"\"H:/tools/monitor.exe\" && \"H:/tools/deckstream.exe\" --session-start 5200 PANE"});
    let custom = json!({"type":"command","command":"echo klart","url":"http://127.0.0.1:5200/hooks/claude/SessionStart"});
    let foreign = json!({"type":"http","url":"http://127.0.0.1:5200/own-service"});
    let ours =
        json!({"type":"command","command":"\"H:/old/deckstream.exe\" --session-start 5200 PANE"});
    let old = json!({"type":"http","url":"http://127.0.0.1:5200/hooks/claude/PreToolUse"});
    let kept = json!([command, custom, foreign]);
    let mut settings = json!({"theme":"dark","hooks":{"SessionStart":[
        {"matcher":"mine","hooks":[command, custom, foreign, ours, old]}]}});
    let exe = Path::new("H:/test/deckstream.exe");
    hooks::merge(&mut settings, 5800, exe, "PANE", true).unwrap();
    let first = settings.clone();
    hooks::merge(&mut settings, 5800, exe, "PANE", true).unwrap();
    assert_eq!(settings, first);
    assert_eq!(settings["theme"], "dark");
    let groups = settings["hooks"]["SessionStart"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0], json!({"matcher":"mine","hooks":kept}));
    assert_eq!(groups[1]["hooks"][0]["type"], "command");
    for event in deckstream_adapters::hook_probe::EVENTS {
        let groups = settings["hooks"][event].as_array().unwrap();
        let hook = &groups.last().unwrap()["hooks"][0];
        assert_eq!(hook["type"], "command");
        assert_eq!(
            hook["command"],
            format!("\"H:/test/deckstream.exe\" --claude-hook 5800 PANE {event}")
        );
        assert_eq!(
            hook["timeout"],
            if event == "PermissionRequest" { 120 } else { 3 }
        );
    }
    hooks::merge(
        &mut settings,
        5900,
        Path::new("H:/new/deckstream.exe"),
        "NEW_PANE",
        false,
    )
    .unwrap();
    assert_eq!(
        settings["hooks"]["SessionStart"][0],
        json!({"matcher":"mine","hooks":kept})
    );
    for event in deckstream_adapters::hook_probe::EVENTS {
        let groups = settings["hooks"][event].as_array().unwrap();
        assert_eq!(
            groups.last().unwrap()["hooks"][0]["command"],
            format!("\"H:/new/deckstream.exe\" --claude-hook 5900 NEW_PANE {event}")
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn uploading_unicode_icon_keeps_open_draft_saveable() {
    let f = Fixture::new().await;
    let mut draft = f.api("state", json!({})).await.json();
    let preview = f.api("preview", json!({"page":"hem"})).await.json();
    let name = "Översikt.PNG";
    let upload = json!({"name": name, "data": preview["keys"][0]});
    assert_eq!(f.api("icon", upload).await.code, 200);
    assert!(f.svc.files.root.join("icons").join(name).is_file());
    assert_eq!(f.svc.live.lock().await.icon_revision, 1);
    draft["layout"]["pages"][0]["keys"]["0"]["icon"] = json!(name);
    assert_eq!(f.api("save", draft).await.code, 200);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unfinished_web_hold_cannot_run_or_be_completed_by_hardware() {
    let f = Fixture::new().await;
    let mut draft = f.api("state", json!({})).await.json();
    let page = draft["layout"]["pages"][1]["id"].clone();
    draft["layout"]["pages"][1]["keys"]["0"] = json!({
        "action":{"type":"brightness","delta":1},"confirm":"hold"
    });
    assert_eq!(f.api("save", draft).await.code, 200);
    assert_eq!(f.api("page", json!({"id":page})).await.code, 200);
    let mut l = f.svc.live.lock().await;
    let hold = l.settings.config.hold_ms;
    assert!(l.edge(0, true, 10, true).is_none());
    assert!(l.press.tick(10 + hold).is_empty());
    assert!(l.edge(0, false, 10 + hold, false).is_none());
    assert!(l.edge(0, false, 10 + hold, true).is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delayed_permission_decision_stays_bound_to_original_request() {
    let f = Fixture::new().await;
    let bound = {
        let mut l = f.svc.live.lock().await;
        let payload =
            json!({"session_id":"one","tool_name":"Read","tool_input":{"file_path":"README.md"}});
        let first = l
            .agents
            .apply_hook("PermissionRequest", &payload, None, 1, 10000, &[])
            .unwrap()
            .request
            .unwrap();
        let bound = l
            .edge(8, true, 10, true)
            .or_else(|| l.edge(8, false, 20, true))
            .unwrap();
        assert_eq!(bound.request, Some(first));
        l.agents.cancel(first).unwrap();
        let second =
            json!({"session_id":"two","tool_name":"Read","tool_input":{"file_path":"README.md"}});
        l.agents
            .apply_hook("PermissionRequest", &second, None, 25, 10000, &[])
            .unwrap();
        bound
    };
    f.svc.execute(bound).await;
    assert_eq!(
        f.svc
            .live
            .lock()
            .await
            .agents
            .queue()
            .front()
            .unwrap()
            .session_id,
        "two"
    );
}
