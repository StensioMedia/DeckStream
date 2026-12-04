use super::*;

async fn calls(fixture: &Fixture, expected: usize) {
    while fixture.count("tools/call").await < expected {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn call(
    clients: Arc<McpClients>,
    definition: McpServerConfig,
    secrets: BTreeMap<String, String>,
    tool: &'static str,
) -> tokio::task::JoinHandle<io::Result<Value>> {
    tokio::spawn(async move {
        clients
            .call("http", &definition, &secrets, tool, &Map::new())
            .await
    })
}

#[tokio::test]
async fn clearing_during_an_active_call_preserves_the_server_gate() {
    let fixture = Fixture::new().await;
    let clients = Arc::new(McpClients::default());
    let secrets = BTreeMap::from([("credential".into(), "test-one".into())]);
    clients
        .tools("http", &fixture.definition, &secrets)
        .await
        .unwrap();
    let first = call(
        clients.clone(),
        fixture.definition.clone(),
        secrets.clone(),
        "hang",
    );
    tokio::time::timeout(Duration::from_secs(1), calls(&fixture, 1))
        .await
        .unwrap();
    let reset_clients = clients.clone();
    let reset = tokio::spawn(async move { reset_clients.clear().await });
    // Let clear reach the occupied server slot before dispatching another call.
    tokio::task::yield_now().await;
    assert!(!reset.is_finished());
    let mut second_definition = fixture.definition.clone();
    second_definition.timeout_s = 10;
    let second = call(clients.clone(), second_definition, secrets, "echo");
    let overlapped = tokio::time::timeout(Duration::from_secs(1), calls(&fixture, 2))
        .await
        .is_ok();
    assert_eq!(
        first.await.unwrap().unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    second.await.unwrap().unwrap();
    reset.await.unwrap();
    clients.clear().await;
    assert!(
        !overlapped,
        "Det andra anropet nådde servern medan clear väntade på det första"
    );
    assert_eq!(fixture.count("tools/call").await, 2);
}

#[tokio::test]
async fn credential_removal_during_an_active_call_preserves_the_server_gate() {
    let fixture = Fixture::new().await;
    let clients = Arc::new(McpClients::default());
    let secrets = BTreeMap::from([("credential".into(), "test-one".into())]);
    clients
        .tools("http", &fixture.definition, &secrets)
        .await
        .unwrap();
    let first = call(
        clients.clone(),
        fixture.definition.clone(),
        secrets.clone(),
        "hang",
    );
    tokio::time::timeout(Duration::from_secs(1), calls(&fixture, 1))
        .await
        .unwrap();
    let missing_clients = clients.clone();
    let mut definition = fixture.definition.clone();
    definition.timeout_s = 10;
    let missing_definition = definition.clone();
    let missing = tokio::spawn(async move {
        missing_clients
            .tools("http", &missing_definition, &BTreeMap::new())
            .await
    });
    tokio::task::yield_now().await;
    let second = call(clients.clone(), definition, secrets, "echo");
    let overlapped = tokio::time::timeout(Duration::from_secs(1), calls(&fixture, 2))
        .await
        .is_ok();
    assert_eq!(
        first.await.unwrap().unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    assert!(
        missing
            .await
            .unwrap()
            .unwrap_err()
            .to_string()
            .contains("hemlighet saknas")
    );
    second.await.unwrap().unwrap();
    clients.clear().await;
    assert!(
        !overlapped,
        "Credential-felet ersatte låset under ett pågående anrop"
    );
    assert_eq!(fixture.count("tools/call").await, 2);
}

#[tokio::test]
async fn clearing_a_busy_server_does_not_delay_revoking_another_idle_server() {
    let fixture = Fixture::new().await;
    let clients = Arc::new(McpClients::default());
    let secrets = BTreeMap::from([("credential".into(), "test-one".into())]);
    for id in ["busy", "idle"] {
        clients
            .tools(id, &fixture.definition, &secrets)
            .await
            .unwrap();
    }
    let busy = clients.slot("busy").await;
    let idle = clients.slot("idle").await;
    let held = busy.lock().await;
    let reset_clients = clients.clone();
    let reset = tokio::spawn(async move { reset_clients.clear().await });
    let independently_cleared = tokio::time::timeout(Duration::from_secs(1), async {
        while idle.lock().await.is_some() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .is_ok();
    drop(held);
    reset.await.unwrap();
    clients.clear().await;
    assert!(
        independently_cleared,
        "En upptagen server fördröjde en annan servers återställning"
    );
}
