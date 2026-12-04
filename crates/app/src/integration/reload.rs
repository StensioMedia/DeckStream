use super::*;
use deckstream_core::{model::Action, runtime::Trigger};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reload_button_shows_success_and_failure_then_restores_its_style() {
    let f = Fixture::new().await;
    let revision = f.svc.live.lock().await.revision;
    for valid in [true, false] {
        if !valid {
            std::fs::write(f.svc.files.root.join("layout.json"), b"invalid json").unwrap();
        }
        let job = f.svc.live.lock().await.bind(Trigger {
            key: 9,
            action: Action::Open {
                target: "deckstream:reload".into(),
            },
        });
        f.svc.execute(job).await;
        let live = f.svc.live.lock().await;
        assert_eq!(live.revision, revision);
        let (until, succeeded) = live.reload_feedback.expect("Resultat saknas");
        assert_eq!(succeeded, valid);
        let active = live.views("system", &live.settings, until - 1).unwrap();
        assert_eq!(active[9].style, if valid { "ok" } else { "err" });
        assert_eq!(active[9].sub, if valid { "Omladdad" } else { "Läsfel" });
        let expired = live.views("system", &live.settings, until).unwrap();
        assert_eq!(expired[9].style, "sys");
        assert_eq!(expired[9].sub, "");
        assert_eq!(expired[8].style, "sys");
    }
}
