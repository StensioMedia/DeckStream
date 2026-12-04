use super::super::ServerIo;
use super::*;
use std::collections::BTreeMap;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

async fn listener() -> (TcpListener, String) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    (listener, url)
}

struct Request {
    line: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

async fn read_request(socket: &mut TcpStream) -> Request {
    let mut buffer = Vec::new();
    let end = loop {
        if let Some(at) = buffer.windows(4).position(|v| v == b"\r\n\r\n") {
            break at + 4;
        }
        let mut chunk = [0; 4096];
        let count = socket.read(&mut chunk).await.unwrap();
        assert!(count > 0 && buffer.len() < 32768);
        buffer.extend_from_slice(&chunk[..count]);
    };
    let text = std::str::from_utf8(&buffer[..end]).unwrap();
    let line = text.lines().next().unwrap().to_owned();
    let headers: BTreeMap<_, _> = text
        .lines()
        .skip(1)
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            Some((key.to_ascii_lowercase(), value.trim().to_owned()))
        })
        .collect();
    let length: usize = headers
        .get("content-length")
        .map_or(0, |s| s.parse().unwrap());
    while buffer.len() < end + length {
        let mut chunk = [0; 4096];
        let count = socket.read(&mut chunk).await.unwrap();
        assert!(count > 0);
        buffer.extend_from_slice(&chunk[..count]);
    }
    Request {
        line,
        headers,
        body: buffer[end..end + length].to_vec(),
    }
}

async fn reply(socket: &mut TcpStream, body: &[u8], head: bool) {
    let headers = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
        body.len()
    );
    socket.write_all(headers.as_bytes()).await.unwrap();
    if !head {
        socket.write_all(body).await.unwrap();
    }
}

#[tokio::test]
async fn get_head_and_post_share_a_client_drain_bodies_and_preserve_wire_data() {
    let (listener, url) = listener().await;
    let body = "héj\r\nx=1&value=+";
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        for (index, method) in ["GET", "HEAD", "POST", "HEAD", "GET"]
            .into_iter()
            .enumerate()
        {
            let request = read_request(&mut socket).await;
            assert_eq!(request.line, format!("{method} / HTTP/1.1"));
            assert_eq!(request.headers["accept"], "*/*");
            if matches!(index, 2 | 3) {
                assert_eq!(request.headers["authorization"], "Bearer test-only");
            } else {
                assert!(!request.headers.contains_key("authorization"));
            }
            if index == 2 {
                assert_eq!(
                    request.headers["content-type"],
                    "application/x-www-form-urlencoded"
                );
                assert_eq!(request.body, body.as_bytes());
            } else {
                assert!(request.body.is_empty());
            }
            reply(&mut socket, &vec![b'a'; 128 * 1024], method == "HEAD").await;
        }
    });
    let io = ServerIo::default();
    for (index, method) in ["GET", "HEAD", "POST", "HEAD", "GET"]
        .into_iter()
        .enumerate()
    {
        let post = index == 2;
        let authenticated = matches!(index, 2 | 3);
        let result = io
            .clone()
            .http(
                method,
                &url,
                authenticated.then_some("test-only"),
                post.then_some(body),
                Duration::from_secs(5),
            )
            .await
            .unwrap();
        assert_eq!(result.status, 200);
    }
    server.await.unwrap();
}

#[tokio::test]
async fn redirects_are_returned_and_failed_posts_are_never_replayed() {
    let (listener, url) = listener().await;
    let location = format!("{url}must-not-follow");
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        assert!(read_request(&mut socket).await.line.starts_with("GET "));
        socket.write_all(format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        drop(socket);
        let (mut socket, _) = listener.accept().await.unwrap();
        assert!(read_request(&mut socket).await.line.starts_with("POST "));
        drop(socket);
        assert!(
            tokio::time::timeout(Duration::from_millis(200), listener.accept())
                .await
                .is_err()
        );
    });
    let io = ServerIo::default();
    assert_eq!(
        io.http("GET", &url, None, None, Duration::from_secs(5))
            .await
            .unwrap()
            .status,
        307
    );
    let error = io
        .http(
            "POST",
            &format!("{url}?fake-query-secret"),
            Some("fake-bearer-secret"),
            Some("fake-body-secret"),
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "HTTP-anropet misslyckades");
    server.await.unwrap();
}

#[tokio::test]
async fn total_deadline_includes_a_slow_body_even_while_data_arrives() {
    let (listener, url) = listener().await;
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        read_request(&mut socket).await;
        reply(&mut socket, b"", false).await;
        read_request(&mut socket).await;
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10000\r\n\r\nfirst")
            .await
            .unwrap();
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(40)).await;
            if socket.write_all(b"x").await.is_err() {
                break;
            }
        }
    });
    let io = ServerIo::default();
    io.http("GET", &url, None, None, Duration::from_secs(5))
        .await
        .unwrap();
    let start = Instant::now();
    let error = io
        .http("GET", &url, None, None, Duration::from_millis(180))
        .await
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() < Duration::from_secs(2));
    server.abort();
}

#[tokio::test]
async fn malformed_body_errors_exclude_server_bytes_url_and_credentials() {
    let (listener, url) = listener().await;
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        read_request(&mut socket).await;
        socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nfake-server-secret\r\n",
            )
            .await
            .unwrap();
    });
    let error = ServerIo::default()
        .http(
            "GET",
            &format!("{url}?fake-query-secret"),
            Some("fake-token-secret"),
            None,
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "HTTP-svaret kunde inte läsas");
    server.await.unwrap();
}

#[test]
fn input_validation_preserves_protocol_and_credential_limits() {
    for (method, url, token, body) in [
        ("TRACE", "http://a", None, None),
        ("GET", "file:///a", None, None),
        ("GET", "http://a\n", None, None),
        ("GET", "https://a", Some("ab\rc"), None),
        ("GET", "https://a", Some(""), None),
        ("POST", "https://a", None, Some("a\0b")),
        ("HEAD", "http://a", None, Some("x")),
        ("HEAD", "http://a", None, Some("")),
    ] {
        assert!(validate(method, url, token, body).is_err());
    }
    assert!(
        validate(
            "POST",
            "https://a",
            None,
            Some(&"x".repeat(1024 * 1024 + 1))
        )
        .is_err()
    );
    assert!(
        validate(
            "POST",
            "https://a",
            Some("abc"),
            Some(&"x".repeat(1024 * 1024))
        )
        .is_ok()
    );
}

#[test]
fn total_deadline_includes_waiting_for_client_initialization() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let blocker = runtime.spawn_blocking(move || {
        entered_tx.send(()).unwrap();
        release_rx.recv().unwrap();
    });
    entered_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    runtime.block_on(async {
        let (listener, url) = listener().await;
        let error = ServerIo::default()
            .http("GET", &url, None, None, Duration::from_millis(80))
            .await
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        release_tx.send(()).unwrap();
        blocker.await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(150), listener.accept())
                .await
                .is_err()
        );
    });
}

#[tokio::test]
async fn head_with_any_body_is_rejected_before_client_initialization() {
    let cache = OnceCell::new();
    for body in ["", "x"] {
        let error = send(
            &cache,
            "HEAD",
            "http://127.0.0.1:0/",
            None,
            Some(body),
            Duration::from_secs(1),
        )
        .await
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(cache.get().is_none());
    }
}
