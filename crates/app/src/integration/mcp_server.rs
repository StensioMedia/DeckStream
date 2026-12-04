use super::*;
mod regressions;

fn initialize() -> Value {
    json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-11-25","capabilities":{},
        "clientInfo":{"name":"DeckStream integration test","version":"1"}
    }})
}

async fn enabled() -> Fixture {
    let f = Fixture::new().await;
    let mut state = f.api("state", json!({})).await.json();
    state["config"]["mcp"]["enabled"] = json!(true);
    assert_eq!(f.api("save", state).await.code, 200);
    f
}

async fn send(f: &Fixture, session: &str, body: Value) -> Reply {
    let token = f.svc.secrets.mcp_token().unwrap();
    let session = if session.is_empty() {
        String::new()
    } else {
        format!("Mcp-Session-Id: {session}\r\n")
    };
    let reply = f.request(
        "POST",
        "/mcp",
        &format!("Authorization: Bearer {token}\r\nAccept: application/json, text/event-stream\r\nMCP-Protocol-Version: 2025-11-25\r\n{session}"),
        &body.to_string(),
    )
    .await;
    let mut reply = decode_chunks(reply);
    if reply
        .headers
        .to_ascii_lowercase()
        .contains("text/event-stream")
    {
        reply.body = reply
            .body
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .next_back()
            .unwrap_or_default()
            .trim()
            .to_owned();
    }
    reply
}

fn decode_chunks(mut reply: Reply) -> Reply {
    if !reply
        .headers
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        return reply;
    }
    let mut remaining = reply.body.as_bytes();
    let mut decoded = Vec::new();
    loop {
        let boundary = remaining
            .windows(2)
            .position(|pair| pair == b"\r\n")
            .unwrap();
        let size = std::str::from_utf8(&remaining[..boundary])
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        let size = usize::from_str_radix(size, 16).unwrap();
        if size == 0 {
            break;
        }
        remaining = &remaining[boundary + 2..];
        decoded.extend_from_slice(&remaining[..size]);
        remaining = &remaining[size + 2..];
    }
    reply.body = String::from_utf8(decoded).unwrap();
    reply
}

async fn connect(f: &Fixture) -> String {
    let reply = send(f, "", initialize()).await;
    assert_eq!(reply.code, 200, "{}", reply.body);
    assert_eq!(reply.json()["result"]["serverInfo"]["name"], "DeckStream");
    let session = reply
        .headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("mcp-session-id")
                .then(|| value.trim().to_owned())
        })
        .expect("MCP session header");
    let ready = send(
        f,
        &session,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    )
    .await;
    assert_eq!(ready.code, 202, "{}", ready.body);
    session
}

async fn tool(f: &Fixture, session: &str, name: &str, arguments: Value) -> Value {
    let reply = send(
        f,
        session,
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
        "params":{"name":name,"arguments":arguments}}),
    )
    .await;
    assert_eq!(reply.code, 200, "{}", reply.body);
    reply.json()
}

fn output(reply: &Value) -> Value {
    assert_ne!(reply["result"]["isError"], true, "{reply}");
    assert!(reply.get("error").is_none(), "{reply}");
    serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_requires_a_separate_token_and_rechecks_enabled_on_existing_sessions() {
    let f = Fixture::new().await;
    let token = f.svc.secrets.mcp_token().unwrap();
    assert_ne!(token, f.token);
    assert!(!f.cookie.contains(&token));
    for authorization in [
        String::new(),
        format!("Authorization: Bearer {}\r\n", f.token),
        format!("Authorization: Bearer {}\r\n", f.cookie),
    ] {
        assert_eq!(
            f.request("POST", "/mcp", &authorization, &initialize().to_string())
                .await
                .code,
            401
        );
    }
    assert_eq!(send(&f, "", initialize()).await.code, 404);
    let f = enabled().await;
    let session = connect(&f).await;
    assert_eq!(f.api("state", json!({})).await.code, 200);
    let mut state = f.api("state", json!({})).await.json();
    state["config"]["mcp"]["enabled"] = json!(false);
    assert_eq!(f.api("save", state).await.code, 200);
    let reply = send(
        &f,
        &session,
        json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}),
    )
    .await;
    assert_eq!(reply.code, 404);
}

