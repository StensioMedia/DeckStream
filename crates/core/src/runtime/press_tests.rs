use super::*;
use crate::model::{Action, Button, Config, Confirm, Layout, Page};

fn engine() -> PressEngine {
    PressEngine::new(1500, 3000, 600_000, 0)
}
fn home(confirm: Confirm) -> Button {
    Button {
        action: Some(Action::Home),
        confirm,
        ..Default::default()
    }
}

fn pane() -> Action {
    Action::Pane {
        text: None,
        key: Some("Esc".into()),
        enter: false,
    }
}

#[test]
fn a_blocked_hold_cannot_arm_a_later_confirm_press() {
    let cfg = Config::default();
    let mut keys = engine();
    let button = Button {
        action: Some(pane()),
        ..home(Confirm::Hold2)
    };
    assert!(keys.down(1, Some(&button), &cfg, false, 0).is_none());
    keys.tick(1500);
    assert_eq!(keys.gesture(1, 1500), Gesture::Idle);
    assert!(keys.up(1, 1550).is_none());
    assert!(keys.down(1, Some(&button), &cfg, true, 1600).is_none());
    assert_eq!(keys.gesture(1, 1600), Gesture::Holding(0));
    keys.up(1, 3100);
    assert_eq!(keys.gesture(1, 3100), Gesture::AwaitingSecond);
    assert!(keys.down(1, Some(&button), &cfg, false, 3200).is_none());
    assert_eq!(keys.gesture(1, 3200), Gesture::Idle);
}

#[test]
fn mixed_button_keeps_original_timing_for_the_available_action() {
    let cfg = Config::default();
    for (tap, hold, short, long) in [
        (Action::Home, pane(), Some(Action::Home), None),
        (pane(), Action::Back, None, Some(Action::Back)),
    ] {
        let mut keys = engine();
        let button = Button {
            action: Some(tap),
            hold_action: Some(hold),
            ..Button::default()
        };
        assert!(keys.down(1, Some(&button), &cfg, false, 0).is_none());
        assert_eq!(keys.up(1, 1499).map(|t| t.action), short);
        assert!(keys.down(1, Some(&button), &cfg, false, 2000).is_none());
        assert_eq!(keys.up(1, 3500).map(|t| t.action), long);
    }
}

#[test]
fn down_is_immediate_and_hardware_repeats_do_not_trigger_twice() {
    let mut keys = engine();
    let button = home(Confirm::None);
    let cfg = Config::default();
    let press = keys.down(31, Some(&button), &cfg, true, 7).unwrap();
    assert_eq!(
        press,
        Trigger {
            key: 31,
            action: Action::Home
        }
    );
    assert!(keys.down(31, Some(&button), &cfg, true, 8).is_none());
    assert!(keys.up(31, 10).is_none());
    assert!(keys.up(35, 10).is_none());
    assert!(keys.down(255, Some(&button), &cfg, true, 20).is_none());
}

#[test]
fn tap_and_alternate_hold_each_run_only_once() {
    let mut keys = engine();
    let button = Button {
        hold_action: Some(Action::Back),
        ..home(Confirm::None)
    };
    let cfg = Config::default();
    assert!(keys.down(1, Some(&button), &cfg, true, 0).is_none());
    assert_eq!(keys.gesture(1, 750), Gesture::Holding(50));
    assert_eq!(keys.up(1, 1499).unwrap().action, Action::Home);
    keys.down(1, Some(&button), &cfg, true, 2000);
    assert!(keys.tick(3499).is_empty());
    assert_eq!(
        keys.tick(3500),
        vec![Trigger {
            key: 1,
            action: Action::Back
        }]
    );
    assert!(keys.tick(3600).is_empty());
    assert!(keys.up(1, 3700).is_none());
}

#[test]
fn hold_requires_threshold_and_release_handles_late_timer() {
    let cfg = Config::default();
    let mut keys = engine();
    let button = home(Confirm::Hold);
    keys.down(0, Some(&button), &cfg, true, 0);
    assert!(keys.up(0, 1499).is_none());
    keys.down(0, Some(&button), &cfg, true, 2000);
    assert_eq!(keys.up(0, 3500).unwrap().action, Action::Home);
    assert!(keys.tick(3550).is_empty());
}

#[test]
fn second_press_requires_release_and_respects_exact_deadline() {
    let cfg = Config::default();
    let button = home(Confirm::Hold2);
    let mut keys = engine();
    keys.down(1, Some(&button), &cfg, true, 0);
    assert!(keys.tick(1500).is_empty());
    assert_eq!(keys.gesture(1, 1500), Gesture::AwaitingSecond);
    assert!(keys.down(1, Some(&button), &cfg, true, 2000).is_none());
    assert!(keys.up(1, 2200).is_none());
    assert_eq!(
        keys.down(1, Some(&button), &cfg, true, 4500)
            .unwrap()
            .action,
        Action::Home
    );
    assert!(keys.up(1, 4501).is_none());
    keys.down(1, Some(&button), &cfg, true, 5000);
    keys.up(1, 6500);
    assert!(keys.down(1, Some(&button), &cfg, true, 9501).is_none());
    assert_eq!(keys.gesture(1, 9501), Gesture::Holding(0));
}

#[test]
fn another_key_page_change_and_expiry_cancel_second_press() {
    let mut keys = engine();
    let cfg = Config::default();
    let button = home(Confirm::Hold2);
    keys.down(0, Some(&button), &cfg, true, 0);
    keys.up(0, 1500);
    keys.down(1, None, &cfg, true, 1600);
    assert_eq!(keys.gesture(0, 1700), Gesture::Idle);
    keys.down(0, Some(&button), &cfg, true, 2000);
    keys.cancel_gestures();
    assert!(keys.up(0, 4000).is_none());
    keys.down(0, Some(&button), &cfg, true, 5000);
    keys.up(0, 14000);
    assert_eq!(keys.gesture(0, 14000), Gesture::Idle);
}

#[test]
fn wake_consumes_entire_first_press_and_incoming_question_restores_light() {
    let cfg = Config::default();
    let mut keys = engine();
    let button = home(Confirm::None);
    assert!(keys.tick(600_000).is_empty());
    assert!(keys.dimmed());
    assert!(keys.down(0, Some(&button), &cfg, true, 600_001).is_none());
    assert!(!keys.dimmed());
    assert!(keys.up(0, 602_000).is_none());
    assert!(keys.down(0, Some(&button), &cfg, true, 603_000).is_some());
    keys.up(0, 603_010);
    keys.tick(1_300_000);
    keys.wake(1_300_001);
    assert!(keys.down(0, Some(&button), &cfg, true, 1_300_002).is_some());
}

#[test]
fn home_back_and_reload_preserve_only_valid_pages() {
    let mut layout = Layout {
        home: "hem".into(),
        pages: ["hem", "a", "b"]
            .map(|id| Page {
                id: id.into(),
                name: id.into(),
                keys: Default::default(),
            })
            .to_vec(),
    };
    let mut nav = Navigation::new(&layout);
    assert!(!nav.open("saknas", &layout));
    assert!(nav.open("a", &layout));
    assert!(nav.open("b", &layout));
    nav.back(&layout);
    assert_eq!(nav.current(), "a");
    layout.pages.retain(|p| p.id != "a");
    nav.reconcile(&layout);
    assert_eq!(nav.current(), "hem");
    nav.back(&layout);
    assert_eq!(nav.current(), "hem");
}
