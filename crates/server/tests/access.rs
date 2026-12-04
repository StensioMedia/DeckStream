#![cfg(test)]

use deckstream_server::{Backend, ConfigReply, Endpoint, make_router, serve};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Default)]
struct CountCalls(AtomicUsize);

impl Backend for CountCalls {
    fn call<'a>(
        &'a self,
        _: Endpoint,
        _: String,
        _: Value,
        _: deckstream_server::HookSource,
    ) -> ConfigReply<'a> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(json!({})) })
    }
}

async fn http(port: u16, method: &str, path: &str, host: &str, extra: &str) -> String {
    let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let body = if method == "POST" { "{}" } else { "" };
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{extra}Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    client.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        client.read_to_string(&mut response),
    )
    .await
    .unwrap()
    .unwrap();
    response
}

async fn check_login(port: u16, host: &str) {
    let login = http(port, "GET", "/ui?t=test-login", host, "")
        .await
        .to_ascii_lowercase();
    assert!(login.starts_with("http/1.1 303"));
    for attr in [
        "set-cookie: deckstream=test-session",
        "httponly",
        "samesite=strict",
        "location: /ui",
        "cache-control: no-store",
    ] {
        assert!(login.contains(attr));
    }
    assert!(
        http(port, "GET", "/ui/editor.js", host, "")
            .await
            .starts_with("HTTP/1.1 403")
    );
}

#[tokio::test]
async fn cookie_token_and_origin_are_checked_before_dispatch() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let host = format!("127.0.0.1:{port}");
    let backend = Arc::new(CountCalls::default());
    let router = make_router(
        backend.clone(),
        port,
        "test-hook".into(),
        "test-login".into(),
        "test-session".into(),
    );
    let server = tokio::spawn(serve(listener, router));
    check_login(port, &host).await;
    let valid = "Cookie: deckstream=test-session\r\nX-DeckStream: 1\r\n";
    for (hostname, headers) in [
        (host.as_str(), "X-DeckStream: 1\r\n".into()),
        (&host, "Cookie: deckstream=test-session\r\n".into()),
        ("example.invalid", valid.to_owned()),
        (&host, format!("{valid}Origin: https://example.invalid\r\n")),
        (&host, format!("{valid}X-DeckStream: 1\r\n")),
    ] {
        let rejected = http(port, "POST", "/api/state", hostname, &headers).await;
        assert!(rejected.starts_with("HTTP/1.1 403"));
    }
    let missing_token = http(port, "POST", "/hooks/claude/Stop", &host, "").await;
    assert!(missing_token.starts_with("HTTP/1.1 401"));
    assert_eq!(backend.0.load(Ordering::SeqCst), 0);
    let same_origin = format!("{valid}Origin: http://{host}\r\n");
    assert!(
        http(port, "POST", "/api/state", &host, &same_origin)
            .await
            .starts_with("HTTP/1.1 200")
    );
    let auth = "Authorization: Bearer test-hook\r\n";
    assert!(
        http(port, "POST", "/hooks/claude/Stop", &host, auth)
            .await
            .starts_with("HTTP/1.1 200")
    );
    assert_eq!(backend.0.load(Ordering::SeqCst), 2);
    server.abort();
}
