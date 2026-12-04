use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hardware_page_change_wakes_an_idle_display_without_waiting_for_its_timer() {
    let layout = serde_json::from_value(json!({"home":"hem","pages":[
        {"id":"hem","name":"Hem","keys":{"0":{"action":{"type":"page","id":"andra"}}}},
        {"id":"andra","name":"Andra","keys":{"0":{"style":"ok","action":{"type":"back"}}}}
    ]}))
    .unwrap();
    let mut f = Fixture::with_server_settings(Some(files::Settings {
        layout,
        config: Default::default(),
    }))
    .await;
    tokio::time::timeout(Duration::from_secs(3), f.frames.changed())
        .await
        .unwrap()
        .unwrap();
    let before = f.frames.borrow_and_update().keys[0].clone();
    tokio::time::sleep(Duration::from_millis(25)).await;
    f.events
        .send(DeckEvent::Key { key: 0, down: true })
        .unwrap();
    tokio::time::timeout(Duration::from_millis(150), f.frames.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(f.svc.live.lock().await.navigation.current(), "andra");
    assert_ne!(before, f.frames.borrow_and_update().keys[0]);
}
