use super::*;
use deckstream_core::{model::Config, runtime::Gesture};

async fn fixture(button: Value) -> Fixture {
    let layout = serde_json::from_value(json!({"home":"hem","pages":[
        {"id":"hem","name":"Hem","keys":{}},
        {"id":"prov","name":"Prov","keys":{"0":button}}
    ]}))
    .unwrap();
    let f = Fixture::with_server_settings(Some(files::Settings {
        layout,
        config: Config {
            hold_ms: 100,
            double_window_ms: 1500,
            ..Default::default()
        },
    }))
    .await;
    assert_eq!(f.api("page", json!({"id":"prov"})).await.code, 200);
    f
}

async fn edge(f: &Fixture, down: bool) {
    assert_eq!(
        f.api(
            "press",
            json!({"key":0,"edge":if down {"down"} else {"up"},"page":"prov"}),
        )
        .await
        .code,
        200
    );
}

async fn brightness(f: &Fixture, expected: u8) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while f.svc.live.lock().await.brightness != expected {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Hållåtgärden kördes inte medan testknappen var nedtryckt");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn web_hold_and_hold_action_fire_once_before_release() {
    for button in [
        json!({"confirm":"hold","action":{"type":"brightness","delta":5}}),
        json!({"action":{"type":"brightness","delta":1},
            "hold_action":{"type":"brightness","delta":5}}),
    ] {
        let f = fixture(button).await;
        edge(&f, true).await;
        brightness(&f, 75).await;
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(f.svc.live.lock().await.brightness, 75);
        edge(&f, false).await;
        assert_eq!(f.svc.live.lock().await.brightness, 75);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn web_hold2_arms_before_release_and_requires_a_second_press() {
    let f = fixture(json!({"confirm":"hold2", "action":{"type":"brightness","delta":5}})).await;
    edge(&f, true).await;
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let l = f.svc.live.lock().await;
            if l.web_press.gesture(0, f.svc.now()) == Gesture::AwaitingSecond {
                break;
            }
            drop(l);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Håll+2 armerades inte medan testknappen var nedtryckt");
    assert_eq!(f.svc.live.lock().await.brightness, 70);
    edge(&f, false).await;
    assert_eq!(f.svc.live.lock().await.brightness, 70);
    edge(&f, true).await;
    brightness(&f, 75).await;
    edge(&f, false).await;
    assert_eq!(f.svc.live.lock().await.brightness, 75);
}
