use super::*;
use crate::model::{Action, Button, Config, Confirm, Layout, Page, PermissionDecision, Tile};
use serde_json::json;

fn pane_button_view(button: Button, enabled: bool, pane_available: bool) -> KeyView {
    let mut config = Config::default();
    config.psmux.enabled = enabled;
    let ctx = ViewContext {
        config: &config,
        agents: &Agents::default(),
        pane_available,
        tiles: &TileStates::new(),
        now_ms: 0,
        clock: "",
        alarm_count: 0,
        muted: false,
    };
    KeyView::from_button(Some(&button), Gesture::Idle, &ctx)
}

#[test]
fn pane_buttons_show_why_they_are_blocked_and_recover_with_a_target() {
    let command = Action::Pane {
        text: None,
        key: Some("Esc".into()),
        enter: false,
    };
    let button = Button {
        action: Some(Action::Multi {
            steps: vec![Action::Home, command.clone()],
        }),
        hold_action: Some(command),
        sub: "Till Claude".into(),
        ..Button::default()
    };
    for (enabled, available, label) in [(true, false, "Ingen panel"), (false, true, "psmux av")] {
        let view = pane_button_view(button.clone(), enabled, available);
        assert!(view.disabled && view.dimmed);
        assert_eq!(view.sub, label);
    }
    let ready = pane_button_view(button, true, true);
    assert!(!ready.disabled && !ready.dimmed);
    assert_eq!(ready.sub, "Till Claude");
}

#[test]
fn a_mixed_button_identifies_only_the_gesture_that_needs_a_panel() {
    let command = Action::Pane {
        text: None,
        key: Some("Esc".into()),
        enter: false,
    };
    for (tap, hold, label) in [
        (command.clone(), Action::Home, "Tryck spärrat"),
        (Action::Home, command, "Håll spärrat"),
    ] {
        let button = Button {
            action: Some(tap),
            hold_action: Some(hold),
            ..Button::default()
        };
        let view = pane_button_view(button, true, false);
        assert!(!view.disabled && !view.dimmed);
        assert_eq!(view.sub, label);
    }
}

#[test]
fn empty_disabled_danger_and_progress_are_visible_in_key_descriptions() {
    let config = Config::default();
    let ctx = ViewContext {
        config: &config,
        agents: &Agents::default(),
        pane_available: false,
        tiles: &TileStates::new(),
        now_ms: 0,
        clock: "22:01",
        alarm_count: 0,
        muted: false,
    };
    assert!(KeyView::from_button(Some(&Button::default()), Gesture::Idle, &ctx).blank);
    let dangerous = Button {
        action: Some(Action::Ssh {
            server: "dev".into(),
            command: "reboot".into(),
        }),
        ..Button::default()
    };
    let v = KeyView::from_button(Some(&dangerous), Gesture::AwaitingSecond, &ctx);
    assert_eq!(v.confirm, Confirm::Hold2);
    assert_eq!(v.sub, "TRYCK IGEN");
    let disabled = Button {
        v2: true,
        ..dangerous
    };
    let v = KeyView::from_button(Some(&disabled), Gesture::Holding(42), &ctx);
    assert!(v.disabled && !v.dimmed);
    assert_eq!((v.style.as_str(), v.progress), ("v2", None));
}

#[test]
fn permission_session_and_alarm_tiles_reflect_live_decisions() {
    let config = Config::default();
    let mut agents = Agents::default();
    let payload = json!({"session_id":"one","cwd":"H:/dev/projekt","tool_name":"Bash","tool_input":{"command":"rm -rf tmp"}});
    let effect = agents
        .apply_hook(
            "PermissionRequest",
            &payload,
            None,
            0,
            5000,
            &config.dangerous_always_patterns,
        )
        .unwrap();
    let alarm = Button {
        tile: Some(Tile::Alarm),
        ..Button::default()
    };
    let agent = Button {
        tile: Some(Tile::Agent { slot: 1 }),
        ..Button::default()
    };
    let always = Button {
        action: Some(Action::Permission {
            decision: PermissionDecision::Always,
        }),
        ..Button::default()
    };
    let ctx = ViewContext {
        config: &config,
        agents: &agents,
        pane_available: false,
        tiles: &TileStates::new(),
        now_ms: 0,
        clock: "22:01",
        alarm_count: 3,
        muted: false,
    };
    let v = KeyView::from_button(Some(&agent), Gesture::Idle, &ctx);
    assert!(v.selected && v.blink);
    assert_eq!(v.label, "projekt");
    assert!(KeyView::from_button(Some(&always), Gesture::Idle, &ctx).blank);
    assert!(KeyView::from_button(Some(&alarm), Gesture::Idle, &ctx).blink);
    let muted = ViewContext { muted: true, ..ctx };
    assert!(!KeyView::from_button(Some(&alarm), Gesture::Idle, &muted).blink);
    agents.decide(effect.request.unwrap(), PermissionDecision::Deny, 1);
    assert!(agents.queue().is_empty());
}

