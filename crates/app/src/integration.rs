use super::*;
mod hook_bridge;
mod mcp_server;
mod reload;
mod render_wakeup;
mod review;
mod server_poll;
mod web_holds;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

struct Fixture {
    svc: service::Service,
    frames: signal::Receiver<DeckFrame>,
    events: mpsc::UnboundedSender<DeckEvent>,
    cookie: String,
    token: String,
    _watch: notify::RecommendedWatcher,
    _server: tokio::task::JoinHandle<()>,
    _logs: tracing_appender::non_blocking::WorkerGuard,
}
struct Reply {
    code: u16,
    headers: String,
    body: String,
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn windows_setup_requires_editor_auth_and_refuses_a_virtual_deck() {
    let f = Fixture::new().await;
    for op in ["setup_autostart", "setup_brain_ssh"] {
        let reply = f
            .request("POST", &format!("/api/{op}"), "X-DeckStream: 1\r\n", "{}")
            .await;
        assert_eq!(reply.code, 403);
        let reply = f.api(op, json!({"data_dir":"ignoreras"})).await;
        assert_eq!(reply.code, 400);
        assert!(reply.body.contains("vanliga Windows-instansen"));
        assert!(f.svc.audit.tail().iter().any(|line| line.contains(op)));
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removing_hooks_requires_an_authenticated_editor_and_a_windows_instance() {
    let f = Fixture::new().await;
    assert_eq!(
        f.request("POST", "/api/uninstall_hooks", "X-DeckStream: 1\r\n", "{}")
            .await
            .code,
        403
    );
    let response = f.api("uninstall_hooks", json!({})).await;
    assert_eq!(response.code, 400);
    assert!(response.body.contains("vanliga Windows-instansen"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn editor_login_links_are_single_use_even_under_concurrent_exchange() {
    let f = Fixture::new().await;
    let url = || {
        let link = f.svc.http.url().unwrap();
        format!("/ui{}", link.split_once("/ui").unwrap().1)
    };
    let stale = url();
    let fresh = url();
    assert_eq!(f.request("GET", &stale, "", "").await.code, 401);
    let (a, b) = tokio::join!(
        f.request("GET", &fresh, "", ""),
        f.request("GET", &fresh, "", "")
    );
    let mut codes = [a.code, b.code];
    codes.sort();
    assert_eq!(codes, [303, 401]);
    let cookie = format!("Cookie: {}\r\n", f.cookie);
    assert_eq!(f.request("GET", &fresh, &cookie, "").await.code, 401);
    assert_eq!(f.request("GET", "/ui", &cookie, "").await.code, 200);
    assert_eq!(f.request("GET", &url(), "", "").await.code, 303);
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).expect("JSON-svar")
    }
}
impl Fixture {
    async fn new() -> Self {
        Self::with_server_settings(None).await
    }
    async fn with_server_settings(test_settings: Option<files::Settings>) -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-runs")
            .join(secrets::token().unwrap());
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let files = files::Files::new(root.clone()).unwrap();
        let live_io = test_settings.is_some();
        let previous = files.load().unwrap();
        let mut settings = test_settings.unwrap_or_else(|| previous.clone());
        settings.config.port = listener.local_addr().unwrap().port();
        settings.config.permission_timeout_s = 1;
        files.save(&previous, &settings).unwrap();
        let (svc, (frames, events), _server, _watch, _logs) =
            start(root, true, live_io, Some(listener)).await.unwrap();
        let token = svc.secrets.hook_token().unwrap();
        let mut fixture = Self {
            svc,
            frames,
            events,
            cookie: String::new(),
            token,
            _watch,
            _server,
            _logs,
        };
        let link = fixture.svc.http.url().unwrap();
        let url = link.split_once("/ui").unwrap().1;
        let login = fixture.request("GET", &format!("/ui{url}"), "", "").await;
        assert_eq!(login.code, 303);
        fixture.cookie = login
            .headers
            .lines()
            .find_map(|l| {
                l.to_ascii_lowercase().starts_with("set-cookie:").then(|| {
                    l.split_once(':')
                        .unwrap()
                        .1
                        .trim()
                        .split(';')
                        .next()
                        .unwrap()
                        .to_owned()
                })
            })
            .unwrap();
        fixture
    }
    async fn request(&self, method: &str, path: &str, extra: &str, body: &str) -> Reply {
        let port = self.svc.http.port();
        let mut conn = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let msg = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        conn.write_all(msg.as_bytes()).await.unwrap();
        let mut result = Vec::new();
        conn.read_to_end(&mut result).await.unwrap();
        let full = String::from_utf8(result).unwrap();
        let (headers, body) = full.split_once("\r\n\r\n").unwrap();
        Reply {
            code: headers.split_whitespace().nth(1).unwrap().parse().unwrap(),
            headers: headers.into(),
            body: body.into(),
        }
    }
    async fn api(&self, op: &str, body: Value) -> Reply {
        self.request(
            "POST",
            &format!("/api/{op}"),
            &format!("Cookie: {}\r\nX-DeckStream: 1\r\n", self.cookie),
            &body.to_string(),
        )
        .await
    }
    async fn hook(&self, event: &str, body: Value) -> Reply {
        self.request(
            "POST",
            &format!("/hooks/claude/{event}"),
            &format!("Authorization: Bearer {}\r\n", self.token),
            &body.to_string(),
        )
        .await
    }
    async fn queued(&self) {
        for _ in 0..50 {
            if !self.svc.live.lock().await.agents.queue().is_empty() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await
        }
        panic!("Ingen fråga i kö")
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn editor_requires_session_and_rejects_foreign_origin() {
    let f = Fixture::new().await;
    assert_eq!(f.request("GET", "/ui", "", "").await.code, 401);
    assert_eq!(
        f.request("POST", "/api/state", "X-DeckStream: 1\r\n", "{}")
            .await
            .code,
        403
    );
    assert_eq!(
        f.request(
            "POST",
            "/api/state",
            &format!("Cookie: {}\r\n", f.cookie),
            "{}"
        )
        .await
        .code,
        403
    );
    assert_eq!(
        f.request(
            "POST",
            "/api/state",
            &format!(
                "Cookie: {}\r\nX-DeckStream: 1\r\nOrigin: http://other.invalid\r\n",
                f.cookie
            ),
            "{}"
        )
        .await
        .code,
        403
    );
    assert_eq!(
        f.request("POST", "/hooks/claude/SessionStart", "", "{}")
            .await
            .code,
        401
    );
    assert_eq!(f.api("state", json!({})).await.code, 200);
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn save_undo_reload_and_preview_on_virtual_deck() {
    let f = Fixture::new().await;
    let mut snapshot = f.api("state", json!({})).await.json();
    let previous = snapshot["layout"]["pages"][0]["name"].clone();
    snapshot["layout"]["pages"][0]["name"] = json!("Testhem");
    assert_eq!(f.api("save", snapshot.clone()).await.code, 200);
    assert_eq!(f.api("save", snapshot).await.code, 400);
    assert_eq!(
        f.api("state", json!({})).await.json()["layout"]["pages"][0]["name"],
        "Testhem"
    );
    assert_eq!(f.api("undo", json!({})).await.code, 200);
    assert_eq!(
        f.api("state", json!({})).await.json()["layout"]["pages"][0]["name"],
        previous
    );
    let preview = f.api("preview", json!({"page":"hem"})).await.json();
    assert_eq!(preview["keys"].as_array().unwrap().len(), 32);
    assert!(preview["keys"][0].as_str().unwrap().starts_with("iVBOR"));
    let mut disk = f.svc.files.load().unwrap();
    disk.layout.pages[0].name = "Ändrad för hand".into();
    files::atomic_write(
        &f.svc.files.root.join("layout.json"),
        &serde_json::to_vec(&disk.layout).unwrap(),
    )
    .unwrap();
    for _ in 0..40 {
        if f.svc.live.lock().await.settings.layout.pages[0].name == "Ändrad för hand" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("Filbevakningen laddade inte om");
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn permission_lifecycle_uses_real_http_and_virtual_keys() {
    let f = Fixture::new().await;
    let request =
        json!({"session_id":"one","tool_name":"Read","tool_input":{"file_path":"README.md"}});
    let answer = async {
        f.queued().await;
        assert_eq!(
            f.api("press", json!({"key":8,"edge":"down","page":"hem"}))
                .await
                .code,
            200
        );
        f.api("press", json!({"key":8,"edge":"up","page":"hem"}))
            .await;
    };
    let (decision, _) = tokio::join!(f.hook("PermissionRequest", request.clone()), answer);
    assert_eq!(
        decision.json()["hookSpecificOutput"]["decision"]["behavior"],
        "allow"
    );
    let answered_elsewhere = async {
        f.queued().await;
        f.hook("PreToolUse", json!({"session_id":"one"})).await;
    };
    let (decision, _) = tokio::join!(
        f.hook("PermissionRequest", request.clone()),
        answered_elsewhere
    );
    assert_eq!(decision.json(), json!({}));
    assert_eq!(f.hook("PermissionRequest", request).await.json(), json!({}));
    assert!(f.svc.live.lock().await.agents.queue().is_empty());
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "Körs med lokal Chromium och Playwright"]
async fn browser_against_real_server() {
    let f = Fixture::new().await;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let result = tokio::process::Command::new("node")
        .arg("tools/test-editor-live.mjs")
        .current_dir(root)
        .env("DECKSTREAM_TEST_URL", f.svc.http.url().unwrap())
        .env(
            "DECKSTREAM_TEST_LAYOUT",
            f.svc.files.root.join("layout.json"),
        )
        .status()
        .await
        .unwrap();
    assert!(result.success());
    assert_eq!(
        f.svc.secrets.user_get("webblasartest").unwrap().as_deref(),
        Some("provvarde-tva")
    );
}
