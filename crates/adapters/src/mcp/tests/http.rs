use super::*;
#[path = "http_clear.rs"]
mod clear;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

struct Fixture {
    definition: McpServerConfig,
    requests: Arc<Mutex<Vec<Value>>>,
    worker: tokio::task::JoinHandle<()>,
}

impl Fixture {
    async fn new() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = requests.clone();
        let worker = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let log = log.clone();
                tokio::spawn(async move { respond(socket, log).await });
            }
        });
        Self {
            definition: McpServerConfig {
                timeout_s: 3,
                transport: McpTransport::Http {
                    url,
                    secret: Some("credential".into()),
                },
            },
            requests,
            worker,
        }
    }

    async fn count(&self, method: &str) -> usize {
        self.requests
            .lock()
            .await
            .iter()
            .filter(|v| v["method"] == method)
            .count()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.worker.abort()
    }
}

async fn incoming(socket: &mut TcpStream) -> (String, Value) {
    let mut buffer = Vec::new();
    let end = loop {
        let mut block = [0; 1024];
        let count = socket.read(&mut block).await.unwrap();
        assert!(count > 0);
        buffer.extend_from_slice(&block[..count]);
        if let Some(end) = buffer.windows(4).position(|s| s == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let headers = String::from_utf8_lossy(&buffer[..end]).to_string();
    let length: usize = headers
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse().unwrap())
        })
        .unwrap_or(0);
    while buffer.len() < end + length {
        let mut block = [0; 1024];
        let count = socket.read(&mut block).await.unwrap();
        assert!(count > 0);
        buffer.extend_from_slice(&block[..count]);
    }
    let body = serde_json::from_slice(&buffer[end..end + length]).unwrap_or(Value::Null);
    (headers, body)
}

async fn respond(mut socket: TcpStream, log: Arc<Mutex<Vec<Value>>>) {
    let (headers, request) = incoming(&mut socket).await;
    let mut status = "200 OK";
    let result = match request["method"].as_str() {
        Some("initialize") => json!({
            "protocolVersion":request["params"]["protocolVersion"],
            "capabilities":{"tools":{}}, "serverInfo":{"name":"fixture","version":"1"}
        }),
        Some("tools/list") => tools_page(&request),
        Some("tools/call") => {
            match request["params"]["name"].as_str() {
                Some("expired") => status = "404 Not Found",
                Some("redirect") => status = "307 Temporary Redirect",
                Some("hang") => {
                    log.lock().await.push(request);
                    let mut byte = [0];
                    let _ = socket.read(&mut byte).await;
                    return;
                }
                _ => {}
            }
            json!({"content":[],"structuredContent":request["params"]["arguments"]})
        }
        _ => {
            status = "202 Accepted";
            json!({})
        }
    };
    if headers.starts_with("GET ") {
        status = "405 Method Not Allowed"
    }
    if request.is_object() {
        assert!(
            headers
                .to_ascii_lowercase()
                .contains("authorization: bearer test-")
        );
        log.lock().await.push(request.clone());
    }
    let body = if request.get("id").is_some() && status == "200 OK" {
        json!({"jsonrpc":"2.0","id":request["id"],"result":result}).to_string()
    } else {
        String::new()
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nMcp-Session-Id: fixture-session\r\nLocation: /replayed\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = socket.write_all(response.as_bytes()).await;
}

fn tools_page(request: &Value) -> Value {
    let second = request["params"]["cursor"] == "page-two";
    let mut list = json!({"tools":[{
        "name":if second {"second"} else {"echo"}, "inputSchema":{"type":"object"}
    }]});
    if !second {
        list["nextCursor"] = json!("page-two")
    }
    list
}

#[tokio::test]
async fn http_pagination_reuse_and_credential_refresh() {
    let fixture = Fixture::new().await;
    let clients = McpClients::default();
    let mut secrets = BTreeMap::from([("credential".into(), "test-one".into())]);
    let tools = clients
        .tools("http", &fixture.definition, &secrets)
        .await
        .unwrap();
    assert_eq!(tools["tools"].as_array().unwrap().len(), 2);
    assert_eq!(fixture.count("tools/list").await, 2);
    let arguments = Map::from_iter([("answer".into(), json!(42))]);
    let reply = clients
        .call("http", &fixture.definition, &secrets, "echo", &arguments)
        .await
        .unwrap();
    assert_eq!(reply["structuredContent"]["answer"], 42);
    assert_eq!(fixture.count("initialize").await, 1);
    secrets.insert("credential".into(), "test-two".into());
    clients
        .tools("http", &fixture.definition, &secrets)
        .await
        .unwrap();
    assert_eq!(fixture.count("initialize").await, 2);
    clients.clear().await;
}

#[tokio::test]
async fn expired_session_and_timeout_do_not_replay_tools() {
    let fixture = Fixture::new().await;
    let clients = McpClients::default();
    let secrets = BTreeMap::from([("credential".into(), "test-one".into())]);
    clients
        .tools("http", &fixture.definition, &secrets)
        .await
        .unwrap();
    assert!(
        clients
            .call(
                "http",
                &fixture.definition,
                &secrets,
                "expired",
                &Map::new()
            )
            .await
            .is_err()
    );
    assert_eq!(fixture.count("tools/call").await, 1);
    assert!(
        clients
            .call(
                "http",
                &fixture.definition,
                &secrets,
                "redirect",
                &Map::new()
            )
            .await
            .is_err()
    );
    assert_eq!(fixture.count("tools/call").await, 2);
    let error = clients
        .call("http", &fixture.definition, &secrets, "hang", &Map::new())
        .await
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert_eq!(fixture.count("tools/call").await, 3);
    clients.clear().await;
}
