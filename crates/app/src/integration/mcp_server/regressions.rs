use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn future_revision_layout_request_cannot_restore_an_old_configuration() {
    use std::{future::Future, task::Poll};
    let f = enabled().await;
    let disk = f.svc.disk.lock().await;
    let original = f.svc.files.load().unwrap();
    let next_revision = f.svc.live.lock().await.revision + 1;
    let mut request = Box::pin(f.svc.mcp(
        "deckstream_update_layout",
        json!({
            "layout":original.layout, "revision":next_revision
        }),
    ));
    std::future::poll_fn(|context| {
        assert!(request.as_mut().poll(context).is_pending());
        Poll::Ready(())
    })
    .await;
    let mut trusted = original.clone();
    trusted.config.brightness = 19;
    f.svc.files.save(&original, &trusted).unwrap();
    f.svc
        .live
        .lock()
        .await
        .replace(trusted.clone(), f.svc.now());
    drop(disk);
    request.await.unwrap();
    assert_eq!(f.svc.files.load().unwrap().config, trusted.config);
    assert_eq!(f.svc.live.lock().await.settings.config, trusted.config);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_layout_cannot_introduce_a_command_poll_but_can_preserve_a_reviewed_one() {
    let f = enabled().await;
    let session = connect(&f).await;
    let mut state = f.api("state", json!({})).await.json();
    state["config"]["commands"]["local-read"] = json!({"run":["cmd.exe","/c","echo approved"]});
    assert_eq!(f.api("save", state).await.code, 200);
    let original = f.svc.files.load().unwrap();
    let mut update = output(&tool(&f, &session, "deckstream_get_layout", json!({})).await);
    update["layout"]["pages"][0]["keys"]["31"] = json!({"tile":{"type":"cmd","id":"local-read"}});
    let blocked = tool(&f, &session, "deckstream_update_layout", update.clone()).await;
    assert_eq!(blocked["result"]["isError"], true);
    assert!(f.svc.files.load().unwrap() == original);
    update["config"] = serde_json::to_value(&original.config).unwrap();
    assert_eq!(f.api("save", update).await.code, 200);
    let mut reviewed = output(&tool(&f, &session, "deckstream_get_layout", json!({})).await);
    reviewed["layout"]["pages"][0]["name"] = json!("Reviewed command kept");
    output(&tool(&f, &session, "deckstream_update_layout", reviewed).await);
    assert_eq!(
        f.svc.files.load().unwrap().layout.pages[0].keys[&31].tile,
        Some(deckstream_core::model::Tile::Cmd {
            id: "local-read".into()
        })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_cannot_activate_a_disabled_command_tile_or_change_its_revision_on_rejection() {
    let f = enabled().await;
    let session = connect(&f).await;
    let mut state = f.api("state", json!({})).await.json();
    state["config"]["commands"]["inactive-read"] = json!({"run":["cmd.exe","/c","echo dormant"]});
    state["layout"]["pages"][0]["keys"]["31"] =
        json!({"v2":true,"tile":{"type":"cmd","id":"inactive-read"}});
    assert_eq!(f.api("save", state).await.code, 200);
    let original = f.svc.files.load().unwrap();
    let mut update = output(&tool(&f, &session, "deckstream_get_layout", json!({})).await);
    let revision = update["revision"].as_u64().unwrap();
    update["layout"]["pages"][0]["keys"]["31"]["v2"] = json!(false);
    let blocked = tool(&f, &session, "deckstream_update_layout", update.clone()).await;
    assert_eq!(blocked["result"]["isError"], true);
    assert_eq!(f.svc.live.lock().await.revision, revision);
    assert!(f.svc.files.load().unwrap() == original);
    update["layout"]["pages"][0]["keys"]["31"]["v2"] = json!(true);
    update["layout"]["pages"][0]["keys"]["30"] =
        json!({"v2":true,"tile":{"type":"cmd","id":"inactive-read"}});
    output(&tool(&f, &session, "deckstream_update_layout", update).await);
    assert_eq!(f.svc.live.lock().await.revision, revision + 1);
    let saved = f.svc.files.load().unwrap();
    assert!(saved.layout.pages[0].keys[&30].v2);
    assert!(saved.layout.pages[0].keys[&31].v2);
}
