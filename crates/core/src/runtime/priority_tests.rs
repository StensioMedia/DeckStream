use super::*;
use crate::model::Config;
use serde_json::json;

#[test]
fn delayed_permission_notification_does_not_steal_latest_selection() {
    let mut agents = Agents::default();
    let rules = Config::default().dangerous_always_patterns;
    for (id, time) in [("earlier", 1), ("later", 2)] {
        agents
            .apply_hook(
                "PermissionRequest",
                &json!({"session_id":id,"tool_name":"Edit",
            "tool_input":{"file_path":"README.md"}}),
                Some("%1"),
                time,
                110_000,
                &rules,
            )
            .unwrap();
    }
    agents
        .apply_hook(
            "Notification",
            &json!({"session_id":"earlier","notification_type":"permission_prompt"}),
            None,
            3,
            110_000,
            &rules,
        )
        .unwrap();
    assert_eq!(agents.selected().unwrap().id, "later");
    assert_eq!(agents.target_request().unwrap().session_id, "earlier");
}