async fn with_host(f: &Fixture, host: &str, origin: &str) -> u16 {
    let mut stream = TcpStream::connect(("127.0.0.1", f.svc.http.port()))
        .await
        .unwrap();
    let token = f.svc.secrets.mcp_token().unwrap();
    let body = initialize().to_string();
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).await.unwrap();
    reply.split_whitespace().nth(1).unwrap().parse().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_rejects_foreign_host_origin_and_ambiguous_authorization() {
    let f = enabled().await;
    let host = format!("127.0.0.1:{}", f.svc.http.port());
    assert_eq!(
        with_host(&f, "other.invalid:47600", "http://other.invalid:47600").await,
        403
    );
    assert_eq!(with_host(&f, &host, "http://other.invalid").await, 403);
    let token = f.svc.secrets.mcp_token().unwrap();
    let headers = format!("Authorization: Bearer {token}\r\nAuthorization: Bearer {token}\r\n");
    assert_eq!(f.request("POST", "/mcp", &headers, "{}").await.code, 401);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_lists_only_safe_tools() {
    let f = enabled().await;
    let session = connect(&f).await;
    let list = send(
        &f,
        &session,
        json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}),
    )
    .await
    .json();
    let mut names: Vec<_> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "deckstream_get_layout",
            "deckstream_set_brightness",
            "deckstream_show_page",
            "deckstream_status",
            "deckstream_update_layout"
        ]
    );
    for name in [
        "command",
        "permission",
        "press",
        "secret_set",
        "deckstream_approve",
        "unknown",
    ] {
        let reply = tool(&f, &session, name, json!({})).await;
        assert!(reply.get("error").is_some(), "{reply}");
    }
    let unknown = send(
        &f,
        &session,
        json!({
            "jsonrpc":"2.0","id":4,"method":"permission","params":{"decision":"allow"}
        }),
    )
    .await;
    assert_eq!(unknown.code, 200);
    assert_eq!(unknown.json()["error"]["code"], -32601);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_status_omits_credentials_and_executable_configuration() {
    let f = enabled().await;
    f.svc
        .secrets
        .user_set("private-test", "credential-value-only-in-store")
        .unwrap();
    let session = connect(&f).await;
    let reply = tool(&f, &session, "deckstream_status", json!({})).await;
    let status = output(&reply);
    assert!(status.get("config").is_none());
    assert!(status.get("layout").is_none());
    let wire = reply.to_string();
    for secret in [
        f.svc.secrets.mcp_token().unwrap(),
        f.token.clone(),
        f.cookie.clone(),
        "credential-value-only-in-store".into(),
    ] {
        assert!(!wire.contains(&secret));
    }
    assert_eq!(
        f.api("secrets", json!({})).await.json()["names"],
        json!(["private-test"])
    );
    for name in ["mcp-token", "MCP-TOKEN", "hook-token"] {
        assert_eq!(
            f.api("secret_set", json!({"name":name,"value":"replacement"}))
                .await
                .code,
            400
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_layout_updates_validate_revision_and_keep_backup_and_configuration() {
    let f = enabled().await;
    let session = connect(&f).await;
    let original = f.svc.files.load().unwrap();
    let mut update = output(&tool(&f, &session, "deckstream_get_layout", json!({})).await);
    let revision = update["revision"].as_u64().unwrap();
    update["layout"]["pages"][0]["name"] = json!("MCP-testhem");
    output(&tool(&f, &session, "deckstream_update_layout", update.clone()).await);
    let saved = f.svc.files.load().unwrap();
    assert_eq!(saved.layout.pages[0].name, "MCP-testhem");
    assert_eq!(saved.config, original.config);
    assert!(f.svc.files.previous().unwrap() == original);
    assert_eq!(f.svc.live.lock().await.revision, revision + 1);
    assert_eq!(
        tool(&f, &session, "deckstream_update_layout", update.clone()).await["result"]["isError"],
        true
    );
    update["revision"] = json!(revision + 1);
    update["config"] = json!({"commands":{"injected":{"run":["cmd.exe"]}}});
    assert_eq!(
        tool(&f, &session, "deckstream_update_layout", update.clone()).await["result"]["isError"],
        true
    );
    update.as_object_mut().unwrap().remove("config");
    update["layout"]["home"] = json!("nonexistent");
    assert_eq!(
        tool(&f, &session, "deckstream_update_layout", update).await["result"]["isError"],
        true
    );
    assert!(f.svc.files.load().unwrap() == saved);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_page_and_brightness_change_runtime_only_with_valid_arguments() {
    let f = enabled().await;
    let session = connect(&f).await;
    let original = f.svc.files.load().unwrap();
    for percent in [0, 100, 43] {
        let reply = tool(
            &f,
            &session,
            "deckstream_set_brightness",
            json!({"percent":percent}),
        )
        .await;
        assert_eq!(output(&reply)["brightness"], percent);
        assert_eq!(f.svc.live.lock().await.brightness, percent);
    }
    for percent in [json!(-1), json!(101), json!(2.5), json!("50"), Value::Null] {
        assert_eq!(
            tool(
                &f,
                &session,
                "deckstream_set_brightness",
                json!({"percent":percent})
            )
            .await["result"]["isError"],
            true
        );
    }
    output(&tool(&f, &session, "deckstream_show_page", json!({"id":"claude"})).await);
    assert_eq!(f.svc.live.lock().await.navigation.current(), "claude");
    assert_eq!(
        tool(&f, &session, "deckstream_show_page", json!({"id":"absent"})).await["result"]["isError"],
        true
    );
    assert!(f.svc.files.load().unwrap() == original);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn official_sdk_client_initializes_lists_and_calls_the_live_http_server() {
    use rmcp::{
        ServiceExt,
        model::CallToolRequestParams,
        transport::{
            StreamableHttpClientTransport,
            streamable_http_client::StreamableHttpClientTransportConfig,
        },
    };
    let f = enabled().await;
    let config = StreamableHttpClientTransportConfig::with_uri(format!(
        "http://127.0.0.1:{}/mcp",
        f.svc.http.port()
    ))
    .auth_header(f.svc.secrets.mcp_token().unwrap());
    let client = tokio::time::timeout(
        Duration::from_secs(10),
        ().serve(StreamableHttpClientTransport::from_config(config)),
    )
    .await
    .unwrap()
    .unwrap();
    let tools = client.peer().list_tools(None).await.unwrap();
    assert_eq!(tools.tools.len(), 5);
    let reply = client
        .peer()
        .call_tool(CallToolRequestParams::new("deckstream_status"))
        .await
        .unwrap();
    let wire = serde_json::to_value(reply).unwrap();
    assert_eq!(output(&json!({"result":wire}))["page"], "hem");
    client.cancel().await.unwrap();
}