#[test]
fn error_counts_exclude_v2_and_tiles_no_longer_in_layout() {
    let tile = Tile::Cmd { id: "check".into() };
    let b = Button {
        tile: Some(tile.clone()),
        ..Button::default()
    };
    let page = Page {
        id: "hem".into(),
        name: "Hem".into(),
        keys: [(0, b.clone()), (1, Button { v2: true, ..b })].into(),
    };
    let mut states = TileStates::new();
    let error = TileState {
        level: Level::Error,
        label: None,
        sub: "Fel".into(),
    };
    states.insert(tile, error.clone());
    states.insert(
        Tile::Cmd {
            id: "borttagen".into(),
        },
        error,
    );
    let layout = Layout {
        home: "hem".into(),
        pages: vec![page],
    };
    assert_eq!(alarm_count(&layout, &states), 1);
}

#[test]
fn expired_permission_directs_only_its_own_session_to_claude() {
    let mut agents = Agents::default();
    for (id, timeout) in [("one", 100), ("two", 200)] {
        let payload =
            json!({"session_id":id,"tool_name":"Write","tool_input":{"file_path":"prov.txt"}});
        agents
            .apply_hook("PermissionRequest", &payload, None, 0, timeout, &[])
            .unwrap();
    }
    let view = |agents: &Agents, slot| {
        let ctx = ViewContext {
            config: &Config::default(),
            agents,
            pane_available: false,
            tiles: &TileStates::new(),
            now_ms: 100,
            clock: "",
            alarm_count: 0,
            muted: false,
        };
        let button = Button {
            tile: Some(Tile::Agent { slot }),
            ..Button::default()
        };
        KeyView::from_button(Some(&button), Gesture::Idle, &ctx)
    };
    assert_eq!(view(&agents, 1).sub, "Behöver tillstånd");
    agents.expire(100);
    let expired = view(&agents, 1);
    assert_eq!(expired.sub, "Se Claude");
    assert!(!expired.blink);
    assert_eq!(expired.style, "idle");
    assert!(view(&agents, 2).blink);
    assert_eq!(view(&agents, 2).sub, "Behöver tillstånd");
    let notice = json!({"session_id":"one","notification_type":"permission_prompt"});
    agents
        .apply_hook("Notification", &notice, None, 101, 100, &[])
        .unwrap();
    assert!(!view(&agents, 1).blink);
    agents
        .apply_hook("Stop", &json!({"session_id":"one"}), None, 102, 100, &[])
        .unwrap();
    assert_eq!(view(&agents, 1).sub, "Klar");
    let fresh = json!({"session_id":"one","tool_name":"Write","tool_input":{"file_path":"ny.txt"}});
    agents
        .apply_hook("PermissionRequest", &fresh, None, 103, 100, &[])
        .unwrap();
    assert!(view(&agents, 1).blink);
}

fn permission_view(
    decision: PermissionDecision,
    style: &str,
    tile: Option<Tile>,
    agents: &Agents,
) -> KeyView {
    let button = Button {
        style: style.into(),
        action: Some(Action::Permission { decision }),
        tile,
        ..Button::default()
    };
    let ctx = ViewContext {
        config: &Config::default(),
        agents,
        pane_available: false,
        tiles: &TileStates::new(),
        clock: "",
        now_ms: 0,
        alarm_count: 2,
        muted: false,
    };
    KeyView::from_button(Some(&button), Gesture::Idle, &ctx)
}

#[test]
fn idle_decisions_keep_their_configured_colors_and_restore_full_color_on_request() {
    let mut agents = Agents::default();
    let buttons = [
        (PermissionDecision::Allow, "ok"),
        (PermissionDecision::Deny, "err"),
    ];
    for (decision, style) in buttons {
        let view = permission_view(decision, style, None, &agents);
        assert_eq!(view.style, style);
        assert!(view.disabled && view.dimmed && !view.blank);
    }
    assert!(permission_view(PermissionDecision::Always, "ask", None, &agents).blank);
    let alarm = permission_view(PermissionDecision::Allow, "ok", Some(Tile::Alarm), &agents);
    assert_eq!(alarm.style, "err");
    assert!(alarm.blink && !alarm.dimmed);

    agents.apply_hook("PermissionRequest", &json!({
        "session_id":"one", "tool_name":"Bash", "tool_input":{"command":"git status"},
        "permission_suggestions":[{"type":"addRules","destination":"localSettings","behavior":"allow",
            "rules":[{"toolName":"Bash","ruleContent":"git status"}]}]
    }), None, 0, 5000, &Config::default().dangerous_always_patterns).unwrap();
    for (decision, style) in buttons
        .into_iter()
        .chain([(PermissionDecision::Always, "ask")])
    {
        let view = permission_view(decision, style, None, &agents);
        assert_eq!(view.style, style);
        assert_eq!(view.sub, "git status");
        assert!(!view.disabled && !view.dimmed && !view.blank);
    }
}
