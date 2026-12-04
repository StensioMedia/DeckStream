use super::*;
use serde_json::{Value, json};

fn config() -> Config {
    parse_config(
        &json!({"mcp":{"enabled":true,
            "servers":{
                "local":{"transport":"stdio","command":["example","--stdio"]},
                "remote":{"transport":"http","url":"https://example.test/mcp","timeout_s":45}
            },
            "bindings":{"read":{"server":"local","tool":"read_file","arguments":{"path":"README.md"}}}
        }})
        .to_string(),
    )
    .unwrap()
}

fn layout(home: Value, other: Value) -> Layout {
    parse_layout(
        &json!({"home":"hem","pages":[
            {"id":"hem","name":"Hem","keys":{"0":home}},
            {"id":"mer","name":"Mer","keys":{"0":other}}
        ]})
        .to_string(),
    )
    .unwrap()
}

#[test]
fn old_configs_keep_mcp_disabled_and_new_transports_round_trip() {
    let old = parse_config(include_str!("../../../../assets/defaults/config.json")).unwrap();
    assert_eq!(old.mcp, McpConfig::default());
    assert!(!old.mcp.enabled);
    let cfg = config();
    assert_eq!(cfg.mcp.servers["local"].timeout_s, 30);
    assert_eq!(cfg.mcp.servers["remote"].timeout_s, 45);
    assert_eq!(
        parse_config(&serde_json::to_string(&cfg).unwrap()).unwrap(),
        cfg
    );
    validate(&layout(json!({}), json!({})), &cfg).unwrap();
}

#[test]
fn missing_servers_and_bindings_are_rejected_even_inside_nested_actions() {
    let mut cfg = config();
    cfg.mcp.bindings.get_mut("read").unwrap().server = "missing".into();
    assert!(validate(&layout(json!({}), json!({})), &cfg).is_err());
    for button in [
        json!({"action":{"type":"mcp","id":"missing"}}),
        json!({"hold_action":{"type":"mcp","id":"missing"}}),
        json!({"action":{"type":"multi","steps":[{"type":"multi","steps":[{"type":"mcp","id":"missing"}]}]}}),
    ] {
        let error = validate(&layout(json!({}), button), &config()).unwrap_err();
        assert!(error.contains("MCP-kopplingen"), "{error}");
    }
}

#[test]
fn mcp_defaults_to_hold_and_its_minimum_applies_to_home_and_nested_multi() {
    let mut cfg = config();
    assert_eq!(cfg.mcp.bindings["read"].confirm, Confirm::Hold);
    let action = Action::Mcp { id: "read".into() };
    assert_eq!(action.minimum_confirm(&cfg), Confirm::Hold);
    for field in ["action", "hold_action"] {
        let button = json!({field:{"type":"mcp","id":"read"},"confirm":"none"});
        let other = layout(json!({}), button.clone());
        assert_eq!(
            other.pages[1].keys[&0].effective_confirm(&cfg),
            Confirm::Hold
        );
        validate(&other, &cfg).unwrap();
        assert!(
            validate(&layout(button, json!({})), &cfg)
                .unwrap_err()
                .contains("startsidan")
        );
    }
    cfg.mcp.bindings.get_mut("read").unwrap().confirm = Confirm::Hold2;
    let nested = Action::Multi {
        steps: vec![Action::Multi {
            steps: vec![action],
        }],
    };
    assert_eq!(nested.minimum_confirm(&cfg), Confirm::Hold2);
    let button = json!({"action":nested,"confirm":"none"});
    assert!(
        validate(&layout(button, json!({})), &cfg)
            .unwrap_err()
            .contains("startsidan")
    );
    cfg.mcp.bindings.get_mut("read").unwrap().confirm = Confirm::None;
    validate(
        &layout(json!({"action":{"type":"mcp","id":"read"}}), json!({})),
        &cfg,
    )
    .unwrap();
}

#[test]
fn mcp_rejects_bad_transports_timeouts_and_tool_names() {
    let empty = layout(json!({}), json!({}));
    for server in [
        json!({"transport":"stdio","command":[]}),
        json!({"transport":"stdio","command":["example"],"cwd":""}),
        json!({"transport":"http","url":"file:///secret"}),
        json!({"transport":"http","url":"https://example.test","timeout_s":0}),
        json!({"transport":"http","url":"https://example.test","timeout_s":121}),
    ] {
        let cfg = parse_config(&json!({"mcp":{"servers":{"bad":server}}}).to_string()).unwrap();
        assert!(validate(&empty, &cfg).is_err());
    }
    for tool in ["", "tool name", "tool;run"] {
        let mut cfg = config();
        cfg.mcp.bindings.get_mut("read").unwrap().tool = tool.into();
        assert!(validate(&empty, &cfg).is_err());
    }
}

#[test]
fn duplicate_mcp_server_and_binding_ids_are_rejected_like_existing_config_maps() {
    for duplicate in [
        r#"{"mcp":{"servers":{"a":{"transport":"http","url":"https://one.test"},"a":{"transport":"http","url":"https://two.test"}}}}"#,
        r#"{"mcp":{"bindings":{"a":{"server":"x","tool":"read","confirm":"hold2"},"a":{"server":"x","tool":"write","confirm":"none"}}}}"#,
        r#"{"mcp":{"servers":{"a":{"transport":"stdio","command":["example"],"env_secrets":{"TOKEN":"one","TOKEN":"two"}}}}}"#,
    ] {
        assert!(
            parse_config(duplicate).is_err(),
            "Dubbla MCP-id:n accepterades: {duplicate}"
        );
    }
}
