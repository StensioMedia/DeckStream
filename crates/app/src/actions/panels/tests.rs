use super::*;
use std::sync::Mutex;

#[derive(Default)]
struct Panes {
    sent: Mutex<Vec<(PaneTarget, String)>>,
    unavailable: bool,
}

impl PaneSender for Panes {
    async fn send(
        &self,
        _: &PsmuxConfig,
        target: &PaneTarget,
        command: PaneCommand<'_>,
    ) -> io::Result<()> {
        if self.unavailable {
            return Err(io::Error::other("Panelen är stängd"));
        }
        let value = match command {
            PaneCommand::Text(v) | PaneCommand::Key(v) => v,
            PaneCommand::Focus => "focus",
        };
        self.sent
            .lock()
            .unwrap()
            .push((target.clone(), value.into()));
        Ok(())
    }
}

fn target(server: &str) -> PaneTarget {
    PaneTarget {
        id: "%1".into(),
        session: Some(server.into()),
    }
}

#[tokio::test]
async fn text_and_enter_stay_in_selected_server_when_pane_ids_collide() {
    let panes = Panes::default();
    let cfg = PsmuxConfig::default();
    send(&panes, &cfg, &target("alpha"), Some("/compact"), None, true)
        .await
        .unwrap();
    send(&panes, &cfg, &target("beta"), None, Some("Esc"), false)
        .await
        .unwrap();
    assert_eq!(
        *panes.sent.lock().unwrap(),
        [
            (target("alpha"), "/compact".into()),
            (target("alpha"), "Enter".into()),
            (target("beta"), "Esc".into()),
        ]
    );
}

#[tokio::test]
async fn unavailable_selected_pane_never_types_into_another_window() {
    let panes = Panes {
        unavailable: true,
        ..Default::default()
    };
    let cfg = PsmuxConfig::default();
    assert!(
        send(&panes, &cfg, &target("busy"), Some("hej"), None, true)
            .await
            .is_err()
    );
}
