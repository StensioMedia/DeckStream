use super::*;
use serde_json::{Value, json};

#[test]
fn packaged_defaults_load_and_validate_together() {
    let layout = parse_layout(include_str!("../../../../assets/defaults/layout.json")).unwrap();
    let config = parse_config(include_str!("../../../../assets/defaults/config.json")).unwrap();
    validate(&layout, &config).unwrap();
    assert_eq!(layout.pages.len(), 9);
    assert_eq!(layout.page(&layout.home).unwrap().keys.len(), 32);
    for (page, key) in [("hem", 15), ("claude", 27)] {
        assert_eq!(
            layout.page(page).unwrap().keys[&key].action,
            Some(Action::Open {
                target: "deckstream:codex-review".into()
            })
        );
    }
    assert!(config.commands.contains_key("codex-review"));
}

fn documents(home_key: Value, other_key: Value) -> (Layout, Config) {
    let layout = json!({"home":"hem","pages":[
        {"id":"hem","name":"Hem","keys":{"0":home_key}},
        {"id":"mer","name":"Mer","keys":{"31":other_key}}]});
    let config = json!({"servers":{"debian":{"ssh_alias":"deck-host","url":"https://example.test"}},
        "commands":{"farlig":{"run":["example"],"confirm":"hold2"}}});
    (
        parse_layout(&layout.to_string()).unwrap(),
        parse_config(&config.to_string()).unwrap(),
    )
}

#[test]
fn defaults_round_trip_without_io() {
    let cfg = parse_config("{}").unwrap();
    assert_eq!(cfg, Config::default());
    assert_eq!(cfg.brightness, 70);
    assert_eq!(cfg.permission_timeout_s, 110);
    assert_eq!(
        parse_config(&serde_json::to_string(&cfg).unwrap()).unwrap(),
        cfg
    );
    let empty = documents(json!({}), json!({})).0;
    assert_eq!(empty.pages[0].keys[&0], Button::default());
    assert!(validate(&empty, &cfg).is_ok());
}

#[test]
fn minimum_levels_apply_to_ssh_text_and_nested_multi() {
    let cases = [
        (
            json!({"type":"ssh","server":"debian","command":"reboot"}),
            Confirm::Hold2,
        ),
        (
            json!({"type":"ssh","server":"debian","command":"reload nginx"}),
            Confirm::Hold,
        ),
        (json!({"type":"text","text":"/clear"}), Confirm::Hold),
        (
            json!({"type":"pane","text":"hello\r\n /clear arg"}),
            Confirm::Hold,
        ),
        (
            json!({"type":"multi","steps":[{"type":"multi","steps":[{"type":"command","id":"farlig"}]}]}),
            Confirm::Hold2,
        ),
    ];
    for (action, level) in cases {
        let key = json!({"action":action,"confirm":"none"});
        let (other, cfg) = documents(json!({}), key.clone());
        assert_eq!(other.pages[1].keys[&31].effective_confirm(&cfg), level);
        assert!(validate(&other, &cfg).is_ok());
        let (home, _) = documents(key, json!({}));
        assert!(validate(&home, &cfg).unwrap_err().contains("startsidan"));
    }
}

#[test]
fn home_and_alternate_press_obey_same_constraints() {
    let key = json!({"action":{"type":"back"},"hold_action":{"type":"ssh","server":"debian","command":"restart nginx"}});
    let (home, cfg) = documents(key.clone(), json!({}));
    assert!(validate(&home, &cfg).unwrap_err().contains("startsidan"));
    let (other, _) = documents(json!({}), key);
    assert!(validate(&other, &cfg).is_ok());
    let conflicting =
        json!({"action":{"type":"command","id":"farlig"},"hold_action":{"type":"back"}});
    assert!(validate(&documents(json!({}), conflicting).0, &cfg).is_err());
}

#[test]
fn unsupported_remote_commands_never_execute_but_have_safe_minimum_levels() {
    for (cmd, level) in [("shutdown", Confirm::Hold2), ("stop nginx", Confirm::Hold)] {
        assert!(!valid_deck_command(cmd));
        let action = Action::Ssh {
            server: "debian".into(),
            command: cmd.into(),
        };
        assert_eq!(action.minimum_confirm(&Config::default()), level);
    }
}

