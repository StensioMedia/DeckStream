use super::*;
use deckstream_core::model::{Metric, Thresholds};
use deckstream_core::runtime::Level;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const REPORT: &str = r#"{"cpu":80,"mem":91,"disk":[{"mount":"/","pct":42}],"load":[1,1,1],
"uptime_s":86401,"failed":[],"apt":3,"services":{"nginx":"inactive","mail.timer":"active"},
"timers":{"mail.timer":{"last":"2026-11-27 07:00","result":"success"}}}"#;

#[test]
fn stopped_service_and_missing_unit_are_red_and_limits_are_inclusive() {
    let m = Metrics::parse(REPORT).unwrap();
    let limits = Thresholds::default();
    for (kind, name, level) in [
        (Metric::Cpu, None, Level::Warning),
        (Metric::Mem, None, Level::Error),
        (Metric::Service, Some("nginx"), Level::Error),
        (Metric::Service, Some("missing"), Level::Error),
        (Metric::Timer, Some("mail.timer"), Level::Ok),
        (Metric::Summary, None, Level::Error),
        (Metric::Disk, None, Level::Ok),
        (Metric::Apt, None, Level::Warning),
    ] {
        assert_eq!(m.tile(kind, name, &limits).level, level);
    }
    assert!(Metrics::parse(&REPORT.replace("91", "110")).is_err());
    assert!(Metrics::parse("{}").is_err());
}

#[test]
fn summary_agrees_with_timer_service_and_overfull_disk() {
    let normal = REPORT
        .replace("80", "10")
        .replace("91", "20")
        .replace("inactive", "active");
    let limits = Thresholds::default();
    for (report, metric, name, level) in [
        (
            normal.replace("42", "104"),
            Metric::Disk,
            None,
            Level::Error,
        ),
        (
            normal.replace("success", "failed"),
            Metric::Timer,
            Some("mail.timer"),
            Level::Error,
        ),
        (
            normal.replace("2026-11-27 07:00", "n/a"),
            Metric::Timer,
            Some("mail.timer"),
            Level::Warning,
        ),
        (
            normal.replace("\"nginx\":\"active\"", "\"nginx\":\"activating\""),
            Metric::Service,
            Some("nginx"),
            Level::Warning,
        ),
    ] {
        let m = Metrics::parse(&report).unwrap();
        assert_eq!(m.tile(metric, name, &limits).level, level);
        assert_eq!(m.tile(Metric::Summary, None, &limits).level, level);
        assert_eq!(m.tile(Metric::Cpu, None, &limits).level, Level::Ok);
    }
    assert!(Metrics::parse(&normal.replace("42", "-3")).is_err());
}

#[tokio::test]
async fn http_status_round_trip_does_not_require_ssh() {
    let sock = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/health", sock.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut client, _) = sock.accept().await.unwrap();
        let mut request = Vec::new();
        let mut buf = [0; 512];
        while !request.windows(4).any(|part| part == b"\r\n\r\n") {
            let n = client.read(&mut buf).await.unwrap();
            assert!(n > 0 && request.len() < 8192);
            request.extend_from_slice(&buf[..n]);
        }
        let header = String::from_utf8(request).unwrap();
        assert!(header.starts_with("GET /health HTTP/"));
        assert!(
            header
                .to_ascii_lowercase()
                .contains("authorization: bearer test-only")
        );
        client
            .write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
    });
    let h = ServerIo::default()
        .http("GET", &url, Some("test-only"), None, Duration::from_secs(3))
        .await
        .unwrap();
    assert_eq!(h.status, 503);
    server.await.unwrap();
}

#[tokio::test]
async fn hung_server_times_out_and_other_tasks_keep_running() {
    let sock = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/unanswered", sock.local_addr().unwrap());
    let io = ServerIo::default();
    let warmup = async {
        let (mut client, _) = sock.accept().await.unwrap();
        let mut request = [0; 4096];
        assert!(client.read(&mut request).await.unwrap() > 0);
        client
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n")
            .await
            .unwrap();
        client
    };
    let (ready, _connected_client) = tokio::time::timeout(Duration::from_secs(6), async {
        tokio::join!(
            io.http("GET", &url, None, None, Duration::from_secs(5)),
            warmup
        )
    })
    .await
    .unwrap();
    ready.unwrap();
    let poll = tokio::spawn(async move {
        io.http("GET", &url, None, None, Duration::from_millis(450))
            .await
    });
    tokio::task::yield_now().await;
    assert!(!poll.is_finished());
    assert_eq!(
        poll.await.unwrap().unwrap_err().kind(),
        std::io::ErrorKind::TimedOut
    );
}
