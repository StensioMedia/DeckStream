use super::*;
use tokio::time::timeout;

fn settings(quick: &TcpListener, stalled: &TcpListener) -> files::Settings {
    let http = |server: &str, expect| {
        let mut button = json!({"tile":{"type":"http","server":server,"expect":expect}});
        if server == "quick" {
            // Testa statusfärg och oberoende uppdateringar, inte curl-startens latens.
            // Gränsen ligger över HTTP-anropets deadline på tio sekunder.
            button["tile"]["warn_ms"] = json!(60_000);
        }
        button
    };
    let layout = json!({"home":"home","pages":[
        {"id":"home","name":"Hem","keys":{
            "0":{"action":{"type":"page","id":"servers"}}
        }},
        {"id":"servers","name":"Servrar","keys":{
            "0":http("quick", 200), "1":http("quick", 503), "2":http("stalled", 200),
            "3":{"tile":{"type":"alarm"},"action":{"type":"mute","minutes":1}},
            "4":{"action":{"type":"brightness","delta":1}}
        }}
    ]});
    let endpoint = |socket: &TcpListener| json!({"ssh_alias":"unused", "url":format!("http://{}", socket.local_addr().unwrap())});
    serde_json::from_value(json!({"layout":layout,"config":{
        "servers":{"quick":endpoint(quick),"stalled":endpoint(stalled)}
    }}))
    .unwrap()
}

fn tap(f: &Fixture, key: u8) {
    for down in [true, false] {
        f.events.send(DeckEvent::Key { key, down }).unwrap();
    }
}

async fn wait_for_state(f: &Fixture, limit: Duration, ready: impl Fn(&Value) -> bool) -> Value {
    timeout(limit, async {
        loop {
            let reply = f.api("state", json!({})).await;
            assert_eq!(reply.code, 200);
            let state = reply.json();
            if ready(&state) {
                return state;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("Förväntat tillstånd uteblev")
}

async fn wait_for_border(f: &mut Fixture, key: usize, rgb: [u8; 3]) {
    let mut seen = std::collections::BTreeSet::new();
    let ready = timeout(Duration::from_secs(5), async {
        loop {
            let png = Arc::clone(&f.frames.borrow_and_update().keys[key]);
            if !png.is_empty() {
                let img = image::load_from_memory(&png).unwrap().to_rgb8();
                assert_eq!(img.dimensions(), (96, 96));
                let pixel = img.get_pixel(48, 0).0;
                seen.insert(pixel);
                if pixel == rgb {
                    return;
                }
            }
            f.frames.changed().await.unwrap();
        }
    })
    .await;
    if ready.is_err() {
        let live = f.svc.live.lock().await;
        let views = live
            .views(live.navigation.current(), &live.settings, f.svc.now())
            .unwrap();
        panic!(
            "Förväntad knappbild uteblev: key={key}, expected={rgb:?}, seen={seen:?}, view={:?}, tiles={:?}",
            views[key], live.tiles
        );
    }
}

async fn assert_alarm(f: &Fixture, expected_sub: &str, muted: bool) {
    let live = f.svc.live.lock().await;
    for (phase, blink) in [(0, !muted), (600, false)] {
        let view = &live.views("servers", &live.settings, phase).unwrap()[3];
        assert_eq!(view.style, "err");
        assert_eq!(view.sub, expected_sub);
        assert_eq!(view.blink, blink);
    }
}

async fn received_request(listener: TcpListener) -> TcpStream {
    timeout(Duration::from_secs(5), async {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut input = [0; 2048];
        assert!(stream.read(&mut input).await.unwrap() > 0);
        stream
    })
    .await
    .expect("Servern fick ingen HTTP-förfrågan")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stalled_http_does_not_block_navigation_or_other_tiles_and_mute_preserves_errors() {
    let quick = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let stalled = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let mut f = Fixture::with_server_settings(Some(settings(&quick, &stalled))).await;
    let serve = tokio::spawn(async move {
        received_request(quick)
            .await
            .write_all(
                b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await
            .unwrap();
    });
    let _no_reply = received_request(stalled).await;
    let start = Instant::now();
    tap(&f, 0);
    wait_for_state(&f, Duration::from_secs(2), |s| s["page"] == "servers").await;
    let navigated = start.elapsed();
    tap(&f, 4);
    let state = wait_for_state(&f, Duration::from_secs(3), |s| {
        s["brightness"] == 71 && s["poll_errors"].as_array().unwrap().len() == 1
    })
    .await;
    let error = &state["poll_errors"][0];
    assert_eq!(error["tile"]["server"], "quick");
    assert!(error["message"].as_str().unwrap().starts_with("503"));
    wait_for_border(&mut f, 0, [0x7f, 0x1d, 0x1d]).await;
    wait_for_border(&mut f, 1, [0x1f, 0x6b, 0x40]).await;
    assert_alarm(&f, "1 fel", false).await;
    tap(&f, 3);
    wait_for_state(&f, Duration::from_secs(2), |s| {
        s["log"]
            .as_array()
            .unwrap()
            .iter()
            .any(|line| line.as_str().unwrap().contains(" | mute | ok"))
    })
    .await;
    assert_alarm(&f, "1 fel · tyst", true).await;
    let state = wait_for_state(&f, Duration::from_secs(15), |s| {
        s["poll_errors"].as_array().unwrap().len() == 2
    })
    .await;
    assert!(
        state["poll_errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["tile"]["server"] == "stalled")
    );
    wait_for_border(&mut f, 2, [0x7f, 0x1d, 0x1d]).await;
    wait_for_border(&mut f, 3, [0x7f, 0x1d, 0x1d]).await;
    assert_alarm(&f, "2 fel · tyst", true).await;
    serve.await.unwrap();
    println!(
        "Virtuell deck: sidbytet observerades efter {navigated:?} medan HTTP-svaret dröjde. Två fel behöll sina röda bilder efter tystning."
    );
}