#[test]
fn icon_files_are_local_and_avoid_reserved_windows_devices() {
    assert!(valid_icon_name("grön knapp.PNG"));
    for invalid in [
        "CON.png",
        "LPT1.png",
        "./x.png",
        "COM¹.preview.png",
        "x.png:stream",
        "bad\\name.png",
    ] {
        assert!(!valid_icon_name(invalid), "{invalid}");
    }
}

#[test]
fn layout_references_and_coordinates() {
    let (mut layout, cfg) = documents(json!({}), json!({}));
    layout.pages[0].keys.insert(32, Button::default());
    assert!(validate(&layout, &cfg).unwrap_err().contains("0–31"));
    layout.pages[0].keys.remove(&32);
    layout.home = "saknad".into();
    assert!(validate(&layout, &cfg).unwrap_err().contains("Startsidan"));
    layout.pages[1].id = "hem".into();
    assert!(
        validate(&layout, &cfg)
            .unwrap_err()
            .contains("flera gånger")
    );
    for key in [
        json!({"action":{"type":"page","id":"saknad"}}),
        json!({"hold_action":{"type":"multi","steps":[{"type":"command","id":"saknas"}]}}),
        json!({"tile":{"type":"ssh_metrics","server":"saknas","show":"cpu"}}),
        json!({"tile":{"type":"agent","slot":0}}),
        json!({"tile":{"type":"cmd","id":"farlig"}}),
    ] {
        let (layout, cfg) = documents(json!({}), key);
        assert!(validate(&layout, &cfg).is_err());
    }
}

#[test]
fn unknown_types_and_duplicate_keys_have_swedish_diagnostics() {
    let unknown = r#"{"home":"hem","pages":[{"id":"hem","name":"Hem","keys":{"0":{"action":{"type":"okänd"}}}}]}"#;
    assert!(parse_layout(unknown).unwrap_err().contains("Okänd typ"));
    let dup = r#"{"home":"hem","pages":[{"id":"hem","name":"Hem","keys":{"0":{},"0":{}}}]}"#;
    assert!(parse_layout(dup).unwrap_err().contains("flera gånger"));
    let too_large = dup.replace("\"0\"", "\"256\"");
    assert!(
        parse_layout(&too_large)
            .unwrap_err()
            .contains("Ogiltig layout")
    );
    assert!(parse_config(r#"{"commands":{"a":{"run":["x"]},"a":{"run":["y"]}}}"#).is_err());
}

#[test]
fn rejects_inconsistent_config_and_unsafe_file_or_command_inputs() {
    let (layout, _) = documents(json!({}), json!({}));
    for value in [
        json!({"port":0}),
        json!({"brightness":110}),
        json!({"thresholds":{"warn":91,"error":90}}),
        json!({"commands":{"x":{"run":[]}}}),
        json!({"servers":{"debian":{"ssh_alias":"-oProxyCommand","url":"https://example.test"}}}),
        json!({"poll_s":{"http":0}}),
        json!({"psmux":{"focus":["psmux","select-pane"]}}),
        json!({"pane_env":"A\nB"}),
    ] {
        let cfg = parse_config(&value.to_string()).unwrap();
        assert!(validate(&layout, &cfg).is_err(), "accepted {value}");
    }
    for key in [
        json!({"icon":"../fil.png"}),
        json!({"icon":"C:\\foto.png"}),
        json!({"action":{"type":"pane","key":"Enter","text":"hello"}}),
        json!({"action":{"type":"ssh","server":"debian","command":"metrics; reboot"}}),
        json!({"action":{"type":"open","target":"file:///bin/cmd"}}),
        json!({"action":{"type":"http","url":"https://x","method":"BAD"}}),
    ] {
        let (layout, cfg) = documents(json!({}), key);
        assert!(validate(&layout, &cfg).is_err());
    }
}
